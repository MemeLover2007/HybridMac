// SPDX-License-Identifier: GPL-3.0-or-later
//! What the title wants the triggers of a DualSense to do. It works that out on every console, and the part of it that has
//! the pad in hand takes what is for the grips and leaves the triggers out. There this listens: after that part has done
//! its work, what it was given for the left and the right trigger goes to `winmac_hle` (`gameinput_triggers.rs`), which
//! decides what the controller does. The title gets the same as without it.
//!
//! Where that is says a title profile alone (`[pad_effects]`). Without one, or if anything there is not as it should be,
//! nothing is placed and nothing is different. No function of the title's is called: what kind of effect a thing is
//! stands in the code of its class (`mov eax, N` and `ret`), and that is read.

use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use winmac_game::profile::PadEffects;
use winmac_hle::modules::gameinput::triggers::{self, Sort};

/// `IMAGE_SCN_MEM_EXECUTE`, `IMAGE_SCN_MEM_WRITE`.
const EXECUTE: u32 = 0x2000_0000;
const WRITE: u32 = 0x8000_0000;
/// More effects than this at once are not taken for real.
const MANY: u32 = 16;
/// `mov eax, N` and `ret`.
const NUMBER: usize = 6;

/// What the title hands over: pointers to so many things.
#[repr(C)]
struct List {
    things: *const *const Thing,
    count: u32,
}

/// The beginning of an effect. What describes it comes right after.
#[repr(C)]
struct Thing {
    class: usize,
    target: u32,
    _pad: u32,
}

struct Listener {
    places: PadEffects,
    /// The title's code, and its data that never changes, where its classes are.
    code: Vec<Range<usize>>,
    fixed: Vec<Range<usize>>,
}

fn inside(ranges: &[Range<usize>], at: usize, len: usize) -> bool {
    at.checked_add(len).is_some_and(|end| ranges.iter().any(|r| r.start <= at && end <= r.end))
}

/// The first whole instructions of a function, as many as a detour needs, if they do nothing but put registers aside.
fn entry(code: &[u8]) -> Option<&[u8]> {
    let mut len = 0;
    while len < 5 {
        len += match code.get(len..)? {
            [0x50..=0x57, ..] => 1,
            [0x41, 0x50..=0x57, ..] => 2,
            _ => return None,
        };
    }
    Some(&code[..len])
}

impl Listener {
    fn new(base: usize, sections: &[winmac_pe::SectionInfo], places: PadEffects) -> Listener {
        let of = |wanted: fn(u32) -> bool| {
            let there = sections.iter().filter(|s| wanted(s.characteristics));
            there.map(|s| base + s.rva as usize..base + s.rva as usize + s.virtual_size as usize).collect()
        };
        Listener { places, code: of(|c| c & EXECUTE != 0), fixed: of(|c| c & (EXECUTE | WRITE) == 0) }
    }

    /// Whether the title has at both places what the profile says, and the bytes the detour goes over.
    ///
    /// # Safety
    /// The image of the sections is mapped at `base` for the rest of the run.
    unsafe fn fits(&self, base: usize) -> Result<&'static [u8], &'static str> {
        let (slot, function) = (base + self.places.slot as usize, base + self.places.function as usize);
        if !slot.is_multiple_of(8) || !inside(&self.fixed, slot, 8) || !inside(&self.code, function, 16) {
            return Err("the profile's places are not in the title");
        }
        // SAFETY: both were just found inside the image.
        let (points_at, code) = unsafe { ((slot as *const usize).read(), std::slice::from_raw_parts(function as *const u8, 16)) };
        if points_at != function {
            return Err("the title's table is not the one the profile names");
        }
        entry(code).ok_or("the title's code is not the one the profile names")
    }

    /// The number that the class of a thing says of itself with its second function.
    ///
    /// # Safety
    /// The image is mapped.
    unsafe fn number(&self, class: usize) -> Option<u32> {
        if !class.is_multiple_of(8) || !inside(&self.fixed, class, 16) {
            return None;
        }
        // SAFETY: inside the image's data.
        let function = unsafe { (class as *const usize).add(1).read() };
        if !inside(&self.code, function, NUMBER) {
            return None;
        }
        // SAFETY: inside the image's code.
        match unsafe { (function as *const [u8; NUMBER]).read() } {
            [0xB8, a, b, c, d, 0xC3] => Some(u32::from_le_bytes([a, b, c, d])),
            _ => None,
        }
    }

    fn sort(&self, number: u32) -> Option<Sort> {
        let k = &self.places.kinds;
        let all = [k.off, k.push, k.point, k.buzz, k.push_zones, k.slope, k.buzz_zones];
        all.iter().position(|&n| n == number).map(|i| Sort::ALL[i])
    }

    /// What is in `list` for a trigger: whether it is the right one, what kind of effect (or its number, where the
    /// profile knows none), and the bytes that describe it.
    ///
    /// # Safety
    /// `list` is what the title just handed to the function behind the detour, and that has gone through it: the list, the
    /// pointers in it and the beginning of each thing are there. The class is checked before what comes after is read.
    unsafe fn hear(&self, list: *const List, mut say: impl FnMut(bool, Result<Sort, u32>, &[u8])) {
        // SAFETY: the caller's promise.
        let List { things, count } = unsafe { list.read_unaligned() };
        if things.is_null() || count > MANY {
            return;
        }
        for i in 0..count as usize {
            // SAFETY: the list has so many pointers.
            let thing = unsafe { things.add(i).read_unaligned() };
            if thing.is_null() {
                continue;
            }
            // SAFETY: the title has followed every pointer that is not null.
            let Thing { class, target, .. } = unsafe { thing.read_unaligned() };
            if target != self.places.left && target != self.places.right {
                continue;
            }
            // SAFETY: the image is mapped.
            let Some(number) = (unsafe { self.number(class) }) else { continue };
            let sort = self.sort(number).ok_or(number);
            let len = sort.map_or(0, Sort::bytes);
            // SAFETY: a thing of this class has so many bytes after its beginning.
            let said = unsafe { std::slice::from_raw_parts(thing.add(1).cast::<u8>(), len) };
            say(target == self.places.right, sort, said);
        }
    }
}

static TITLES: AtomicUsize = AtomicUsize::new(0);
static LISTENER: OnceLock<Listener> = OnceLock::new();

/// In place of that part of the title: it runs as it was, and what it gives back is given back.
extern "system" fn effects(pad: usize, list: *const List) -> usize {
    // SAFETY: the function as it was, with its own arguments; stored before the detour was placed.
    let title: extern "system" fn(usize, *const List) -> usize = unsafe { std::mem::transmute(TITLES.load(Ordering::Acquire)) };
    let given = title(pad, list);
    if !list.is_null()
        && let Some(listener) = LISTENER.get()
    {
        // SAFETY: the title's own list, on the thread that hands it over, and the title has just gone through it.
        unsafe { listener.hear(list, triggers::title_says) };
    }
    given
}

/// Places the detour, or says why not.
#[cfg(windows)]
fn place(base: usize, info: &winmac_pe::ImageInfo) -> Result<(), String> {
    let places = crate::tables::pad_effects(None).ok_or("no [pad_effects] in a title profile")??;
    let listener = Listener::new(base, &info.sections, places);
    // SAFETY: the title's image is mapped at `base` with these sections, for the run.
    let entry = unsafe { listener.fits(base) }?;
    let function = base + listener.places.function as usize;
    let _ = LISTENER.set(listener);
    // SAFETY: the start of a function of the title's, of which `entry` is whole instructions without a branch or an
    // address; no title code runs yet, and the hook has the function's arguments.
    unsafe { winmac_loader::detour(function, entry, &[], effects as *const () as usize, &TITLES) }.map_err(|e| e.to_string())
}

/// Call before the title runs, after `crate::hooks::seat`. Nothing is placed where no DualSense can be read, nor with
/// `WINMAC_DUALSENSE_TRIGGERS=0`.
#[cfg(windows)]
pub fn install(base: usize, info: &winmac_pe::ImageInfo) {
    if !triggers::possible() {
        return;
    }
    match place(base, info) {
        Ok(()) => {
            triggers::heard();
            let wheel = if winmac_hle::seat::available() { "" } else { "; nobody sees the wheel, so the gas has nothing of its own" };
            println!("triggers       a DualSense's do what the title says{wheel}");
        }
        Err(why) => println!("triggers       a DualSense's do nothing: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winmac_game::profile::EffectKinds;

    const KINDS: EffectKinds = EffectKinds { off: 12, push: 13, point: 14, buzz: 15, push_zones: 17, slope: 18, buzz_zones: 19 };
    const PLACES: PadEffects = PadEffects { slot: 0x2100, function: 0x1100, left: 5, right: 6, kinds: KINDS };
    /// Where the class that says `n` of itself is, and its second function.
    const fn class(n: usize) -> usize {
        0x2200 + 16 * (n - 10)
    }
    const fn says(n: usize) -> usize {
        0x1200 + 8 * (n - 10)
    }

    /// A made-up title: a page of code, one of data that never changes and one that does.
    struct Title {
        memory: Vec<u64>,
    }

    impl Title {
        fn new() -> Title {
            let mut title = Title { memory: vec![0; 0x4000 / 8] };
            title.put(0x1100, &[0x41, 0x55, 0x53, 0x56, 0x57, 0x90]);
            title.point(0x2100, 0x1100);
            for n in 10..30 {
                title.put(says(n), &[0xB8, n as u8, 0, 0, 0, 0xC3]);
                title.point(class(n) + 8, says(n));
            }
            title
        }

        fn base(&self) -> usize {
            self.memory.as_ptr() as usize
        }

        fn put(&mut self, at: usize, bytes: &[u8]) {
            for (i, &b) in bytes.iter().enumerate() {
                let (word, shift) = (&mut self.memory[(at + i) / 8], (at + i) % 8 * 8);
                *word = *word & !(0xFF << shift) | u64::from(b) << shift;
            }
        }

        fn point(&mut self, at: usize, to: usize) {
            self.memory[at / 8] = (self.base() + to) as u64;
        }

        fn listener(&self, places: PadEffects) -> Listener {
            let section = |name: &str, rva, characteristics| winmac_pe::SectionInfo {
                name: name.into(),
                rva,
                virtual_size: 0x1000,
                file_offset: 0,
                file_size: 0x1000,
                characteristics,
            };
            let all = [section("code", 0x1000, 0x6000_0020), section("fixed", 0x2000, 0x4000_0040), section("data", 0x3000, 0xC000_0040)];
            Listener::new(self.base(), &all, places)
        }

        fn thing(&self, n: usize, target: u32, said: &[u8]) -> [u64; 4] {
            let mut bytes = [0; 16];
            bytes[..said.len()].copy_from_slice(said);
            let [a, b] = [0, 8].map(|i| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap()));
            [(self.base() + class(n)) as u64, u64::from(target), a, b]
        }

        fn hears(&self, things: &[Option<&[u64; 4]>], count: u32) -> Vec<(bool, Result<Sort, u32>, Vec<u8>)> {
            let pointers: Vec<*const Thing> = things.iter().map(|t| t.map_or(std::ptr::null(), |t| t.as_ptr().cast())).collect();
            let (list, mut heard) = (List { things: pointers.as_ptr(), count }, Vec::new());
            // SAFETY: the test's own list, with things of the size the classes have.
            unsafe { self.listener(PLACES).hear(&list, |right, sort, said| heard.push((right, sort, said.to_vec()))) };
            heard
        }
    }

    #[test]
    fn what_is_for_a_trigger_is_heard_and_nothing_else() {
        let title = Title::new();
        let zones: Vec<u8> = (1..=10).collect();
        let (push, off) = (title.thing(17, 5, &zones), title.thing(12, 6, &[9; 16]));
        let (grip, light) = (title.thing(13, 1, &[1, 2]), title.thing(11, 7, &[3; 3]));
        assert_eq!(
            title.hears(&[Some(&grip), Some(&push), None, Some(&light), Some(&off)], 5),
            [(false, Ok(Sort::PushZones), zones), (true, Ok(Sort::Off), vec![])]
        );
        // A kind the profile does not name is said by its number, without what comes after.
        assert_eq!(title.hears(&[Some(&title.thing(20, 6, &[1; 16]))], 1), [(true, Err(20), vec![])]);
        for (n, sort) in [(13, Sort::Push), (14, Sort::Point), (15, Sort::Buzz), (18, Sort::Slope), (19, Sort::BuzzZones)] {
            let heard = title.hears(&[Some(&title.thing(n, 6, &[7; 16]))], 1);
            assert_eq!(heard, [(true, Ok(sort), vec![7; sort.bytes()])]);
        }
    }

    #[test]
    fn a_thing_that_is_none_is_passed_over() {
        let mut title = Title::new();
        let good = title.thing(13, 5, &[1, 2]);
        assert_eq!(title.hears(&[Some(&good)], 1).len(), 1);
        assert_eq!(title.hears(&[Some(&good)], 0), []);
        assert_eq!(title.hears(&[Some(&good)], MANY + 1), []);
        for class in [0, 1, 8, title.base() + class(13) + 4, title.base() + 0x3000, title.base() + 0x2FF8, usize::MAX - 7] {
            assert_eq!(title.hears(&[Some(&[class as u64, 5, 0, 0])], 1), [], "{class:#x}");
        }
        // It looks like a class, but it is in the data that changes.
        title.point(0x3008, says(13));
        assert_eq!(title.hears(&[Some(&[(title.base() + 0x3000) as u64, 5, 0, 0])], 1), []);
        // A class whose second function is elsewhere, or does anything but say a number.
        for elsewhere in [0x3000, 0x1100] {
            title.point(class(13) + 8, elsewhere);
            assert_eq!(title.hears(&[Some(&good)], 1), []);
        }
        title.point(class(13) + 8, says(13));
        for other in [[0xB8, 13, 0, 0, 0, 0x90], [0xB9, 13, 0, 0, 0, 0xC3]] {
            title.put(says(13), &other);
            assert_eq!(title.hears(&[Some(&good)], 1), [], "{other:x?}");
        }
    }

    #[test]
    fn it_is_placed_only_where_the_title_is_as_the_profile_says() {
        let title = Title::new();
        // SAFETY: the test's own memory; what comes back is copied while it is there.
        let fits = |title: &Title, places| unsafe { title.listener(places).fits(title.base()).map(<[u8]>::to_vec) };
        assert_eq!(fits(&title, PLACES), Ok(vec![0x41, 0x55, 0x53, 0x56, 0x57]));
        for wrong in [
            PadEffects { slot: 0x2108, ..PLACES },
            PadEffects { slot: 0x2104, ..PLACES },
            PadEffects { slot: 0x3100, ..PLACES },
            PadEffects { slot: 0x7000_0000, ..PLACES },
            PadEffects { function: 0x1101, ..PLACES },
            PadEffects { function: 0x2100, ..PLACES },
            PadEffects { function: 0x1FF8, ..PLACES },
        ] {
            assert!(fits(&title, wrong.clone()).is_err(), "{wrong:?}");
        }
        let mut other = Title::new();
        other.put(0x1102, &[0x48]);
        assert!(fits(&other, PLACES).is_err());
    }

    #[test]
    fn the_function_behind_it_gets_and_gives_the_same() {
        extern "system" fn title(pad: usize, list: *const List) -> usize {
            pad * 2 + list as usize
        }
        TITLES.store(title as *const () as usize, Ordering::Release);
        assert_eq!(effects(21, std::ptr::null()), 42);
        let empty = List { things: std::ptr::null(), count: 3 };
        assert_eq!(effects(0, &empty), &raw const empty as usize);
    }
}
