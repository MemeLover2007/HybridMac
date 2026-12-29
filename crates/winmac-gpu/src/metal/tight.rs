//! mac (`WINMAC_METAL_TIGHT=1`, off unless set): the Metal side of
//! `crate::tight`, which says why, when and what goes.
//!
//! It costs a Mac with enough memory nothing: the figures come with the look
//! at the heaps that `super::texture::evict_unused` takes every 15 frames
//! anyway (`super::governor::sample_heaps`), and each frame only the bridge's
//! count of errors is read. After an error the look comes at once.
//!
//! While it is tight the bridge is given a target ([`target`]), as by the
//! governor: above it empty heaps go back at once, and the memory of commands
//! at rest goes too (tools/metal/bridge/tight-memory.h).
//!
//! On a Mac with enough memory `WINMAC_METAL_TIGHT_GB` brings the first two
//! levels, and `WINMAC_M4_ERHOLUNG_TEST=30000,32000,34000` what follows work
//! that was lost: three submissions, some seven seconds apart in a world, are
//! taken for lost for want of memory though they ran.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use super::bridge::MemoryArgs;
use crate::tight::{Guard, Level, Look};

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::switch::on("WINMAC_METAL_TIGHT");
        if on {
            tracing::info!(
                "WINMAC_METAL_TIGHT=1: when the graphics memory is nearly full, or work was lost for want of it, what can be done without goes"
            );
        }
        on
    })
}

/// A smaller limit for the run (`WINMAC_METAL_TIGHT_GB`).
fn asked() -> Option<&'static str> {
    static ASKED: OnceLock<Option<String>> = OnceLock::new();
    ASKED.get_or_init(|| std::env::var("WINMAC_METAL_TIGHT_GB").ok()).as_deref()
}

struct Now {
    guard: Guard,
    began: Option<Instant>,
    share: u64,
    lines: u32,
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);
/// What the last look said, for whoever asks many times a frame.
static LEVEL: AtomicU8 = AtomicU8::new(0);
static TARGET: AtomicU64 = AtomicU64::new(0);
static OVER: AtomicU64 = AtomicU64::new(0);
/// The bridge's count of errors at the last frame.
static ERRORS: AtomicU64 = AtomicU64::new(0);
/// So many changes of the level are said.
const LINES: u32 = 200;

pub(crate) fn level() -> Level {
    Level::of(LEVEL.load(Relaxed))
}

/// What the device is to stay under, in bytes; 0: it is not tight.
pub(crate) fn target() -> u64 {
    TARGET.load(Relaxed)
}

/// The bytes past it.
pub(crate) fn over() -> u64 {
    OVER.load(Relaxed)
}

/// What the rules go by of what the bridge says.
fn look_of(memory: &MemoryArgs, at_ms: u64, asked: Option<&str>) -> Look {
    Look {
        at_ms,
        allocated: memory.allocated,
        resident: memory.residency,
        limit: crate::tight::limit(memory.working_set, asked),
        lost: crate::tight::lost_in(memory.detail).unwrap_or(0),
    }
}

/// The bridge has said what the device holds.
pub(crate) fn told(memory: &MemoryArgs) {
    if !on() {
        return;
    }
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    let now = now.get_or_insert_with(|| Now { guard: Guard::default(), began: None, share: 1000, lines: 0 });
    let before = level();
    let look = look_of(memory, now.began.get_or_insert_with(Instant::now).elapsed().as_millis() as u64, asked());
    let level = now.guard.look(&look);
    LEVEL.store(level as u8, Relaxed);
    TARGET.store(now.guard.target(), Relaxed);
    OVER.store(now.guard.over(), Relaxed);
    let share = now.guard.share();
    let eased = if share < now.share { crate::pager::ease(share) } else { None };
    if (level != before || share < now.share) && now.lines < LINES {
        now.lines += 1;
        let mib = |b: u64| b >> 20;
        let (used, limit) = now.guard.figures();
        tracing::warn!(
            used_mib = mib(used),
            limit_mib = mib(limit),
            named_mib = mib(look.limit),
            resident_mib = mib(look.resident),
            lost = look.lost,
            "WINMAC_METAL_TIGHT: the graphics memory was {before:?} and is {level:?}{}",
            eased.map_or(String::new(), |(own, put)| format!(
                "; the title has room for {} MB of what it streams now instead of {} MB, so the finest levels go",
                mib(put),
                mib(own)
            ))
        );
    }
    now.share = share;
}

/// Once a frame. After an error the bridge is asked at once whether it was for want of memory. True if what can go is to
/// go in this frame.
pub(crate) fn frame(frame: u64) -> bool {
    if !on() {
        return false;
    }
    let Some(m) = super::metal() else { return false };
    let errors = m.errors();
    if ERRORS.swap(errors, Relaxed) == errors {
        return false;
    }
    super::governor::look_at_heaps(m, frame);
    if level() != Level::Lost {
        return false;
    }
    // Once more, with the target that this look brought: the bridge lets go of its own part.
    super::governor::look_at_heaps(m, frame);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each number of the bridge's answer goes where the rules look for it, and an order lost for want of memory is seen with
    /// the same look.
    #[test]
    fn the_rules_get_the_bridges_numbers() {
        let gib = |n: u64| n << 30;
        let said = MemoryArgs {
            target: gib(1),
            detail: 0x4c4f_5354 << 32 | 3,
            allocated: gib(11),
            working_set: gib(12),
            pruned: gib(2),
            tex: gib(3),
            tex_used: gib(4),
            rt: gib(5),
            rt_used: gib(6),
            buf: gib(7),
            buf_used: gib(8),
            residency: gib(9),
            phys_footprint: gib(14),
        };
        let look = look_of(&said, 17, None);
        assert_eq!((look.at_ms, look.allocated, look.resident, look.limit, look.lost), (17, gib(11), gib(9), gib(12), 3));
        assert_eq!(Guard::default().look(&look), Level::Lost);
        // An answer of an older bridge, and a smaller limit asked for.
        let look = look_of(&MemoryArgs { detail: 1, ..said }, 18, Some("10"));
        assert_eq!((look.limit, look.lost), (gib(10), 0));
        assert_eq!(Guard::default().look(&look), Level::Close);
        for level in [Level::Calm, Level::Near, Level::Close, Level::Lost] {
            assert_eq!(Level::of(level as u8), level);
        }
    }
}
