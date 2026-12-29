// SPDX-License-Identifier: GPL-3.0-or-later
//! mac: what the two triggers of a DualSense do, resistance and vibration, and only while something happens in the game.
//!
//! The title's pad has a motor in each trigger, but the title leaves both at zero. What it means the triggers to do it
//! works out all the same, and drops it where it has the pad in hand. There `apps/winmac` (`hooks.rs`, `pad_effects`)
//! listens, if a title profile says where that is, and tells [`title_says`]. The title says an effect again and again for
//! as long as it is on.
//!
//! [`Triggers`] makes one thing out of that and of where the player is (`crate::seat`):
//! - A trigger does what the title says, and nothing where it says nothing: on foot both are free.
//! - At the wheel L2 is hard only when the title says that the car brakes hard: a lighter curve is there on every drive,
//!   and nothing is to be hard all the time.
//! - Where the title says nothing of the gas R2 has a stop on its way while it is pulled, in place of the title's.
//!
//! Where no title profile says how to listen all of it stays off: no trigger ever does anything ([`heard`]).
//!
//! How strong all of it is are the player's settings (`super::padmap`), 0 for nothing at all.
//!
//! No trigger stays hard. What the title said counts for [`LASTS`]. A pause, the map, the settings menu, another seat and
//! a trigger let go of end it at once. The bridge ends by itself what it is not told again, and what is on when the app
//! goes to the background, the controller goes or the game ends (`tools/macos/dualsense.m`).
//!
//! Nothing of the title waits for any of this: its thread leaves a number behind, and the input's own poll does the rest.
//! `WINMAC_DUALSENSE_TRIGGERS=0` leaves all of it out. `WINMAC_TRIGGER_TRACE=1` writes down what the title says and what
//! the controller is told, also without a controller.
#![cfg_attr(not(windows), allow(dead_code))]

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use super::lock;
use crate::seat::Place;

/// The places on a trigger's way that can each have a strength of their own.
const ZONES: usize = 10;
/// The strongest the title says, and the strongest the bridge takes.
const TITLE_FULL: u8 = 8;
const FULL: u8 = 15;
/// The weakest that can be felt: a DualSense knows eight strengths. What is on at all is never less.
const LEAST: u8 = 2;
/// Microseconds that count for what the title said last. It says what is on again with each of its updates.
const LASTS: u64 = 250_000;
/// The bridge ends by itself what it has not heard of for as long. So it is told in good time, also when a poll is late.
const AGAIN: u64 = 80_000;
/// The stop on R2's way at the wheel: from 70 % of it to 80 %.
const STOP: usize = 7;
/// A trigger pulled less than this is let go of.
const TOUCHED: f32 = 0.02;
/// From here on, of [`TITLE_FULL`], what the title says of L2 at the wheel is hard braking: more than half.
const HARD: u8 = 5;

/// The kinds of effects a title has for a trigger (`[pad_effects]` in a title profile), and how many bytes describe one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Off,
    /// From a zone on: the zone, the strength.
    Push,
    /// A stop that gives way: its first zone, its last one, the strength.
    Point,
    /// Vibration from a zone on: the zone, the strength, how fast.
    Buzz,
    /// The strength in each zone.
    PushZones,
    /// From one strength to another: the first zone, the last one, both strengths.
    Slope,
    /// How fast, and the strength in each zone.
    BuzzZones,
}

impl Sort {
    pub const ALL: [Sort; 7] = [Sort::Off, Sort::Push, Sort::Point, Sort::Buzz, Sort::PushZones, Sort::Slope, Sort::BuzzZones];

    pub const fn bytes(self) -> usize {
        match self {
            Sort::Off => 0,
            Sort::Push => 2,
            Sort::Point | Sort::Buzz => 3,
            Sort::Slope => 4,
            Sort::PushZones => ZONES,
            Sort::BuzzZones => ZONES + 1,
        }
    }
}

/// What one trigger does. The strengths are the title's or the bridge's, whichever it is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    Push([u8; ZONES]),
    Point { from: u8, to: u8, force: u8 },
    Buzz { speed: u8, force: [u8; ZONES] },
}

impl Effect {
    /// What the title says, `None` for nothing and for what makes no sense.
    fn of(sort: Sort, said: &[u8]) -> Option<Effect> {
        let from_zone = |from: u8, force: u8| std::array::from_fn(|zone| if zone >= usize::from(from) { force } else { 0 });
        let effect = match (sort, said) {
            (Sort::Push, &[from, force]) => Effect::Push(from_zone(from, force)),
            (Sort::Point, &[from, to, force]) if from < to && usize::from(to) < ZONES => Effect::Point { from, to, force },
            (Sort::Buzz, &[from, force, speed]) => Effect::Buzz { speed, force: from_zone(from, force) },
            (Sort::PushZones, said) => Effect::Push(said.try_into().ok()?),
            (Sort::Slope, &[from, to, first, last]) if from < to && usize::from(to) < ZONES && first.max(last) <= TITLE_FULL => {
                let (from, to, first, last) = (i32::from(from), i32::from(to), i32::from(first), i32::from(last));
                Effect::Push(std::array::from_fn(|zone| match zone as i32 {
                    zone if (from..=to).contains(&zone) => (first + (last - first) * (zone - from) / (to - from)) as u8,
                    _ => 0,
                }))
            }
            (Sort::BuzzZones, &[speed, ref force @ ..]) => Effect::Buzz { speed, force: force.try_into().ok()? },
            _ => return None,
        };
        let still = matches!(effect, Effect::Buzz { speed: 0, .. });
        (!still && (1..=TITLE_FULL).contains(&effect.hardest())).then_some(effect)
    }

    fn hardest(self) -> u8 {
        match self {
            Effect::Push(force) | Effect::Buzz { force, .. } => force.into_iter().max().unwrap_or(0),
            Effect::Point { force, .. } => force,
        }
    }

    fn buzzes(self) -> bool {
        matches!(self, Effect::Buzz { .. })
    }

    /// The title's effect for the bridge, at `share` of its strength. `None`: the player wants nothing of it.
    fn at(self, share: f32) -> Option<Effect> {
        let force = |title: u8| match title {
            0 => 0,
            _ => strength(share * f32::from(title) / f32::from(TITLE_FULL)),
        };
        (share > 0.0).then(|| match self {
            Effect::Push(zones) => Effect::Push(zones.map(force)),
            Effect::Point { from, to, force: title } => Effect::Point { from, to, force: force(title) },
            Effect::Buzz { speed, force: zones } => Effect::Buzz { speed, force: zones.map(force) },
        })
    }

    /// The stop on the way of the gas, `None` where the player wants none.
    fn stop(share: f32) -> Option<Effect> {
        (share > 0.0).then(|| Effect::Push(std::array::from_fn(|zone| if zone == STOP { strength(share) } else { 0 })))
    }

    /// As one number: `DS_OP_TRIGGERS` in tools/macos/dualsense.m says what is where in it. 0 is nothing.
    fn word(self) -> u64 {
        let zones = |force: [u8; ZONES]| force.iter().rev().fold(0, |all, &f| all << 4 | u64::from(f)) << 24;
        match self {
            Effect::Point { from, to, force } => 1 | u64::from(from) << 4 | u64::from(to) << 8 | u64::from(force) << 12,
            Effect::Push(force) => 4 | zones(force),
            Effect::Buzz { speed, force } => 5 | u64::from(speed) << 16 | zones(force),
        }
    }

    fn from_word(word: u64) -> Option<Effect> {
        let zones = || std::array::from_fn(|zone| (word >> (24 + 4 * zone) & 0xF) as u8);
        let four = |at: u32| (word >> at & 0xF) as u8;
        match word & 0xF {
            1 => Some(Effect::Point { from: four(4), to: four(8), force: four(12) }),
            4 => Some(Effect::Push(zones())),
            5 => Some(Effect::Buzz { speed: (word >> 16) as u8, force: zones() }),
            _ => None,
        }
    }
}

fn strength(share: f32) -> u8 {
    ((share * f32::from(FULL)).round() as u8).clamp(LEAST, FULL)
}

/// What the title said last of L2 and R2 ([`Effect::word`], its own strengths), and when, in microseconds. Two stores that
/// somebody reads in between make an effect of one update last until the next: nobody waits for that.
static SAID: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static SAID_AT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// Somebody listens to the title.
static HEARD: AtomicBool = AtomicBool::new(false);
/// Somebody plays with a DualSense and wants something of its triggers.
static WANTED: AtomicBool = AtomicBool::new(false);

fn yes(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim(), "1" | "on" | "true"))
}

fn off(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim(), "0" | "off" | "false"))
}

/// Whether this run is to know what the title says at all: with the native way for a DualSense, or to write it down.
pub fn possible() -> bool {
    tracing_it() || super::dualsense::enabled() && !off(std::env::var("WINMAC_DUALSENSE_TRIGGERS").ok().as_deref())
}

/// From now on [`title_says`] is told what the title says. Before that no trigger does anything.
pub fn heard() {
    HEARD.store(true, Ordering::Relaxed);
}

pub(super) fn is_heard() -> bool {
    HEARD.load(Ordering::Relaxed)
}

/// Whether what the title says is of use now. Costs two loads: without a DualSense that is all there is.
pub fn listens() -> bool {
    WANTED.load(Ordering::Relaxed) || tracing_it()
}

/// The title says what its left or right trigger does: a kind of effect, or the number of one nobody knows. On a thread of
/// the title's: it waits for nothing.
pub fn title_says(right: bool, sort: Result<Sort, u32>, said: &[u8]) {
    let (side, now) = (usize::from(right), super::now());
    let sort = match sort {
        Ok(sort) => sort,
        Err(number) if tracing_it() => return lock(&TRACE).say(&format!("the title says {} a kind {number}", Trace::SIDES[side])),
        Err(_) => return,
    };
    let effect = Effect::of(sort, said);
    SAID[side].store(effect.map_or(0, Effect::word), Ordering::Relaxed);
    SAID_AT[side].store(now.max(1), Ordering::Release);
    if tracing_it() {
        lock(&TRACE).title(side, sort, said, now);
    }
}

fn title_said() -> [(u64, Option<Effect>); 2] {
    std::array::from_fn(|side| {
        let at = SAID_AT[side].load(Ordering::Acquire);
        (at, Effect::from_word(SAID[side].load(Ordering::Relaxed)))
    })
}

/// The bridge was told last that a trigger does something.
static ON: AtomicBool = AtomicBool::new(false);

/// Tells the bridge. False: it knows nothing of this.
pub(super) fn tell(left: u64, right: u64) -> bool {
    ON.store(left | right != 0, Ordering::Relaxed);
    #[cfg(windows)]
    return winmac_gpu::metal_dualsense_triggers(left, right);
    #[cfg(not(windows))]
    false
}

/// The game ends, and nobody is there any more to end what a trigger does: it lets go now. That takes no time where none
/// does anything, and half a second at the most (`DS_SHUTDOWN_MS`).
#[cfg(windows)]
pub(crate) fn let_go() {
    HEARD.store(false, Ordering::Relaxed);
    if ON.load(Ordering::Relaxed) {
        winmac_gpu::metal_dualsense_shutdown();
    }
}

/// What a poll knows of the player.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Seen {
    /// A DualSense is played with the native way, and the title has it: not the settings menu.
    pub(super) there: bool,
    /// Where the player is. `leaves`: perhaps on foot by now. `menu`: a pause, the map.
    pub(super) place: Place,
    pub(super) leaves: bool,
    pub(super) menu: bool,
    /// How far L2 and R2 are pulled, and which of the title's triggers each of them is now (0 left, 1 right).
    pub(super) pulled: [f32; 2],
    pub(super) is: [Option<usize>; 2],
    /// The player's settings, 0 to 1: how strong resistance is in L2 and R2, and vibration in both.
    pub(super) resist: [f32; 2],
    pub(super) buzz: f32,
}

/// What the bridge was told, and what it is to be told next.
#[derive(Debug, Default)]
pub(super) struct Triggers {
    told: [u64; 2],
    told_at: u64,
    /// Where the player was at the last poll, and since when: what was said before that is of another car.
    place: Place,
    since: u64,
    /// The title has said there how hard R2 is: then it has a word of its own for the gas, and no stop is needed.
    gas: bool,
    /// The bridge is one from before this.
    deaf: bool,
}

impl Triggers {
    /// Once in each poll: the two words for the bridge, if it is to be told anything.
    pub(super) fn poll(&mut self, seen: &Seen, now: u64) -> Option<[u64; 2]> {
        let wanted = seen.there && !self.deaf && (seen.buzz > 0.0 || seen.resist.iter().any(|&r| r > 0.0));
        if WANTED.load(Ordering::Relaxed) != wanted {
            WANTED.store(wanted, Ordering::Relaxed);
        }
        let news = self.step(seen, title_said(), now);
        if tracing_it() {
            lock(&TRACE).poll(seen, news, now);
        }
        news
    }

    /// The bridge knows nothing of this: it is not asked again.
    pub(super) fn deaf(&mut self) {
        self.deaf = true;
        tracing::info!("triggers: this bridge has no effects for them");
    }

    fn step(&mut self, seen: &Seen, said: [(u64, Option<Effect>); 2], now: u64) -> Option<[u64; 2]> {
        if self.deaf {
            return None;
        }
        if seen.place != self.place {
            (self.place, self.since, self.gas) = (seen.place, now, false);
        }
        let said = said.map(|(at, effect)| effect.filter(|_| at >= self.since.max(1) && now.saturating_sub(at) < LASTS));
        self.gas |= said[1].is_some_and(|e| !e.buzzes());
        let words = match seen.there && !seen.menu {
            true => std::array::from_fn(|side| does(seen, side, said, self.gas).map_or(0, Effect::word)),
            false => [0; 2],
        };
        let again = words != [0; 2] && now.saturating_sub(self.told_at) >= AGAIN;
        if words == self.told && !again {
            return None;
        }
        (self.told, self.told_at) = (words, now);
        Some(words)
    }
}

/// What the controller's own trigger `side` does. `said`: what the title says of its two, `gas`: it has a word for R2 here.
fn does(seen: &Seen, side: usize, said: [Option<Effect>; 2], gas: bool) -> Option<Effect> {
    let title = seen.is[side]?;
    let (share, said) = (seen.resist[side], said[title]);
    // A vibration is short and says more than a resistance.
    if let Some(buzz) = said.filter(|e| e.buzzes()).and_then(|e| e.at(seen.buzz)) {
        return Some(buzz);
    }
    let push = said.filter(|e| !e.buzzes());
    match (seen.place, title) {
        (Place::Wheel, 1) if !gas => Effect::stop(share).filter(|_| !seen.leaves && seen.pulled[side] > TOUCHED),
        // Where nobody knows whether this is a car it could be one.
        (Place::Wheel | Place::Unknown, 0) => push.filter(|e| e.hardest() >= HARD)?.at(share),
        _ => push?.at(share),
    }
}

// ---- WINMAC_TRIGGER_TRACE: what is said, for whoever wants to know it ----------------------------------------------------

fn tracing_it() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| yes(std::env::var("WINMAC_TRIGGER_TRACE").ok().as_deref()))
}

static TRACE: Mutex<Trace> = Mutex::new(Trace::new());

/// The title sets its four motors. For the trace alone.
pub(super) fn motors(levels: [f32; 4]) {
    if tracing_it() {
        lock(&TRACE).motors(levels, super::now());
    }
}

/// What was said last, how often, and since when.
struct Trace {
    title: [Option<(Sort, [u8; ZONES + 1], u32, u64, u64)>; 2],
    /// The highest level of each motor, and the calls, since the last line about them.
    levels: [f32; 4],
    calls: u32,
    levels_at: u64,
    seen: Seen,
    told: [u64; 2],
    lines: u32,
}

impl Trace {
    const LINES: u32 = 6000;
    const SIDES: [&str; 2] = ["L2", "R2"];

    const fn new() -> Trace {
        let seen = Seen {
            there: false,
            place: Place::Unknown,
            leaves: false,
            menu: false,
            pulled: [0.0; 2],
            is: [None; 2],
            resist: [0.0; 2],
            buzz: 0.0,
        };
        Trace { title: [None; 2], levels: [0.0; 4], calls: 0, levels_at: 0, seen, told: [0; 2], lines: 0 }
    }

    fn say(&mut self, line: &str) {
        self.lines += 1;
        match self.lines {
            Self::LINES => tracing::info!("triggers: no more lines after this one"),
            n if n < Self::LINES => tracing::info!("triggers: {line}"),
            _ => {}
        }
    }

    /// A line for each change, with how often the one before was said: that is how long an effect may go without news.
    fn title(&mut self, side: usize, sort: Sort, said: &[u8], now: u64) -> Option<String> {
        let mut bytes = [0; ZONES + 1];
        let n = said.len().min(bytes.len());
        bytes[..n].copy_from_slice(&said[..n]);
        let before = self.title[side];
        if let Some((s, b, times, _, last)) = &mut self.title[side]
            && (*s, *b) == (sort, bytes)
        {
            (*times, *last) = (*times + 1, now);
            return None;
        }
        self.title[side] = Some((sort, bytes, 1, now, now));
        let ms = |from: u64, to: u64| to.saturating_sub(from) / 1000;
        let mut line = format!("the title says {} {sort:?} {:?}", Self::SIDES[side], &bytes[..n]);
        if let Some((sort, _, times, first, last)) = before {
            let _ = write!(line, ", after {sort:?} {times} times in {} ms and {} ms of nothing", ms(first, last), ms(last, now));
        }
        let Seen { place, pulled: [left, right], .. } = self.seen;
        let _ = write!(line, "; {place:?}, pulled {left:.2} {right:.2}");
        self.say(&line);
        Some(line)
    }

    /// A line a second while any of them runs, and one for the last stop.
    fn motors(&mut self, levels: [f32; 4], now: u64) -> Option<String> {
        self.calls += 1;
        self.levels = std::array::from_fn(|i| self.levels[i].max(levels[i]));
        if now.saturating_sub(self.levels_at) < 1_000_000 || self.levels == [0.0; 4] {
            return None;
        }
        let [low, high, left, right] = self.levels;
        let line = format!("motors: the most in {} calls: grips {low:.2} {high:.2}, L2 {left:.2}, R2 {right:.2}", self.calls);
        (self.levels, self.calls, self.levels_at) = ([0.0; 4], 0, now);
        self.say(&line);
        Some(line)
    }

    /// A line for each change of what the controller is told, and one when the player sits somewhere else.
    fn poll(&mut self, seen: &Seen, news: Option<[u64; 2]>, _now: u64) -> Option<String> {
        let place = (seen.place, seen.menu, seen.there);
        let moved = place != (self.seen.place, self.seen.menu, self.seen.there);
        self.seen = *seen;
        let told = news.filter(|&words| words != self.told);
        if let Some(words) = told {
            self.told = words;
        }
        if !moved && told.is_none() {
            return None;
        }
        let [left, right] = self.told.map(|word| Effect::from_word(word).map_or("off".to_owned(), |e| format!("{e:?}")));
        let line = format!("the controller is told L2 {left}, R2 {right}; {place:?}, pulled {:.2} {:.2}", seen.pulled[0], seen.pulled[1]);
        self.say(&line);
        Some(line)
    }
}

#[cfg(test)]
#[path = "gameinput_triggers_tests.rs"]
mod tests;
