// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! The game's own button symbols as PlayStation's or as the keys of the keyboard (`WINMAC_PROMPTS`).
//!
//! The game draws them all from one small movie of its user interface, whose runtime (Scaleform GFx) asks one function
//! of the game, through a pointer, for the address of every movie it loads. That pointer leads here. A movie the game
//! has just read passes by once: if it is the one with the symbols, a copy of it is drawn anew
//! (`winmac_game::prompts`). When another movie then loads it by its name, the answer is the copy's address instead of
//! the original's. The original is never written to, every other answer is the game's own, and so is this one as soon
//! as anything is not as expected.
//!
//! Which pointer, which function and which symbol shows which button is said by a title profile alone (`[prompts]`).
//! No thread of the game waits here for another: the first to bring the movie draws, in place, and whoever asks
//! meanwhile gets the original.
//!
//! `WINMAC_PROMPTS_DUMP=FOLDER` (off) writes the movies that pass by, a list of them and the new copy there.
#![cfg_attr(not(windows), allow(dead_code))]

use std::ffi::CString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use winmac_game::prompts::{Control, Icons, Look, describe, is_icon_movie, length, redraw};

/// The longest movie looked at (`length` has the same limit) and the shortest head of one.
const LONGEST: usize = 1 << 20;
const HEAD: usize = 8;
/// The longest text of the runtime read here, and how many places of the symbols are remembered at once.
const TEXT: usize = 1024;
const PLACES: usize = 32;
/// The most movies `WINMAC_PROMPTS_DUMP` writes.
const DUMPS: usize = 600;

/// The runtime's string: a pointer to its size (8 bytes), its count of users (4) and its text, with the kind of its
/// memory in the pointer's two lowest bits.
#[repr(transparent)]
#[derive(Clone, Copy)]
struct Text(usize);
const TEXT_AT: usize = 12;

/// What the runtime wants a movie for, and the name it was asked for by. The path of who asks follows.
#[repr(C)]
#[derive(Clone, Copy)]
struct Request {
    purpose: u32,
    name: Text,
}
/// A movie as such, as the game hands one over that it has just read, and one that a movie loads.
const HANDED_OVER: u32 = 0;
const LOADED_BY_A_MOVIE: u32 = 3;

type Address = unsafe extern "system" fn(usize, *mut Text, *const Request) -> usize;
type Assign = unsafe extern "system" fn(*mut Text, *const std::ffi::c_char) -> usize;

/// Everything the function below needs, there before the pointer leads to it.
struct Way {
    address: Address,
    assign: Assign,
    icons: Icons,
    style: Option<Style>,
    dump: Option<PathBuf>,
}
static WAY: OnceLock<Way> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    PlayStation,
    Keyboard,
}

/// `WINMAC_PROMPTS`: `None` leaves the game its own symbols.
fn style_from(value: Option<&str>) -> Result<Option<Style>, String> {
    match value.map(str::trim) {
        None | Some("" | "0" | "xbox") => Ok(None),
        Some("playstation") => Ok(Some(Style::PlayStation)),
        Some("keyboard") => Ok(Some(Style::Keyboard)),
        Some(other) => Err(format!("WINMAC_PROMPTS={other} is not xbox, playstation or keyboard")),
    }
}

/// The keys as they are now. `None` without the PC layout: then no key belongs on a button.
fn look(style: Style) -> Option<Look> {
    Some(match style {
        Style::PlayStation => Look::PlayStation,
        Style::Keyboard => {
            let keys: std::collections::BTreeMap<_, _> = winmac_hle::modules::gameinput::prompt_keys()
                .into_iter()
                .filter_map(|(word, key)| Some((Control::from_word(word)?, key)))
                .collect();
            if keys.is_empty() {
                return None;
            }
            Look::Keyboard(keys)
        }
    })
}

/// A movie in memory as the game names it: `memory:$ADDRESS,LENGTH,NUMBER:NAME`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place<'a> {
    address: usize,
    len: usize,
    name: &'a str,
}

fn place(text: &str) -> Option<Place<'_>> {
    let (numbers, name) = text.strip_prefix("memory:$")?.split_once(':')?;
    let mut numbers = numbers.split(',');
    let address = usize::from_str_radix(numbers.next()?, 16).ok()?;
    let len = numbers.next()?.parse().ok()?;
    (address != 0 && (HEAD..=LONGEST).contains(&len) && address.checked_add(len).is_some()).then_some(Place { address, len, name })
}

/// The same for a movie of ours. The number 0: nobody frees it. Its name is the one it was asked for by, not the
/// original's: the runtime keeps what it has loaded by name, and must not take one for the other.
fn named(movie: &[u8], name: &str) -> Option<CString> {
    CString::new(format!("memory:${:016X},{},0:winmac:{name}", movie.as_ptr().addr(), movie.len())).ok()
}

/// # Safety
/// `text` is a string of the runtime that lives and does not change meanwhile.
unsafe fn read(text: Text) -> Option<String> {
    let block = text.0 & !3;
    if block == 0 {
        return None;
    }
    let from = (block + TEXT_AT) as *const u8;
    // SAFETY: the text ends with a zero, and nothing behind that is read.
    let bytes: Vec<u8> = (0..TEXT).map(|i| unsafe { from.add(i).read() }).take_while(|&b| b != 0).collect();
    (!bytes.is_empty() && bytes.len() < TEXT).then(|| String::from_utf8(bytes).ok())?
}

/// The movie with the symbols and our copy of it, which stays for the run: the game may read it at any time.
struct Drawn {
    original: Vec<u8>,
    copy: &'static [u8],
}

/// What has passed by so far.
struct Seen {
    /// A thread has taken the drawing on; there is only one movie of the kind.
    taken: AtomicBool,
    drawn: OnceLock<Drawn>,
    /// What the game calls the original: the address it was read to, its length and its name. These words stay good when the
    /// memory is used for the next movie, because the runtime finds a movie it knows by them and does not read it again.
    /// Held for a few comparisons, never while anything is drawn, written or asked.
    places: Mutex<Vec<(usize, usize, String)>>,
    given: AtomicBool,
    dumped: AtomicUsize,
}
static SEEN: Seen = Seen::new();

impl Seen {
    const fn new() -> Self {
        Self { taken: AtomicBool::new(false), drawn: OnceLock::new(), places: Mutex::new(Vec::new()), given: AtomicBool::new(false), dumped: AtomicUsize::new(0) }
    }

    fn places(&self) -> std::sync::MutexGuard<'_, Vec<(usize, usize, String)>> {
        self.places.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The game has just read a movie. `draw` makes the copy.
    ///
    /// # Safety
    /// The bytes at `at` may be read during this call.
    unsafe fn handed_over(&self, at: Place<'_>, icons: &Icons, draw: impl FnOnce(&[u8]) -> Result<Vec<u8>, &'static str>) {
        // SAFETY: by contract; at least the head is there.
        let head = unsafe { std::slice::from_raw_parts(at.address as *const u8, HEAD) };
        // A copy: the game uses its memory again.
        // SAFETY: by contract.
        let movie = (length(head) == Some(at.len)).then(|| unsafe { std::slice::from_raw_parts(at.address as *const u8, at.len) }.to_vec());
        let drawn = self.drawn.get();
        if drawn.is_some_and(|d| movie.as_ref() == Some(&d.original)) {
            return self.remember(at);
        }
        // Another movie has this name now. One that is only read to the same address changes nothing.
        self.places().retain(|(_, _, name)| name != at.name);
        let Some(movie) = movie.filter(|m| drawn.is_none() && is_icon_movie(m, icons)) else { return };
        if self.taken.swap(true, Ordering::AcqRel) {
            return;
        }
        let begun = std::time::Instant::now();
        match draw(&movie) {
            Ok(copy) if length(&copy) == Some(copy.len()) => {
                println!("prompts        drawn anew: {} bytes from {}, {} us", copy.len(), movie.len(), begun.elapsed().as_micros());
                let _ = self.drawn.set(Drawn { original: movie, copy: Box::leak(copy.into_boxed_slice()) });
                self.remember(at);
            }
            Ok(_) => println!("prompts        the game keeps its own symbols: the new movie has a wrong length"),
            Err(why) => println!("prompts        the game keeps its own symbols: {why}"),
        }
    }

    fn remember(&self, at: Place<'_>) {
        let place = (at.address, at.len, at.name.to_owned());
        let mut places = self.places();
        places.retain(|p| *p != place);
        if places.len() == PLACES {
            places.remove(0);
        }
        places.push(place);
    }

    /// Our copy, if the movie at `at` is the one with the symbols.
    fn copy_of(&self, at: Place<'_>) -> Option<&'static [u8]> {
        let copy = self.drawn.get()?.copy;
        self.places().iter().any(|(address, len, name)| (*address, *len, name.as_str()) == (at.address, at.len, at.name)).then_some(copy)
    }

    /// For the diagnosis only: every movie that passes by, once each time.
    fn dump(&self, folder: &std::path::Path, purpose: u32, name: &str, answer: &str, movie: Option<&[u8]>) {
        use std::io::Write;
        let number = self.dumped.fetch_add(1, Ordering::Relaxed);
        if number >= DUMPS {
            return;
        }
        let file = movie.map(|movie| {
            let file = format!("{number:03}.gfx");
            let _ = std::fs::write(folder.join(&file), movie);
            file
        });
        if let Ok(mut list) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("movies.tsv")) {
            let _ = writeln!(list, "{number}\t{purpose}\t{name}\t{answer}\t{}", file.unwrap_or_default());
        }
    }
}

/// In the place of the game's function: it answers, and only a movie with the symbols gets another address.
extern "system" fn movie_address(this: usize, out: *mut Text, request: *const Request) -> usize {
    let Some(way) = WAY.get() else { return 0 };
    // SAFETY: the game's own function with its own arguments.
    let result = unsafe { (way.address)(this, out, request) };
    if out.is_null() || request.is_null() {
        return result;
    }
    // SAFETY: both are the runtime's, alive during the call, and `out` has just got its text.
    let (request, answer) = unsafe { (request.read_unaligned(), read(out.read_unaligned())) };
    let Some(answer) = answer else { return result };
    let Some(at) = place(&answer) else { return result };
    match request.purpose {
        HANDED_OVER => {
            if let Some(folder) = &way.dump {
                // SAFETY: the game names these bytes as a movie it has just read.
                let movie = unsafe { std::slice::from_raw_parts(at.address as *const u8, at.len) };
                // SAFETY: as above.
                SEEN.dump(folder, request.purpose, &unsafe { read(request.name) }.unwrap_or_default(), &answer, Some(movie));
            }
            let Some(style) = way.style else { return result };
            // SAFETY: as above.
            unsafe {
                SEEN.handed_over(at, &way.icons, |movie| {
                    if let Some(folder) = &way.dump {
                        let _ = std::fs::write(folder.join("symbols.gfx"), movie);
                        let _ = std::fs::write(folder.join("symbols.txt"), describe(movie, &way.icons).join("\n"));
                    }
                    let copy = redraw(movie, &way.icons, &look(style).ok_or("the keyboard has no PC layout (WINMAC_KEYMAP=pc)")?)?;
                    if let Some(folder) = &way.dump {
                        let _ = std::fs::write(folder.join("symbols-new.gfx"), &copy);
                        let _ = std::fs::write(folder.join("symbols-new.txt"), describe(&copy, &way.icons).join("\n"));
                    }
                    Ok(copy)
                });
            }
        }
        LOADED_BY_A_MOVIE => {
            // SAFETY: the name is the request's, alive during the call.
            let name = unsafe { read(request.name) };
            if let Some(folder) = &way.dump {
                SEEN.dump(folder, request.purpose, name.as_deref().unwrap_or_default(), &answer, None);
            }
            let text = SEEN.copy_of(at).zip(name).and_then(|(copy, name)| named(copy, &name));
            if let Some(text) = text {
                // SAFETY: the game's own function for exactly this, with its own string and a text that ends with a zero.
                unsafe { (way.assign)(out, text.as_ptr()) };
                if !SEEN.given.swap(true, Ordering::AcqRel) {
                    println!("prompts        given to the game");
                }
            }
        }
        _ => {}
    }
    result
}

/// `WINMAC_PROMPTS`: from now on the addresses of the interface's movies in the image at `base` pass by here. The places
/// are the title profile's (`[prompts]`): without them nothing changes. Call before the title runs.
#[cfg(windows)]
pub fn install(base: usize, info: &winmac_pe::ImageInfo) {
    let style = match style_from(std::env::var("WINMAC_PROMPTS").ok().as_deref()) {
        Ok(style) => style,
        Err(why) => return println!("prompts        left out: {why}"),
    };
    let dump = std::env::var_os("WINMAC_PROMPTS_DUMP").filter(|f| !f.is_empty()).map(PathBuf::from);
    if style.is_none() && dump.is_none() {
        return;
    }
    let t = match crate::tables::prompts(None) {
        Some(Ok(t)) => t,
        Some(Err(why)) => return println!("prompts        the game keeps its own symbols: {why}"),
        None => return println!("prompts        the game keeps its own symbols: no [prompts] in a title profile"),
    };
    let code = |rva: usize| {
        let of = |s: &&winmac_pe::SectionInfo| (s.rva as usize..s.rva as usize + s.virtual_size as usize).contains(&rva);
        info.sections.iter().find(of).is_some_and(|s| s.characteristics & winmac_core::profile::SECTION_EXECUTE != 0)
    };
    if t.address + 8 > info.size_of_image as usize || !code(t.assign) {
        return println!("prompts        the game keeps its own symbols: the profile's places are not in the title");
    }
    // SAFETY: eight bytes of the mapped image, compared with its size.
    let own = unsafe { ((base + t.address) as *const usize).read() };
    if !own.checked_sub(base).is_some_and(code) {
        return println!("prompts        the game keeps its own symbols: the pointer leads to no code of the title");
    }
    if let Some(folder) = &dump {
        let _ = std::fs::create_dir_all(folder);
    }
    // SAFETY: both are code of the title, and the profile is this build's (its BLAKE3) and says that they are these functions.
    let (address, assign) = unsafe { (std::mem::transmute::<usize, Address>(own), std::mem::transmute::<usize, Assign>(base + t.assign)) };
    if WAY.set(Way { address, assign, icons: t.icons, style, dump }).is_err() {
        return;
    }
    let ours = movie_address as *const () as usize;
    // SAFETY: the pointer's own eight bytes, which nobody reads yet.
    match unsafe { winmac_loader::patch(base + t.address, &own.to_le_bytes(), &ours.to_le_bytes()) } {
        Ok(()) => println!("prompts        {}", match style {
            Some(Style::PlayStation) => "PlayStation symbols, once the game loads its own",
            Some(Style::Keyboard) => "keys of the keyboard, once the game loads its symbols",
            None => "the game's own symbols, its movies are written down",
        }),
        Err(why) => println!("prompts        the game keeps its own symbols: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movie(fill: u8, len: usize) -> Vec<u8> {
        let mut m = b"GFX\x0b".to_vec();
        m.extend((len as u32).to_le_bytes());
        m.resize(len, fill);
        m
    }

    #[test]
    fn the_switch_names_a_look_or_nothing() {
        for none in [None, Some(""), Some("0"), Some("xbox")] {
            assert_eq!(style_from(none), Ok(None));
        }
        assert_eq!((style_from(Some("playstation")), style_from(Some(" keyboard"))), (Ok(Some(Style::PlayStation)), Ok(Some(Style::Keyboard))));
        assert!(style_from(Some("ps5")).is_err());
    }

    #[test]
    fn only_the_name_of_a_movie_in_memory_is_read() {
        assert_eq!(place("memory:$000000ABC0,4711,0:a:b"), Some(Place { address: 0xABC0, len: 4711, name: "a:b" }));
        for other in ["", "a.gfx", "memory:$0,100,0:a", "memory:$10,7,0:a", "memory:$10,1048577,0:a", "memory:$FFFFFFFFFFFFFFF0,100,0:a", "memory:$1x,100,0:a", "memory:$10:a", "memory:$10,100,0", "memory:10,100,0:a"] {
            assert_eq!(place(other), None, "{other}");
        }
        let m = movie(1, 100);
        let text = named(&m, "x").unwrap();
        let at = place(text.to_str().unwrap()).unwrap();
        assert_eq!((at.address, at.len, at.name), (m.as_ptr().addr(), 100, "winmac:x"));
        assert!(named(&m, "a\0b").is_none());
    }

    #[test]
    fn a_text_ends_with_its_zero() {
        let block = |text: &[u8]| {
            let mut b = vec![0u8; TEXT_AT];
            b.extend(text);
            b.push(0);
            b.into_boxed_slice()
        };
        for (text, kind) in [("a.gfx", 0), ("", 1), ("ä", 2)] {
            // Aligned by hand: the two lowest bits are the runtime's.
            let mut room = vec![0u8; 64];
            let at = room.as_ptr().addr().next_multiple_of(8) - room.as_ptr().addr();
            let b = block(text.as_bytes());
            room[at..at + b.len()].copy_from_slice(&b);
            let read = unsafe { read(Text(room.as_ptr().addr() + at + kind)) };
            assert_eq!(read.as_deref(), (!text.is_empty()).then_some(text));
        }
        assert_eq!(unsafe { read(Text(2)) }, None);
        let long = block(&[b'a'; TEXT + 1]);
        let mut room = vec![0u8; long.len() + 8];
        let at = room.as_ptr().addr().next_multiple_of(8) - room.as_ptr().addr();
        room[at..at + long.len()].copy_from_slice(&long);
        assert_eq!(unsafe { read(Text(room.as_ptr().addr() + at)) }, None);
    }

    /// Nothing is drawn for a movie that is another one, or of another length than it says.
    #[test]
    fn other_movies_pass_by() {
        let seen = Seen::new();
        for (m, len) in [(movie(1, 100), 100), (movie(1, 100), 90), (b"CFX\x0b\x64\0\0\0................".to_vec(), 24)] {
            let at = Place { address: m.as_ptr().addr(), len, name: "a" };
            unsafe { seen.handed_over(at, &Icons(Vec::new()), |_| panic!("drawn")) };
            assert!(seen.copy_of(at).is_none() && seen.places().is_empty());
        }
    }

    /// The way through a made-up game: only a movie that loads the symbols gets another address, by the game's own function and under the name it asked for.
    #[test]
    fn only_who_loads_the_symbols_gets_the_copy() {
        static ANSWER: Mutex<Text> = Mutex::new(Text(0));
        static ASSIGNED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn text(words: &str) -> Text {
            let mut block = vec![0u64; 2 + words.len() / 8 + 1];
            let bytes = unsafe { std::slice::from_raw_parts_mut(block.as_mut_ptr().cast::<u8>(), block.len() * 8) };
            bytes[TEXT_AT..TEXT_AT + words.len()].copy_from_slice(words.as_bytes());
            Text(Box::leak(block.into_boxed_slice()).as_ptr().addr() | 1)
        }
        extern "system" fn address(this: usize, out: *mut Text, _: *const Request) -> usize {
            unsafe { out.write(*ANSWER.lock().unwrap()) };
            this + 1
        }
        extern "system" fn assign(_: *mut Text, words: *const std::ffi::c_char) -> usize {
            ASSIGNED.lock().unwrap().push(unsafe { std::ffi::CStr::from_ptr(words) }.to_str().unwrap().to_owned());
            0
        }
        assert!(WAY.set(Way { address, assign, icons: Icons(Vec::new()), style: Some(Style::PlayStation), dump: None }).is_ok());
        let (symbols, other, copy) = (movie(1, 100), movie(2, 100), &*Box::leak(movie(9, 120).into_boxed_slice()));
        assert!(SEEN.drawn.set(Drawn { original: symbols.clone(), copy }).is_ok());
        let ask = |movie: &Vec<u8>, purpose: u32| {
            *ANSWER.lock().unwrap() = text(&format!("memory:${:X},{},0:store", movie.as_ptr().addr(), movie.len()));
            let (mut out, request) = (Text(0), Request { purpose, name: text("hints.gfx") });
            assert_eq!(movie_address(41, &mut out, &request), 42);
            std::mem::take(&mut *ASSIGNED.lock().unwrap())
        };
        assert!(ask(&symbols, LOADED_BY_A_MOVIE).is_empty(), "nobody has handed it over yet");
        assert!(ask(&symbols, HANDED_OVER).is_empty() && ask(&symbols, 1).is_empty());
        assert_eq!(ask(&symbols, LOADED_BY_A_MOVIE), [format!("memory:${:016X},120,0:winmac:hints.gfx", copy.as_ptr().addr())]);
        assert!(ask(&other, HANDED_OVER).is_empty() && ask(&other, LOADED_BY_A_MOVIE).is_empty());
        assert_eq!(symbols, movie(1, 100));
    }

    /// The game reads its movies to the same few addresses, one after the other, and goes on calling each by the address it had
    /// (seen in both test drives). Only another movie under the same name ends that.
    #[test]
    fn a_movie_keeps_its_name_when_its_memory_is_used_again() {
        let seen = Seen::new();
        let (first, again, other) = (movie(1, 100), movie(1, 100), movie(2, 100));
        assert!(seen.drawn.set(Drawn { original: first.clone(), copy: Box::leak(movie(9, 120).into_boxed_slice()) }).is_ok());
        let at = |m: &Vec<u8>, name| Place { address: m.as_ptr().addr(), len: m.len(), name };
        let bring = |p: Place<'static>| unsafe { seen.handed_over(p, &Icons(Vec::new()), |_| panic!("drawn twice")) };
        // The memory of the symbols, as the game uses it: first they are there, then another movie.
        let mut room = first.clone();
        let symbols = at(&room, "a");
        bring(symbols);
        assert_eq!(seen.copy_of(symbols).map(<[u8]>::len), Some(120));
        assert!(seen.copy_of(Place { name: "b", ..symbols }).is_none() && seen.copy_of(Place { len: 99, ..symbols }).is_none());
        room.copy_from_slice(&other);
        bring(at(&room, "b"));
        assert!(seen.copy_of(symbols).is_some() && seen.copy_of(at(&room, "b")).is_none());
        // Read again elsewhere, twice: both places are good, each once.
        bring(at(&again, "a"));
        bring(at(&again, "a"));
        assert!(seen.copy_of(at(&again, "a")).is_some() && seen.places().len() == 2);
        bring(at(&other, "a"));
        assert!(seen.places().is_empty());
        for i in 0..PLACES + 5 {
            seen.remember(Place { address: i + 1, len: 100, name: "c" });
        }
        assert_eq!(seen.places().len(), PLACES);
    }
}
