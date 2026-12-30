// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: how much darker the title makes the corners of the picture (`WINMAC_VIGNETTE`, a share from 0 to 1; the F10 menu changes it while the
//! title runs). 1, or nothing: as the title does it, and then nothing here records anything.
//!
//! The title's last program for the picture, the one that lays its colours on, multiplies what is outside an ellipse with a colour, the more
//! the further out it is: with 1 where nothing happens, with the colour itself where all of it does. The colour and how much of it there is
//! come from a block of constants ([`BLOCK`]). There are twelve forms of that program (with grain, with masks and so on), and they all do it
//! the same way.
//!
//! So a colour that is nearer to white by the share ([`colour`]) gives exactly the picture in between: at 0 the one without a vignette, bit
//! for bit. The amount in the block would do as well, but the title also uses it for something else, a blur towards the edges that its
//! menus have.
//!
//! No program is changed for it, and none of the title's memory. For that one draw the GPU gets a copy of the block with the other colour, in
//! this order, with a barrier between the steps:
//!
//! 1. the block is copied as it is right then, all but the colour, which the processor has put there; and the address in the entry of the
//!    program's table that names the block is kept;
//! 2. that entry has the copy's address;
//! 3. the draw;
//! 4. the entry is what it was, before anything but the draws of the same pass can look.
//!
//! The processor reads the title's colour right before the list goes to the graphics chip, and not when the draw is recorded: until then the
//! title may still write its constants, as it may on the console. Whether it writes them even later shows in what the graphics chip found
//! there, which is looked at when the draw is long done, and the log says so once.
//!
//! What stays: a vignette with a colour of its own, as a red edge would be ([`tint`]). That is no darkening of the lens but something the
//! title wants to say. The bars and fades of a cutscene and the ring of a scope are drawn by others.
//!
//! What does not fit (other programs, no block where it is looked for, no memory) is left as the title does it, and the log says so once.
//! After an error of the graphics chip it stays off ([`crate::lent`]). For that it is looked at some more draws after the last one that had
//! a copy ([`wanted`]): one of the lists on their way may still have the error.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

/// What `card` has of the layer. On a Mac its tests have a graphics chip of their own there.
#[cfg(windows)]
mod chip {
    pub(super) use crate::descriptor::metal::{ENTRY_BYTES, Entry, make_again};
    pub(super) use crate::host::read_into;
    pub(super) use crate::metal::given::Use;
    pub(super) use crate::metal::memory::{Place as Held, pin};
    pub(super) use crate::metal::pages::Ours;
    pub(super) use crate::metal::{Handle, Stream};
}
#[cfg(all(test, not(windows)))]
#[path = "vignette/card_tests.rs"]
mod chip;
#[cfg(any(windows, test))]
mod card;
#[cfg(windows)]
pub(crate) use card::{Back, Colour, less, look_after};

pub(crate) const NAME: &str = "WINMAC_VIGNETTE";
/// The log target: a filter that shows the Metal backend's lines, as the starter's does, shows these.
const LOG: &str = "winmac_gpu::metal::vignette";

/// The programs, by the [`mark`](crate::pipeline::keep_bounds::mark) of their hash (`crate::screen_effects` looks for them).
pub(crate) const PROGRAMS: [u32; 12] = [
    0x16a9_0142, 0xf740_60ac, 0x5db8_b3c9, 0xfd70_6367, 0xfbf1_a84e, 0x887d_6003, 0x56f6_089c, 0x8ff8_02c9, 0xb7d5_9197, 0x1114_cb80,
    0xc966_dc5c, 0xc995_6554,
];

/// Where the program's table is (its root parameter), and at which dword it names the block.
pub(crate) const TABLE: usize = 1;
pub(crate) const BLOCK: u32 = 336;
/// The byte in the block where the colour is, three numbers, and the amount right behind them.
const COLOUR: u64 = 608;
const COLOUR_BYTES: u64 = 12;
const LOOKED: usize = 16;
/// How much of the block the programs read, and how much of it is copied at most. (The entry still says how long the title's is.)
const NEEDED: u64 = 1352;
const COPIED: u64 = 1536;

/// The share asked for by the environment and the menu, as bits of an `f32`. While it is 1 this is all a draw looks at.
static SHARE: AtomicU32 = AtomicU32::new(ALL);
const ALL: u32 = 1.0f32.to_bits();
/// What the menu asks for, or [`NOT_ASKED`].
static ASKED: AtomicU32 = AtomicU32::new(NOT_ASKED);
const NOT_ASKED: u32 = u32::MAX;
/// Whether this version of the title has a program that is known here.
static FOUND: AtomicBool = AtomicBool::new(false);
/// Whether an error of the graphics chip ended it.
static ENDED: AtomicBool = AtomicBool::new(false);
/// Whether the title asks for any where it draws: as one of its draws was last handed over with less than all of it.
static ASKS: AtomicU8 = AtomicU8::new(NOBODY_LOOKED);
const NOBODY_LOOKED: u8 = 0;
const NONE: u8 = 1;
const SOME: u8 = 2;
/// Whether the title wrote its vignette after a list with it was handed over.
static LATER: AtomicBool = AtomicBool::new(false);
/// At how many more draws it is looked whether the graphics chip had an error, once none gets a copy any more.
static WATCHED: AtomicU32 = AtomicU32::new(0);

/// The share a value of the environment asks for; none: it is no share.
fn share_by(value: &str) -> Option<f32> {
    value.trim().parse::<f32>().ok().filter(|s| (0.0..=1.0).contains(s))
}

fn environment() -> f32 {
    static ASKED: OnceLock<f32> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let value = std::env::var(NAME).unwrap_or_default();
        if value.trim().is_empty() {
            return 1.0;
        }
        share_by(&value).unwrap_or_else(|| {
            tracing::warn!("{NAME} is a share from 0 (none) to 1 (as the game does it), not {value:?}: the vignette is as the game does it");
            1.0
        })
    })
}

fn settle() {
    let share = match ASKED.load(Ordering::Acquire) {
        NOT_ASKED => environment(),
        asked => f32::from_bits(asked),
    };
    SHARE.store(share.to_bits(), Ordering::Release);
}

/// Before the title draws: the environment counts from here on, and the log says so.
pub(crate) fn announce() {
    settle();
    if !whole() {
        tracing::info!(target: LOG, "{NAME}={}: the corners of the picture get {} % of the game's vignette", share(), percent());
    }
}

/// From any thread: this share of the vignette (0 to 1) from the next draw on; `None`: as the environment says.
pub fn ask(share: Option<f64>) {
    let asked = share.map_or(NOT_ASKED, |s| if s.is_finite() { (s.clamp(0.0, 1.0) as f32).to_bits() } else { ALL });
    ASKED.store(asked, Ordering::Release);
    settle();
}

fn share() -> f32 {
    f32::from_bits(SHARE.load(Ordering::Relaxed))
}

/// How much of the vignette there is now, in percent.
pub fn percent() -> u32 {
    (share() * 100.0).round() as u32
}

/// Whether it can be changed in this version of the title.
pub fn known() -> bool {
    FOUND.load(Ordering::Relaxed)
}

/// Whether an error of the graphics chip ended it: then it is as the title does it until the next start, whatever is asked for.
pub fn ended() -> bool {
    ENDED.load(Ordering::Relaxed)
}

/// Whether the title itself has none where it draws at the moment, so that less of it changes nothing.
pub fn none_here() -> bool {
    ASKS.load(Ordering::Relaxed) == NONE
}

/// Whether it is as the title does it: then nothing is recorded for it.
#[inline]
pub(crate) fn whole() -> bool {
    SHARE.load(Ordering::Relaxed) == ALL
}

/// Whether a draw of the [`PROGRAMS`] is looked at at all. Not if there was never less of it than the title has.
#[inline]
pub(crate) fn wanted() -> bool {
    !whole() || WATCHED.load(Ordering::Relaxed) != 0
}

/// A pipeline with one of the [`PROGRAMS`] was made.
pub(crate) fn found() {
    FOUND.store(true, Ordering::Relaxed);
}

/// How much of a vignette's colour is a hue: 0 for black and every grey, 1 from a clearly red or blue one on, with no step between them, so
/// that nothing jumps while the title goes from one to the other.
///
/// The numbers say how much of the light is left, and the eye tells little light apart far better than much: an edge with a tenth of the red
/// and nothing else is a dark red one, and with a hundredth of it a black one. So it is one as soon as either the light or the eye says so.
fn tint(colour: [f32; 3]) -> f32 {
    let apart = |c: [f32; 3]| c.into_iter().fold(f32::MIN, f32::max) - c.into_iter().fold(f32::MAX, f32::min);
    let between = |x: f32, grey: f32, clear: f32| (x - grey) / (clear - grey);
    let seen = colour.map(|c| c.max(0.0).sqrt());
    let t = between(apart(colour), 0.1, 0.3).max(between(apart(seen), 0.15, 0.3)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The colour that leaves `share` of the vignette with the title's `colour` and `amount`; none: the title's own does.
fn colour(colour: [f32; 3], amount: f32, share: f32) -> Option<[f32; 3]> {
    if amount == 0.0 || !amount.is_finite() || colour.iter().any(|c| !c.is_finite()) {
        return None;
    }
    let share = share + (1.0 - share) * tint(colour);
    let less = colour.map(|c| 1.0 + share * (c - 1.0));
    (share < 1.0 && less != colour).then_some(less)
}

/// The colour and the amount in the bytes at [`COLOUR`] of the block.
fn read(bytes: [u8; LOOKED]) -> ([f32; 3], f32) {
    let at = |i: usize| f32::from_le_bytes(std::array::from_fn(|b| bytes[i * 4 + b]));
    ([at(0), at(1), at(2)], at(3))
}

/// The bytes a copy has for the colour where the title's block has `there` at [`COLOUR`]: the title's own ones, bit for bit, where nothing
/// would change.
fn made(there: [u8; LOOKED], share: f32) -> [u8; COLOUR_BYTES as usize] {
    let (title, amount) = read(there);
    let less = colour(title, amount, share).map(|c| c.map(f32::to_le_bytes));
    std::array::from_fn(|b| less.map_or(there[b], |c| c[b / 4][b % 4]))
}

/// How much of a block of `len` bytes is copied; none: it is no block of theirs.
fn copied(len: u64) -> Option<u64> {
    (len >= NEEDED).then_some(len.min(COPIED) & !3)
}

/// Bytes of an entry of the title's tables that say where a block is, and where they are in it.
const ADDRESS: u64 = 8;
const ADDRESS_AT: u64 = 0;
/// Our memory: so many places for a copy of the block, each this long. Behind the copy: its own address, the one that is kept, and what the
/// graphics chip and the processor found at [`COLOUR`] in the title's block.
const PLACES: usize = 128;
const PLACE: u64 = 2048;
const OWN_AT: u64 = COPIED;
const KEPT_AT: u64 = COPIED + ADDRESS;
const SEEN_AT: u64 = KEPT_AT + ADDRESS;
const READ_AT: u64 = SEEN_AT + LOOKED as u64;
const MEMORY: usize = PLACES * PLACE as usize;

/// Where bytes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Place {
    /// In the title's block.
    Block(u64),
    /// In the title's table: the byte in its heap.
    Table(u64),
    /// In our memory: the byte in it.
    Ours(u64),
}

/// What the GPU does around the draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// What comes next waits for all before it, and sees it.
    Barrier,
    /// So many bytes go from one place to another.
    Copy(Place, Place, u64),
}

/// Of draw `turn`, whose block is named by `slot` of a heap with `entry` bytes each: where its address is in the title's table, and where
/// our place for it begins.
fn places(slot: u32, entry: u64, turn: usize) -> (Place, u64) {
    (Place::Table(u64::from(slot) * entry + ADDRESS_AT), (turn % PLACES) as u64 * PLACE)
}

/// Steps 1 and 2 for a block of which `bytes` are copied. (The colour in our place is there already.)
fn ahead((there, ours): (Place, u64), bytes: u64) -> [Step; 8] {
    use Step::{Barrier, Copy};
    let behind = COLOUR + COLOUR_BYTES;
    [
        Barrier,
        Copy(Place::Block(0), Place::Ours(ours), COLOUR),
        Copy(Place::Block(behind), Place::Ours(ours + behind), bytes - behind),
        Copy(Place::Block(COLOUR), Place::Ours(ours + SEEN_AT), LOOKED as u64),
        Copy(there, Place::Ours(ours + KEPT_AT), ADDRESS),
        Barrier,
        Copy(Place::Ours(ours + OWN_AT), there, ADDRESS),
        Barrier,
    ]
}

/// Step 4.
fn behind((there, ours): (Place, u64)) -> [Step; 3] {
    [Step::Barrier, Step::Copy(Place::Ours(ours + KEPT_AT), there, ADDRESS), Step::Barrier]
}

/// Why it is left as the title does it, once for each reason.
pub(crate) fn said(why: &'static str) {
    static SAID: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.contains(&why) {
        said.push(why);
        tracing::warn!("the vignette stays as the game draws it: {why}");
    }
}

/// Lines on what the title asks for: this many different ones, in steps of a tenth.
const TOLD: usize = 12;

/// Notes a vignette of the title's: true if it is one the log has not named yet.
fn new_to(told: &mut Vec<[i32; 4]>, colour: [f32; 3], amount: f32) -> bool {
    let tenths = |x: f32| (x * 10.0).round() as i32;
    let it = [tenths(colour[0]), tenths(colour[1]), tenths(colour[2]), tenths(amount)];
    let new = told.len() < TOLD && !told.contains(&it);
    if new {
        told.push(it);
    }
    new
}

/// `there`: what the title's block has at [`COLOUR`]. `late`: it had something else when the draw was recorded.
fn tell(there: [u8; LOOKED], late: bool) {
    static NAMED: Mutex<Vec<[i32; 4]>> = Mutex::new(Vec::new());
    static LATE: AtomicBool = AtomicBool::new(false);
    static WITHOUT: AtomicBool = AtomicBool::new(false);
    let (title, amount) = read(there);
    let none = amount == 0.0;
    ASKS.store(if none { NONE } else { SOME }, Ordering::Relaxed);
    if none && !WITHOUT.swap(true, Ordering::Relaxed) {
        tracing::info!(target: LOG, "the game asks for no vignette here, so there is nothing to change (said once; a line with its colour comes where it does)");
    }
    if !none && new_to(&mut NAMED.lock().unwrap_or_else(|e| e.into_inner()), title, amount) {
        let less = colour(title, amount, share()).unwrap_or(title);
        tracing::info!(target: LOG, "the game's vignette: colour {title:.2?}, amount {amount:.2}; at {} % the colour is {less:.2?}", percent());
    }
    if late && !LATE.swap(true, Ordering::Relaxed) {
        tracing::info!(target: LOG, "the game writes its vignette after the draw is recorded; what counts is what it is when the list is handed over");
    }
}

/// Of a draw that is long done: what the processor had found at [`COLOUR`] when its list was handed over, and what the graphics chip found.
fn compare(had: [u8; LOOKED], seen: [u8; LOOKED]) {
    if had != seen && !LATER.swap(true, Ordering::Relaxed) {
        let ((colour, amount), (other, much)) = (read(had), read(seen));
        tracing::warn!(target: LOG, "the game wrote its vignette after its list was handed over: colour {other:.2?}, amount {much:.2}, and not colour {colour:.2?}, amount {amount:.2}, by which less of it was made");
    }
}

/// Whoever changes the share in a test has it alone meanwhile.
#[cfg(test)]
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};

    use super::*;

    const BLACK: [f32; 3] = [0.0; 3];
    const RED: [f32; 3] = [1.0, 0.0, 0.0];

    /// What the title's programs make of a pixel: `ramp` says how far out it is.
    fn title(pixel: [f32; 3], colour: [f32; 3], amount: f32, ramp: f32) -> [f32; 3] {
        std::array::from_fn(|i| (colour[i] * pixel[i] - pixel[i]) * (amount * ramp) + pixel[i])
    }

    #[test]
    fn a_share_is_a_number_from_none_to_all() {
        for (value, share) in [("0", 0.0), (" 0.35 ", 0.35), ("1", 1.0), ("1.0", 1.0), (".5", 0.5)] {
            assert_eq!(share_by(value), Some(share), "{value:?}");
        }
        for value in ["", "off", "-0.1", "1.01", "50", "NaN", "inf", "50%"] {
            assert_eq!(share_by(value), None, "{value:?}");
        }
    }

    #[test]
    fn the_picture_is_the_one_in_between() {
        let pixels = [[0.2, 0.4, 0.9], [3.0, 0.01, 1.0], [0.0; 3]];
        for vignette in [BLACK, [0.2; 3], [0.10, 0.08, 0.05], [0.9; 3]] {
            for (amount, ramp) in [(1.0, 1.0), (0.6, 0.35), (1.3, 0.9), (0.4, 0.0)] {
                for pixel in pixels {
                    let all = title(pixel, vignette, amount, ramp);
                    for share in [0.0f32, 0.1, 0.5, 0.9] {
                        let less = colour(vignette, amount, share).expect("another colour");
                        let made = title(pixel, less, amount, ramp);
                        for i in 0..3 {
                            let between = pixel[i] + share * (all[i] - pixel[i]);
                            assert!((made[i] - between).abs() <= 1e-6 * pixel[i].max(1.0), "{vignette:?} {amount} {ramp} {share}: {} for {between}", made[i]);
                        }
                        if share == 0.0 {
                            assert_eq!(made.map(f32::to_bits), pixel.map(f32::to_bits), "without it not one bit is another");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn nothing_is_recorded_where_the_picture_would_be_the_same() {
        assert_eq!(colour(BLACK, 0.7, 1.0), None, "all of it");
        assert_eq!(colour(BLACK, 0.0, 0.0), None, "the title has none");
        assert_eq!(colour([1.0; 3], 0.7, 0.0), None, "white changes nothing");
        for broken in [f32::NAN, f32::INFINITY] {
            assert_eq!(colour(BLACK, broken, 0.0), None);
            assert_eq!(colour([0.0, broken, 0.0], 1.0, 0.0), None);
        }
    }

    /// A red edge says something: it stays. And between a grey one and a red one nothing jumps.
    #[test]
    fn a_vignette_with_a_colour_of_its_own_stays() {
        for own in [RED, [0.5, 0.0, 0.0], [0.0, 0.2, 0.8], [0.6, 0.1, 0.1], [1.0, 0.7, 0.7], [0.1, 0.0, 0.0], [0.0, 0.0, 0.1], [0.2, 0.05, 0.0]] {
            assert_eq!(colour(own, 1.0, 0.0), None, "{own:?}");
        }
        for grey in [BLACK, [0.5; 3], [0.08, 0.05, 0.02], [0.02, 0.0, 0.0], [0.5, 0.45, 0.42]] {
            assert_eq!(colour(grey, 1.0, 0.0), Some([1.0; 3]), "{grey:?}");
        }
        let mut last = 0.0;
        for step in 0..=1000 {
            let now = tint([step as f32 / 1000.0, 0.0, 0.0]);
            assert!(now >= last && now - last < 0.03, "{step}: {last} to {now}");
            last = now;
        }
        assert_eq!(last, 1.0);
    }

    #[test]
    fn the_menu_counts_more_than_the_environment() {
        let _alone = alone();
        assert!(whole(), "without either: as the title does it");
        ask(Some(0.35));
        assert_eq!((percent(), whole()), (35, false));
        ask(Some(0.0));
        assert_eq!((percent(), whole()), (0, false));
        for n in 0..=100 {
            ask(Some(f64::from(n) / 100.0));
            assert_eq!((percent(), whole()), (n, n == 100));
        }
        for all in [Some(1.0), Some(7.0), Some(f64::NAN), None] {
            ask(Some(0.5));
            ask(all);
            assert_eq!((percent(), whole()), (100, true), "{all:?}");
        }
    }

    #[test]
    fn the_colour_and_the_amount_are_read_in_their_order() {
        let mut bytes = [0u8; LOOKED];
        for (i, x) in [0.1f32, 0.2, 0.3, 0.4].into_iter().enumerate() {
            bytes[i * 4..][..4].copy_from_slice(&x.to_le_bytes());
        }
        assert_eq!(read(bytes), ([0.1, 0.2, 0.3], 0.4));
    }

    #[test]
    fn the_log_does_not_fill() {
        let mut told = Vec::new();
        assert!(new_to(&mut told, BLACK, 0.5));
        assert!(!new_to(&mut told, BLACK, 0.51), "no line for a hundredth");
        assert!(new_to(&mut told, BLACK, 0.7));
        assert_eq!((0..1000).filter(|&i| new_to(&mut told, [i as f32; 3], 1.0)).count(), TOLD - 2);
    }

    const ENTRY: u64 = 24;
    const SLOT: u32 = 77;

    /// The four bytes at a place, by the place of the first.
    type Word = Place;

    fn word(place: Place, by: u64) -> Word {
        match place {
            Place::Block(at) => Place::Block(at + by),
            Place::Table(at) => Place::Table(at + by),
            Place::Ours(at) => Place::Ours(at + by),
        }
    }

    /// A graphics chip that does the steps, and finds fault where one reads or writes what nothing waits for.
    #[derive(Default)]
    struct Chip {
        words: HashMap<Word, u64>,
        read: BTreeSet<Word>,
        written: BTreeSet<Word>,
    }

    impl Chip {
        fn reads(&mut self, what: Word) -> u64 {
            assert!(!self.written.contains(&what), "{what:?} is read, and nothing waits for what wrote it");
            self.read.insert(what);
            self.words[&what]
        }

        fn writes(&mut self, what: Word, is: u64) {
            assert!(!self.written.contains(&what) && !self.read.contains(&what), "{what:?} is written, and nothing waits for what used it");
            assert!(!matches!(what, Place::Block(_)), "the title's memory stays as it is");
            self.written.insert(what);
            self.words.insert(what, is);
        }

        fn run(&mut self, steps: &[Step]) {
            for &step in steps {
                match step {
                    Step::Barrier => (self.read, self.written) = Default::default(),
                    Step::Copy(from, to, bytes) => {
                        assert!(bytes > 0 && bytes % 4 == 0);
                        for by in (0..bytes).step_by(4) {
                            let is = self.reads(word(from, by));
                            self.writes(word(to, by), is);
                        }
                    }
                }
            }
        }

        /// The block a program finds behind the table's entry, whose two words say where it is.
        fn block(&mut self, bytes: u64) -> Vec<u64> {
            let there = places(SLOT, ENTRY, 0).0;
            let at = [self.reads(there), self.reads(word(there, 4))];
            (0..bytes).step_by(4).map(|by| self.reads(if at == TITLES { Place::Block(by) } else { assert_eq!(at[1], OURS); Place::Ours(at[0] + by) })).collect()
        }
    }

    /// The title's address, and the second word of each of ours.
    const TITLES: [u64; 2] = [0xaaaa, 0xbbbb];
    const OURS: u64 = 0xcccc;
    /// What the processor puts where the colour is.
    const LESS: u64 = 0xdddd;

    #[test]
    fn the_draw_finds_the_block_of_now_with_the_other_colour_and_the_table_is_the_titles_again() {
        let mut chip = Chip::default();
        let there = places(SLOT, ENTRY, 0).0;
        chip.words.extend([(there, TITLES[0]), (word(there, 4), TITLES[1])]);
        for place in 0..PLACES as u64 {
            chip.words.extend([(Place::Ours(place * PLACE + OWN_AT), place * PLACE), (Place::Ours(place * PLACE + OWN_AT + 4), OURS)]);
        }
        for turn in 0..PLACES + 3 {
            let bytes = if turn % 2 == 0 { COPIED } else { NEEDED };
            let is = |by: u64| turn as u64 * 10_000 + by;
            chip.words.extend((0..COPIED).step_by(4).map(|by| (Place::Block(by), is(by))));
            let places = places(SLOT, ENTRY, turn);
            for by in (0..COLOUR_BYTES).step_by(4) {
                chip.words.insert(Place::Ours(places.1 + COLOUR + by), LESS + turn as u64);
            }
            chip.run(&ahead(places, bytes));
            let colour = COLOUR..COLOUR + COLOUR_BYTES;
            let want: Vec<u64> = (0..bytes).step_by(4).map(|by| if colour.contains(&by) { LESS + turn as u64 } else { is(by) }).collect();
            assert_eq!(chip.block(bytes), want, "the block of now, and only the colour is another");
            chip.run(&behind(places));
            let titles: Vec<u64> = (0..bytes).step_by(4).map(is).collect();
            assert_eq!(chip.block(bytes), titles, "whatever looks next finds the title's");
            chip.run(&[Step::Barrier]);
        }
    }

    /// The recorder itself does not run on a Mac. What would be lost there without a word is looked for in its text.
    #[test]
    fn the_recorder_lends_right_ahead_of_the_pass_and_puts_back_right_behind_it() {
        let recorder = include_str!("list/metal.rs");
        // The lines of a function, without what is said beside them.
        let code = |of: &str| {
            let (_, rest) = recorder.split_once(&format!("\n    {of}")).unwrap_or_else(|| panic!("no {of}"));
            let body = rest.split_once("\n    }\n").expect("its end").0;
            body.lines().map(|l| l.split("//").next().unwrap().trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
        };
        let in_order = |of: &str, parts: &[&str]| {
            let code = code(of);
            let mut rest = &code[..];
            for part in parts {
                rest = rest.split_once(part).unwrap_or_else(|| panic!("{of} has no {part}, or not there: {code}")).1;
            }
        };
        let once = |part: &str| assert_eq!(recorder.matches(part).count(), 1, "{part}");

        // Nothing comes between it and the pass, and with all of the vignette nothing of it is asked.
        in_order("fn bind_draw_rects(", &["self.keep_world(); }", "self.part_pass(); }", concat!(
            "if crate::vignette::wanted() && crate::pipeline::screen_part(self.pipeline as This) == crate::screen_effects::Part::Corners { self.vignette(); } ",
            "if !self.pass() { self.put_back(); self.stage_args = stages; return None; }",
        )]);
        once("self.vignette();");
        // One place ends the pass of the title's draws, and puts back behind it.
        in_order("fn end_pass(", &["if self.pass.take().is_some() { self.current.stream.end_pass();", "self.current.stream.barrier(); } self.put_back(); }"]);
        in_order("fn put_back(", &["if let Some(lent) = self.lent.take() { lent.record(&mut self.current.stream); }"]);
        once("self.pass.take()");
        once("self.pass = ");
        once("self.lent = ");
        in_order("fn vignette(", &[
            "if whole() { return look_after(m.errors()); }",
            "let (start, end, step, heap) = self.heap_spans[0]?; let &Root::Table(table) = self.roots[0].get(TABLE)? else { return None };",
            "let at = table + u64::from(BLOCK) * 4; let slot = (start..end).contains(&at).then_some(((at - start) / step) as u32)?;",
            "if self.lent.as_ref().is_some_and(|lent| lent.serves(heap.handle(), slot, block)) && self.pass == Some(self.pass_key()) { return; }",
            "let Some(less) = less(m.errors(), std::ptr::from_ref(heap) as usize, slot, block, len) else { return };",
            "self.translate_cached(block, less.bytes).filter(|p| p.left as u64 >= less.bytes)",
            "self.end_pass(); let (back, colour) = less.record(&mut self.current.stream, heap.handle(), slot, block, place);",
            "self.lent = Some(back); self.current.vignettes.push(colour);",
        ]);
        // The colours are put in before the commands go to the graphics chip.
        in_order("pub(crate) fn expand_rects(", &["for v in &self.vignettes { v.fill(); }"]);
        assert!(include_str!("metal/queue.rs").split_once("segment.expand_rects();").unwrap().1.contains("batch_words.extend_from_slice(segment.stream.words());"));
        // What the window chose counts from the start.
        assert!(include_str!("metal/mod.rs").contains("\n    crate::vignette::announce();\n"));
    }

    /// Read from the title's twelve programs, which are not here to compare them with. Another number is another place in its constants.
    #[test]
    fn the_block_is_where_the_titles_programs_have_it() {
        assert_eq!((TABLE, BLOCK, COLOUR, COLOUR_BYTES, NEEDED), (1, 336, 608, 12, 1352));
    }

    #[test]
    fn each_place_is_its_own_and_starts_where_a_block_may() {
        const { assert!(READ_AT + LOOKED as u64 <= PLACE && KEPT_AT + ADDRESS <= SEEN_AT && COLOUR + LOOKED as u64 <= NEEDED && PLACE % 256 == 0) };
        assert_eq!([0, NEEDED - 1, NEEDED, 1355, COPIED, 1 << 16].map(copied), [None, None, Some(NEEDED), Some(NEEDED), Some(COPIED), Some(COPIED)]);
        let starts: BTreeSet<u64> = (0..PLACES).map(|turn| places(SLOT, ENTRY, turn).1).collect();
        assert_eq!(starts.len(), PLACES);
        const { assert!(PLACES >= 2 * 4 * 16, "two draws a picture, four pictures on their way, and sixteen times as much") };
        assert!(starts.iter().all(|s| s % PLACE == 0 && s + PLACE <= MEMORY as u64));
        assert_eq!(places(SLOT, ENTRY, 0), places(SLOT, ENTRY, PLACES), "and nothing piles up");
        assert_eq!(places(3, ENTRY, 0).0, Place::Table(72));
    }
}
