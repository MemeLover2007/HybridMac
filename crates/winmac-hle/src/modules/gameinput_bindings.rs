// SPDX-License-Identifier: GPL-3.0-or-later
//! mac: keys of one's own for the PC layout (`WINMAC_KEY_BINDINGS`, a text file that HybridMac's window writes).
//!
//! The layout's tables stay as they are ([`super::PC_BUTTONS`], [`super::fallback_with`]). In front of them comes one
//! translation: of what is held down it makes the keys and mouse buttons that these tables have for the same action.
//! Whoever has changed nothing never gets there.
//!
//! The file has a line for each action that is not as it comes: `foot.jump=Mouse4,Space`, with nothing behind the `=` for
//! no key at all. Keys are named by the place that they have on a US keyboard. It may change while the title runs: a thread
//! of its own looks once a second, and the input's poll only sees that there is something new.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use super::{KeyState, LEFT_SHOULDER, PadState, RIGHT_SHOULDER, RIGHT_STICK, lock, us_key};
#[cfg(test)]
use super::{Keymap, fallback_with};

/// What a player can put on other keys: its name in the file, what it says in the window, and its keys as the tables have
/// them. `foot.`: with the walking keys, `car.`: with the driving keys, `both.`: with either, and so in the title's menus
/// and on the phone. The window has the same list (tools/starter/kern/tasten.py, `HANDLUNGEN`), and a test compares them.
pub(super) const ACTIONS: [(&str, &str, &str); 41] = [
    ("foot.forward", "Walk forward", "W"),
    ("foot.back", "Walk back", "S"),
    ("foot.left", "Walk left", "A"),
    ("foot.right", "Walk right", "D"),
    ("foot.slow", "Walk slowly (hold)", "LeftAlt"),
    ("foot.run", "Run", "LeftShift,RightShift"),
    ("foot.jump", "Jump", "Space"),
    ("foot.crouch", "Crouch", "C,LeftControl"),
    ("foot.use", "Get in, interact", "F,E"),
    ("foot.shoot", "Shoot", "MouseLeft,O"),
    ("foot.aim", "Aim", "MouseRight,U"),
    ("foot.hit", "Hit", "R"),
    ("foot.cover", "Cover", "Q,WheelUp"),
    ("foot.wheel", "Weapon wheel (hold)", "Tab,WheelDown"),
    ("foot.behind", "Look behind (hold)", "Z,MouseMiddle"),
    ("car.gas", "Gas", "W,O"),
    ("car.brake", "Brake, reverse", "S,U"),
    ("car.left", "Steer left", "A"),
    ("car.right", "Steer right", "D"),
    ("car.slow", "Steer gently (hold)", "LeftAlt"),
    ("car.handbrake", "Handbrake", "Space"),
    ("car.horn", "Horn", "E,LeftShift,RightShift"),
    ("car.lights", "Headlights", "C,LeftControl"),
    ("car.out", "Get out", "F"),
    ("car.shoot", "Shoot", "MouseLeft,Q,WheelUp"),
    ("car.hit", "Hit", "R"),
    ("car.wheel", "Weapon wheel (hold)", "Tab,WheelDown"),
    ("car.behind", "Look behind (hold)", "Z,MouseMiddle"),
    ("both.phone", "Phone, up", "ArrowUp"),
    ("both.down", "Down", "ArrowDown"),
    ("both.dleft", "Left", "ArrowLeft"),
    ("both.dright", "Right", "ArrowRight"),
    ("both.confirm", "Confirm", "Enter"),
    ("both.cancel", "Back, cancel", "Backspace"),
    ("both.map", "Map", "V,M"),
    ("both.pause", "Pause", "Escape,P"),
    ("both.camleft", "Camera left", "J"),
    ("both.camright", "Camera right", "L"),
    ("both.camup", "Camera up", "I"),
    ("both.camdown", "Camera down", "K"),
    ("both.driving", "Driving keys on or off by hand", "G,F5"),
];

/// A key's or a mouse button's place, as a number: the virtual key that a US keyboard has there, and for the mouse the
/// numbers below, none of which a keyboard sends.
pub(super) type Place = u8;
pub(super) const MOUSE_LEFT: Place = 0x01;
pub(super) const MOUSE_RIGHT: Place = 0x02;
pub(super) const MOUSE_MIDDLE: Place = 0x04;
pub(super) const MOUSE_4: Place = 0x05;
pub(super) const MOUSE_5: Place = 0x06;
pub(super) const WHEEL_UP: Place = 0x0E;
pub(super) const WHEEL_DOWN: Place = 0x0F;
/// The bits of [`super::Source::mouse_sides`]: the buttons at the side of a mouse.
const SIDES: [(u32, Place); 2] = [(8, MOUSE_4), (16, MOUSE_5)];

pub(super) const SPACE: Place = 0x20;
pub(super) const ENTER: Place = 0x0D;
pub(super) const TAB: Place = 0x09;
pub(super) const BACKSPACE: Place = 0x08;
pub(super) const ESCAPE: Place = 0x1B;
pub(super) const LEFT_SHIFT: Place = 0xA0;
pub(super) const RIGHT_SHIFT: Place = 0xA1;
pub(super) const LEFT_CONTROL: Place = 0xA2;
pub(super) const ARROWS: [Place; 4] = [0x26, 0x28, 0x25, 0x27];
/// These stay what they are whatever the file says, or nobody would get to the pause menu any more, or out of another.
const ALWAYS: [Place; 3] = [ESCAPE, ENTER, BACKSPACE];

/// Every name but the letters, the digits, `Num0` to `Num9` and `F1` to `F19`.
const NAMES: [(&str, Place); 47] = [
    ("Minus", 0xBD),
    ("Equal", 0xBB),
    ("BracketLeft", 0xDB),
    ("BracketRight", 0xDD),
    ("Backslash", 0xDC),
    ("Semicolon", 0xBA),
    ("Quote", 0xDE),
    ("Backquote", 0xC0),
    ("Comma", 0xBC),
    ("Period", 0xBE),
    ("Slash", 0xBF),
    ("IntlBackslash", 0xE2),
    ("Space", SPACE),
    ("Enter", ENTER),
    ("Tab", TAB),
    ("Backspace", BACKSPACE),
    ("Escape", ESCAPE),
    ("CapsLock", 0x14),
    ("LeftShift", LEFT_SHIFT),
    ("RightShift", RIGHT_SHIFT),
    ("LeftControl", LEFT_CONTROL),
    ("RightControl", 0xA3),
    ("LeftAlt", 0xA4),
    ("RightAlt", 0xA5),
    ("ArrowUp", 0x26),
    ("ArrowDown", 0x28),
    ("ArrowLeft", 0x25),
    ("ArrowRight", 0x27),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Home", 0x24),
    ("End", 0x23),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("NumAdd", 0x6B),
    ("NumSubtract", 0x6D),
    ("NumMultiply", 0x6A),
    ("NumDivide", 0x6F),
    ("NumDecimal", 0x6E),
    // Wine gives both the same virtual key, so they are one here.
    ("NumEnter", ENTER),
    ("MouseLeft", MOUSE_LEFT),
    ("MouseRight", MOUSE_RIGHT),
    ("MouseMiddle", MOUSE_MIDDLE),
    ("Mouse4", MOUSE_4),
    ("Mouse5", MOUSE_5),
    ("WheelUp", WHEEL_UP),
    ("WheelDown", WHEEL_DOWN),
];

/// F7 to F10 are the layer's own.
fn place_named(name: &str) -> Option<Place> {
    let number = |head: &str| name.strip_prefix(head).filter(|n| !n.starts_with(['0', '+']) || *n == "0")?.parse::<u8>().ok();
    if let [sign @ (b'A'..=b'Z' | b'0'..=b'9')] = name.as_bytes() {
        return Some(*sign);
    }
    if let Some(n @ (1..=6 | 11..=19)) = number("F") {
        return Some(0x6F + n);
    }
    if let Some(n @ 0..=9) = number("Num") {
        return Some(0x60 + n);
    }
    NAMES.iter().find(|n| n.0 == name).map(|n| n.1)
}

pub(super) fn is_mouse(place: Place) -> bool {
    matches!(place, MOUSE_LEFT | MOUSE_RIGHT | MOUSE_MIDDLE | MOUSE_4 | MOUSE_5 | WHEEL_UP | WHEEL_DOWN)
}

/// Where `k` lies, 0 for a place without a name. For a key of the PC layout the same as [`us_key`]. The signs go by their
/// scan codes alone: beside the 1 and beside the left Shift, a European keyboard and a US one have theirs the other way
/// round, and Wine has set that right in the scan codes.
pub(super) fn place(k: &KeyState) -> Place {
    const DIGITS: &[u8] = b"1234567890";
    const SIGNS: [(u32, Place); 12] = [
        (0x0C, 0xBD), (0x0D, 0xBB), (0x1A, 0xDB), (0x1B, 0xDD), (0x27, 0xBA), (0x28, 0xDE), (0x29, 0xC0), (0x2B, 0xDC), (0x33, 0xBC),
        (0x34, 0xBE), (0x35, 0xBF), (0x56, 0xE2),
    ];
    match us_key(k) {
        0 => {
            let digit = k.scan_code.checked_sub(2).and_then(|n| DIGITS.get(n as usize)).copied();
            digit.or_else(|| SIGNS.iter().find(|s| s.0 == k.scan_code).map(|s| s.1)).unwrap_or(0)
        }
        key if is_mouse(key) => 0,
        key => key,
    }
}

fn factory(action: usize) -> Vec<Place> {
    ACTIONS[action].2.split(',').filter_map(place_named).collect()
}

/// Which key is what: for the walking keys and for the driving keys each key or button that does something, and the one
/// that the PC layout's tables have for it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Bindings {
    table: [Vec<(Place, Place)>; 2],
    /// How many keys do something that they do not do as they come, and how many actions are not as they come. Without one
    /// of these nothing here is used.
    keys: usize,
    actions: usize,
}

impl Default for Bindings {
    fn default() -> Self {
        Bindings::of(&std::array::from_fn(factory))
    }
}

impl Bindings {
    fn of(chosen: &[Vec<Place>; ACTIONS.len()]) -> Self {
        let mut all = Bindings { table: [Vec::new(), Vec::new()], keys: 0, actions: 0 };
        for (action, places) in chosen.iter().enumerate() {
            let factory = factory(action);
            let strange = places.iter().filter(|p| !factory.contains(p)).count();
            all.keys += strange;
            all.actions += usize::from(strange != 0 || factory.iter().any(|p| !places.contains(p)));
            let on = match ACTIONS[action].0.split_once('.').map(|a| a.0) {
                Some("foot") => [true, false],
                Some("car") => [false, true],
                _ => [true, true],
            };
            for &place in places {
                // A key that the tables have for this is itself: W and O are both gas, but only W may be a shot on foot.
                // Another one is the first that they have, a mouse button if it is one and they have one.
                let like = factory.iter().find(|&&f| is_mouse(f) == is_mouse(place)).or(factory.first());
                let is = if factory.contains(&place) { place } else { *like.expect("no action without a key as it comes") };
                for (table, _) in all.table.iter_mut().zip(on).filter(|(_, on)| *on) {
                    if !table.contains(&(place, is)) {
                        table.push((place, is));
                    }
                }
            }
        }
        for table in &mut all.table {
            for place in ALWAYS {
                if !table.contains(&(place, place)) {
                    table.push((place, place));
                }
            }
        }
        all
    }

    /// The file's `text`, and what in it means nothing.
    pub(super) fn parse(text: &str) -> (Self, Vec<String>) {
        let mut chosen: [Vec<Place>; ACTIONS.len()] = std::array::from_fn(factory);
        let mut strange = Vec::new();
        // A name of a broken file may be anything of any length.
        let mut left_out = |what: &str| strange.push(what.chars().filter(|c| !c.is_control()).take(40).collect::<String>());
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let Some((id, keys)) = line.split_once('=') else {
                left_out(line);
                continue;
            };
            let Some(action) = ACTIONS.iter().position(|a| a.0 == id.trim()) else {
                left_out(id);
                continue;
            };
            let (mut places, mut any) = (Vec::new(), false);
            for name in keys.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                any = true;
                match place_named(name) {
                    Some(place) if places.contains(&place) => {}
                    Some(place) => places.push(place),
                    None => left_out(name),
                }
            }
            // Of a line with nothing but unknown names the action keeps its keys: it was meant to have one.
            if !places.is_empty() || !any {
                chosen[action] = places;
            }
        }
        (Bindings::of(&chosen), strange)
    }

    /// Whether anything is not as it comes.
    pub(super) fn own(&self) -> bool {
        self.actions != 0
    }

    /// What `place` is for the tables, with the driving keys (`car`) or the walking keys.
    fn is(&self, car: bool, place: Place) -> impl Iterator<Item = Place> {
        self.table[usize::from(car)].iter().filter(move |t| t.0 == place).map(|t| t.1)
    }

    /// The keys and buttons that are `is` for the tables, in the player's order, and last what it is always.
    pub(super) fn keys_for(&self, car: bool, is: Place) -> impl Iterator<Item = Place> {
        self.table[usize::from(car)].iter().filter(move |t| t.1 == is).map(|t| t.0)
    }

    /// The pad while `place` alone is held.
    #[cfg(test)]
    pub(super) fn alone(&self, car: bool, classic: bool, place: Place) -> PadState {
        let is: Vec<_> = self.is(car, place).collect();
        let keys: Vec<_> = is.iter().filter(|&&p| !is_mouse(p)).map(|&p| key(p)).collect();
        let mut mouse = buttons(&is, PadState::default());
        if car {
            // `State::mouse_on_pad`.
            mouse.buttons |= if mouse.right_trigger > 0.0 { RIGHT_SHOULDER } else { 0 };
            (mouse.left_trigger, mouse.right_trigger) = (0.0, 0.0);
        }
        super::merge_pad(fallback_with(&keys, Keymap::Pc { classic, driving: car }), mouse)
    }
}

/// `place` as the keyboard says it.
fn key(place: Place) -> KeyState {
    KeyState { virtual_key: place, ..Default::default() }
}

/// `mouse` with the buttons and the wheel of `is`, and its own motion.
fn buttons(is: &[Place], mouse: PadState) -> PadState {
    let on = |place| is.contains(&place);
    let bit = |place, bit| if on(place) { bit } else { 0 };
    PadState {
        buttons: bit(MOUSE_MIDDLE, RIGHT_STICK) | bit(WHEEL_UP, RIGHT_SHOULDER) | bit(WHEEL_DOWN, LEFT_SHOULDER),
        left_trigger: f32::from(u8::from(on(MOUSE_RIGHT))),
        right_trigger: f32::from(u8::from(on(MOUSE_LEFT))),
        ..mouse
    }
}

/// Everything that is held down but the scripted keys (`WINMAC_KEYS`), which stay on the old table.
pub(super) fn held(keys: &[KeyState], scripted: &[u8], mouse: &PadState, sides: u32) -> Vec<Place> {
    let keys = keys.iter().filter(|k| !scripted.contains(&k.virtual_key)).map(place).filter(|&p| p != 0);
    keys.chain(held_on_mouse(mouse, sides)).collect()
}

/// What is held on the mouse: `mouse` as [`super::Source::mouse_pad`] has it, and the buttons at its side.
fn held_on_mouse(mouse: &PadState, sides: u32) -> Vec<Place> {
    let held = [
        (mouse.right_trigger > 0.0, MOUSE_LEFT),
        (mouse.left_trigger > 0.0, MOUSE_RIGHT),
        (mouse.buttons & RIGHT_STICK != 0, MOUSE_MIDDLE),
        (mouse.buttons & RIGHT_SHOULDER != 0, WHEEL_UP),
        (mouse.buttons & LEFT_SHOULDER != 0, WHEEL_DOWN),
    ];
    let sides = SIDES.map(|(bit, place)| (sides & bit != 0, place));
    held.into_iter().chain(sides).filter_map(|(on, place)| on.then_some(place)).collect()
}

/// The bindings in use, and what is held down.
#[derive(Default)]
pub(super) struct Own {
    pub(super) bindings: Arc<Bindings>,
    edition: u32,
    held: Vec<Place>,
    /// Held while the bindings changed, and something else since: it is nothing until it is let go. So is a key that would be
    /// the one for getting out from one moment to the next ([`Self::turn`]).
    muted: Vec<Place>,
    /// The key for getting out, still held after it brought the walking keys back: it stays that key until it is let go.
    out: Vec<Place>,
    car: bool,
    /// Buttons at the side of the mouse that are held on from the settings menu.
    sides: u32,
    /// The translation runs without a reason: what it makes of the keys as they come must be what they are without it.
    #[cfg(test)]
    always: bool,
}

impl Own {
    /// The key that `Driving` takes for getting out.
    const OUT: Place = b'F';

    /// Whether the translation is needed at all.
    pub(super) fn on(&self) -> bool {
        #[cfg(test)]
        if self.always {
            return true;
        }
        self.bindings.own() || !self.muted.is_empty()
    }

    /// The buttons at the side of the mouse, `taken` while the settings menu has the input. What is held on from it is
    /// nothing until it is let go, as `MenuRelease` has it for the rest.
    pub(super) fn sides(&mut self, taken: bool, sides: u32) -> u32 {
        self.sides = if taken { u32::MAX } else { self.sides & sides };
        sides & !self.sides
    }

    /// Before each poll: other bindings, if there are any. `held`: what is down now.
    pub(super) fn look(&mut self, held: impl FnOnce() -> Vec<Place>) {
        let edition = edition();
        if edition != self.edition {
            self.edition = edition;
            self.change(current(), &held());
        }
    }

    pub(super) fn change(&mut self, bindings: Arc<Bindings>, held: &[Place]) {
        let was = std::mem::replace(&mut self.bindings, bindings);
        let same = |&p: &Place| [false, true].iter().all(|&car| was.is(car, p).eq(self.bindings.is(car, p)));
        self.muted.extend(held.iter().filter(|p| !same(p)));
    }

    /// What is held down in this poll.
    pub(super) fn hold(&mut self, held: Vec<Place>) {
        self.muted.retain(|p| held.contains(p));
        self.out.retain(|p| held.contains(p));
        self.held = held;
    }

    /// Whether anything on the mouse is held down.
    pub(super) fn on_mouse(&self) -> bool {
        self.held.iter().any(|&p| is_mouse(p))
    }

    fn is(&self) -> Vec<Place> {
        let mut is = Vec::new();
        for p in self.held.iter().filter(|p| !self.muted.contains(p)) {
            if !self.car && self.out.contains(p) {
                is.push(Self::OUT);
            } else {
                is.extend(self.bindings.is(self.car, *p));
            }
        }
        is
    }

    fn turn(&mut self, car: bool) {
        let is_out = |car, p| self.bindings.is(car, p).any(|is| is == Self::OUT);
        let held = self.held.iter().copied().filter(|&p| is_out(true, p));
        if self.car && !car {
            self.out = held.collect();
        } else if !self.car && car {
            // Whoever still holds the key that got into the car, or the one that closed the title's menu, does not want to get
            // out already. A key that was nothing until now was pressed for just that.
            let other = |&p: &Place| !self.out.contains(&p) && !is_out(false, p) && self.bindings.is(false, p).next().is_some();
            self.muted.extend(held.filter(other).collect::<Vec<_>>());
        }
        self.car = car;
    }

    /// The keys that the tables have for what is held down. `car`: with the driving keys.
    pub(super) fn keys(&mut self, car: bool) -> Vec<KeyState> {
        self.turn(car);
        self.is().into_iter().filter(|&p| !is_mouse(p)).map(key).collect()
    }

    /// `mouse` with the buttons that the tables have for what is held down.
    pub(super) fn mouse(&mut self, mouse: PadState, car: bool) -> PadState {
        self.turn(car);
        buttons(&self.is(), mouse)
    }
}

/// One more with every change of the bindings.
static EDITION: AtomicU32 = AtomicU32::new(0);
static NOW: LazyLock<Mutex<Arc<Bindings>>> = LazyLock::new(|| {
    let mut file = File::from_env();
    let first = file.as_mut().and_then(File::news).unwrap_or_default();
    if let Some(mut file) = file {
        EDITION.fetch_add(u32::from(first.own()), Ordering::Release);
        let look = move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if let Some(new) = file.news() {
                    *lock(&NOW) = new;
                    EDITION.fetch_add(1, Ordering::Release);
                }
            }
        };
        if let Err(error) = std::thread::Builder::new().name("key bindings".into()).spawn(look) {
            tracing::warn!(%error, "WINMAC_KEY_BINDINGS: no thread; a change counts from the next start on");
        }
    }
    Mutex::new(first)
});

/// [`super::prompt_keys_edition`]
pub(super) fn edition() -> u32 {
    EDITION.load(Ordering::Acquire)
}

/// Another control scheme: the keys do the same, on other buttons.
pub(super) fn renamed() {
    EDITION.fetch_add(1, Ordering::Release);
}

/// The driving keys are on, as the last poll had it.
static DRIVES: AtomicBool = AtomicBool::new(false);

/// After each poll. The hints name the keys of one's own that count now, so they are other ones with the driving keys. Without
/// such keys they are the same all the time, and the edition stays what it is.
pub(super) fn drives(on: bool, own: bool) {
    if DRIVES.load(Ordering::Relaxed) != on {
        DRIVES.store(on, Ordering::Relaxed);
        EDITION.fetch_add(u32::from(own), Ordering::Release);
    }
}

pub(super) fn driving() -> bool {
    DRIVES.load(Ordering::Relaxed)
}

/// The bindings now. The first call reads the file.
pub(super) fn current() -> Arc<Bindings> {
    lock(&NOW).clone()
}

/// The file, and what was last seen of it.
struct File {
    path: PathBuf,
    seen: Option<(Option<SystemTime>, u64)>,
    last: Arc<Bindings>,
}

impl File {
    const LONGEST: u64 = 64 << 10;

    fn from_env() -> Option<Self> {
        let path = std::env::var_os("WINMAC_KEY_BINDINGS").filter(|p| !p.is_empty())?;
        super::pc_keymap_enabled().then(|| File::new(Path::new(&path)))
    }

    fn new(path: &Path) -> Self {
        File { path: path.to_owned(), seen: None, last: Arc::default() }
    }

    /// Other bindings than the last time; reads only when the file is another one. Without the file, or with one that is
    /// none, the keys are as they come.
    fn news(&mut self) -> Option<Arc<Bindings>> {
        let seen = std::fs::metadata(&self.path).ok().filter(|m| m.is_file()).map(|m| (m.modified().ok(), m.len()));
        if seen == self.seen {
            return None;
        }
        self.seen = seen;
        let new = Arc::new(if seen.is_some() { self.read() } else { Bindings::default() });
        if new == self.last {
            return None;
        }
        self.last = new.clone();
        match (new.actions, new.keys) {
            (0, _) => tracing::info!("keyboard: the keys are as they come"),
            (actions, keys) => tracing::info!(actions, "keyboard: {keys} keys of your own"),
        }
        Some(new)
    }

    fn read(&self) -> Bindings {
        let mut bytes = Vec::new();
        let read = std::fs::File::open(&self.path).and_then(|f| f.take(Self::LONGEST + 1).read_to_end(&mut bytes));
        let text = match read {
            Err(error) => Err(error.to_string()),
            Ok(_) if bytes.len() as u64 > Self::LONGEST => Err("longer than 64 KB".to_owned()),
            Ok(_) => std::str::from_utf8(&bytes).map_err(|error| error.to_string()),
        };
        match text.map(Bindings::parse) {
            Ok((bindings, strange)) => {
                if !strange.is_empty() {
                    tracing::warn!(count = strange.len(), "WINMAC_KEY_BINDINGS: not known, left out: {}", strange[..strange.len().min(5)].join(", "));
                }
                bindings
            }
            Err(error) => {
                tracing::warn!(error, "WINMAC_KEY_BINDINGS: the file cannot be read, the keys are as they come");
                Bindings::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{A, B, Hub, LEFT_STICK, MENU, PADS, Source, UP, VIEW, Value, X, Y};
    use super::*;

    struct Nobody;
    impl Source for Nobody {
        fn pad(&mut self, _: usize) -> Option<PadState> {
            None
        }
        fn keys(&mut self) -> Vec<KeyState> {
            Vec::new()
        }
        fn rumble(&mut self, _: usize, _: u16, _: u16) {}
    }

    /// A keyboard and a mouse at the PC layout.
    struct Desk {
        hub: &'static Hub,
        now: u64,
        classic: bool,
    }

    impl Desk {
        fn new(text: &str) -> Desk {
            let desk = Desk { hub: Hub::new(Box::new(Nobody), false), now: 1_000_000, classic: false };
            desk.hub.state().own.change(Arc::new(own(text)), &[]);
            desk
        }

        /// With the keys as they come, and the translation at work although it would not be.
        fn through(text: &str) -> Desk {
            let desk = Desk::new(text);
            assert!(!desk.hub.state().own.on());
            desk.hub.state().own.always = true;
            desk
        }

        fn driving(self, on: bool) -> Desk {
            self.hub.state().driving.own = Some(on);
            self
        }

        fn drives(&self) -> bool {
            self.hub.state().driving.on()
        }

        /// A poll, as `State::poll` has it with the PC layout.
        fn holds(&mut self, keys: &[KeyState], mouse: PadState, sides: u32) -> PadState {
            self.now += 8_000;
            let mut state = self.hub.state();
            if state.own.on() {
                state.own.hold(held(keys, &[], &mouse, sides));
            }
            let mouse = if state.on_map { mouse } else { state.mouse_on_pad(mouse, self.now, true) };
            let pad = state.keyboard_pad_as(keys, &[], self.now, Some(self.classic));
            super::super::merge_pad(pad, mouse)
        }

        /// The pad after the keys and buttons of these names were held so long that the steering is where it goes. The
        /// buttons are the same all the time.
        fn does(&mut self, names: &str) -> PadState {
            let places: Vec<_> = names.split_whitespace().map(|n| place_named(n).unwrap()).collect();
            let keys: Vec<_> = places.iter().filter(|&&p| !is_mouse(p)).map(|&p| key(p)).collect();
            let sides = SIDES.iter().filter(|s| places.contains(&s.1)).fold(0, |all, s| all | s.0);
            let pads: Vec<_> = (0..30).map(|_| self.holds(&keys, buttons(&places, PadState::default()), sides)).collect();
            assert!(pads.iter().all(|p| p.buttons == pads[0].buttons), "{names}");
            pads[29]
        }

        fn change(&self, text: &str, held: &str) {
            let held: Vec<_> = held.split_whitespace().map(|n| place_named(n).unwrap()).collect();
            self.hub.state().own.change(Arc::new(own(text)), &held);
        }
    }

    fn own(text: &str) -> Bindings {
        let (bindings, strange) = Bindings::parse(text);
        assert_eq!(strange, [""; 0]);
        bindings
    }

    fn as_they_come() -> String {
        ACTIONS.iter().map(|a| format!("{}={}\n", a.0, a.2)).collect()
    }

    /// Every key that the host says, those too that do nothing.
    fn all_keys() -> impl Iterator<Item = u8> + Clone {
        (0x08..=0xFE).filter(|vk| !(0x10..=0x12).contains(vk) && !is_mouse(*vk))
    }

    #[test]
    fn the_list_is_what_the_tables_have() {
        let factory = Bindings::default();
        assert!(!factory.own());
        assert_eq!(factory, own(&as_they_come()));
        for (car, classic) in [(false, false), (false, true), (true, false), (true, true)] {
            for vk in all_keys() {
                let now = fallback_with(&[key(vk)], Keymap::Pc { classic, driving: car });
                assert_eq!(factory.alone(car, classic, vk), now, "{vk:#x} {car} {classic}: nothing that does something is missing in the list");
            }
        }
        for (n, (id, text, keys)) in ACTIONS.iter().enumerate() {
            assert!(ACTIONS.iter().skip(n + 1).all(|a| a.0 != *id), "{id} twice");
            assert!(!text.is_empty() && keys.split(',').all(|k| place_named(k).is_some()), "{id}");
            // What the mouse does a key does too: another key takes the place of that one.
            assert!(super::factory(n).iter().any(|&k| !is_mouse(k)), "{id}");
        }
        // With either of the two a key is only one thing.
        for table in &factory.table {
            assert!(table.iter().enumerate().all(|(n, t)| table[n + 1..].iter().all(|u| u.0 != t.0)));
        }
    }

    /// Nobody who changes nothing may notice any of this: each key and each pair of keys, with and without a mouse button, on
    /// foot and in a car, under both control schemes.
    #[test]
    fn the_keys_as_they_come_do_what_they_do_without_it() {
        let mice = [0, 1, 2, 4, 8, 16].map(|bit: u32| PadState {
            right_trigger: (bit & 1) as f32,
            left_trigger: (bit >> 1 & 1) as f32,
            buttons: if bit & 4 != 0 { RIGHT_STICK } else { 0 } | if bit & 8 != 0 { LEFT_SHOULDER } else { 0 } | if bit & 16 != 0 { RIGHT_SHOULDER } else { 0 },
            right_x: 0.25,
            right_y: -0.5,
            ..Default::default()
        });
        let (mut pads, factory) = (0, Bindings::default());
        for (text, car, classic) in [("", false, false), ("", false, true), ("", true, false), (as_they_come().as_str(), true, true)] {
            let (mut plain, mut through) = (Desk::new(""), Desk::through(text));
            (plain.classic, through.classic) = (classic, classic);
            for first in all_keys() {
                let known = |vk: &u8| *vk == first || factory.is(car, *vk).next().is_some();
                for second in all_keys().filter(known) {
                    let keys = if first == second { vec![key(first)] } else { vec![key(first), key(second)] };
                    let mouse = mice[usize::from(first ^ second) % mice.len()];
                    for desk in [&plain, &through] {
                        let mut state = desk.hub.state();
                        state.driving = Default::default();
                        state.driving.own = Some(car);
                    }
                    let both = [&mut plain, &mut through].map(|desk| (desk.holds(&keys, mouse, 0), desk.drives(), desk.hub.state().told));
                    assert_eq!(both[0], both[1], "{first:#x} {second:#x} {car} {classic}");
                    pads += 1;
                }
            }
        }
        assert!(pads > 30_000, "{pads}");
    }

    /// The same over time: keys go down and up, the driving keys go on and off with them, and the buttons at the side of the
    /// mouse are nothing.
    #[test]
    fn a_long_game_with_the_keys_as_they_come_is_the_same() {
        let (mut plain, mut through) = (Desk::new(""), Desk::through(&as_they_come()));
        let known: Vec<_> = Bindings::default().table.concat().iter().map(|t| t.0).filter(|&p| !is_mouse(p)).chain(*b"X1").collect();
        let (mut seed, mut keys, mut drove) = (0x2545_F491_u32, Vec::<u8>::new(), 0);
        let mut dice = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as usize % n
        };
        for n in 0..60_000 {
            match dice(3) {
                0 if keys.len() < 5 => keys.push(known[dice(known.len())]),
                1 if !keys.is_empty() => drop(keys.remove(dice(keys.len()))),
                _ => {}
            }
            let bits = dice(64) as u32;
            let mouse = PadState {
                right_trigger: (bits & 1) as f32,
                left_trigger: (bits >> 1 & 1) as f32,
                buttons: if bits & 4 != 0 { RIGHT_STICK } else { 0 },
                right_x: 0.1,
                ..Default::default()
            };
            let states: Vec<_> = keys.iter().map(|&k| key(k)).collect();
            assert_eq!(plain.holds(&states, mouse, 0), through.holds(&states, mouse, bits & 24), "poll {n}: {keys:x?}");
            assert_eq!(plain.drives(), through.drives(), "poll {n}");
            drove += usize::from(plain.drives());
        }
        assert!((10_000..50_000).contains(&drove), "{drove}");
    }

    #[test]
    fn a_key_put_on_an_action_does_it_and_nothing_else() {
        let mut foot = Desk::new("foot.jump=X\nfoot.shoot=Mouse4,B\nfoot.forward=ArrowUp\nboth.phone=1\nfoot.run=MouseRight\nfoot.aim=CapsLock");
        assert_eq!(foot.does("X").buttons, A);
        assert_eq!(foot.does("Space"), PadState::default(), "taken from its key");
        assert_eq!((foot.does("Mouse4").right_trigger, foot.does("B").right_trigger, foot.does("MouseLeft").right_trigger), (1.0, 1.0, 0.0));
        assert_eq!((foot.does("ArrowUp").left_y, foot.does("ArrowUp").buttons), (1.0, 0));
        assert_eq!(foot.does("1").buttons, UP);
        assert_eq!((foot.does("MouseRight").buttons, foot.does("MouseRight").left_trigger), (LEFT_STICK, 0.0));
        assert_eq!(foot.does("CapsLock").left_trigger, 1.0);
        assert_eq!(foot.does("W"), PadState::default());
        // What is not in the file is as it comes, and in a car all of it.
        assert_eq!(foot.does("R C").buttons, X | B);
        let mut car = Desk::new("foot.jump=X\nfoot.forward=ArrowUp\nboth.phone=1").driving(true);
        assert_eq!((car.does("W").right_trigger, car.does("Space").buttons, car.does("X").buttons), (1.0, A, 0));
        // Under "Classic" the same actions are on other buttons.
        foot.classic = true;
        assert_eq!((foot.does("X").buttons, foot.does("MouseRight").buttons), (X, A));
    }

    /// A key takes the place of a key and a mouse button that of one. It matters where the two are not the same: only the key
    /// gets to the title's map, and only the button is nothing while the player may be out of the car already.
    #[test]
    fn a_key_stands_for_a_key_and_a_button_for_a_button() {
        let bindings = own("foot.shoot=B,Mouse4\ncar.shoot=B,Mouse4\nfoot.jump=Mouse5");
        let is = |car, place| bindings.is(car, place).collect::<Vec<_>>();
        assert_eq!([is(false, b'B'), is(false, MOUSE_4), is(false, MOUSE_5)], [[b'O'], [MOUSE_LEFT], [SPACE]]);
        assert_eq!([is(true, b'B'), is(true, MOUSE_4)], [[b'Q'], [MOUSE_LEFT]]);
    }

    #[test]
    fn keys_that_change_places_do_so() {
        let mut two = Desk::new("foot.jump=C\nfoot.crouch=Space");
        assert_eq!((two.does("C").buttons, two.does("Space").buttons, two.does("C Space").buttons), (A, B, A | B));
        let mut ring = Desk::new("foot.left=D\nfoot.right=S\nfoot.back=A");
        assert_eq!((ring.does("D").left_x, ring.does("S").left_x, ring.does("A").left_y), (-1.0, 1.0, -1.0));
        let mut mouse = Desk::new("foot.aim=MouseLeft\nfoot.shoot=MouseRight\nfoot.cover=WheelDown\nfoot.wheel=WheelUp");
        assert_eq!((mouse.does("MouseLeft").left_trigger, mouse.does("MouseLeft").right_trigger), (1.0, 0.0));
        assert_eq!((mouse.does("WheelUp").buttons, mouse.does("WheelDown").buttons), (LEFT_SHOULDER, RIGHT_SHOULDER));
    }

    #[test]
    fn a_key_twice_does_both_and_an_action_may_have_none() {
        let mut desk = Desk::new("foot.jump=C\nfoot.hit=\nfoot.use= ");
        assert_eq!(desk.does("C").buttons, A | B);
        assert_eq!((desk.does("R"), desk.does("F"), desk.does("E")), Default::default());
    }

    #[test]
    fn the_ways_out_stay() {
        let mut desk = Desk::new("both.pause=1\nboth.confirm=2\nboth.cancel=\nfoot.jump=Escape");
        assert_eq!((desk.does("1").buttons, desk.does("P").buttons, desk.does("Escape").buttons), (MENU, 0, MENU | A));
        assert_eq!((desk.does("2").buttons, desk.does("Enter").buttons, desk.does("Backspace").buttons), (A, A, B));
        let mut car = Desk::new("both.pause=\nboth.confirm=\nboth.cancel=\ncar.handbrake=").driving(true);
        assert_eq!((car.does("Escape").buttons, car.does("Enter").buttons, car.does("Backspace").buttons), (MENU, A, B));
    }

    #[test]
    fn the_wheel_and_the_mouse_do_what_a_key_does() {
        let mut desk = Desk::new("foot.jump=WheelUp\nfoot.forward=Mouse5\nfoot.cover=Q");
        assert_eq!((desk.does("WheelUp").buttons, desk.does("Q").buttons, desk.does("Mouse5").left_y), (A, RIGHT_SHOULDER, 1.0));
        // Its motion is always the camera.
        let moved = PadState { right_x: 0.5, right_y: -0.25, ..Default::default() };
        assert_eq!(desk.holds(&[], moved, 0), moved);
        // In a car the right button is free, and does what it is put on.
        let mut car = Desk::new("car.gas=MouseRight\ncar.shoot=Mouse4,B").driving(true);
        assert_eq!((car.does("MouseRight").right_trigger, car.does("MouseRight").left_trigger), (1.0, 0.0));
        assert_eq!((car.does("Mouse4").buttons, car.does("B").buttons, car.does("MouseLeft").buttons), (RIGHT_SHOULDER, RIGHT_SHOULDER, 0));
        assert_eq!(car.does("W"), PadState::default());
    }

    #[test]
    fn the_driving_keys_go_on_and_off_by_their_new_keys() {
        let mut desk = Desk::new("both.driving=1\ncar.gas=B\ncar.out=X\nfoot.use=N\nfoot.jump=X");
        desk.does("G");
        assert!(!desk.drives());
        // At once, in the very poll that switches them.
        assert_eq!(desk.holds(&[key(b'1'), key(b'B')], PadState::default(), 0).right_trigger, 1.0);
        assert!(desk.drives());
        assert_eq!((desk.does("B").right_trigger, desk.does("W").right_trigger), (1.0, 0.0));
        desk.does("F");
        assert!(desk.drives(), "F is no way out any more");
        // Getting out: the button stays the same as long as the key is held, though on foot it is the one to jump with.
        assert_eq!(desk.does("X").buttons, Y);
        assert!(!desk.drives());
        assert_eq!((desk.does("N").buttons, desk.does("X").buttons), (Y, A));
    }

    /// One key for getting in and for getting out, held until the seat is found: it does not end the driving keys that have
    /// just gone on, and the one that closes a menu does not throw anybody out of the car.
    #[test]
    fn a_key_still_held_when_the_driving_keys_go_on_does_not_get_out() {
        use crate::seat::Look;
        let sits = |desk: &Desk, look: Look, polls: u64| {
            let mut state = desk.hub.state();
            (1..=polls).for_each(|n| state.driving.sit(look, desk.now + n * 8_000));
        };
        let mut desk = Desk::new("foot.use=E\ncar.out=E\nfoot.crouch=N\nboth.cancel=Backspace\ncar.horn=LeftShift");
        sits(&desk, Look::Foot, 1);
        assert_eq!(desk.does("E").buttons, Y);
        sits(&desk, Look::Wheel(Some(3)), 30);
        assert_eq!(desk.does("E").buttons, 0);
        assert!(desk.drives());
        assert_eq!(desk.does("E W").right_trigger, 1.0);
        // Let go and pressed again it is the way out.
        desk.does("W");
        assert_eq!(desk.does("E").buttons, Y);
        assert!(!desk.drives());
        // Whoever holds it on and sits there still after a while keeps the button down, and the driving keys come back.
        sits(&desk, Look::Wheel(Some(3)), 400);
        assert_eq!((desk.does("E").buttons, desk.drives()), (Y, true));
        // N closes the menu, and in the car it is the way out.
        let mut desk = Desk::new("foot.crouch=N\ncar.out=N,T");
        sits(&desk, Look::Wheel(Some(3)), 30);
        assert!(desk.drives());
        sits(&desk, Look::Away, 60);
        assert_eq!((desk.drives(), desk.does("N").buttons), (false, B));
        sits(&desk, Look::Wheel(Some(3)), 1);
        assert_eq!((desk.does("N").buttons, desk.drives()), (0, true));
        // T is nothing in the menu: who holds it wants to get out.
        sits(&desk, Look::Away, 60);
        assert_eq!([desk.does("").buttons, desk.does("T").buttons], [0, 0]);
        sits(&desk, Look::Wheel(Some(3)), 1);
        assert_eq!((desk.does("T").buttons, desk.drives()), (Y, false));
        // As it comes F is the same button in both, and the key held stays down.
        let mut desk = Desk::new("foot.jump=X");
        sits(&desk, Look::Foot, 1);
        assert_eq!(desk.does("F").buttons, Y);
        sits(&desk, Look::Wheel(Some(3)), 30);
        assert_eq!((desk.does("F").buttons, desk.drives()), (Y, true));
    }

    #[test]
    fn nothing_hangs_when_the_keys_change_while_they_are_held() {
        let mut desk = Desk::new("");
        assert_eq!(desk.does("Space W").buttons, A);
        desk.change("foot.jump=X\nfoot.hit=Space", "Space W");
        // The button for it goes up at once, W walks on, and Space is nothing until it has been let go.
        assert_eq!((desk.does("Space W").buttons, desk.does("Space W").left_y), (0, 1.0));
        assert_eq!(desk.does("Space X").buttons, A);
        assert_eq!(desk.does("X").buttons, A);
        assert_eq!(desk.does("Space").buttons, X);
        // In a car it counts what the key is there.
        let mut car = Desk::new("car.horn=N").driving(true);
        assert_eq!(car.does("N").buttons, LEFT_STICK);
        car.change("car.lights=N", "N");
        assert_eq!([car.does("N"), car.does(""), car.does("N")].map(|pad| pad.buttons), [0, 0, B]);
        // And back to the keys as they come.
        desk.change("", "Space");
        assert!(desk.hub.state().own.on());
        assert_eq!(desk.does("Space R").buttons, X);
        desk.does("");
        assert!(!desk.hub.state().own.on());
        assert_eq!(desk.does("Space").buttons, A);
    }

    #[test]
    fn the_menu_keeps_a_button_held_on_from_it() {
        let mut own = Own::default();
        let polls = [(false, 8), (true, 8), (false, 24), (false, 24), (false, 8), (false, 16), (false, 24)];
        assert_eq!(polls.map(|(taken, sides)| own.sides(taken, sides)), [8, 0, 0, 0, 0, 16, 24]);
        own.sides(false, 0);
        assert_eq!(own.sides(false, 8), 8);
    }

    /// On the title's map the walking keys move the crosshair, whichever keys they are, also where the driving keys are on.
    #[test]
    fn on_the_map_the_walking_keys_count() {
        let mut desk = Desk::new("foot.forward=T\ncar.gas=T\nfoot.jump=N\ncar.out=N").driving(true);
        assert_eq!((desk.does("T").left_y, desk.does("T").right_trigger), (0.0, 1.0));
        desk.hub.state().on_map = true;
        assert_eq!((desk.does("T").left_y, desk.does("T").right_trigger), (1.0, 0.0));
        // And the key for getting out is the one that it is on foot.
        assert_eq!((desk.does("N").buttons, desk.drives()), (A, true));
    }

    #[test]
    fn scripted_keys_are_not_translated() {
        let desk = Desk::new("foot.jump=E\nfoot.forward=1");
        let mut state = desk.hub.state();
        let keys = [key(b'E'), key(b'W')];
        state.own.hold(held(&keys, b"EW", &PadState::default(), 0));
        let pad = state.keyboard_pad_as(&keys, b"EW", 1_000_000, Some(false));
        assert_eq!((pad.buttons, pad.left_y), (RIGHT_SHOULDER, 1.0), "the old table");
    }

    /// Keys lie where they lie, whatever is written on them.
    #[test]
    fn a_key_is_named_by_its_place() {
        let at = |scan_code, virtual_key| place(&KeyState { scan_code, virtual_key, ..Default::default() });
        // German: Y and Z, the O with dots, the sharp s. French: A and Q, the M beside the L, the row of digits.
        assert_eq!((at(0x15, b'Z'), at(0x2C, b'Y'), at(0x27, 0xC0), at(0x0C, 0xDB)), (b'Y', b'Z', 0xBA, 0xBD));
        assert_eq!((at(0x10, b'A'), at(0x1E, b'Q'), at(0x27, b'M'), at(0x02, b'1'), at(0x0B, b'0')), (b'Q', b'A', 0xBA, b'1', b'0'));
        // Beside the 1 and beside the left Shift: a Mac's European keyboards have these two the other way round than its US
        // ones, and Wine sets that right in the scan codes. They count, whatever the virtual keys are.
        for (scan_code, virtual_key, name) in
            [(0x29, 0xC0, "Backquote"), (0x56, 0xE2, "IntlBackslash"), (0x29, 0xDC, "Backquote"), (0x29, 0xE2, "Backquote"), (0x56, 0xC0, "IntlBackslash")]
        {
            assert_eq!(Some(at(scan_code, virtual_key)), place_named(name), "{scan_code:#x} {virtual_key:#x}");
        }
        // A media key with the scan code of a letter, the mouse's numbers, and a key without a name.
        assert_eq!((at(0x10, 0xB1), at(0, 0x01), at(0, 0x0E), at(0x5F, 0xDF)), (0xB1, 0, 0, 0));
        let mut desk = Desk::new("foot.jump=Semicolon\nfoot.hit=Z");
        let mut german = |scan_code, virtual_key| desk.holds(&[KeyState { scan_code, virtual_key, ..Default::default() }], PadState::default(), 0).buttons;
        assert_eq!((german(0x27, 0xC0), german(0x15, b'Z')), (A, 0));
        assert_eq!(german(0x2C, b'Y'), X | RIGHT_STICK, "looking behind is on it too");
    }

    #[test]
    fn names_are_what_the_window_writes() {
        let known = [("A", b'A'), ("9", b'9'), ("F1", 0x70), ("F6", 0x75), ("F11", 0x7A), ("F19", 0x82), ("Num0", 0x60), ("Num9", 0x69)];
        assert!(known.iter().chain(&NAMES).all(|n| place_named(n.0) == Some(n.1)));
        for name in ["", "a", "F0", "F7", "F8", "F9", "F10", "F20", "F01", "Num10", "Num", "Num00", "space", "Mouse6", "AA", "Command", "\u{e9}"] {
            assert_eq!(place_named(name), None, "{name}");
        }
    }

    #[test]
    fn what_the_file_does_not_mean_is_left_out() {
        let text = "\u{feff}# mine\r\n\r\nfoot.jump = X , Foo,X\r\nfoot.fly=B\nnonsense\nfoot.hit=Foo\ncar.aim=U";
        let (bindings, strange) = Bindings::parse(text);
        assert_eq!(strange, ["Foo", "foot.fly", "nonsense", "Foo", "car.aim"]);
        assert_eq!(bindings, own("foot.jump=X"), "an action with nothing but strange keys keeps its own");
        assert_eq!((bindings.keys, bindings.actions), (1, 1));
        let bindings = own("foot.jump=\nfoot.run=LeftShift,B");
        assert_eq!((bindings.keys, bindings.actions), (1, 2));
        // The log has room for the beginning of a line, and only for signs that can be seen.
        assert_eq!(Bindings::parse(&format!("{}\nfoot.jump=a\u{7}b", "x".repeat(200))).1, ["x".repeat(40), "ab".to_owned()]);
        // The last word counts, and the order of the keys is nothing.
        assert!(!own("foot.jump=X\nfoot.jump=Space\nfoot.run=RightShift,LeftShift").own());
    }

    #[test]
    fn the_file_is_read_when_it_changes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("keys.txt");
        let write = |bytes: &[u8]| {
            // In one move, as the starter does it.
            std::fs::write(folder.path().join("new"), bytes).unwrap();
            std::fs::rename(folder.path().join("new"), &path).unwrap();
        };
        let mut file = File::new(&path);
        assert!(file.news().is_none(), "no file: the keys as they come");
        write(b"");
        assert!(file.news().is_none(), "an empty one too");
        write(b"foot.jump=X\n");
        assert_eq!(*file.news().unwrap(), own("foot.jump=X"));
        assert!(file.news().is_none());
        write(b"foot.jump=X\n\n");
        assert!(file.news().is_none(), "another file that says the same");
        let mut too_long = b"foot.jump=N\n".to_vec();
        too_long.resize((64 << 10) + 1, b'\n');
        for broken in [&b"foot.jump=N\n\xff"[..], &too_long] {
            write(b"foot.jump=B\n");
            assert!(file.news().unwrap().own());
            write(broken);
            assert!(!file.news().unwrap().own(), "what cannot be read is no file");
        }
        let mut longest = b"foot.jump=N\n".to_vec();
        longest.resize(64 << 10, b'\n');
        write(&longest);
        assert!(file.news().unwrap().own());
        std::fs::remove_file(&path).unwrap();
        assert!(!file.news().unwrap().own());
        std::fs::create_dir(&path).unwrap();
        assert!(file.news().is_none());
    }

    /// The whole way with the PC layout, in a process of its own because the environment is read once: from the file to the
    /// pad, and a change while it runs.
    fn on_its_own(test: &str, text: &str, mouse: &str) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("keys.txt");
        std::fs::write(&path, text).unwrap();
        let mut run = std::process::Command::new(std::env::current_exe().unwrap());
        run.args(["--exact", "--ignored", "--test-threads=1", &format!("modules::gameinput::bindings::tests::{test}")]);
        let run = run.env("WINMAC_KEYMAP", "pc").env("WINMAC_KEY_BINDINGS", &path).env("WINMAC_MOUSE_PAD", mouse).output().unwrap();
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && said.contains("1 passed"), "{said}");
    }

    #[test]
    fn a_file_reaches_the_pad() {
        on_its_own("with_the_environment_of_the_launcher", "foot.jump=Mouse4,X\n", "1");
    }

    #[test]
    fn a_file_with_nothing_in_it_says_nothing_until_it_has_keys() {
        on_its_own("with_an_empty_file", "", "1");
    }

    #[test]
    fn where_the_mouse_does_not_play_no_place_names_it() {
        on_its_own("with_the_pointer", "foot.jump=Mouse4,N\n", "pointer");
    }

    #[test]
    #[ignore = "where_the_mouse_does_not_play_no_place_names_it runs it"]
    fn with_the_pointer() {
        use super::super::{button_keys, prompt_keys};
        for (keys, first) in [(button_keys(), ("A", "N, Return")), (prompt_keys(), ("a", "N"))] {
            assert_eq!((keys[0].0, keys[0].1.as_str()), first);
            assert!(!keys.iter().any(|k| k.1.to_lowercase().contains("mouse")), "{keys:?}");
        }
        written("");
        assert!(!button_keys().iter().any(|k| k.1.contains("mouse")));
    }

    /// The keys held, and the buttons at the side of the mouse.
    #[derive(Clone, Default)]
    struct Host(Arc<Mutex<(Vec<u8>, u32)>>);
    impl Source for Host {
        fn pad(&mut self, _: usize) -> Option<PadState> {
            None
        }
        fn keys(&mut self) -> Vec<KeyState> {
            lock(&self.0).0.iter().map(|&k| key(k)).collect()
        }
        fn mouse_sides(&self) -> u32 {
            lock(&self.0).1
        }
        fn rumble(&mut self, _: usize, _: u16, _: u16) {}
    }

    /// The buttons that the title gets.
    fn polled(hub: &Hub, host: &Host, keys: &[u8], sides: u32) -> u32 {
        *lock(&host.0) = (keys.to_vec(), sides);
        hub.poll();
        match hub.state().slots[PADS].history.back().unwrap().value {
            Value::Pad(pad) => pad.buttons,
            Value::Keys(_) => unreachable!(),
        }
    }

    /// Writes the file, and waits until it counts.
    fn written(text: &str) {
        let was = edition();
        std::fs::write(std::env::var_os("WINMAC_KEY_BINDINGS").unwrap(), text).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while edition() == was && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(edition(), was + 1);
    }

    #[test]
    #[ignore = "a_file_with_nothing_in_it_says_nothing_until_it_has_keys runs it"]
    fn with_an_empty_file() {
        use super::super::{button_keys, controls, keys_for_prompts, keys_of_buttons, prompt_keys};
        use crate::settings::options::Control;
        static NOTICES: Mutex<Vec<String>> = Mutex::new(Vec::new());
        struct Log;
        impl tracing::Subscriber for Log {
            fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
                true
            }
            fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
                tracing::span::Id::from_u64(1)
            }
            fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
            fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
            fn event(&self, event: &tracing::Event<'_>) {
                event.record(&mut |_: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                    if let Some(notice) = format!("{value:?}").strip_prefix("notice: ") {
                        lock(&NOTICES).push(notice.to_owned());
                    }
                });
            }
            fn enter(&self, _: &tracing::span::Id) {}
            fn exit(&self, _: &tracing::span::Id) {}
        }
        tracing::subscriber::set_global_default(Log).unwrap();
        let host = Host::default();
        let hub = Hub::new(Box::new(host.clone()), false);
        let pad = |keys: &[u8], sides| polled(hub, &host, keys, sides);
        // What the layer says when these keys go down one after the other.
        let says = |keys: &[&[u8]]| {
            pad(b"", 0);
            (hub.state().told, hub.state().driving) = ([true, true, false], super::super::Driving::default());
            lock(&NOTICES).clear();
            for keys in keys {
                pad(keys, 0);
                pad(b"", 0);
                hub.state().notice.step(u64::MAX);
            }
            std::mem::take(&mut *lock(&NOTICES))
        };
        let as_ever = |classic| (keys_for_prompts(classic, |_| 0), keys_of_buttons(classic, true, false, |_| 0));
        assert_eq!((prompt_keys(), button_keys()), as_ever(false));
        assert_eq!(says(&[b"F"]), ["In a car press G: W is gas, S brakes, Space is the handbrake / Without G the left mouse button or O is gas, the right one or U brakes"]);
        assert_eq!(says(&[b"G", b"G"]).len(), 2);
        assert_eq!((pad(b"", 8), pad(b"", 0)), (0, 0), "nothing without keys of one's own");
        // The mouse's speed has no part in it, the control scheme has.
        controls::set(Control::MouseSpeed, Some(2.0));
        assert_eq!(edition(), 0, "whoever draws the hints has nothing to ask for");
        controls::set(Control::Scheme, Some(1.0));
        assert_eq!((edition(), prompt_keys(), button_keys()), (1, as_ever(true).0, as_ever(true).1));
        controls::set(Control::Scheme, None);
        // Now there are some, and every place knows them.
        written("foot.use=N\ncar.gas=I\ncar.out=N\nboth.driving=T\nfoot.jump=Mouse4\n");
        assert_eq!(button_keys()[0], ("A", "Mouse button 4, Return".to_owned()));
        assert_eq!(says(&[b"N"]), ["In a car press T: I is gas, S brakes, Space is the handbrake / Without T left mouse button or O is gas, right mouse button or U brakes"]);
        assert_eq!(says(&[b"T"]), ["Driving keys: I gas, S brake, Space handbrake, left mouse button shoots / T or getting out (N) brings the walking keys back"]);
        assert!(says(&[b"F", b"G"]).is_empty());
        // The button at the side is nothing in the settings menu, nor after it until it has been let go.
        let folder = tempfile::tempdir().unwrap();
        crate::settings::load(folder.path().join("settings.txt"), true);
        assert_eq!([pad(b"", 8), pad(b"\x79", 8), pad(b"", 8), pad(b"\x79", 8)], [A, 0, 0, 0]);
        assert_eq!([pad(b"", 8), pad(b"", 0), pad(b"", 8)], [0, 0, A]);
        // Another file while it is held, and while a key is.
        written("foot.hit=Mouse4\nfoot.jump=B\n");
        assert_eq!([pad(b"", 8), pad(b"B", 8), pad(b"", 0), pad(b"", 8), pad(b"B", 0)], [0, A, 0, X, A]);
        written("foot.hit=B\n");
        assert_eq!([pad(b"B", 0), pad(b"", 0), pad(b"B", 0)], [0, 0, X]);
    }

    #[test]
    #[ignore = "a_file_reaches_the_pad runs it"]
    fn with_the_environment_of_the_launcher() {
        let host = Host::default();
        let hub = Hub::new(Box::new(host.clone()), false);
        assert!(current().own() && edition() == 1);
        let pad = |keys: &[u8], sides| polled(hub, &host, keys, sides);
        assert_eq!([pad(b"", 0), pad(b"", 8), pad(b"", 0), pad(b" ", 0), pad(b"V", 0), pad(b"X", 0)], [0, A, 0, 0, VIEW, A]);
        // The title gets the keys themselves as ever.
        assert!(matches!(&hub.state().slots[PADS + 1].history.back().unwrap().value, Value::Keys(k) if k.len() == 1 && k[0].virtual_key == b'X'));
        written("foot.jump=B\nfoot.hit=X\n");
        assert_eq!([pad(b"X", 0), pad(b"XB", 0), pad(b"", 0), pad(b"X", 0)], [0, A, 0, X]);
        // The hints name the key that counts now, and are asked for again when the driving keys go on or off.
        let hint = |word| super::super::prompt_keys().into_iter().find(|k| k.0 == word).unwrap().1;
        assert_eq!((hint("a"), hint("rt"), edition()), ("B".to_owned(), "Left mouse".to_owned(), 2));
        pad(b"G", 0);
        assert_eq!((hint("a"), hint("rt"), edition()), ("Space".to_owned(), "W".to_owned(), 3));
        pad(b"", 0);
        assert_eq!(edition(), 3, "only when they change");
        pad(b"G", 0);
        assert_eq!((hint("a"), edition()), ("B".to_owned(), 4));
        // With the keys as they come again they are what they always were, on foot and at the wheel.
        written("");
        let always = super::super::keys_for_prompts(false, |_| 0);
        for keys in [&b""[..], b"G", b"", b"G", b""] {
            pad(keys, 0);
            assert_eq!((super::super::prompt_keys(), edition()), (always.clone(), 5));
        }
    }
}
