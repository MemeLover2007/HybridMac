// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: three effects of the title that make the distance soft, for players who want it sharp (`WINMAC_HEAT_HAZE=0`,
//! `WINMAC_DISTANCE_BLUR=0`, `WINMAC_DEPTH_OF_FIELD=0`; the F10 menu changes each while the title runs).
//!
//! Each of them covers what is far away with a picture of half the size, or a smaller one still. How soft that looks depends on how large the
//! game's own picture is: half of 1280x720 is 640x360, however large the screen.
//!
//! - Depth of field: what the lens is not focused on is covered with a blurred picture of half the size. The last draw of it blends that
//!   picture over the sharp one, so without this draw the sharp one stays.
//! - Heat haze: two draws paint a picture of where hot ground makes the air flicker. A later program moves the pixels there and takes them from
//!   the picture of half the size.
//! - Distance blur: a dispatch writes a picture of how much the air between the eye and each pixel scatters its light. The same later program
//!   takes the softer pictures by it.
//!
//! For the last one `crate::air_whole` gives that later program the whole picture in place of the first of these softer ones.
//!
//! That later program also lays the light of the air over the picture, so it runs as always, and finds the pictures of the last two empty.
//! Then nothing flickers or softens, and it leaves out the costly part on its own.
//!
//! No program is changed for it, only what is recorded. So there is nothing to translate again, and the pipelines and their keys are the same
//! with and without the switches. The wobble under water is a third draw into the same picture, and stays.
//!
//! The programs are known by the [`mark`] of their hash, as in `crate::pipeline::keep_bounds`. A version of the title with other programs is
//! left as it is, and the log says so once.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use crate::pipeline::keep_bounds::mark;

/// The log target: a filter that shows the Metal backend's lines, as the starter's does, shows these.
const LOG: &str = "winmac_gpu::metal::screen_effects";

/// What can be left out, by its bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Effect {
    DepthOfField = 1,
    HeatHaze = 2,
    DistanceBlur = 4,
}

const EFFECTS: [Effect; 3] = [Effect::DepthOfField, Effect::HeatHaze, Effect::DistanceBlur];

impl Effect {
    const fn name(self) -> &'static str {
        match self {
            Effect::DepthOfField => "WINMAC_DEPTH_OF_FIELD",
            Effect::HeatHaze => "WINMAC_HEAT_HAZE",
            Effect::DistanceBlur => "WINMAC_DISTANCE_BLUR",
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Effect::DepthOfField => "depth of field",
            Effect::HeatHaze => "heat haze",
            Effect::DistanceBlur => "the blur of the distance",
        }
    }
}

/// What a title pipeline does for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Part {
    /// Nothing.
    #[default]
    None,
    /// The blurred picture over the sharp one.
    Blend,
    /// The picture of where the air flickers.
    Haze,
    /// The picture of how much the air scatters (a dispatch).
    Air,
    /// The later program that lays all of it over the picture (a dispatch). Never left out: see `crate::air_whole`.
    Lays,
    /// The last program for the picture, which also makes its corners darker. Never left out: see `crate::vignette`.
    Corners,
}

/// What becomes of a draw or dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Instead {
    Draw,
    /// It is left out; what is there stays.
    Nothing,
    /// It is left out, and what it writes is empty.
    Empty,
}

/// The programs, by the [`mark`] of their hash.
const KNOWN: [(u32, Part); 6] = [
    (0xf0c9_fc18, Part::Blend),
    // Where the air flickers, then the same made wider and drawn upwards, over what stands behind the hot ground.
    (0x6015_b99e, Part::Haze),
    (0x4d2f_dcc1, Part::Haze),
    (0x7ee8_2afa, Part::Air),
    // With hot air in the picture, and without.
    (0x32a9_983e, Part::Lays),
    (0x9110_ff2a, Part::Lays),
];

/// What is left out now, as bits of [`Effect`]. While it is 0 this is all a draw looks at.
static OFF: AtomicU8 = AtomicU8::new(0);
/// Which of the effects this version of the title has programs for that are known here.
static FOUND: AtomicU8 = AtomicU8::new(0);
/// The bit of [`Part::Lays`] in [`FOUND`].
const LAYS: u8 = 0x80;
/// What the F10 menu asks for, by effect: [`NOT_ASKED`], or whether the effect is there (1) or left out (0).
static ASKED: [AtomicU8; EFFECTS.len()] = [const { AtomicU8::new(NOT_ASKED) }; EFFECTS.len()];
const NOT_ASKED: u8 = 2;

/// The title makes its pipelines in the first seconds: after this many pictures, a program not seen will not come.
const LATEST: u64 = 1_800;

/// Whether a value of the environment asks for the effect to be left out: only `0` does.
fn left_out_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "0")
}

/// What the environment leaves out, read once.
fn environment() -> u8 {
    static BITS: OnceLock<u8> = OnceLock::new();
    *BITS.get_or_init(|| EFFECTS.iter().filter(|e| left_out_by(std::env::var(e.name()).ok().as_deref())).fold(0, |bits, &e| bits | e as u8))
}

/// What is left out, of what the environment and the menu ask for.
fn left_out(environment: u8, asked: [u8; EFFECTS.len()]) -> u8 {
    EFFECTS.iter().zip(asked).fold(0, |bits, (&e, asked)| match asked {
        0 => bits | e as u8,
        NOT_ASKED => bits | (environment & e as u8),
        _ => bits,
    })
}

fn settle() {
    let asked = std::array::from_fn(|i| ASKED[i].load(Ordering::Acquire));
    OFF.store(left_out(environment(), asked), Ordering::Release);
}

/// Before the title draws: the environment counts from here on, and the log says so.
pub(crate) fn announce() {
    settle();
    for e in EFFECTS.iter().filter(|&&e| off() & e as u8 != 0) {
        tracing::info!(target: LOG, "{}=0: the picture comes without {}", e.name(), e.words());
    }
}

/// From any thread: `effect` is there (`Some(true)`) or left out from the next draw on; `None`: as the environment says.
pub fn ask(effect: Effect, there: Option<bool>) {
    ASKED[(effect as u8).trailing_zeros() as usize].store(there.map_or(NOT_ASKED, u8::from), Ordering::Release);
    settle();
}

/// Whether `effect` is there now.
pub fn there(effect: Effect) -> bool {
    off() & effect as u8 == 0
}

/// Whether `effect` can be left out in this version of the title.
pub fn known(effect: Effect) -> bool {
    FOUND.load(Ordering::Relaxed) & effect as u8 != 0
}

/// What is left out now, as bits.
#[inline]
pub(crate) fn off() -> u8 {
    OFF.load(Ordering::Relaxed)
}

/// What a new pipeline with the programs `hashes` does.
pub(crate) fn part<'a>(hashes: impl IntoIterator<Item = &'a str>) -> Part {
    noted(part_of(&KNOWN, hashes))
}

/// This version of the title has a program for `part`.
fn noted(part: Part) -> Part {
    match part {
        Part::Corners => crate::vignette::found(),
        _ => {
            FOUND.fetch_or(if part == Part::Lays { LAYS } else { effect_of(part) }, Ordering::Relaxed);
        }
    }
    part
}

fn part_of<'a>(known: &[(u32, Part)], hashes: impl IntoIterator<Item = &'a str>) -> Part {
    hashes.into_iter().map(mark).find_map(|m| marked(known, m)).unwrap_or_default()
}

fn marked(known: &[(u32, Part)], mark: u32) -> Option<Part> {
    known.iter().find(|k| k.0 == mark).map(|k| k.1).or_else(|| crate::vignette::PROGRAMS.contains(&mark).then_some(Part::Corners))
}

/// The effect a part belongs to, as its bit; 0 for none.
const fn effect_of(part: Part) -> u8 {
    match part {
        Part::None | Part::Lays | Part::Corners => 0,
        Part::Blend => Effect::DepthOfField as u8,
        Part::Haze => Effect::HeatHaze as u8,
        Part::Air => Effect::DistanceBlur as u8,
    }
}

/// What becomes of a draw or dispatch of `part` while `off` is left out.
pub(crate) const fn instead(part: Part, off: u8) -> Instead {
    match part {
        _ if effect_of(part) & off == 0 => Instead::Draw,
        Part::Haze | Part::Air => Instead::Empty,
        _ => Instead::Nothing,
    }
}

/// A picture was shown: says once what was asked for and cannot be done.
#[cfg(any(windows, test))]
pub(crate) fn presented() {
    static PICTURES: AtomicU64 = AtomicU64::new(0);
    if PICTURES.load(Ordering::Relaxed) < LATEST && PICTURES.fetch_add(1, Ordering::Relaxed) + 1 == LATEST {
        let found = FOUND.load(Ordering::Relaxed);
        for e in missing(off(), found) {
            tracing::warn!("{}=0 changes nothing: this version of the game has other programs for {}", e.name(), e.words());
        }
        if found & LAYS == 0 && crate::air_whole::on() {
            tracing::warn!("haze stays as the game draws it: this version of the game has another program for it");
        }
        if !crate::vignette::known() && !crate::vignette::whole() {
            crate::vignette::said("this version of the game has other programs for it");
        }
    }
}

fn missing(off: u8, found: u8) -> impl Iterator<Item = Effect> {
    EFFECTS.into_iter().filter(move |&e| off & !found & e as u8 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELD: u8 = Effect::DepthOfField as u8;
    const HAZE: u8 = Effect::HeatHaze as u8;
    const AIR: u8 = Effect::DistanceBlur as u8;
    const ALL: u8 = FIELD | HAZE | AIR;
    const N: u8 = NOT_ASKED;

    #[test]
    fn only_a_zero_leaves_an_effect_out() {
        assert!(left_out_by(Some("0")) && left_out_by(Some(" 0 ")));
        for v in [None, Some(""), Some("1"), Some("off"), Some("00")] {
            assert!(!left_out_by(v), "{v:?}");
        }
    }

    #[test]
    fn the_menu_counts_more_than_the_environment() {
        assert_eq!(left_out(0, [N; 3]), 0, "nothing asked: the game's picture");
        assert_eq!(left_out(ALL, [N; 3]), ALL);
        assert_eq!(left_out(ALL, [1, N, N]), HAZE | AIR);
        assert_eq!(left_out(0, [N, 0, N]), HAZE);
        assert_eq!(left_out(0, [N, N, 0]), AIR);
        assert_eq!(left_out(HAZE, [0, 1, N]), FIELD);
    }

    /// It lays the light of the air over the picture: without it the haze of the distance would be gone.
    #[test]
    fn the_program_that_lays_the_air_over_the_picture_always_runs() {
        assert_eq!(KNOWN.iter().filter(|k| k.1 == Part::Lays).count(), 2);
        assert!((0..=ALL).all(|off| [Part::Lays, Part::Corners].iter().all(|&p| instead(p, off) == Instead::Draw)));
        assert_eq!(LAYS & ALL, 0, "a bit of its own");
    }

    #[test]
    fn what_is_asked_of_an_effect_is_its_own() {
        for e in EFFECTS {
            ask(e, Some(false));
            assert_eq!(off() & e as u8, e as u8, "{e:?}");
            assert!(!there(e));
            ask(e, Some(true));
            assert!(there(e));
            assert_eq!(off(), 0);
        }
    }

    #[test]
    fn each_switch_changes_its_own_programs_and_no_others() {
        for part in [Part::None, Part::Blend, Part::Haze, Part::Air] {
            assert_eq!(instead(part, 0), Instead::Draw, "{part:?} without a switch");
        }
        for off in 0..=ALL {
            let when = |bit: u8, i: Instead| if off & bit != 0 { i } else { Instead::Draw };
            assert_eq!(instead(Part::None, off), Instead::Draw);
            assert_eq!(instead(Part::Blend, off), when(FIELD, Instead::Nothing));
            assert_eq!(instead(Part::Haze, off), when(HAZE, Instead::Empty));
            assert_eq!(instead(Part::Air, off), when(AIR, Instead::Empty));
        }
    }

    #[test]
    fn a_program_is_known_by_its_mark_in_any_stage() {
        let known = [(mark("0123456789abcdef"), Part::Blend), (mark("8899aabbccddeeff"), Part::Haze)];
        assert_eq!(part_of(&known, ["ffffffffffffffff", "0123456789ABCDEF"]), Part::Blend);
        assert_eq!(part_of(&known, ["8899aabbccddeeff"]), Part::Haze);
        assert_eq!(part_of(&known, ["ffffffffffffffff"]), Part::None);
        assert_eq!(part_of(&known, []), Part::None);
        assert!(crate::vignette::PROGRAMS.iter().all(|&m| marked(&known, m) == Some(Part::Corners)));
    }

    /// Else the menu says that this version of the game has other programs, and offers nothing.
    #[test]
    fn a_program_that_was_found_is_noted() {
        let found = || (FOUND.load(Ordering::Relaxed), crate::vignette::known());
        assert_eq!((noted(Part::None), found()), (Part::None, (0, false)));
        assert_eq!((noted(Part::Haze), found()), (Part::Haze, (HAZE, false)));
        assert_eq!((noted(Part::Lays), found()), (Part::Lays, (HAZE | LAYS, false)));
        assert_eq!((noted(Part::Corners), found()), (Part::Corners, (HAZE | LAYS, true)));
    }

    #[test]
    fn no_mark_is_there_twice() {
        for (i, a) in KNOWN.iter().enumerate() {
            assert!(KNOWN[i + 1..].iter().all(|b| b.0 != a.0));
        }
        let all: std::collections::BTreeSet<u32> = KNOWN.iter().map(|k| k.0).chain(crate::vignette::PROGRAMS).collect();
        assert_eq!(all.len(), KNOWN.len() + crate::vignette::PROGRAMS.len());
        assert!(EFFECTS.iter().all(|&e| KNOWN.iter().any(|k| effect_of(k.1) == e as u8)), "each effect has a program");
    }

    #[test]
    fn what_this_version_of_the_game_does_not_have_is_said() {
        assert_eq!(missing(ALL, ALL).count(), 0);
        assert_eq!(missing(ALL, HAZE).collect::<Vec<_>>(), [Effect::DepthOfField, Effect::DistanceBlur]);
        assert_eq!(missing(HAZE, 0).collect::<Vec<_>>(), [Effect::HeatHaze]);
        assert_eq!(missing(0, 0).count(), 0, "nothing asked, nothing said");
    }
}
