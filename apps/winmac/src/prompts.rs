// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! The game's own button symbols as the signs of the controller somebody plays with, or as the keys of the keyboard, and
//! always as the button or the key that counts now (`WINMAC_PROMPTS`).
//!
//! The game draws them all from one small movie of its user interface, whose runtime (Scaleform GFx) asks one function
//! of the game, through a pointer, for the address of every movie it loads. That pointer leads here. A movie the game
//! has just read passes by once: if it is the one with the symbols, a copy of it is drawn anew
//! (`winmac_game::prompts`). When another movie then loads it by its name, the answer is the copy's address instead of
//! the original's. The original is never written to, every other answer is the game's own, and so is this one as soon
//! as anything is not as expected.
//!
//! Each movie of the interface loads the symbols once and keeps them, the one that is always on the screen for the whole
//! run. So the copy has every sign in it, and each of its symbols asks a few times a second which one it should show. It
//! asks as the interface's own code does, by the name of a class, and the runtime's function that finds a class passes by
//! here as well: that one question gets another name as its answer, every other goes on untouched. Where a title profile
//! does not know that function, or the symbols never ask, each binding gets a copy of its own, and what is loaded from then
//! on is right.
//!
//! Which pointer, which functions and which symbol shows which button is said by a title profile alone (`[prompts]`).
//! No thread of the game waits here for another: the first to need a copy draws it, in place, and whoever asks
//! meanwhile gets the original, or the copy before.
//!
//! `WINMAC_PROMPTS_FOLLOW=1` goes by what was used last, a controller or the keyboard; `WINMAC_PROMPTS` is then only what
//! counts until something is used. The copy whose symbols ask is only given to whoever needs it: with that switch, or as soon
//! as a button or a key is not where it comes. Everybody else gets the plain copy that there always was. `WINMAC_PROMPTS_LIVE=1`
//! gives it to everybody, so that a first change in a running game is seen at once too, and `0` to nobody.
//! `WINMAC_PROMPTS_DUMP=FOLDER` (off) writes the movies that pass by, a list of them, the new copy and what the symbols
//! ask there. `WINMAC_PROMPTS_TURN=SECONDS` (off) shows the signs of one device after the other, to look at them.
#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use winmac_game::prompts::{ASKS, Button, Control, Family, Hands, Icons, Live, describe, fixed, is_icon_movie, length, live};
use winmac_hle::modules::gameinput::{self, LastUsed, PadKind, PadPrompts};

/// The longest movie looked at (`length` has the same limit) and the shortest head of one.
const LONGEST: usize = 1 << 20;
const HEAD: usize = 8;
/// The longest text of the runtime read here, and how many places of the symbols are remembered at once.
const TEXT: usize = 1024;
const PLACES: usize = 32;
/// The most movies `WINMAC_PROMPTS_DUMP` writes.
const DUMPS: usize = 600;
/// The most copies for one binding each that a run keeps: the game may read them at any time, so none is ever freed. After
/// that the last one stays.
const COPIES: usize = 64;
/// The numbers that a symbol can have.
const NUMBERS: usize = 256;
/// The game has made so many symbols, and none of them has asked: they do not work here.
const SILENT: u32 = 12;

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
/// The runtime's search for a class: for whom, where, where the answer goes, and the name with its length.
type Search = unsafe extern "system" fn(usize, usize, usize, *const u8, u32) -> usize;

/// Everything the functions below need, there before anything leads to them.
struct Way {
    address: Address,
    assign: Assign,
    icons: Icons,
    wish: Wish,
    /// What somebody plays with, and a number that is another one as soon as that may be different (a few loads).
    input: fn() -> Input,
    edition: fn() -> u64,
    /// The symbols can ask, and everybody gets the copy in which they do.
    asks: bool,
    always: bool,
    /// What the player's keyboard has on it that a US one has not.
    signs: String,
    dump: Option<PathBuf>,
}
static WAY: OnceLock<Way> = OnceLock::new();
/// The runtime's search as it was.
static SEARCH: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Pad(Family),
    Keyboard,
}

/// What the player wants to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wish {
    /// `None`: the game's own, which are an Xbox controller's.
    style: Option<Style>,
    /// What was used last counts.
    follow: bool,
    /// For a look at all of them: so many seconds each.
    turn: Option<u64>,
}

/// `WINMAC_PROMPTS`: `None` leaves the game its own symbols.
fn style_from(value: Option<&str>) -> Result<Option<Style>, String> {
    match value.map(str::trim) {
        None | Some("" | "0" | "xbox") => Ok(None),
        Some("playstation") => Ok(Some(Style::Pad(Family::PlayStation))),
        Some("nintendo") => Ok(Some(Style::Pad(Family::Nintendo))),
        Some("keyboard") => Ok(Some(Style::Keyboard)),
        Some(other) => Err(format!("WINMAC_PROMPTS={other} is not xbox, playstation, nintendo or keyboard")),
    }
}

/// What the layer's input knows, as this file needs it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Input {
    /// A button and the name of its key. Empty without the PC layout: then no key belongs on a button.
    keys: BTreeMap<Control, String>,
    /// Whose signs the controller has that is there or was used last.
    family: Option<Family>,
    /// Which of its buttons presses which of the game's.
    pad: BTreeMap<Control, Option<Button>>,
    /// The keyboard or the mouse was used last, or a controller; `None` before either.
    keyboard: Option<bool>,
}

/// Goes up or changes whenever [`input`] may say something else. A few loads.
fn edition() -> u64 {
    u64::from(gameinput::prompt_keys_edition()) | u64::from(gameinput::pad_prompts_edition()) << 32
}

fn input() -> Input {
    static LAST: Mutex<Option<Input>> = Mutex::new(None);
    let keys = gameinput::prompt_keys().into_iter();
    let pad = while_it_is_away(&mut lock(&LAST), with_pad(&gameinput::pad_prompts()));
    Input { keys: keys.filter_map(|(word, key)| Some((Control::from_word(word)?, key))).collect(), ..pad }
}

/// A controller that is away (asleep, its battery empty, its cable out) leaves its signs and its buttons on the screen: else the
/// hints would show another one's until it is back. Another controller, or the keyboard, counts at once.
fn while_it_is_away(last: &mut Option<Input>, now: Input) -> Input {
    if now.family.is_some() {
        *last = Some(now.clone());
        return now;
    }
    match last {
        Some(Input { family, pad, .. }) => Input { family: *family, pad: pad.clone(), ..now },
        None => now,
    }
}

fn with_pad(now: &PadPrompts) -> Input {
    let family = now.kind.map(|kind| match kind {
        PadKind::DualSense | PadKind::DualShock4 => Family::PlayStation,
        PadKind::Nintendo => Family::Nintendo,
        PadKind::Xbox | PadKind::Other => Family::Xbox,
    });
    let buttons = now.buttons.iter().filter_map(|(word, button)| Some((Control::from_word(word)?, button.and_then(|b| Button::from_word(b.word())))));
    let mut pad: BTreeMap<_, _> = buttons.collect();
    // Only what is not where it comes. On a PlayStation controller the touchpad's click is View, and that is the picture there
    // always was: Create is named where the touchpad does something else now.
    pad.retain(|&control, &mut button| match button {
        Some(Button::Create) if control == Control::View => family == Some(Family::PlayStation),
        Some(button) => button.home() != Some(control),
        None => true,
    });
    Input { family, pad, keyboard: now.used.map(|used| used == LastUsed::Keys), ..Input::default() }
}

impl Wish {
    fn wants(&self) -> bool {
        self.style.is_some() || self.follow || self.turn.is_some()
    }

    /// What somebody plays with, for the symbols. `None`: keys are wanted and there are none.
    fn hands(&self, input: Input, seconds: u64) -> Option<Hands> {
        let mut style = self.style.unwrap_or(Style::Pad(Family::Xbox));
        if self.follow {
            style = match (input.keyboard, input.family) {
                (Some(true), _) if !input.keys.is_empty() => Style::Keyboard,
                (Some(false), Some(family)) => Style::Pad(family),
                // Nothing was used yet, or nobody knows what it is.
                (_, family) if style != Style::Keyboard => Style::Pad(family.or(match style {
                    Style::Pad(family) => Some(family),
                    Style::Keyboard => None,
                })?),
                _ => style,
            };
        }
        if let Some(turn) = self.turn {
            style = [Style::Keyboard, Style::Pad(Family::PlayStation), Style::Pad(Family::Nintendo), Style::Pad(Family::Xbox)]
                [(seconds / turn.max(1)) as usize % 4];
        }
        match style {
            Style::Keyboard => (!input.keys.is_empty()).then_some(Hands::Keys(input.keys)),
            Style::Pad(family) => Some(Hands::Pad(family, input.pad)),
        }
    }
}

impl Way {
    /// What the symbols go by now, and the number of this state.
    fn now(&self) -> (u64, Option<Hands>) {
        // First the number: what changes in between is asked again.
        let number = self.number();
        (number, self.wish.hands((self.input)(), since_start().as_secs()))
    }

    /// Whether the plain copy will not do: something is not where it comes, or the device counts that was used last.
    fn changes(&self, hands: &Hands) -> bool {
        self.always || self.wish.follow || self.wish.turn.is_some() || match hands {
            Hands::Pad(..) => !hands.as_it_comes(),
            // The keyboard's own number: 0 until the player's keys or the control scheme are other ones.
            Hands::Keys(_) => (self.edition)() as u32 != 0,
        }
    }

    fn number(&self) -> u64 {
        self.number_at(since_start().as_secs())
    }

    fn number_at(&self, seconds: u64) -> u64 {
        (self.edition)() ^ self.wish.turn.map_or(0, |turn| (seconds / turn.max(1) + 1) << 48)
    }
}

fn since_start() -> std::time::Duration {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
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
/// original's, and says which copy it is: the runtime keeps what it has loaded by name, and must not take one for the other.
fn named(copy: Ours, name: &str) -> Option<CString> {
    let Ours { movie, number } = copy;
    let number = if number == 0 { String::new() } else { number.to_string() };
    CString::new(format!("memory:${:016X},{},0:winmac{number}:{name}", movie.as_ptr().addr(), movie.len())).ok()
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

/// A copy of ours, which stays for the run: the game may read it at any time. The first one has the number 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ours {
    movie: &'static [u8],
    number: usize,
}

/// The copies drawn so far.
#[derive(Default)]
struct Copies {
    /// The one whose symbols ask. `Some(None)`: there is none for this movie.
    asking: Option<Option<Ours>>,
    /// One for each binding: `None` where the game's own is the right one.
    fixed: Vec<(Hands, Option<Ours>)>,
    count: usize,
}

/// What has passed by so far.
struct Seen {
    /// The movie with the symbols. There is only one of the kind.
    original: OnceLock<Vec<u8>>,
    /// Held for a few comparisons, never while anything is drawn.
    copies: Mutex<Copies>,
    /// A thread draws.
    draws: AtomicBool,
    /// The names of the classes that the symbols can be told, each with a zero behind it, and those that the game asks for.
    asking: OnceLock<(Live, Vec<String>)>,
    /// For the number of each symbol one more than the place of its answer, and for which state that is.
    answers: [AtomicU16; NUMBERS],
    state: AtomicU64,
    answering: AtomicBool,
    /// How many symbols the game has made since it got the copy, and whether one of them has asked.
    made: AtomicU32,
    asked: AtomicBool,
    /// What the game calls the original: the address it was read to, its length and its name. These words stay good when the
    /// memory is used for the next movie, because the runtime finds a movie it knows by them and does not read it again.
    /// Held for a few comparisons, never while anything is drawn, written or asked.
    places: Mutex<Vec<(usize, usize, String)>>,
    given: AtomicBool,
    /// The same for a copy whose symbols do not ask.
    plain: AtomicBool,
    dumped: AtomicUsize,
    /// For the diagnosis only: what each symbol was told last, and how many questions came in these ten seconds of the run.
    told: Mutex<BTreeMap<usize, u16>>,
    counted: Mutex<(u64, u64)>,
}
static SEEN: Seen = Seen::new();

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

impl Seen {
    const fn new() -> Self {
        Self {
            original: OnceLock::new(),
            copies: Mutex::new(Copies { asking: None, fixed: Vec::new(), count: 0 }),
            draws: AtomicBool::new(false),
            asking: OnceLock::new(),
            answers: [const { AtomicU16::new(0) }; NUMBERS],
            state: AtomicU64::new(u64::MAX),
            answering: AtomicBool::new(false),
            made: AtomicU32::new(0),
            asked: AtomicBool::new(false),
            places: Mutex::new(Vec::new()),
            given: AtomicBool::new(false),
            plain: AtomicBool::new(false),
            dumped: AtomicUsize::new(0),
            told: Mutex::new(BTreeMap::new()),
            counted: Mutex::new((0, 0)),
        }
    }

    fn places(&self) -> std::sync::MutexGuard<'_, Vec<(usize, usize, String)>> {
        lock(&self.places)
    }

    /// The game has just read a movie. `true`: it is the one with the symbols, and here for the first time.
    ///
    /// # Safety
    /// The bytes at `at` may be read during this call.
    unsafe fn handed_over(&self, at: Place<'_>, icons: &Icons) -> bool {
        // SAFETY: by contract; at least the head is there.
        let head = unsafe { std::slice::from_raw_parts(at.address as *const u8, HEAD) };
        // SAFETY: by contract.
        let movie = (length(head) == Some(at.len)).then(|| unsafe { std::slice::from_raw_parts(at.address as *const u8, at.len) });
        let original = self.original.get();
        if original.is_some_and(|original| movie == Some(original)) {
            self.remember(at);
            return false;
        }
        // Another movie has this name now. One that is only read to the same address changes nothing.
        self.places().retain(|(_, _, name)| name != at.name);
        let Some(movie) = movie.filter(|m| original.is_none() && is_icon_movie(m, icons)) else { return false };
        // A copy: the game uses its memory again.
        let first = self.original.set(movie.to_vec()).is_ok();
        if first {
            self.remember(at);
        }
        first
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

    fn is_the_movie(&self, at: Place<'_>) -> bool {
        self.places().iter().any(|(address, len, name)| (*address, *len, name.as_str()) == (at.address, at.len, at.name))
    }

    /// The game has got the copy with this number.
    fn gives(&self, number: Option<usize>) {
        let asks = lock(&self.copies).asking.flatten().map(|copy| copy.number) == number;
        let known = if asks { &self.given } else { &self.plain };
        if !known.swap(true, Ordering::AcqRel) {
            println!("prompts        given to the game{}", if asks { "; its symbols ask what counts" } else { "" });
        }
    }

    /// The symbols ask, or nobody knows yet.
    fn answers(&self, way: &Way, hands: &Hands) -> bool {
        way.asks && (self.asking.get().is_some() || way.changes(hands)) && (self.asked.load(Ordering::Relaxed) || self.made.load(Ordering::Relaxed) < SILENT)
    }

    /// The copy for `hands`; `None`: the game's own movie is the right one. Whoever needs one that is not there draws it.
    fn copy_for(&self, way: &Way, hands: &Hands) -> Option<Ours> {
        let original = self.original.get()?;
        let asks = self.answers(way, hands);
        // Who has the game's own symbols and has changed nothing goes on with the game's own movie, unless its symbols are to change.
        if !asks && !way.wish.wants() && hands.is_the_title_s() {
            return None;
        }
        let known = |copies: &Copies| match copies.asking {
            Some(Some(copy)) if asks => Some(Some(copy)),
            None if asks => None,
            _ => copies.fixed.iter().find(|(known, _)| known == hands).map(|(_, copy)| *copy),
        };
        let last = |copies: &Copies| copies.fixed.iter().rev().find_map(|(_, copy)| *copy);
        let (found, count) = {
            let copies = lock(&self.copies);
            match known(&copies) {
                Some(copy) => return copy,
                None if copies.count >= COPIES => return last(&copies),
                None => (last(&copies), copies.count),
            }
        };
        if self.draws.swap(true, Ordering::AcqRel) {
            return found;
        }
        let copy = self.draw(way, original, hands, asks, count);
        self.draws.store(false, Ordering::Release);
        copy.or_else(|| known(&lock(&self.copies)).flatten())
    }

    /// Only one thread at a time is here.
    fn draw(&self, way: &Way, original: &[u8], hands: &Hands, asks: bool, count: usize) -> Option<Ours> {
        let begun = Instant::now();
        let keep = |movie: Vec<u8>| (length(&movie) == Some(movie.len())).then(|| Ours { movie: Box::leak(movie.into_boxed_slice()), number: count });
        let told = |copy: Ours, what: &str| {
            println!("prompts        drawn anew{what}: {} bytes from {}, {} us", copy.movie.len(), original.len(), begun.elapsed().as_micros());
            if let Some(folder) = &way.dump {
                let name = if copy.number == 0 { "symbols-new".to_owned() } else { format!("symbols-new-{}", copy.number) };
                let _ = std::fs::write(folder.join(format!("{name}.gfx")), copy.movie);
                let _ = std::fs::write(folder.join(format!("{name}.txt")), describe(copy.movie, &way.icons).join("\n"));
            }
        };
        if asks && lock(&self.copies).asking.is_none() {
            let made = live(original, &way.icons, hands, &way.signs).and_then(|mut made| {
                // A question that nobody can answer is an error in the title's own code, where it makes the symbol.
                if made.now(hands).iter().any(|&(number, _)| number as usize >= NUMBERS) {
                    return Err("a symbol has a number that is too high");
                }
                let copy = keep(std::mem::take(&mut made.movie)).ok_or("the new movie has a wrong length")?;
                Ok((copy, made))
            });
            let copy = match made {
                Ok((copy, made)) => {
                    let names = made.classes.iter().map(|name| format!("{name}\0")).collect();
                    // Before anybody can ask there is an answer for every symbol, whatever changes meanwhile.
                    self.tell(&made, hands);
                    let _ = self.asking.set((made, names));
                    self.answer_for(way);
                    told(copy, ", and it goes with the buttons");
                    Some(copy)
                }
                Err(why) => {
                    println!("prompts        the symbols only change when the game loads them again: {why}");
                    None
                }
            };
            let mut copies = lock(&self.copies);
            copies.asking = Some(copy);
            copies.count += usize::from(copy.is_some());
            if copy.is_some() {
                return copy;
            }
        }
        let copy = match fixed(original, &way.icons, hands).map(keep) {
            Ok(Some(copy)) => {
                told(copy, "");
                Some(copy)
            }
            Ok(None) => {
                println!("prompts        the game keeps its own symbols: the new movie has a wrong length");
                None
            }
            Err(why) => {
                println!("prompts        the game keeps its own symbols: {why}");
                None
            }
        };
        let mut copies = lock(&self.copies);
        copies.count += usize::from(copy.is_some());
        copies.fixed.push((hands.clone(), copy));
        copy
    }

    /// Works out what every symbol shows now. Whoever comes while another does it goes on with what was right before.
    fn answer_for(&self, way: &Way) {
        let Some((live, _)) = self.asking.get() else { return };
        if self.answering.swap(true, Ordering::AcqRel) {
            return;
        }
        let (state, hands) = way.now();
        // Without keys: what the symbols show now stays.
        if let Some(hands) = hands {
            self.tell(live, &hands);
        }
        self.state.store(state, Ordering::Release);
        self.answering.store(false, Ordering::Release);
    }

    fn tell(&self, live: &Live, hands: &Hands) {
        for (number, class) in live.now(hands) {
            if let Some(answer) = self.answers.get(number as usize) {
                answer.store(u16::try_from(class + 1).unwrap_or(0), Ordering::Relaxed);
            }
        }
    }

    /// The answer to a question of a symbol; `None` for every other name.
    fn answer(&'static self, way: &Way, name: &[u8]) -> Option<&'static str> {
        let number = std::str::from_utf8(name.strip_prefix(ASKS.as_bytes())?).ok()?.parse::<usize>().ok()?;
        self.asked.store(true, Ordering::Relaxed);
        if self.state.load(Ordering::Acquire) != way.number() {
            self.answer_for(way);
        }
        let answer = self.answers.get(number)?.load(Ordering::Relaxed);
        let (_, names) = self.asking.get()?;
        let name = names.get(usize::from(answer).checked_sub(1)?)?;
        if let Some(folder) = &way.dump {
            self.count(folder, since_start().as_secs());
            self.dump_answer(folder, number, answer, name);
        }
        name.strip_suffix('\0')
    }

    /// Whether symbols are made and none of them ever asks.
    fn listen(&self, name: &[u8]) {
        if self.asked.load(Ordering::Relaxed) || !self.given.load(Ordering::Relaxed) || self.made.load(Ordering::Relaxed) >= SILENT {
            return;
        }
        let Some((live, _)) = self.asking.get() else { return };
        if live.names.iter().any(|n| n.as_bytes() == name) && self.made.fetch_add(1, Ordering::Relaxed) + 1 == SILENT {
            println!("prompts        the symbols on the screen do not ask: from now on each binding gets a movie of its own");
        }
    }

    /// How often the symbols ask, a line for every ten seconds with a question. While the same is on the screen it must not grow:
    /// else symbols that are gone from it go on asking.
    fn count(&self, folder: &std::path::Path, seconds: u64) {
        let (at, mut counted) = (seconds / 10, lock(&self.counted));
        if counted.0 != at {
            if counted.1 > 0 {
                add_line(folder, "questions.tsv", format!("{}\t{}", counted.0 * 10, counted.1));
            }
            *counted = (at, 0);
        }
        counted.1 += 1;
    }

    fn dump_answer(&self, folder: &std::path::Path, number: usize, answer: u16, name: &str) {
        if lock(&self.told).insert(number, answer) != Some(answer) {
            add_line(folder, "answers.tsv", format!("{}\t{number}\t{}", since_start().as_millis(), name.trim_end_matches('\0')));
        }
    }

    /// For the diagnosis only: every movie that passes by, once each time.
    fn dump(&self, folder: &std::path::Path, purpose: u32, name: &str, answer: &str, movie: Option<&[u8]>) {
        let number = self.dumped.fetch_add(1, Ordering::Relaxed);
        if number >= DUMPS {
            return;
        }
        let file = movie.map(|movie| {
            let file = format!("{number:03}.gfx");
            let _ = std::fs::write(folder.join(&file), movie);
            file
        });
        add_line(folder, "movies.tsv", format!("{number}\t{purpose}\t{name}\t{answer}\t{}", file.unwrap_or_default()));
    }
}

/// A line of a list of the diagnosis, written in one piece: several threads of the game ask at once.
fn add_line(folder: &std::path::Path, list: &str, line: String) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join(list)) {
        let _ = file.write_all((line + "\n").as_bytes());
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
            // SAFETY: as above.
            if !unsafe { SEEN.handed_over(at, &way.icons) } {
                return result;
            }
            if let (Some(folder), Some(movie)) = (&way.dump, SEEN.original.get()) {
                let _ = std::fs::write(folder.join("symbols.gfx"), movie);
                let _ = std::fs::write(folder.join("symbols.txt"), describe(movie, &way.icons).join("\n"));
            }
            match way.now().1 {
                Some(hands) => drop(SEEN.copy_for(way, &hands)),
                None => println!("prompts        the game keeps its own symbols: the keyboard has no PC layout (WINMAC_KEYMAP=pc)"),
            }
        }
        LOADED_BY_A_MOVIE => {
            // SAFETY: the name is the request's, alive during the call.
            let name = unsafe { read(request.name) };
            if let Some(folder) = &way.dump {
                SEEN.dump(folder, request.purpose, name.as_deref().unwrap_or_default(), &answer, None);
            }
            let Some(name) = name.filter(|_| SEEN.is_the_movie(at)) else { return result };
            let copy = way.now().1.and_then(|hands| SEEN.copy_for(way, &hands));
            if let Some(text) = copy.and_then(|copy| named(copy, &name)) {
                // SAFETY: the game's own function for exactly this, with its own string and a text that ends with a zero.
                unsafe { (way.assign)(out, text.as_ptr()) };
                SEEN.gives(copy.map(|copy| copy.number));
            }
        }
        _ => {}
    }
    result
}

/// The longest name of a class that is looked at: ours and the symbols' are short.
const NAME: u32 = 128;

/// In the place of the runtime's search for a class by its name: only the question of a symbol of ours gets another name.
extern "system" fn class_search(whose: usize, at: usize, out: usize, name: *const u8, len: u32) -> usize {
    // SAFETY: set before the detour could lead here, and the function has this signature (the title profile says so).
    let search = unsafe { std::mem::transmute::<usize, Search>(SEARCH.load(Ordering::Acquire)) };
    let (mut name, mut len) = (name, len);
    if let Some(way) = WAY.get().filter(|_| !name.is_null() && (1..=NAME).contains(&len)) {
        // SAFETY: the caller's text of this length, alive during the call.
        let asked = unsafe { std::slice::from_raw_parts(name, len as usize) };
        match SEEN.answer(way, asked) {
            Some(answer) => (name, len) = (answer.as_ptr(), answer.len() as u32),
            None => SEEN.listen(asked),
        }
    }
    // SAFETY: the runtime's own function with its own arguments; a name of ours stays for the run.
    unsafe { search(whose, at, out, name, len) }
}

/// What is written on the keys that have a sign, here where a letter, a digit or a sign of a US keyboard is not enough.
#[cfg(windows)]
fn signs() -> String {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MapVirtualKeyW(code: u32, kind: u32) -> u32;
    }
    const TO_CHAR: u32 = 2;
    let keys = (0xBA..=0xC0).chain(0xDB..=0xDF).chain([0xE2]);
    // SAFETY: plain query. Its highest bit says that the key only puts an accent on the next letter.
    let signs = keys.filter_map(|key| char::from_u32(unsafe { MapVirtualKeyW(key, TO_CHAR) } & 0x7FFF_FFFF));
    signs.filter(|sign| !sign.is_control()).flat_map(|sign| [Some(sign), sign.to_uppercase().next()]).flatten().collect()
}

/// `WINMAC_PROMPTS`: from now on the addresses of the interface's movies in the image at `base` pass by here. The places
/// are the title profile's (`[prompts]`): without them nothing changes. Call before the title runs.
#[cfg(windows)]
pub fn install(base: usize, info: &winmac_pe::ImageInfo) {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let style = match style_from(set("WINMAC_PROMPTS").as_deref()) {
        Ok(style) => style,
        Err(why) => return println!("prompts        left out: {why}"),
    };
    let wish = Wish {
        style,
        follow: set("WINMAC_PROMPTS_FOLLOW").as_deref() == Some("1"),
        turn: set("WINMAC_PROMPTS_TURN").and_then(|v| v.trim().parse().ok()).filter(|&seconds| seconds > 0),
    };
    let dump = std::env::var_os("WINMAC_PROMPTS_DUMP").filter(|f| !f.is_empty()).map(PathBuf::from);
    // With settings for controllers the game's own symbols can be wrong too: on another button than they say.
    if !wish.wants() && dump.is_none() && set("WINMAC_PAD_SETTINGS").is_none() {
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
    let dump_only = dump.is_some() && set("WINMAC_PAD_SETTINGS").is_none();
    let live = set("WINMAC_PROMPTS_LIVE");
    let always = live.as_deref() == Some("1");
    let asks = live.as_deref() != Some("0") && {
        let placed = t.search.and_then(|(rva, bytes)| {
            if !code(rva) || !code(rva + bytes.len()) {
                return Err("[prompts_live]: the function is not in the title".to_owned());
            }
            // SAFETY: a function of the title, compared with the profile's bytes before anything is written; no thread of the
            // title runs yet, and until `WAY` is there every question goes on untouched.
            unsafe { winmac_loader::detour(base + rva, &bytes, &[], class_search as *const () as usize, &SEARCH) }.map_err(|why| why.to_string())
        });
        if let Err(why) = &placed {
            println!("prompts        the symbols only change when the game loads them again: {why}");
        }
        placed.is_ok()
    };
    if WAY.set(Way { address, assign, icons: t.icons, wish, input, edition, asks, always, signs: signs(), dump }).is_err() {
        return;
    }
    if asks {
        // All the drawings, long before anybody can need them. Without a thread whoever needs them first makes them.
        let _ = std::thread::Builder::new().name("button symbols".into()).spawn(winmac_game::prompts::prepare);
    }
    let ours = movie_address as *const () as usize;
    // SAFETY: the pointer's own eight bytes, which nobody reads yet.
    match unsafe { winmac_loader::patch(base + t.address, &own.to_le_bytes(), &ours.to_le_bytes()) } {
        Ok(()) => println!("prompts        {}{}", match style {
            _ if wish.follow => "the signs of what is used, once the game loads its symbols",
            Some(Style::Pad(Family::PlayStation)) => "PlayStation symbols, once the game loads its own",
            Some(Style::Pad(Family::Nintendo)) => "Nintendo symbols, once the game loads its own",
            Some(Style::Keyboard) => "keys of the keyboard, once the game loads its symbols",
            Some(Style::Pad(Family::Xbox)) | None if wish.turn.is_none() && dump_only => "the game's own symbols, its movies are written down",
            Some(Style::Pad(Family::Xbox)) | None => "the game's own symbols, on the buttons that count",
        }, if asks && (always || wish.follow) { "; they change at once" } else { "" }),
        Err(why) => println!("prompts        the game keeps its own symbols: {why}"),
    }
}

// The made-up movie of `winmac_game`'s own tests, and what that file needs beside it.
#[cfg(test)]
#[path = "../../../crates/winmac-game/src/prompts/sample.rs"]
mod sample;
#[cfg(test)]
use winmac_game::prompts::movie;

#[cfg(test)]
mod tests {
    use super::*;
    use winmac_game::prompts::{Look, redraw};
    use winmac_hle::modules::gameinput::PadInput;

    fn plain(fill: u8, len: usize) -> Vec<u8> {
        let mut m = b"GFX\x0b".to_vec();
        m.extend((len as u32).to_le_bytes());
        m.resize(len, fill);
        m
    }

    fn keys(list: &[(Control, &str)]) -> BTreeMap<Control, String> {
        list.iter().map(|(control, key)| (*control, (*key).to_owned())).collect()
    }

    const PLAYSTATION: Option<Style> = Some(Style::Pad(Family::PlayStation));

    fn wish(style: Option<Style>, follow: bool) -> Wish {
        Wish { style, follow, turn: None }
    }

    #[test]
    fn the_switch_names_a_look_or_nothing() {
        for none in [None, Some(""), Some("0"), Some("xbox")] {
            assert_eq!(style_from(none), Ok(None));
        }
        assert_eq!((style_from(Some("playstation")), style_from(Some(" keyboard"))), (Ok(PLAYSTATION), Ok(Some(Style::Keyboard))));
        assert_eq!(style_from(Some("nintendo")), Ok(Some(Style::Pad(Family::Nintendo))));
        assert!(style_from(Some("ps5")).is_err());
    }

    /// Without `WINMAC_PROMPTS_FOLLOW` only the switch counts; with it what was used last, and the switch until then.
    #[test]
    fn what_was_used_last_counts_only_where_it_is_asked_for() {
        use Family::{Nintendo, PlayStation, Xbox};
        let keyboard = Some(Style::Keyboard);
        let have = keys(&[(Control::A, "Space")]);
        let pad = BTreeMap::from([(Control::A, Some(Button::East))]);
        for (style, follow, keyboard_last, family, with_keys, want) in [
            (None, false, Some(true), Some(PlayStation), true, Some(Some(Xbox))),
            (PLAYSTATION, false, Some(true), Some(Nintendo), true, Some(Some(PlayStation))),
            (keyboard, false, Some(false), Some(Nintendo), true, Some(None)),
            (keyboard, false, None, None, false, None),
            (PLAYSTATION, true, None, None, true, Some(Some(PlayStation))),
            (PLAYSTATION, true, None, Some(Nintendo), true, Some(Some(Nintendo))),
            (PLAYSTATION, true, Some(true), Some(PlayStation), true, Some(None)),
            (PLAYSTATION, true, Some(true), Some(PlayStation), false, Some(Some(PlayStation))),
            (PLAYSTATION, true, Some(false), Some(Xbox), true, Some(Some(Xbox))),
            (PLAYSTATION, true, Some(false), None, true, Some(Some(PlayStation))),
            (keyboard, true, None, Some(PlayStation), true, Some(None)),
            (keyboard, true, Some(false), Some(PlayStation), true, Some(Some(PlayStation))),
            (None, true, None, None, true, Some(Some(Xbox))),
            (None, true, Some(true), None, true, Some(None)),
        ] {
            let input = Input { keys: if with_keys { have.clone() } else { BTreeMap::new() }, family, pad: pad.clone(), keyboard: keyboard_last };
            let want = want.map(|family| family.map_or_else(|| Hands::Keys(have.clone()), |family| Hands::Pad(family, pad.clone())));
            assert_eq!(wish(style, follow).hands(input, 0), want, "{style:?} {follow} {keyboard_last:?} {family:?} {with_keys}");
        }
        // Each device in its turn.
        let turns = Wish { turn: Some(5), ..wish(None, false) };
        let seen: Vec<_> = (0..25).step_by(5).map(|s| turns.hands(Input { keys: have.clone(), ..Input::default() }, s).unwrap()).collect();
        assert!(seen[0] == seen[4] && (0..4).all(|a| (0..a).all(|b| seen[a] != seen[b])));
    }

    /// Whoever has put nothing somewhere else sees the pictures there always were, whatever the controller is; and where something
    /// has been put somewhere else, the button that counts.
    #[test]
    fn a_controller_as_it_comes_changes_nothing() {
        let factory = PadPrompts::default();
        assert_eq!(factory.buttons.map(|b| b.0), ["a", "b", "x", "y", "lb", "rb", "lt", "rt", "ls", "rs", "up", "down", "left", "right", "view", "menu"]);
        // As the layer names them: View is the touchpad's where there is one.
        let comes = |kind: Option<PadKind>| {
            let mut now = PadPrompts { kind, ..factory.clone() };
            if matches!(kind, Some(PadKind::DualSense | PadKind::DualShock4)) {
                now.buttons.iter_mut().find(|b| b.0 == "view").unwrap().1 = Some(PadInput::Touchpad);
            }
            now
        };
        let changed = |kind, changes: &[(&str, &str)]| {
            let mut now = comes(kind);
            for (button, on) in changes {
                let input = PadInput::ALL.into_iter().find(|i| i.word() == *on);
                now.buttons.iter_mut().find(|b| b.0 == *button).unwrap().1 = input;
            }
            now
        };
        assert_eq!(PadInput::ALL.map(|i| Button::from_word(i.word())), Button::ALL.map(Some), "both sides have the same words");
        let kinds = [None, Some(PadKind::DualSense), Some(PadKind::DualShock4), Some(PadKind::Xbox), Some(PadKind::Nintendo), Some(PadKind::Other)];
        let families = [None, Some(Family::PlayStation), Some(Family::PlayStation), Some(Family::Xbox), Some(Family::Nintendo), Some(Family::Xbox)];
        for (kind, family) in kinds.into_iter().zip(families) {
            let input = with_pad(&comes(kind));
            assert_eq!((input.family, input.keyboard, input.pad.len()), (family, None, 0));
            for style in [None, PLAYSTATION, Some(Style::Pad(Family::Nintendo))] {
                let hands = wish(style, false).hands(with_pad(&comes(kind)), 0).unwrap();
                assert!(hands.as_it_comes(), "{kind:?} {style:?}");
                assert_eq!(hands.is_the_title_s(), style.is_none());
            }
            let input = with_pad(&changed(kind, &[("rt", "R1"), ("rb", "R2"), ("ls", "")]));
            let get = |control| input.pad.get(&control).copied();
            assert_eq!((get(Control::Rt), get(Control::Rb), get(Control::Ls), get(Control::Lb)), (Some(Some(Button::R1)), Some(Some(Button::R2)), Some(None), None));
            // What the player leaves alone keeps its picture. Create stands for itself where the touchpad does something else now,
            // also when that is all there is.
            assert_eq!(get(Control::View), None);
            let only = with_pad(&changed(kind, &[("view", "Create")])).pad;
            assert_eq!(only, if family == Some(Family::PlayStation) { BTreeMap::from([(Control::View, Some(Button::Create))]) } else { BTreeMap::new() });
        }
        for (used, keyboard) in [(LastUsed::Pad, false), (LastUsed::Keys, true)] {
            assert_eq!(with_pad(&PadPrompts { used: Some(used), ..factory.clone() }).keyboard, Some(keyboard));
        }
    }

    /// A controller that falls asleep in a pause is not another one, and nor is it when it comes back.
    #[test]
    fn a_controller_that_is_away_keeps_its_signs() {
        let last = &mut None;
        let mut say = |kind: Option<PadKind>, used: LastUsed, rt: Option<PadInput>| {
            let mut now = PadPrompts { used: Some(used), kind, ..PadPrompts::default() };
            now.buttons[7].1 = rt;
            let input = while_it_is_away(last, with_pad(&now));
            (input.family, input.pad.get(&Control::Rt).copied().flatten(), input.keyboard)
        };
        let (pad, keys, home) = (LastUsed::Pad, LastUsed::Keys, Some(PadInput::R2));
        // Nobody knows what it is, from the start on: what the switch says goes on to count.
        assert_eq!(say(None, pad, home), (None, None, Some(false)));
        let own = (Some(Family::PlayStation), Some(Button::R1), Some(false));
        assert_eq!(say(Some(PadKind::DualSense), pad, Some(PadInput::R1)), own);
        assert_eq!((say(None, pad, home), say(None, pad, home)), (own, own));
        assert_eq!(say(None, keys, home), (own.0, own.1, Some(true)));
        assert_eq!(say(Some(PadKind::DualSense), pad, home), (own.0, None, own.2));
        assert_eq!(say(None, pad, home), (own.0, None, own.2));
        assert_eq!(say(Some(PadKind::Nintendo), pad, home), (Some(Family::Nintendo), None, Some(false)));
    }

    #[test]
    fn only_the_name_of_a_movie_in_memory_is_read() {
        assert_eq!(place("memory:$000000ABC0,4711,0:a:b"), Some(Place { address: 0xABC0, len: 4711, name: "a:b" }));
        for other in ["", "a.gfx", "memory:$0,100,0:a", "memory:$10,7,0:a", "memory:$10,1048577,0:a", "memory:$FFFFFFFFFFFFFFF0,100,0:a", "memory:$1x,100,0:a", "memory:$10:a", "memory:$10,100,0", "memory:10,100,0:a"] {
            assert_eq!(place(other), None, "{other}");
        }
        let m: &'static [u8] = Box::leak(plain(1, 100).into_boxed_slice());
        for (number, name) in [(0, "winmac:x"), (3, "winmac3:x")] {
            let text = named(Ours { movie: m, number }, "x").unwrap();
            let at = place(text.to_str().unwrap()).unwrap();
            assert_eq!((at.address, at.len, at.name), (m.as_ptr().addr(), 100, name));
        }
        assert!(named(Ours { movie: m, number: 0 }, "a\0b").is_none());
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

    fn at<'a>(m: &[u8], name: &'a str) -> Place<'a> {
        Place { address: m.as_ptr().addr(), len: m.len(), name }
    }

    /// Nothing is kept of a movie that is another one, or of another length than it says.
    #[test]
    fn other_movies_pass_by() {
        let seen = Seen::new();
        for (m, len) in [(plain(1, 100), 100), (plain(1, 100), 90), (b"CFX\x0b\x64\0\0\0................".to_vec(), 24)] {
            let at = Place { len, ..at(&m, "a") };
            assert!(!unsafe { seen.handed_over(at, &sample::icons()) });
            assert!(!seen.is_the_movie(at) && seen.places().is_empty() && seen.original.get().is_none());
        }
    }

    /// The game reads its movies to the same few addresses, one after the other, and goes on calling each by the address it had
    /// (seen in both test drives). Only another movie under the same name ends that.
    #[test]
    fn a_movie_keeps_its_name_when_its_memory_is_used_again() {
        let seen = Seen::new();
        let (first, again) = (sample::buttons(true), sample::buttons(true));
        let other = plain(2, first.len());
        let bring = |p: Place<'_>| unsafe { seen.handed_over(p, &sample::icons()) };
        // The memory of the symbols, as the game uses it: first they are there, then another movie.
        let mut room = first.clone();
        let address = room.as_ptr().addr();
        let symbols = |name| Place { address, len: first.len(), name };
        assert!(bring(at(&room, "a")));
        assert!(seen.is_the_movie(symbols("a")) && !seen.is_the_movie(symbols("b")) && !seen.is_the_movie(Place { len: 99, ..symbols("a") }));
        room.copy_from_slice(&other);
        assert!(!bring(at(&room, "b")));
        assert!(seen.is_the_movie(symbols("a")) && !seen.is_the_movie(symbols("b")));
        // Read again elsewhere, twice: both places are good, each once, and it is not the first time any more.
        assert!(!bring(at(&again, "a")) && !bring(at(&again, "a")));
        assert!(seen.is_the_movie(at(&again, "a")) && seen.places().len() == 2);
        // Another movie with symbols does not take its place.
        let second = sample::console(false, &sample::icons(), &[]);
        assert!(!bring(at(&second, "c")) && !seen.is_the_movie(at(&second, "c")));
        bring(at(&other, "a"));
        assert!(seen.places().is_empty());
        for i in 0..PLACES + 5 {
            seen.remember(Place { address: i + 1, len: 100, name: "c" });
        }
        assert_eq!(seen.places().len(), PLACES);
    }

    /// A made-up game for one test: its own [`Seen`], and a way that needs no function of the game's.
    fn game(movie: &[u8], wish: Wish, asks: bool, input: fn() -> Input, edition: fn() -> u64) -> (&'static Seen, Way) {
        extern "system" fn address(_: usize, _: *mut Text, _: *const Request) -> usize {
            unreachable!()
        }
        extern "system" fn assign(_: *mut Text, _: *const std::ffi::c_char) -> usize {
            unreachable!()
        }
        let seen: &'static Seen = Box::leak(Box::new(Seen::new()));
        assert!(unsafe { seen.handed_over(at(movie, "store"), &sample::icons_with_ways()) });
        (seen, Way { address, assign, icons: sample::icons_with_ways(), wish, input, edition, asks, always: true, signs: String::new(), dump: None })
    }

    fn whole() -> Vec<u8> {
        sample::console(true, &sample::icons_with_ways(), &[sample::CODE])
    }

    /// Who has changed nothing gets, byte for byte, the copy that there always was, under the same name; and with an Xbox
    /// controller the game's own movie.
    #[test]
    fn who_changes_nothing_gets_what_there_always_was() {
        let movie = whole();
        let mine = || Input { keys: keys(&[(Control::A, "Space"), (Control::Lt, "U")]), ..Input::default() };
        for (style, look) in [(PLAYSTATION, Look::PlayStation), (Some(Style::Keyboard), Look::Keyboard(mine().keys))] {
            let (seen, way) = game(&movie, wish(style, false), false, mine, || 0);
            let copy = seen.copy_for(&way, &way.now().1.unwrap()).unwrap();
            assert_eq!((copy.movie, copy.number), (&*redraw(&movie, &way.icons, &look).unwrap(), 0));
        }
        for asks in [false, true] {
            let (seen, way) = game(&movie, wish(None, false), asks, mine, || 0);
            let way = Way { always: false, ..way };
            assert_eq!(seen.copy_for(&way, &way.now().1.unwrap()), None);
            assert!(lock(&seen.copies).asking.is_none() && lock(&seen.copies).fixed.is_empty());
        }
    }

    /// The copy whose symbols ask is a new thing, so it is only for whoever has changed something or wants the device used last:
    /// everybody else gets the very bytes there always were.
    #[test]
    fn the_copy_that_asks_is_for_whoever_needs_it() {
        static KEYS: AtomicU64 = AtomicU64::new(0);
        let movie = whole();
        let mine = || Input { keys: keys(&[(Control::A, "Space")]), pad: BTreeMap::from([(Control::A, Some(Button::South))]), ..Input::default() };
        let play = |wish: Wish, input| {
            let (seen, way) = game(&movie, wish, true, input, || KEYS.load(Ordering::Relaxed));
            (seen, Way { always: false, ..way })
        };
        let asking = |seen: &Seen| lock(&seen.copies).asking.flatten();
        for (style, look) in [(PLAYSTATION, Look::PlayStation), (Some(Style::Keyboard), Look::Keyboard(mine().keys))] {
            // Something about the controller: the edition's upper half.
            KEYS.store(7 << 32, Ordering::Relaxed);
            let (seen, way) = play(wish(style, false), mine);
            for _ in 0..3 {
                let copy = seen.copy_for(&way, &way.now().1.unwrap()).unwrap();
                assert_eq!((copy.movie, copy.number), (&*redraw(&movie, &way.icons, &look).unwrap(), 0));
                seen.gives(Some(copy.number));
            }
            assert!(asking(seen).is_none() && !seen.given.load(Ordering::Relaxed));
            for wish in [wish(style, true), Wish { turn: Some(5), ..wish(style, false) }] {
                let (seen, way) = play(wish, mine);
                let copy = seen.copy_for(&way, &way.now().1.unwrap());
                assert!(copy.is_some() && copy == asking(seen));
                seen.gives(copy.map(|c| c.number));
                assert!(seen.given.load(Ordering::Relaxed));
            }
        }
        // A key somewhere else, in the running game: from then on every movie gets the one that asks, back at the start too.
        let (seen, way) = play(wish(Some(Style::Keyboard), false), mine);
        let first = seen.copy_for(&way, &way.now().1.unwrap());
        KEYS.store(1, Ordering::Relaxed);
        let copy = seen.copy_for(&way, &way.now().1.unwrap());
        assert!(copy != first && copy.is_some() && copy == asking(seen));
        KEYS.store(0, Ordering::Relaxed);
        assert_eq!(seen.copy_for(&way, &way.now().1.unwrap()), copy);
        // And a button, on each controller; the game's own symbols too.
        for style in [None, PLAYSTATION, Some(Style::Pad(Family::Nintendo))] {
            let (seen, way) = play(wish(style, false), || Input { pad: BTreeMap::from([(Control::A, Some(Button::East))]), ..Input::default() });
            let copy = seen.copy_for(&way, &way.now().1.unwrap());
            assert!(copy.is_some() && copy == asking(seen));
        }
        // An Xbox controller with nothing changed: the game's own movie, unless the symbols on the screen are to follow the first
        // change. After one they go on asking, also when everything is back in its place.
        static MOVED: AtomicU64 = AtomicU64::new(0);
        let xbox = || Input { pad: if MOVED.load(Ordering::Relaxed) == 1 { BTreeMap::from([(Control::A, Some(Button::East))]) } else { BTreeMap::new() }, ..Input::default() };
        let (seen, way) = game(&movie, wish(None, false), true, xbox, || MOVED.load(Ordering::Relaxed) << 32);
        let way = Way { always: false, ..way };
        let now = |way: &Way| seen.copy_for(way, &way.now().1.unwrap());
        assert!(now(&way).is_none() && lock(&seen.copies).asking.is_none());
        MOVED.store(1, Ordering::Relaxed);
        assert!(now(&way).is_some());
        MOVED.store(2, Ordering::Relaxed);
        assert!(now(&way).is_some() && now(&way) == asking(seen));
        let (seen, way) = game(&movie, wish(None, false), true, Input::default, || 0);
        let copy = seen.copy_for(&way, &way.now().1.unwrap());
        assert!(copy.is_some() && copy == asking(seen));
        let (seen, way) = game(&movie, wish(None, false), false, Input::default, || 0);
        assert!(seen.copy_for(&way, &way.now().1.unwrap()).is_none(), "a game whose symbols cannot ask");
    }

    /// Where the symbols cannot ask, every binding has a copy of its own, and the same one when it comes back. Their number
    /// has an end.
    #[test]
    fn each_binding_has_one_copy() {
        let movie = whole();
        let (seen, way) = game(&movie, wish(PLAYSTATION, false), false, Input::default, || 0);
        let on = |spot| Hands::Pad(Family::PlayStation, BTreeMap::from([(Control::Rt, Some(spot))]));
        let first = seen.copy_for(&way, &on(Button::R2)).unwrap();
        let other = seen.copy_for(&way, &on(Button::R1)).unwrap();
        assert_ne!(first.movie, other.movie);
        assert_eq!((first.number, other.number), (0, 1));
        assert_ne!(named(first, "x"), named(other, "x"));
        for _ in 0..500 {
            assert_eq!((seen.copy_for(&way, &on(Button::R1)), seen.copy_for(&way, &on(Button::R2))), (Some(other), Some(first)));
        }
        assert_eq!(lock(&seen.copies).count, 2);
        let mut last = other;
        for n in 0..COPIES + 20 {
            let key = Hands::Keys(keys(&[(Control::A, &format!("F{}", n % 6 + 1)), (Control::B, &char::from(b'A' + (n / 6) as u8).to_string())]));
            last = seen.copy_for(&way, &key).unwrap();
        }
        assert_eq!((lock(&seen.copies).count, last.number), (COPIES, COPIES - 1));
        assert_eq!(seen.copy_for(&way, &on(Button::R2)), Some(first), "one that is there stays the right one");
        // Another thread draws: nobody waits for it.
        let (seen, way) = game(&movie, wish(PLAYSTATION, false), false, Input::default, || 0);
        seen.draws.store(true, Ordering::Release);
        assert_eq!(seen.copy_for(&way, &on(Button::R1)), None);
        seen.draws.store(false, Ordering::Release);
        assert!(seen.copy_for(&way, &on(Button::R1)).is_some());
    }

    /// One copy for every binding, and its symbols are told what counts, however often that changes.
    #[test]
    fn symbols_that_ask_are_told_what_counts_now() {
        static NOW: Mutex<(u64, Option<Control>)> = Mutex::new((1, None));
        let input = || {
            let on = lock(&NOW).1;
            Input { pad: on.map(|control| BTreeMap::from([(control, Some(Button::L1))])).unwrap_or_default(), ..Input::default() }
        };
        let movie = whole();
        let (seen, way) = game(&movie, wish(PLAYSTATION, false), true, input, || lock(&NOW).0);
        assert_eq!(seen.answer(&way, b"winmac.Now208"), None, "there is no copy yet");
        let copy = seen.copy_for(&way, &way.now().1.unwrap()).unwrap();
        // The sample's numbers: 205 is LB, 208 RT.
        let ask = |number: u32| seen.answer(&way, format!("{ASKS}{number}").as_bytes());
        assert_eq!((ask(205), ask(208), ask(215)), (Some("winmac.Pad205"), Some("winmac.Pad208"), Some("winmac.Title215")));
        for turn in 2..300 {
            *lock(&NOW) = (turn, (turn % 2 == 0).then_some(Control::Rt));
            assert_eq!(ask(208), Some(if turn % 2 == 0 { "winmac.Pad205" } else { "winmac.Pad208" }));
            assert_eq!(seen.copy_for(&way, &way.now().1.unwrap()), Some(copy));
        }
        assert_eq!(lock(&seen.copies).count, 1);
        // While another thread works it out, what was right before is good enough.
        *lock(&NOW) = (1000, Some(Control::Rt));
        seen.answering.store(true, Ordering::Release);
        assert_eq!(ask(208), Some("winmac.Pad208"));
        seen.answering.store(false, Ordering::Release);
        assert_eq!(ask(208), Some("winmac.Pad205"));
        for other in ["winmac.Now", "winmac.Now1", "winmac.Now999", "winmac.Now-1", "winmac.Pad205", "Now205", "winmac.Now208x", "winmac.Now99999999999999999999"] {
            assert_eq!(seen.answer(&way, other.as_bytes()), None, "{other}");
        }
        assert_eq!(seen.answer(&way, b"winmac.Now\xff"), None);
    }

    /// Somebody moves a button in the very moment in which the answers are worked out: the next question gets the new one.
    #[test]
    fn a_change_while_the_answers_are_worked_out_is_not_lost() {
        static STATE: AtomicU64 = AtomicU64::new(1);
        let input = || {
            let pad = if STATE.load(Ordering::Relaxed) == 3 { BTreeMap::from([(Control::Rt, Some(Button::L1))]) } else { BTreeMap::new() };
            let _ = STATE.compare_exchange(2, 3, Ordering::Relaxed, Ordering::Relaxed);
            Input { pad, ..Input::default() }
        };
        let (seen, way) = game(&whole(), wish(PLAYSTATION, false), true, input, || STATE.load(Ordering::Relaxed));
        assert!(seen.copy_for(&way, &way.now().1.unwrap()).is_some());
        let ask = || seen.answer(&way, format!("{ASKS}208").as_bytes());
        assert_eq!(ask(), Some("winmac.Pad208"));
        STATE.store(2, Ordering::Relaxed);
        assert_eq!((ask(), ask(), ask()), (Some("winmac.Pad208"), Some("winmac.Pad205"), Some("winmac.Pad205")));
    }

    /// The look at all signs (`WINMAC_PROMPTS_TURN`): each has its time, and with each the symbols are told anew.
    #[test]
    fn the_look_at_all_signs_goes_round() {
        let input = || Input { keys: keys(&[(Control::A, "Space")]), ..Input::default() };
        let (_, way) = game(&whole(), Wish { turn: Some(5), ..wish(None, false) }, true, input, || 9);
        let shown = |seconds| match way.wish.hands(input(), seconds).unwrap() {
            Hands::Keys(_) => None,
            Hands::Pad(family, _) => Some(family),
        };
        assert_eq!([0, 5, 10, 15, 20].map(shown), [None, Some(Family::PlayStation), Some(Family::Nintendo), Some(Family::Xbox), None]);
        for seconds in 1..100 {
            let same = seconds % 5 != 0;
            assert_eq!((shown(seconds) == shown(seconds - 1), way.number_at(seconds) == way.number_at(seconds - 1)), (same, same), "{seconds}");
        }
        let (_, still) = game(&whole(), wish(None, false), true, input, || 9);
        assert_eq!((still.number_at(0), still.number_at(1000)), (9, 9));
    }

    /// The diagnosis says how often the symbols ask, so that a drive shows whether those that are gone are quiet.
    #[test]
    fn a_diagnosis_counts_the_questions() {
        let folder = std::env::temp_dir().join(format!("winmac-prompts-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (seen, way) = game(&whole(), wish(PLAYSTATION, false), true, Input::default, || 0);
        let way = Way { dump: Some(folder.clone()), ..way };
        assert!(seen.copy_for(&way, &way.now().1.unwrap()).is_some());
        for seconds in [0, 3, 9, 10, 19, 45, 46, 60] {
            seen.count(&folder, seconds);
        }
        let list = std::fs::read_to_string(folder.join("questions.tsv")).unwrap();
        assert_eq!(list, "0\t3\n10\t2\n40\t2\n");
        // A question of a symbol counts, and no other name.
        let before = *lock(&seen.counted);
        assert!(seen.answer(&way, format!("{ASKS}208").as_bytes()).is_some() && seen.answer(&way, b"winmac.Pad208").is_none());
        assert_ne!(*lock(&seen.counted), before);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Threads that ask at once leave whole lines in the lists of the diagnosis.
    #[test]
    fn a_diagnosis_writes_whole_lines() {
        let folder = std::env::temp_dir().join(format!("winmac-prompts-lines-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (seen, _) = game(&whole(), wish(PLAYSTATION, false), true, Input::default, || 0);
        std::thread::scope(|threads| {
            for thread in 0..8_usize {
                let (seen, folder) = (&seen, &folder);
                threads.spawn(move || (0..300).for_each(|n| seen.dump_answer(folder, thread, n, "winmac.Pad208\0")));
            }
        });
        let list = std::fs::read_to_string(folder.join("answers.tsv")).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(list.lines().count(), 2400);
        for line in list.lines() {
            let [time, number, class] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("{line}") };
            assert!(time.parse::<u64>().is_ok() && number.parse::<usize>().is_ok_and(|n| n < 8) && class == "winmac.Pad208", "{line}");
        }
    }

    /// Every symbol that asks gets an answer from the start: a name that the interface does not find is an error in the middle of
    /// the title's own code. So one whose number has no place here does not ask at all, and what was true when the copy was drawn
    /// counts until something else is known.
    #[test]
    fn no_symbol_asks_in_vain() {
        static LEFT: AtomicUsize = AtomicUsize::new(1);
        let once = || Input { keys: if LEFT.swap(0, Ordering::Relaxed) == 1 { keys(&[(Control::A, "Space")]) } else { BTreeMap::new() }, ..Input::default() };
        let (seen, way) = game(&whole(), wish(Some(Style::Keyboard), false), true, once, || 0);
        let hands = way.now().1.unwrap();
        assert!(way.now().1.is_none(), "the keys are gone while it is drawn");
        assert!(seen.copy_for(&way, &hands).is_some());
        let (live, names) = seen.asking.get().unwrap();
        for (number, class) in live.now(&hands) {
            assert_eq!(seen.answer(&way, format!("{ASKS}{number}").as_bytes()), names[class].strip_suffix('\0'), "{number}");
        }
        // A player's own notes can have any number.
        let icons = Icons(sample::icons_with_ways().0.into_iter().map(|(n, control)| (if control == Control::Menu { NUMBERS as u32 } else { n }, control)).collect());
        let movie = sample::console(true, &sample::icons_with_ways(), &[sample::CODE]);
        let seen: &'static Seen = Box::leak(Box::new(Seen::new()));
        let mut high = movie.clone();
        let number = sample::icons_with_ways().0.iter().find(|i| i.1 == Control::Menu).unwrap().0.to_string();
        let ends = |name: &[u8]| name.ends_with(format!("_{number}\0").as_bytes());
        let at = (0..high.len() - 4).find(|&n| ends(&high[n..n + 5])).unwrap();
        high[at + 1..at + 4].copy_from_slice(NUMBERS.to_string().as_bytes());
        assert!(unsafe { seen.handed_over(self::at(&high, "store"), &icons) });
        let way = Way { icons, wish: wish(PLAYSTATION, false), input: Input::default, ..way };
        let copy = seen.copy_for(&way, &way.now().1.unwrap()).unwrap();
        assert!(seen.asking.get().is_none() && lock(&seen.copies).asking == Some(None) && copy.movie.len() < movie.len() * 3);
    }

    /// If the symbols never ask although the game makes them, each binding gets its own copy again.
    #[test]
    fn symbols_that_never_ask_are_given_up() {
        let movie = whole();
        let on = |spot| Hands::Pad(Family::PlayStation, BTreeMap::from([(Control::Rt, Some(spot))]));
        let (seen, way) = game(&movie, wish(PLAYSTATION, false), true, Input::default, || 0);
        let asking = seen.copy_for(&way, &on(Button::R2)).unwrap();
        for _ in 0..SILENT * 2 {
            seen.listen(b"Made.up.Sign_201");
        }
        assert_eq!(seen.copy_for(&way, &on(Button::R1)), Some(asking), "the game has not got it yet");
        seen.given.store(true, Ordering::Release);
        for n in 0..SILENT {
            assert_eq!(seen.copy_for(&way, &on(Button::R1)), Some(asking), "{n}");
            seen.listen(b"Made.up.Sign_213");
            seen.listen(b"Made.up.Sign_201");
        }
        let own = seen.copy_for(&way, &on(Button::R1)).unwrap();
        assert!(own != asking && seen.copy_for(&way, &on(Button::R2)).unwrap() != own);
        // One that has asked is believed for good.
        let (seen, way) = game(&movie, wish(PLAYSTATION, false), true, Input::default, || 0);
        let asking = seen.copy_for(&way, &on(Button::R2)).unwrap();
        seen.given.store(true, Ordering::Release);
        assert!(seen.answer(&way, b"winmac.Now201").is_some());
        for _ in 0..SILENT * 2 {
            seen.listen(b"Made.up.Sign_201");
        }
        assert_eq!(seen.copy_for(&way, &on(Button::R1)), Some(asking));
        // A movie without code of its own cannot ask.
        let bare = sample::console(true, &sample::icons_with_ways(), &[]);
        let (seen, way) = game(&bare, wish(PLAYSTATION, false), true, Input::default, || 0);
        let (one, two) = (seen.copy_for(&way, &on(Button::R1)).unwrap(), seen.copy_for(&way, &on(Button::R2)).unwrap());
        assert!(one != two && seen.asking.get().is_none() && lock(&seen.copies).asking == Some(None));
    }

    /// The way through a made-up game: only a movie that loads the symbols gets another address, by the game's own function and
    /// under the name it asked for; and only a symbol's own question gets another name.
    #[test]
    fn only_who_loads_the_symbols_gets_the_copy() {
        static ANSWER: Mutex<Text> = Mutex::new(Text(0));
        static ASSIGNED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        static SEARCHED: Mutex<Vec<String>> = Mutex::new(Vec::new());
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
        extern "system" fn search(whose: usize, at: usize, out: usize, name: *const u8, len: u32) -> usize {
            assert_eq!((whose, at, out), (1, 2, 3));
            let name = if name.is_null() { "null".into() } else { String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(name, len as usize) }).into_owned() };
            SEARCHED.lock().unwrap().push(name);
            77
        }
        SEARCH.store(search as *const () as usize, Ordering::Release);
        let find = |name: &str| {
            assert_eq!(class_search(1, 2, 3, name.as_ptr(), name.len() as u32), 77);
            std::mem::take(&mut *SEARCHED.lock().unwrap()).concat()
        };
        assert_eq!(find("winmac.Now201"), "winmac.Now201", "nothing is set up yet");
        let icons = sample::icons_with_ways();
        assert!(WAY.set(Way { address, assign, icons, wish: wish(PLAYSTATION, false), input: Input::default, edition: || 0, asks: true, always: true, signs: String::new(), dump: None }).is_ok());
        let (symbols, other) = (whole(), plain(2, 100));
        let ask = |movie: &Vec<u8>, purpose: u32| {
            *ANSWER.lock().unwrap() = text(&format!("memory:${:X},{},0:store", movie.as_ptr().addr(), movie.len()));
            let (mut out, request) = (Text(0), Request { purpose, name: text("hints.gfx") });
            assert_eq!(movie_address(41, &mut out, &request), 42);
            std::mem::take(&mut *ASSIGNED.lock().unwrap())
        };
        assert!(ask(&symbols, LOADED_BY_A_MOVIE).is_empty(), "nobody has handed it over yet");
        assert!(ask(&symbols, HANDED_OVER).is_empty() && ask(&symbols, 1).is_empty());
        let copy = lock(&SEEN.copies).asking.unwrap().unwrap().movie;
        assert_eq!(ask(&symbols, LOADED_BY_A_MOVIE), [format!("memory:${:016X},{},0:winmac:hints.gfx", copy.as_ptr().addr(), copy.len())]);
        assert!(ask(&other, HANDED_OVER).is_empty() && ask(&other, LOADED_BY_A_MOVIE).is_empty());
        assert_eq!(symbols, whole());
        for name in ["Made.up.Sign_201", "flash.display.Sprite", "", "winmac.Now999", &"x".repeat(300)] {
            assert_eq!(find(name), name);
        }
        assert_eq!((find("winmac.Now201").as_str(), find("winmac.Now215").as_str()), ("winmac.Pad201", "winmac.Title215"));
        assert_eq!((class_search(1, 2, 3, std::ptr::null(), 5), SEARCHED.lock().unwrap().pop().as_deref()), (77, Some("null")));
    }
}
