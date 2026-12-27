//! mac: the picture without the title's displays, for frame generation.
//!
//! The title composes the world into the picture it shows and draws its
//! displays (map, icons, text) over it, blended. A made picture must not move
//! them with the world behind them. So the recorder tells the bridge
//! ([`super::stream::Kind::KeepWorld`]) to keep the picture as it is ahead of
//! the first blended draw on it; the made picture is of that, and the displays
//! are laid over it as they are (tools/metal/bridge/fg-guard.h).

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// Whether frame generation is on: from the environment, then as the bridge answers ([`crate::live`]).
static ON: AtomicBool = AtomicBool::new(false);
/// The title resources shown last: it turns between two or three.
static SHOWN: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static NEXT: AtomicUsize = AtomicUsize::new(0);
/// The present at which each of them was shown last, and the presents so far.
static SEEN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static PRESENTS: AtomicU64 = AtomicU64::new(0);
/// Not shown for this many presents: an ordinary target again, or another texture at the address.
const LATELY: u64 = 8;

/// `WINMAC_METALFX_FG_DISPLAYS=0`: the made picture is of the whole picture, as before.
fn wanted() -> bool {
    static WANTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WANTED.get_or_init(|| std::env::var("WINMAC_METALFX_FG_DISPLAYS").map_or(true, |v| v != "0"))
}

/// Read once at the first picture: frame generation as the launcher chose it.
fn begin() {
    static BEGUN: std::sync::Once = std::sync::Once::new();
    BEGUN.call_once(|| {
        let set = |name: &str| std::env::var(name).is_ok_and(|v| !v.is_empty() && v != "0");
        let asked = set("WINMAC_METALFX_FG") || set("WINMAC_REDSTONE_FG");
        turned(asked);
        // Only the bridge knows whether this Mac has it: its answer turns this off again.
        #[cfg(windows)]
        if asked {
            crate::live::ask_environment(crate::live::Live::FrameGeneration);
        }
    });
}

/// Frame generation was turned on or off.
pub(crate) fn turned(on: bool) {
    ON.store(on && wanted(), Ordering::Relaxed);
}

/// Asked at every blended draw.
#[inline(always)]
pub(crate) fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The window shows `resource` (0: nothing).
pub(crate) fn presented(resource: usize) {
    begin();
    let now = PRESENTS.fetch_add(1, Ordering::Relaxed) + 1;
    if resource == 0 {
        return;
    }
    let known = SHOWN.iter().position(|s| s.load(Ordering::Relaxed) == resource);
    let i = known.unwrap_or_else(|| NEXT.fetch_add(1, Ordering::Relaxed) % SHOWN.len());
    SEEN[i].store(now, Ordering::Relaxed);
    SHOWN[i].store(resource, Ordering::Relaxed);
}

/// Whether the window showed `resource` lately.
pub(crate) fn shown(resource: usize) -> bool {
    let now = PRESENTS.load(Ordering::Relaxed);
    SHOWN.iter().zip(&SEEN).any(|(s, at)| {
        s.load(Ordering::Relaxed) == resource && now.saturating_sub(at.load(Ordering::Relaxed)) <= LATELY
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_four_pictures_are_known_and_a_fifth_takes_the_oldest_place() {
        // One test owns the statics.
        assert!(!shown(0x10));
        for r in [0x10, 0x20, 0x10, 0x30, 0x20, 0, 0x40] {
            presented(r);
        }
        assert!([0x10, 0x20, 0x30, 0x40].iter().all(|&r| shown(r)));
        presented(0x50);
        assert!(shown(0x50) && !shown(0x10) && shown(0x20));
        // One that is shown no more is forgotten, those that take turns stay.
        for _ in 0..6 {
            presented(0x60);
            presented(0x70);
        }
        assert!(shown(0x60) && shown(0x70) && !shown(0x50) && !shown(0x20) && !shown(0x40));
        turned(true);
        assert_eq!(on(), wanted());
        turned(false);
        assert!(!on());
    }
}
