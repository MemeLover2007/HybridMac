//! mac: what the settings menu (`winmac_hle::settings`) changes on the
//! native Metal backend while the title runs: frame generation,
//! the present filter and the frame-rate counter, each read once from the
//! environment by the bridge until now. Asked for from any thread; the
//! presenting thread gives what is asked to the bridge ahead of its next
//! present (tools/macos/metal-bridge.sh, entry 18, op 2), so the bridge
//! changes them between two presents and on the thread that presents.


use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// One of the bridge's options, by its number there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Live {
    /// Frame generation: 0 off, 1 Apple's MetalFX, 2 AMD's Redstone.
    FrameGeneration = 0,
    /// The frame-rate counter: 0 off, 1 on.
    FrameCounter = 1,
    /// The present filter: 0 nearest, 1 linear, 2 MetalFX spatial.
    PresentFilter = 2,
    /// Optional input legend. 0 hides it, 1 follows the active pad, 2..=5 are keyboard layouts.
    /// 3 and 4 were options of frame generation that are always on now.
    InputGuide = 5,
    /// HDR's dark tones and colours: 0 as the title means them, 1 as the usual picture looks here.
    HdrLook = 6,
    /// Anti-lag ([`crate::anti_lag`]): 0 off, 1 on.
    AntiLag = 7,
}

const OPTIONS: usize = 8;
/// Nothing asked, or nothing answered yet.
const NONE: u32 = u32::MAX;

/// What is asked and not yet given to the bridge.
static ASKED: [AtomicU32; OPTIONS] = [const { AtomicU32::new(NONE) }; OPTIONS];
/// The one thing a present reads while nothing is asked.
static PENDING: AtomicBool = AtomicBool::new(false);
/// What the bridge last answered: the value in the low byte, the next byte
/// 0 when this Mac does not have the option (frame generation: which kinds
/// it has, as bits), and [`REFUSED`].
static ANSWERED: [AtomicU32; OPTIONS] = [const { AtomicU32::new(NONE) }; OPTIONS];
/// The value given is not the one asked for.
const REFUSED: u32 = 1 << 16;

/// AMD's Redstone is chosen and cannot make the title's picture, as the last present said
/// (tools/metal/bridge/fg-instead.h): 0 it can or is not chosen, [`NOBODY`] or [`METALFX`].
static INSTEAD: AtomicU32 = AtomicU32::new(0);
/// No pictures are made then: this Mac has no other way.
const NOBODY: u32 = 1;
/// MetalFX makes them in its place.
const METALFX: u32 = 2;

/// One more at every answer of the bridge: an open menu sees a new one without a look at every option.
static ANSWERS: AtomicU32 = AtomicU32::new(0);

/// How often the bridge has answered.
pub fn answers() -> u32 {
    ANSWERS.load(Ordering::Acquire)
}

impl Live {
    /// The value that means "as the environment says" to the bridge.
    const fn environment(self) -> u32 {
        match self {
            Live::FrameCounter | Live::HdrLook | Live::AntiLag => 2,
            Live::FrameGeneration | Live::PresentFilter => 3,
            Live::InputGuide => 0,
        }
    }
}

/// Asks for `option` to be `value` from the next present on; `None`: as
/// the option's environment variable says (the launcher's choice).
pub fn ask(option: Live, value: Option<u32>) {
    ASKED[option as usize].store(value.unwrap_or(option.environment()), Ordering::Release);
    PENDING.store(true, Ordering::Release);
}

/// What the button guide's keys are to say, not yet given to the bridge.
static GUIDE_KEYS: Mutex<Option<String>> = Mutex::new(None);

/// The button guide ([`Live::InputGuide`]) with a player's own keys: eight words with a tab between them. `None`: the
/// keys that it has itself.
pub fn guide_keys(words: Option<String>) {
    *GUIDE_KEYS.lock().unwrap_or_else(|e| e.into_inner()) = Some(words.unwrap_or_default());
    PENDING.store(true, Ordering::Release);
}

/// What waits of it, after [`take`].
pub(crate) fn take_guide_keys() -> Option<String> {
    GUIDE_KEYS.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Asks for what the environment says, unless something else is asked already.
#[cfg(any(windows, test))]
pub(crate) fn ask_environment(option: Live) {
    let asked = &ASKED[option as usize];
    if asked.compare_exchange(NONE, option.environment(), Ordering::AcqRel, Ordering::Relaxed).is_ok() {
        PENDING.store(true, Ordering::Release);
    }
}

/// What the bridge last said `option` is, and whether this Mac has it;
/// `None` before the first present after something was asked of it. For
/// frame generation it is who really makes the pictures
/// ([`redstone_cannot`]).
pub fn state(option: Live) -> Option<(u32, bool)> {
    match ANSWERED[option as usize].load(Ordering::Acquire) {
        NONE => None,
        v => {
            let value = match (option, v & 0xFF, INSTEAD.load(Ordering::Relaxed)) {
                (Live::FrameGeneration, 2, METALFX) => 1,
                (Live::FrameGeneration, 2, NOBODY) => 0,
                (_, value, _) => value,
            };
            Some((value, v & 0xFF00 != 0))
        }
    }
}

/// Whether frame generation is on with AMD's Redstone chosen, and Redstone
/// cannot make this picture: [`state`] says who does.
pub fn redstone_cannot() -> bool {
    INSTEAD.load(Ordering::Relaxed) != 0
}

/// What a present said of it.
pub(crate) fn presented(instead: u32) {
    if INSTEAD.load(Ordering::Relaxed) != instead {
        INSTEAD.store(instead, Ordering::Relaxed);
        ANSWERS.fetch_add(1, Ordering::Release);
    }
}

/// Whether the bridge gave `option` another value than the one last asked for.
pub fn refused(option: Live) -> bool {
    match ANSWERED[option as usize].load(Ordering::Acquire) {
        NONE => false,
        v => v & REFUSED != 0,
    }
}

/// The title's frame reset begins (no caller at present: a hook of the title's frame reset would call it): the
/// render targets it gives up from here on may be released once nothing
/// uses them (`WINMAC_METAL_TARGET_EVICT`, `crate::metal::texture`).
pub fn frame_reset_begins() {
    #[cfg(windows)]
    crate::metal::texture::frame_reset_begins();
}

/// Asked by the settings menu before a change that makes the title reset
/// its frame (a row marked "now, resets", the upscaler's mode): `Some` with
/// a line for the panel when the change is refused, the device having too
/// little memory left for the title's old and new render targets together
/// (`WINMAC_METAL_GOVERNOR=1`, `crate::metal::governor`). `None`: go on.
pub fn reset_refused() -> Option<String> {
    #[cfg(windows)]
    return crate::metal::governor::reset_refusal();
    #[cfg(not(windows))]
    None
}

/// Whether anything asked waits for the bridge.
pub(crate) fn pending() -> bool {
    PENDING.load(Ordering::Acquire)
}

/// What waits for the bridge: each option's number and the value asked.
pub(crate) fn take() -> Vec<(u64, u64)> {
    PENDING.store(false, Ordering::Release);
    (0..OPTIONS)
        .filter_map(|i| match ASKED[i].swap(NONE, Ordering::AcqRel) {
            NONE => None,
            v => Some((i as u64, u64::from(v))),
        })
        .collect()
}

/// The bridge's answer for option `slot`, asked to be `asked`.
pub(crate) fn answered(slot: u64, asked: u64, value: u64, has: u64) {
    let Some(a) = ANSWERED.get(slot as usize) else {
        return;
    };
    let refused = if slot == Live::FrameGeneration as u64 && asked < 3 && asked != value { REFUSED } else { 0 };
    a.store((value as u32 & 0xFF) | (has as u32 & 0xFF) << 8 | refused, Ordering::Release);
    ANSWERS.fetch_add(1, Ordering::Release);
    if slot == Live::AntiLag as u64 {
        crate::anti_lag::turned(value != 0);
    }
    #[cfg(windows)]
    if slot == Live::FrameGeneration as u64 {
        crate::metal::world::turned(value != 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_is_taken_once_and_default_is_the_environments_value() {
        // One test owns the statics.
        assert!(!pending());
        ask(Live::FrameGeneration, Some(1));
        ask(Live::PresentFilter, None);
        ask(Live::FrameGeneration, None);
        assert!(pending());
        assert_eq!(take(), vec![(0, 3), (2, 3)]);
        assert!(!pending());
        assert!(take().is_empty());
        assert_eq!(state(Live::FrameGeneration), None);
        answered(0, 3, 1, 1);
        answered(2, 3, 1, 0);
        answered(9, 1, 1, 1);
        assert_eq!(state(Live::FrameGeneration), Some((1, true)));
        assert!(!refused(Live::FrameGeneration), "what the environment says is never refused");
        // Redstone, on a Mac without its files.
        answered(0, 2, 0, 1);
        assert_eq!(state(Live::FrameGeneration), Some((0, true)));
        assert!(refused(Live::FrameGeneration));
        answered(0, 2, 2, 3);
        assert_eq!(state(Live::FrameGeneration), Some((2, true)));
        assert!(!refused(Live::FrameGeneration));
        // It has no plan for the title's size: the bridge says so with a present, and an open menu shows it.
        let before = answers();
        presented(2);
        assert_eq!((state(Live::FrameGeneration), redstone_cannot(), answers()), (Some((1, true)), true, before + 1));
        presented(2);
        assert_eq!(answers(), before + 1, "the same again is no news");
        answered(0, 2, 1, 3);
        assert_eq!((state(Live::FrameGeneration), redstone_cannot()), (Some((1, true)), true), "chosen once more, it is still MetalFX");
        answered(0, 3, 2, 2);
        presented(1);
        assert_eq!((state(Live::FrameGeneration), redstone_cannot()), (Some((0, true)), true), "and without MetalFX nobody");
        presented(0);
        assert_eq!((state(Live::FrameGeneration), redstone_cannot()), (Some((2, true)), false));
        assert_eq!(state(Live::PresentFilter), Some((1, false)));
        assert_eq!(state(Live::FrameCounter), None);
        // The guide's words wait for the bridge once, and nothing else is asked for with them.
        assert_eq!(take_guide_keys(), None);
        guide_keys(Some("X".to_owned()));
        assert!(pending() && take().is_empty() && !pending());
        assert_eq!([take_guide_keys(), take_guide_keys()], [Some("X".to_owned()), None]);
        guide_keys(None);
        assert_eq!((take().len(), take_guide_keys()), (0, Some(String::new())));
        // The question at the start gives way to what the settings asked for.
        ask(Live::FrameGeneration, Some(2));
        ask_environment(Live::FrameGeneration);
        assert_eq!(take(), vec![(0, 2)]);
        ask_environment(Live::FrameGeneration);
        assert_eq!(take(), vec![(0, 3)]);
    }
}
