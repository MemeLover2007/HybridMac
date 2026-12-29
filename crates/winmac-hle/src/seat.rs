// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! Whether the player sits at the wheel. The title only knows a pad, and on a keyboard W is two things: a step on foot
//! and the gas in a car. So the layer looks where the title itself keeps the answer: from the player's figure to the
//! vehicle it is in, from there to the vehicle's seats, and back to who sits at the wheel.
//!
//! Where all of this is says a title profile alone (`[seat]`, placed by `apps/winmac` `hooks.rs`). Without one there is
//! nothing to see here, and the driving keys go on and off with G (`crate::modules::gameinput`).
//!
//! The title goes on changing all of this while it is read. So nothing is read here that could fault, everything is
//! checked before it is followed, and what does not fit is no answer ([`Look::Unclear`]). And a single look is not
//! believed: [`Keeper`] makes one lasting answer out of many.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use winmac_game::profile::{Riding, Seat, Things};

/// What one look at the title finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// It is not being played: a pause, the start screens, the map. Nothing is said of the seat.
    Away,
    /// No answer: something on the way cannot be read, or is not what it should be.
    Unclear,
    /// The player is in no vehicle.
    Foot,
    /// In a vehicle, with somebody else or nobody at its wheel.
    Passenger,
    /// At the controls of something that flies, with its class in the title.
    Cockpit(u32),
    /// At the wheel of anything else, with its class, where that can be read.
    Wheel(Option<u32>),
}

/// Where the player is, by many looks ([`Keeper`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Place {
    /// Nothing has said so yet, or nothing says so any more.
    #[default]
    Unknown,
    Foot,
    /// In a vehicle, but not at its wheel, or in one that flies.
    Aboard,
    Wheel,
}

impl Look {
    /// What it says, if anything.
    pub(crate) fn place(self) -> Option<Place> {
        match self {
            Look::Away | Look::Unclear => None,
            Look::Foot => Some(Place::Foot),
            Look::Passenger | Look::Cockpit(_) => Some(Place::Aboard),
            Look::Wheel(_) => Some(Place::Wheel),
        }
    }
}

/// The name the log gives the lines of this file: that of the keys they are about. Whoever starts the game from the window
/// gets no line below a warning from this file's own name.
const LOG: &str = "winmac_hle::modules::gameinput";

/// The longest distance from the start of a thing, and the most parts of one, that are taken for real.
const FAR: usize = 0x1_0000;
const PARTS: usize = 1024;
/// The largest part or person that is taken for real.
const LARGE: usize = 0x10_0000;
/// The place of a part that a thing does not have.
const NO_PART: u16 = u16::MAX;
/// `IMAGE_SCN_MEM_EXECUTE`.
const EXECUTE: u32 = 0x2000_0000;

/// Whether a table can be followed at all, whatever the title says at its places.
pub fn fits(s: &Seat) -> Result<(), String> {
    let apart = [
        s.kind_at, s.handle_at, s.driver_at, s.sitting_at, s.size_at, s.model_at, s.model_kind_at, s.class_at,
    ];
    let ride = |r: &Riding| r.part < PARTS && r.bit_at < FAR && r.vehicle_at < FAR && r.bit.is_power_of_two();
    let inside = |t: &Things| t.table & !s.table == 0;
    if !pushes(&s.map.bytes) {
        Err("the map's function does not begin with instructions that only put registers aside")
    } else if s.stopped.is_empty() || s.everybody.is_empty() || s.riding.is_empty() || !s.riding.iter().all(ride) {
        Err("a list is empty, or a part of a person is none")
    } else if apart.iter().any(|&at| at >= FAR) || !(1..=64).contains(&s.sitting) {
        Err("something is too far from the start of its thing")
    } else if !(1..=0xFF_FFFF).contains(&s.number) || s.number & (s.number + 1) != 0 || s.number & s.table != 0 {
        Err("the number and the table of a name are not apart")
    } else if !inside(&s.people) || !inside(&s.vehicles) || s.people.table == s.vehicles.table || s.people.kind == s.vehicles.kind {
        Err("people and vehicles are not told apart")
    } else {
        Ok(())
    }
    .map_err(str::to_owned)
}

/// `push` of any of the sixteen registers, five bytes or more of them: room for a jump, and nothing that depends on where
/// it runs.
fn pushes(code: &[u8]) -> bool {
    let mut rest = code;
    while let [0x50..=0x57, more @ ..] | [0x41, 0x50..=0x57, more @ ..] = rest {
        rest = more;
    }
    rest.is_empty() && (5..=32).contains(&code.len())
}

/// Whether every place of `s` is where it belongs in the title: the map's function in code, and everything else whole in
/// one of `sections` that is none.
pub fn in_the_title(s: &Seat, sections: &[winmac_pe::SectionInfo]) -> bool {
    let kinds = [s.people, s.vehicles];
    let tables = kinds.iter().flat_map(|t| [(t.width, 4), (t.slots, 8), (t.parts, 8)]);
    let bytes = s.stopped.iter().chain([&s.seats]).map(|&at| (at, 1));
    let pointers = s.everybody.iter().chain([&s.player]).map(|&at| (at, 8));
    let map = (s.map.rva, s.map.bytes.len() as u64);
    let inside = |(at, len): (u32, u64), code: bool| {
        let (from, to) = (u64::from(at), u64::from(at) + len);
        sections.iter().any(|x| {
            let start = u64::from(x.rva);
            (x.characteristics & EXECUTE != 0) == code && start <= from && to <= start + u64::from(x.virtual_size.max(x.file_size))
        })
    };
    inside(map, true) && bytes.chain(pointers).chain(tables).all(|place| inside(place, false))
}

/// The title's memory, or a made-up one in tests.
trait Memory {
    /// What is in the image's data, always there: `at` is one of the places of [`in_the_title`].
    fn data(&self, at: usize, into: &mut [u8]);
    /// What is anywhere else. False where it cannot be read.
    fn read(&self, at: usize, into: &mut [u8]) -> bool;
}

/// One look: the title's memory, where its image is, and what is where.
struct Walk<'a, M> {
    memory: &'a M,
    base: usize,
    seat: &'a Seat,
}

impl<M: Memory> Walk<'_, M> {
    fn data<const N: usize>(&self, rva: u32) -> [u8; N] {
        let mut bytes = [0; N];
        self.memory.data(self.base + rva as usize, &mut bytes);
        bytes
    }

    fn read<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        self.memory.read(at, &mut bytes).then_some(bytes)
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.read::<1>(at).map(|b| b[0])
    }

    fn number(&self, at: usize) -> Option<u32> {
        self.read(at).map(u32::from_le_bytes)
    }

    /// A pointer to a thing of the title's: in its data, and anywhere else.
    fn known(&self, rva: u32) -> Option<usize> {
        followed(usize::from_le_bytes(self.data(rva)))
    }

    fn pointer(&self, at: usize) -> Option<usize> {
        followed(usize::from_le_bytes(self.read(at)?))
    }

    fn look(&self) -> Look {
        let s = self.seat;
        if s.stopped.iter().any(|&at| self.data(at) != [0]) {
            return Look::Away;
        }
        let Some(player) = self.known(s.player) else { return Look::Away };
        let Some(number) = self.is(player, &s.people) else { return Look::Unclear };
        let mut foot = true;
        for way in &s.riding {
            let bits = match self.part(&s.people, number, way.part) {
                Some(Some(part)) => self.byte(part + way.bit_at).map(|bits| (bits & way.bit != 0).then_some(part)),
                none => none,
            };
            match bits {
                Some(None) => {}
                None => foot = false,
                Some(Some(part)) => {
                    let vehicle = self.pointer(part + way.vehicle_at);
                    if let Some((vehicle, number)) = vehicle.and_then(|v| Some((v, self.is(v, &s.vehicles)?))) {
                        return self.seated(player, vehicle, number);
                    }
                    foot = false;
                }
            }
        }
        if foot { Look::Foot } else { Look::Unclear }
    }

    /// The number of `thing`, if it is one of `these`.
    fn is(&self, thing: usize, these: &Things) -> Option<u32> {
        let s = self.seat;
        let (kind, name) = (self.byte(thing + s.kind_at)?, self.number(thing + s.handle_at)?);
        let number = name & s.number;
        (kind == these.kind && name & s.table == these.table && number != s.number).then_some(number)
    }

    /// Where the part `part` of a thing is: `None` where the tables cannot be read, `Some(None)` for one it does not have.
    /// For each thing there are `width` places in a row, one for each part. Each place is a number in the list of all such
    /// parts, and for each part there are two words: where its list begins, and how large one is.
    fn part(&self, of: &Things, number: u32, part: usize) -> Option<Option<usize>> {
        let width = u32::from_le_bytes(self.data(of.width)) as usize;
        if width > PARTS || part >= width {
            return None;
        }
        let slots = usize::from_le_bytes(self.data(of.slots));
        if !address(slots) || !slots.is_multiple_of(2) {
            return None;
        }
        let slot = u16::from_le_bytes(self.read(slots + 2 * (number as usize * width + part))?);
        if slot == NO_PART {
            return Some(None);
        }
        let both = u128::from_le_bytes(self.read(self.known(of.parts)? + 16 * part)?);
        let (first, size) = (followed(both as usize)?, (both >> 64) as usize);
        (1..=LARGE).contains(&size).then(|| Some(first + usize::from(slot) * size))
    }

    fn seated(&self, player: usize, vehicle: usize, number: u32) -> Look {
        match self.drives(player, number) {
            None => Look::Unclear,
            Some(false) => Look::Passenger,
            Some(true) => match self.class(vehicle) {
                Some(class) if self.seat.aircraft.contains(&class) => Look::Cockpit(class),
                class => Look::Wheel(class),
            },
        }
    }

    /// Whether the player is the one at the wheel of the vehicle with this number.
    fn drives(&self, player: usize, number: u32) -> Option<bool> {
        let s = self.seat;
        let [part] = self.data(s.seats);
        let seats = self.part(&s.vehicles, number, part.into())??;
        let driver = usize::from(self.byte(seats + s.driver_at)?);
        if driver >= s.sitting {
            return Some(false);
        }
        let who = self.number(seats + s.sitting_at + 4 * driver)? & s.number;
        if who == s.number {
            return Some(false);
        }
        let everybody = s.everybody.iter().find_map(|&at| self.known(at))?;
        let (first, size) = (self.pointer(everybody)?, self.number(everybody + s.size_at)? as usize);
        (1..=LARGE).contains(&size).then(|| first + who as usize * size == player)
    }

    /// The class of a vehicle, which its model says.
    fn class(&self, vehicle: usize) -> Option<u32> {
        let s = self.seat;
        let model = self.pointer(vehicle + s.model_at)?;
        let bits = self.byte(model + s.model_kind_at)?;
        (bits & s.model_kind_bits == s.model_kind).then(|| self.number(model + s.class_at))?
    }
}

/// Whether something of a program can be there at all.
fn address(at: usize) -> bool {
    (0x1_0000..1 << 47).contains(&at)
}

fn followed(at: usize) -> Option<usize> {
    (address(at) && at.is_multiple_of(4)).then_some(at)
}

/// The title in this process.
struct Title;

impl Memory for Title {
    fn data(&self, at: usize, into: &mut [u8]) {
        // SAFETY: the image stays mapped for the run, and `placed` takes only places inside its data (`in_the_title`). What
        // the title changes at this very moment may come out half: whatever is there is checked before it is followed.
        unsafe { std::ptr::copy_nonoverlapping(at as *const u8, into.as_mut_ptr(), into.len()) };
    }

    #[cfg(windows)]
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut read = 0;
        // SAFETY: the kernel copies, into memory that is ours. A page that cannot be read fails the call and does not fault.
        let done = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, into.as_mut_ptr().cast(), into.len(), &mut read) };
        done != 0 && read == into.len()
    }

    #[cfg(not(windows))]
    fn read(&self, _: usize, _: &mut [u8]) -> bool {
        false
    }
}

struct Placed {
    base: usize,
    seat: Seat,
    /// Set by the title in every frame in which its map is open.
    map: &'static AtomicBool,
}
static PLACED: OnceLock<Placed> = OnceLock::new();
/// When the map was last seen open (microseconds), 0 for never.
static MAP_AT: AtomicU64 = AtomicU64::new(0);
/// So long after its last frame the map counts as open. A frame may take long, too.
const MAP_LASTS: u64 = 250_000;

/// From now on the title in the image at `base` can be looked at. False if that was so before.
///
/// # Safety
/// `seat` passed [`fits`], and [`in_the_title`] for the sections of that image, which stays mapped.
pub unsafe fn placed(base: usize, seat: Seat, map: &'static AtomicBool) -> bool {
    PLACED.set(Placed { base, seat, map }).is_ok()
}

/// Whether this run can see the seat.
pub fn available() -> bool {
    PLACED.get().is_some()
}

/// Whether the title's map is open, as of the last look, `None` where this run cannot see it. `now` in microseconds.
pub(crate) fn map_open(now: u64) -> Option<bool> {
    #[cfg(test)]
    if let Some(open) = tests::OPEN.get() {
        return Some(open);
    }
    let map = MAP_AT.load(Ordering::Relaxed);
    available().then_some(map != 0 && now.saturating_sub(map) < MAP_LASTS)
}

/// One look, `None` where this run cannot see the seat. `now` in microseconds.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn look(now: u64) -> Option<Look> {
    let p = PLACED.get()?;
    if p.map.swap(false, Ordering::Relaxed) {
        MAP_AT.store(now.max(1), Ordering::Relaxed);
    }
    if map_open(now) == Some(true) {
        return Some(Look::Away);
    }
    Some(Walk { memory: &Title, base: p.base, seat: &p.seat }.look())
}

/// Out of many looks the one answer the keys go by. The original WinMac looks for the same and goes by each look: a
/// player's log (its issue 479) has 29 gaps in 13 minutes at the wheel, some of 130 to 190 ms, others after a pause and
/// longer than a second, and in each of them the mouse buttons were gas and brake. So here no single look changes the
/// answer, a pause or the map leaves it as it was, and the wheel is let go of the later the less harm that can do.
#[derive(Debug, Default)]
pub(crate) struct Keeper {
    place: Place,
    /// Another place, and since when the looks find it.
    other: Option<(Place, u64)>,
    /// At the wheel: when that ends, if no look finds it before.
    ends: Option<u64>,
    /// At the wheel: a look has found the player on foot, and none the wheel since.
    foot: bool,
    /// Since when the title is not being played, and whether that is a menu or the map by now.
    away: Option<u64>,
    menu: bool,
    /// At the wheel: since when no look has found it, and what the first one said, for the log.
    gap: Option<(u64, Look)>,
    told: u32,
}

impl Keeper {
    /// So long the looks have to find the wheel until it counts, and so long any other place.
    const WHEEL: u64 = 100_000;
    const OTHER: u64 = 250_000;
    /// So long the wheel still counts while they find the player on foot: longer than the short gaps seen. Nothing shoots
    /// meanwhile ([`Self::foot`]).
    const FOOT: u64 = 250_000;
    /// In the vehicle, but not at its wheel.
    const ABOARD: u64 = 600_000;
    /// With no answer.
    const UNCLEAR: u64 = 2_000_000;
    /// The title stops for moments by itself. Only what lasts longer is a menu, or the map.
    const MENU: u64 = 250_000;
    /// So many lines about gaps are enough for one log.
    const LINES: u32 = 40;

    /// Takes one look into account. True if the place is another one now.
    pub(crate) fn step(&mut self, look: Look, now: u64) -> bool {
        if look == Look::Away {
            // The place from before still counts, and every wait begins anew after it.
            (self.other, self.ends) = (None, None);
            let since = *self.away.get_or_insert(now);
            self.menu = now.saturating_sub(since) >= Self::MENU;
            return false;
        }
        (self.away, self.menu) = (None, false);
        let next = if self.place == Place::Wheel { self.at_the_wheel(look, now) } else { self.elsewhere(look, now) };
        let Some(place) = next else { return false };
        *self = Keeper { place, told: self.told, ..Keeper::default() };
        tracing::info!(target: LOG, "seat: {look:?}");
        true
    }

    fn at_the_wheel(&mut self, look: Look, now: u64) -> Option<Place> {
        let found = look.place();
        let stays = match found {
            Some(Place::Wheel) => {
                (self.ends, self.foot) = (None, false);
                if let Some((since, what)) = self.gap.take()
                    && self.told < Self::LINES
                {
                    self.told += 1;
                    tracing::info!(target: LOG, "seat: {look:?} again after {} ms of {what:?}, the keys stayed", now.saturating_sub(since) / 1000);
                }
                return None;
            }
            Some(Place::Foot) => Self::FOOT,
            None => Self::UNCLEAR,
            _ => Self::ABOARD,
        };
        self.gap.get_or_insert((now, look));
        self.foot |= found == Some(Place::Foot);
        let ends = self.ends.map_or(now + stays, |ends| ends.min(now + stays));
        self.ends = Some(ends);
        (now >= ends).then(|| found.unwrap_or_default())
    }

    fn elsewhere(&mut self, look: Look, now: u64) -> Option<Place> {
        // Without an answer it goes on as it was.
        let found = look.place()?;
        let since = match self.other {
            _ if found == self.place => {
                self.other = None;
                return None;
            }
            Some((other, since)) if other == found => since,
            _ => now,
        };
        self.other = Some((found, since));
        (now.saturating_sub(since) >= if found == Place::Wheel { Self::WHEEL } else { Self::OTHER }).then_some(found)
    }

    pub(crate) fn place(&self) -> Place {
        self.place
    }

    /// In a vehicle as far as is known, but the player may be on foot by now: until that is sure nothing is to shoot, and
    /// nobody has to walk yet.
    pub(crate) fn foot(&self) -> bool {
        self.foot || self.place == Place::Aboard && matches!(self.other, Some((Place::Foot, _)))
    }

    /// In a menu of the title's or on its map, wherever the player is.
    pub(crate) fn menu(&self) -> bool {
        self.menu
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use winmac_game::profile::Code;

    thread_local! {
        /// Whether the map is open, where a test of the input says so.
        pub(crate) static OPEN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }

    /// A made-up title. No number here is one of a real one.
    fn seat() -> Seat {
        Seat {
            map: Code { rva: 0x1000, bytes: vec![0x41, 0x55, 0x53, 0x56, 0x57] },
            stopped: vec![0x5000, 0x5001],
            player: 0x5008,
            kind_at: 0x11,
            handle_at: 0x14,
            number: 0xFFF,
            table: 0x7000,
            people: Things { kind: 9, table: 0x3000, width: 0x5010, slots: 0x5018, parts: 0x5020 },
            vehicles: Things { kind: 7, table: 0x5000, width: 0x5030, slots: 0x5038, parts: 0x5040 },
            riding: vec![
                Riding { part: 1, bit_at: 0x21, bit: 0x40, vehicle_at: 0x28 },
                Riding { part: 2, bit_at: 0x31, bit: 0x02, vehicle_at: 0x38 },
            ],
            seats: 0x5050,
            driver_at: 0x31,
            sitting_at: 0x34,
            sitting: 4,
            everybody: vec![0x5058, 0x5060],
            size_at: 0x18,
            model_at: 0x40,
            model_kind_at: 0x52,
            model_kind_bits: 0x3,
            model_kind: 2,
            class_at: 0x54,
            aircraft: vec![1, 4],
        }
    }

    const BASE: usize = 0x1_4000_0000;
    const PEOPLE: usize = 0x20_0000;
    const PERSON: usize = 0x100;
    /// The player is the sixth of all people, and number 5 in the tables.
    const PLAYER: usize = PEOPLE + 6 * PERSON;
    const VEHICLE: usize = 0x30_0000;
    const MODEL: usize = 0x31_0000;
    const RIDES: usize = 0x40_0000;
    const SEATS: usize = 0x50_0000;

    #[derive(Clone)]
    struct World {
        bytes: BTreeMap<usize, u8>,
        /// Where was read outside the image, and how much.
        asked: RefCell<Vec<(usize, usize)>>,
    }

    impl Memory for World {
        fn data(&self, at: usize, into: &mut [u8]) {
            assert!(self.get(at, into), "{at:#x} is not in the image");
        }
        fn read(&self, at: usize, into: &mut [u8]) -> bool {
            self.asked.borrow_mut().push((at, into.len()));
            self.get(at, into)
        }
    }

    impl World {
        fn get(&self, at: usize, into: &mut [u8]) -> bool {
            into.iter_mut().enumerate().all(|(i, b)| self.bytes.get(&(at + i)).is_some_and(|&is| {
                *b = is;
                true
            }))
        }
        fn put(&mut self, at: usize, bytes: &[u8]) {
            self.bytes.extend(bytes.iter().enumerate().map(|(i, &b)| (at + i, b)));
        }
        fn set(&mut self, rva: u32, bytes: &[u8]) {
            self.put(BASE + rva as usize, bytes);
        }
        fn thing(&mut self, at: usize, kind: u8, name: u32) {
            self.put(at, &[0; 0x80]);
            self.put(at + 0x11, &[kind]);
            self.put(at + 0x14, &name.to_le_bytes());
        }
        /// The tables of one kind: four parts each, all missing but `has` (thing, part, place), and the lists of parts.
        fn tables(&mut self, of: Things, at: usize, has: &[(usize, usize, u16)], lists: &[(usize, usize, usize)]) {
            self.set(of.width, &4u32.to_le_bytes());
            self.set(of.slots, &at.to_le_bytes());
            self.set(of.parts, &(at + 0x1000).to_le_bytes());
            self.put(at, &[0xFF; 0x200]);
            self.put(at + 0x1000, &[0; 0x40]);
            for &(thing, part, place) in has {
                self.put(at + 2 * (4 * thing + part), &place.to_le_bytes());
            }
            for &(part, first, size) in lists {
                self.put(at + 0x1000 + 16 * part, &first.to_le_bytes());
                self.put(at + 0x1000 + 16 * part + 8, &size.to_le_bytes());
            }
        }

        /// The player at the wheel of a vehicle of class 3.
        fn new() -> World {
            let (s, mut w) = (seat(), World { bytes: BTreeMap::new(), asked: RefCell::default() });
            w.set(0x5000, &[0; 0x80]);
            w.set(s.player, &PLAYER.to_le_bytes());
            w.thing(PLAYER, 9, 0xA000_3005);
            w.tables(s.people, 0x60_0000, &[(5, 1, 3), (5, 2, 0)], &[(1, RIDES, 0x80), (2, RIDES + 0x1000, 0x80)]);
            w.put(RIDES + 3 * 0x80, &[0; 0x80]);
            w.put(RIDES + 0x1000, &[0; 0x80]);
            w.put(RIDES + 3 * 0x80 + 0x21, &[0x41]);
            w.put(RIDES + 3 * 0x80 + 0x28, &VEHICLE.to_le_bytes());
            w.thing(VEHICLE, 7, 0x5008);
            w.put(VEHICLE + 0x40, &MODEL.to_le_bytes());
            w.put(MODEL + 0x52, &[0xFE]);
            w.put(MODEL + 0x54, &3u32.to_le_bytes());
            w.tables(s.vehicles, 0x70_0000, &[(8, 3, 2)], &[(3, SEATS, 0x100)]);
            w.set(s.seats, &[3]);
            w.put(SEATS + 0x200, &[0xFF; 0x100]);
            w.put(SEATS + 0x200 + 0x31, &[1]);
            // Behind the number is how often its place was used, which says nothing of who it is.
            w.put(SEATS + 0x200 + 0x34 + 4, &0x0004_0006u32.to_le_bytes());
            w.set(s.everybody[0], &0x80_0000usize.to_le_bytes());
            w.put(0x80_0000, &PEOPLE.to_le_bytes());
            w.put(0x80_0018, &(PERSON as u32).to_le_bytes());
            w
        }
        fn look(&self) -> Look {
            Walk { memory: self, base: BASE, seat: &seat() }.look()
        }
        fn with(change: impl FnOnce(&mut World)) -> Look {
            let mut w = World::new();
            change(&mut w);
            w.look()
        }
    }

    #[test]
    fn a_look_finds_who_is_at_the_wheel() {
        assert_eq!((fits(&seat()), World::new().look()), (Ok(()), Look::Wheel(Some(3))));
        // The title is not being played, or there is no player yet.
        for rva in seat().stopped {
            assert_eq!(World::with(|w| w.set(rva, &[1])), Look::Away);
        }
        assert_eq!(World::with(|w| w.set(0x5008, &[0; 8])), Look::Away);
        // On foot: the bit is not set, or the player has no such part.
        let bit = RIDES + 3 * 0x80 + 0x21;
        assert_eq!(World::with(|w| w.put(bit, &[0xBF])), Look::Foot);
        assert_eq!(World::with(|w| w.put(0x60_0000 + 2 * (4 * 5 + 1), &[0xFF; 4])), Look::Foot);
        // The second part says it where the first does not, also where the first has no vehicle yet.
        let second = |w: &mut World| {
            w.put(RIDES + 0x1000 + 0x31, &[2]);
            w.put(RIDES + 0x1000 + 0x38, &VEHICLE.to_le_bytes());
        };
        for first in [[0xBF], [0x41]] {
            assert_eq!(World::with(|w| { w.put(bit, &first); w.put(bit + 7, &[0; 8]); second(w) }), Look::Wheel(Some(3)));
        }
        // Somebody else drives, nobody sits on that seat, or there is no such seat.
        let seats = SEATS + 0x200;
        assert_eq!(World::with(|w| w.put(seats + 0x34 + 4, &0x0004_0007u32.to_le_bytes())), Look::Passenger);
        assert_eq!(World::with(|w| w.put(seats + 0x31, &[2])), Look::Passenger);
        assert_eq!(World::with(|w| { w.put(seats + 0x31, &[4]); w.put(seats + 0x34 + 16, &0x0004_0006u32.to_le_bytes()) }), Look::Passenger);
        assert_eq!(World::with(|w| w.put(seats + 0x31, &[0xFF])), Look::Passenger);
        // What flies. A model that is none of a vehicle has no class.
        assert_eq!(World::with(|w| w.put(MODEL + 0x54, &[4])), Look::Cockpit(4));
        assert_eq!(World::with(|w| w.put(MODEL + 0x52, &[0xFD])), Look::Wheel(None));
        // All people are found by the second pointer while the first is null.
        assert_eq!(World::with(|w| { w.set(0x5058, &[0; 8]); w.set(0x5060, &0x80_0000usize.to_le_bytes()) }), Look::Wheel(Some(3)));
    }

    /// Whatever is gone or half made: no answer, and never that the player is on foot or somebody else drives.
    #[test]
    fn what_cannot_be_read_or_does_not_fit_is_no_answer() {
        let whole = World::new();
        whole.look();
        let asked = whole.asked.take();
        assert_eq!(asked.len(), 17, "reads of a look at the wheel");
        for (at, len) in asked {
            let gone = World::with(|w| w.bytes.retain(|b, _| !(at..at + len).contains(b)));
            let class = at == VEHICLE + 0x40 || (MODEL..MODEL + 0x100).contains(&at);
            assert_eq!(gone, if class { Look::Wheel(None) } else { Look::Unclear }, "{at:#x}");
        }
        for (at, bytes) in [
            (PLAYER + 0x11, &[7][..]),                                       // no person
            (PLAYER + 0x14, &0x5005u32.to_le_bytes()),                       // a name of another table
            (PLAYER + 0x14, &0x3FFFu32.to_le_bytes()),                       // a name without a number
            (VEHICLE + 0x11, &[9]),                                          // no vehicle
            (RIDES + 3 * 0x80 + 0x28, &[0; 8]),                              // no vehicle yet
            (RIDES + 3 * 0x80 + 0x28, &(VEHICLE + 2).to_le_bytes()),         // no pointer
            (BASE + 0x5010, &1025u32.to_le_bytes()),                         // too many parts
            (BASE + 0x5010, &1u32.to_le_bytes()),                            // too few
            (BASE + 0x5018, &0x60_0001usize.to_le_bytes()),
            (BASE + 0x5020, &[0; 8]),
            (BASE + 0x5050, &[4]),                                           // no such part
            (0x70_0000 + 2 * (4 * 8 + 3), &[0xFF; 2]),                       // a vehicle without seats
            (0x70_1000 + 16 * 3 + 8, &[0; 8]),                               // parts of no size
            (0x80_0018, &[0; 4]),                                            // people of no size
            (BASE + 0x5058, &[0; 8]),
        ] {
            assert_eq!(World::with(|w| w.put(at, bytes)), Look::Unclear, "{at:#x} {bytes:x?}");
        }
    }

    /// Anything at all in the title's memory: no look goes wrong in itself.
    #[test]
    fn no_memory_is_too_strange_to_look_at() {
        let whole = World::new();
        whole.look();
        let mut touched: Vec<usize> = whole.asked.take().iter().flat_map(|&(at, len)| at..at + len).collect();
        touched.extend(BASE + 0x5000..BASE + 0x5080);
        let mut dice = 1u64;
        let mut roll = |sides: usize| {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (dice >> 33) as usize % sides
        };
        for _ in 0..20_000 {
            let mut w = whole.clone();
            for _ in 0..=roll(3) {
                w.bytes.insert(touched[roll(touched.len())], [0, 1, 0x7F, 0x80, 0xFF, roll(256) as u8][roll(6)]);
            }
            w.look();
        }
    }

    #[test]
    fn a_table_that_cannot_be_right_is_refused() {
        let changes: [fn(&mut Seat); 17] = [
            |s| s.map.bytes = vec![0x41, 0x55, 0x53, 0x56],             // no room for a jump
            |s| s.map.bytes = vec![0x53, 0x53, 0x48, 0x83, 0xEC, 0x20], // another instruction
            |s| s.map.bytes = vec![0x53, 0x53, 0x53, 0x53, 0x53, 0x41], // half of one
            |s| s.stopped.clear(),
            |s| s.everybody.clear(),
            |s| s.riding.clear(),
            |s| s.riding[1].bit = 3,
            |s| s.riding[0].part = 1024,
            |s| s.handle_at = 0x1_0000,
            |s| s.sitting = 0,
            |s| s.number = 0,
            |s| s.number = 0xFFE,
            |s| s.number = u32::MAX,
            |s| s.number = 0x1FFF,
            |s| s.people.table = 0x8000,
            |s| s.vehicles.table = s.people.table,
            |s| s.vehicles.kind = s.people.kind,
        ];
        for (n, change) in changes.iter().enumerate() {
            let mut s = seat();
            change(&mut s);
            assert!(fits(&s).is_err(), "{n}");
        }
    }

    #[test]
    fn a_place_outside_the_data_is_refused() {
        let section = |rva, virtual_size, characteristics| winmac_pe::SectionInfo {
            name: String::new(),
            rva,
            virtual_size,
            file_offset: 0,
            file_size: 0,
            characteristics,
        };
        let code = section(0x1000, 0x1000, 0x6000_0020);
        assert!(in_the_title(&seat(), &[code.clone(), section(0x5000, 0x68, 0xC000_0040)]));
        // The last eight bytes are not all there, the first is not, it is code, or there is nothing.
        assert!(!in_the_title(&seat(), &[code.clone(), section(0x5000, 0x67, 0xC000_0040)]));
        assert!(!in_the_title(&seat(), &[code.clone(), section(0x5001, 0x67, 0xC000_0040)]));
        assert!(!in_the_title(&seat(), &[section(0x1000, 0x9000, 0x6000_0020)]));
        assert!(!in_the_title(&seat(), &[code]));
        // The map's function is no code, or half of it is not there.
        let data = section(0x5000, 0x68, 0xC000_0040);
        assert!(!in_the_title(&seat(), &[section(0x1000, 0x1000, 0xC000_0040), data.clone()]));
        assert!(!in_the_title(&seat(), &[section(0x1000, 4, 0x6000_0020), data]));
    }

    /// While the title draws its map every look is one away from the world, and for a quarter of a second after it. What is
    /// placed once stays for the run.
    #[test]
    fn the_map_is_away_until_a_moment_after_its_last_frame() {
        static FRAME: AtomicBool = AtomicBool::new(false);
        assert_eq!((available(), look(1)), (false, None));
        // A title that is being played, with a player who cannot be read here.
        let image: &'static mut [u8] = Box::leak(vec![0; 0x5100].into_boxed_slice());
        image[0x5008..0x5010].copy_from_slice(&PLAYER.to_le_bytes());
        // SAFETY: the places of `seat` are inside this memory, which stays.
        assert!(unsafe { placed(image.as_ptr() as usize, seat(), &FRAME) } && available());
        let second = 1_000_000;
        assert_eq!(look(second), Some(Look::Unclear));
        FRAME.store(true, Ordering::Relaxed);
        for (at, away) in [(0, true), (240_000, true), (260_000, false)] {
            assert_eq!(look(second + at), Some(if away { Look::Away } else { Look::Unclear }), "{at}");
        }
        // SAFETY: as above.
        assert!(!unsafe { placed(0, seat(), &FRAME) });
    }

    /// Looks every 8 ms, as the pad is read: each `(what, how many milliseconds)`. Whether the answer was yes, the player
    /// perhaps on foot, and in a menu after each.
    fn kept(looks: &[(Look, u64)]) -> Vec<(bool, bool, bool)> {
        let (mut keeper, mut now) = (Keeper::default(), 0);
        let mut all = Vec::new();
        for &(look, ms) in looks {
            for _ in 0..ms / 8 {
                now += 8_000;
                keeper.step(look, now);
            }
            all.push((keeper.place() == Place::Wheel, keeper.foot(), keeper.menu()));
        }
        all
    }
    const WHEEL: Look = Look::Wheel(Some(3));
    const YES: (bool, bool, bool) = (true, false, false);
    const NO: (bool, bool, bool) = (false, false, false);

    #[test]
    fn the_wheel_counts_after_a_moment_and_gaps_change_nothing() {
        assert_eq!(kept(&[(Look::Foot, 1000), (WHEEL, 96), (WHEEL, 16)]), [NO, NO, YES]);
        // Getting in: nobody at the wheel yet, then a look or two without an answer.
        assert_eq!(kept(&[(Look::Passenger, 1000), (WHEEL, 48), (Look::Unclear, 24), (WHEEL, 48)]), [NO, NO, NO, YES]);
        // One look in between that says something else begins the wait anew.
        assert_eq!(kept(&[(WHEEL, 96), (Look::Passenger, 8), (WHEEL, 96), (WHEEL, 16)]), [NO, NO, NO, YES]);
        // The gaps of that log, whatever the looks say in them. On foot nothing shoots from the first of them on.
        for ms in [8, 136, 192] {
            for (look, foot) in [(Look::Foot, true), (Look::Passenger, false), (Look::Cockpit(1), false), (Look::Unclear, false), (Look::Away, false)] {
                assert_eq!(kept(&[(WHEEL, 200), (look, ms), (WHEEL, 8), (look, ms), (WHEEL, 8)]), [YES, (true, foot, false), YES, (true, foot, false), YES], "{look:?} {ms}");
            }
        }
        // Longer without an answer, and even longer in a menu.
        assert_eq!(kept(&[(WHEEL, 200), (Look::Unclear, 1900), (WHEEL, 8)]), [YES, YES, YES]);
        assert_eq!(kept(&[(WHEEL, 200), (Look::Away, 600_000), (Look::Unclear, 1900), (WHEEL, 8)]), [YES, (true, false, true), YES, YES]);
    }

    #[test]
    fn the_answer_ends_when_the_player_is_gone() {
        assert_eq!(kept(&[(WHEEL, 200), (Look::Foot, 248), (Look::Foot, 16)]), [YES, (true, true, false), NO]);
        assert_eq!(kept(&[(WHEEL, 200), (Look::Passenger, 600), (Look::Passenger, 16)]), [YES, YES, NO]);
        assert_eq!(kept(&[(WHEEL, 200), (Look::Unclear, 2000), (Look::Unclear, 16)]), [YES, YES, NO]);
        // The shortest wait of all that began counts: on foot after a second without an answer, and the other way round.
        assert_eq!(kept(&[(WHEEL, 200), (Look::Unclear, 1000), (Look::Foot, 264)]), [YES, YES, NO]);
        assert_eq!(kept(&[(WHEEL, 200), (Look::Foot, 8), (Look::Unclear, 240), (Look::Unclear, 16)]), [YES, (true, true, false), (true, true, false), NO]);
        // A menu, and then another place in the world: nothing shoots from the first look on.
        assert_eq!(kept(&[(WHEEL, 200), (Look::Away, 5000), (Look::Foot, 8), (Look::Foot, 256)]), [YES, (true, false, true), (true, true, false), NO]);
        // A menu in the middle of a wait: it begins anew after it.
        assert_eq!(kept(&[(WHEEL, 200), (Look::Unclear, 1900), (Look::Away, 5000), (Look::Unclear, 1900), (WHEEL, 8)]), [YES, YES, (true, false, true), YES, YES]);
        // On foot, and a menu right after it.
        assert_eq!(kept(&[(WHEEL, 200), (Look::Foot, 8), (Look::Away, 200)])[2], (true, true, false));
    }

    /// Away from the wheel the place changes too, once for each that lasts.
    #[test]
    fn every_place_counts_once_it_lasts() {
        let mut keeper = Keeper::default();
        let mut now = 0;
        let mut after = |look, ms| {
            let changes = (0..ms / 8).filter(|_| {
                now += 8_000;
                keeper.step(look, now)
            });
            (changes.count(), keeper.place())
        };
        assert_eq!(after(Look::Away, 1000), (0, Place::Unknown));
        assert_eq!(after(Look::Unclear, 1000), (0, Place::Unknown));
        assert_eq!(after(Look::Foot, 248), (0, Place::Unknown));
        assert_eq!(after(Look::Foot, 1000), (1, Place::Foot));
        // A moment of something else, or none of an answer, is nothing.
        assert_eq!(after(Look::Passenger, 248), (0, Place::Foot));
        assert_eq!(after(Look::Foot, 8), (0, Place::Foot));
        assert_eq!(after(Look::Unclear, 5000), (0, Place::Foot));
        // Beside the driver, and then a pilot: that is one place for the keys.
        assert_eq!(after(Look::Passenger, 264), (1, Place::Aboard));
        assert_eq!(after(Look::Cockpit(1), 1000), (0, Place::Aboard));
        assert_eq!(after(WHEEL, 112), (1, Place::Wheel));
        assert_eq!(after(Look::Unclear, 2008), (1, Place::Unknown));
        assert_eq!(after(WHEEL, 112), (1, Place::Wheel));
        assert_eq!(after(Look::Foot, 264), (1, Place::Foot));
    }

    /// Whoever sits in a vehicle may be on foot from the first look that says so, until another one says otherwise.
    #[test]
    fn perhaps_on_foot_begins_with_the_first_look() {
        for (look, place) in [(WHEEL, Place::Wheel), (Look::Passenger, Place::Aboard), (Look::Cockpit(1), Place::Aboard)] {
            let mut keeper = Keeper::default();
            assert!(!keeper.step(look, 0) && keeper.step(look, 250_000));
            assert_eq!((keeper.place(), keeper.foot()), (place, false));
            keeper.step(Look::Foot, 260_000);
            assert_eq!((keeper.place(), keeper.foot()), (place, true));
            keeper.step(look, 270_000);
            assert_eq!((keeper.place(), keeper.foot()), (place, false));
        }
    }
}
