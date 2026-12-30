// SPDX-License-Identifier: GPL-3.0-or-later
//! mac: what the keys are called where the layer shows them, for a player with keys of one's own
//! ([`super::bindings`]): on the page Controls, in the game's own hints, in the button guide and in the lines at the top of
//! the picture. Without such keys every one of these places has the words it always had, and nothing here is asked.

use std::cell::OnceCell;

use super::bindings::*;
use super::{A, B, DOWN, Driving, KeyState, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, RIGHT, RIGHT_SHOULDER, RIGHT_STICK, UP, VIEW, X, Y, pc_buttons};

/// Where a key's name stands.
#[derive(Clone, Copy, PartialEq)]
enum On {
    /// In a line of text.
    Line,
    /// On a key drawn into the game's hints. Of a name that `winmac_game::prompts` cannot draw the game keeps its own picture.
    Cap,
    /// On the button guide's small keys.
    Guide,
}

/// The names of the keys that are neither a letter, a digit nor a sign, without F1 to F19 and the number pad's digits: in a line,
/// on a cap and in the guide.
const NAMES: [(Place, [&str; 3]); 34] = [
    (ESCAPE, ["Esc", "Esc", "Esc"]),
    (LEFT_SHIFT, ["left Shift", "Shift", "Shift"]),
    (RIGHT_SHIFT, ["right Shift", "Shift", "Shift"]),
    (SPACE, ["Space", "Space", "Space"]),
    (ENTER, ["Return", "Return", "Return"]),
    (LEFT_CONTROL, ["Control", "Ctrl", "Ctrl"]),
    (0xA3, ["right Control", "Ctrl", "Ctrl"]),
    (BACKSPACE, ["Delete", "Backspace", "Delete"]),
    (TAB, ["Tab", "Tab", "Tab"]),
    // Wine has the Command keys as Alt.
    (0xA4, ["left Command", "Cmd", "Cmd"]),
    (0xA5, ["right Command", "Cmd", "Cmd"]),
    (0x14, ["Caps Lock", "Caps", "Caps"]),
    (0x26, ["arrow up", "Up", "↑"]),
    (0x28, ["arrow down", "Down", "↓"]),
    (0x25, ["arrow left", "Left", "←"]),
    (0x27, ["arrow right", "Right", "→"]),
    (0x2D, ["Insert", "Ins", "Ins"]),
    (0x2E, ["Forward Delete", "Del", "Del"]),
    (0x24, ["Home", "Home", "Home"]),
    (0x23, ["End", "End", "End"]),
    (0x21, ["Page Up", "PgUp", "PgUp"]),
    (0x22, ["Page Down", "PgDn", "PgDn"]),
    (0x6B, ["Num +", "Num+", "Num+"]),
    (0x6D, ["Num -", "Num-", "Num-"]),
    (0x6A, ["Num *", "Num*", "Num*"]),
    (0x6F, ["Num /", "Num/", "Num/"]),
    (0x6E, ["Num .", "Num.", "Num."]),
    (MOUSE_LEFT, ["left mouse button", "Left mouse", "LMB"]),
    (MOUSE_RIGHT, ["right mouse button", "Right mouse", "RMB"]),
    (MOUSE_MIDDLE, ["middle mouse button", "Middle mouse", "MMB"]),
    (MOUSE_4, ["mouse button 4", "M4", "M4"]),
    (MOUSE_5, ["mouse button 5", "M5", "M5"]),
    (WHEEL_UP, ["mouse wheel up", "Wheel up", "Whl↑"]),
    (WHEEL_DOWN, ["mouse wheel down", "Wheel down", "Whl↓"]),
];

/// What a US keyboard has on the keys with a sign.
const SIGNS: [(Place, char); 12] = [
    (0xBD, '-'), (0xBB, '='), (0xDB, '['), (0xDD, ']'), (0xDC, '\\'), (0xBA, ';'), (0xDE, '\''), (0xC0, '`'), (0xBC, ','), (0xBE, '.'), (0xBF, '/'),
    (0xE2, '<'),
];

/// How many letters the page Controls has room for behind a button.
const ROOM: usize = 25;

/// A trigger of the pad, beside the bits of its buttons.
const LEFT_TRIGGER: u32 = 1 << 30;
const RIGHT_TRIGGER: u32 = 1 << 31;

/// The keys of a player, with the words of this Mac's keyboard.
pub(super) struct Labels<'a> {
    pub(super) bindings: &'a Bindings,
    /// The title's control scheme is "Classic".
    pub(super) classic: bool,
    /// Whether the mouse plays: without it no button of it is named.
    pub(super) mouse: bool,
    /// Where the key with a virtual key lies, and what is written on it.
    pub(super) scan_code: &'a dyn Fn(u8) -> u32,
    pub(super) sign: &'a dyn Fn(u8) -> Option<char>,
    /// Every key that has something written on it, and where it lies: asked once for all the names, for a thread of the
    /// title's may be waiting for them.
    pub(super) all: OnceCell<Vec<(u8, u32)>>,
}

impl Labels<'_> {
    /// What is written on the key at `place`: a letter, a digit or a sign.
    fn written(&self, place: Place) -> Option<char> {
        let there = |&&(vk, scan_code): &&(u8, u32)| super::bindings::place(&KeyState { scan_code, virtual_key: vk, ..Default::default() }) == place;
        let all = self.all.get_or_init(|| (b'A'..=b'Z').chain(b'0'..=b'9').chain(SIGNS.map(|s| s.0)).map(|vk| (vk, (self.scan_code)(vk))).collect());
        // One that this keyboard does not have lies nowhere, and only counts when nothing else is there.
        let &(vk, _) = all.iter().filter(|k| (1..0x60).contains(&k.1)).find(there).or_else(|| all.iter().find(there))?;
        if vk.is_ascii_alphanumeric() { Some(char::from(vk)) } else { (self.sign)(vk).or_else(|| us(vk)) }
    }

    fn name(&self, place: Place, on: On) -> Option<String> {
        if let Some((_, names)) = NAMES.iter().find(|n| n.0 == place) {
            return Some(names[on as usize].to_owned());
        }
        let between = if on == On::Line { " " } else { "" };
        match place {
            0x60..=0x69 => return Some(format!("Num{between}{}", place - 0x60)),
            0x70..=0x82 => return Some(format!("F{}", place - 0x6F)),
            _ => {}
        }
        // Where this keyboard has nothing, the place is named by what a US one has there.
        match (self.written(place), on) {
            (Some(sign), _) => Some(sign.to_string()),
            (None, On::Cap) => None,
            (None, On::Guide) => us(place).map(String::from),
            (None, On::Line) => us(place).map(|sign| format!("US {sign}")),
        }
    }

    /// The keys that are one of `is` for the tables, in their order.
    fn keys(&self, car: bool, is: impl IntoIterator<Item = Place>) -> Vec<Place> {
        let mut all = Vec::new();
        for is in is {
            for place in self.bindings.keys_for(car, is) {
                if (self.mouse || !is_mouse(place)) && !all.contains(&place) {
                    all.push(place);
                }
            }
        }
        all
    }

    fn names(&self, keys: &[Place]) -> Vec<String> {
        let shifts = [LEFT_SHIFT, RIGHT_SHIFT].iter().all(|s| keys.contains(s));
        let mut names = Vec::new();
        for &place in keys {
            let name = if shifts && matches!(place, LEFT_SHIFT | RIGHT_SHIFT) { Some("Shift".to_owned()) } else { self.name(place, On::Line) };
            names.extend(name.filter(|n| !names.contains(n)));
        }
        names
    }

    /// The first of these keys, for a sentence. The letters of the notices at the top of the picture are the layer's own, and
    /// there are no others than those of English.
    fn first(&self, car: bool, is: impl IntoIterator<Item = Place>) -> Option<String> {
        self.keys(car, is).first().and_then(|&place| self.english(place))
    }

    fn english(&self, place: Place) -> Option<String> {
        self.name(place, On::Line).filter(|n| n.is_ascii()).or_else(|| us(place).map(|sign| format!("US {sign}")))
    }

    /// What the tables have for a button of the pad, or a trigger: the keys first.
    fn table(&self, car: bool, button: u32) -> Vec<Place> {
        let mut is: Vec<_> = pc_buttons(self.classic, car).filter(|k| k.1 == button).map(|k| k.0).collect();
        is.extend_from_slice(match (button, car) {
            (LEFT_TRIGGER, false) => &[b'U', MOUSE_RIGHT],
            (LEFT_TRIGGER, true) => b"SU",
            (RIGHT_TRIGGER, false) => &[b'O', MOUSE_LEFT],
            (RIGHT_TRIGGER, true) => b"WO",
            (RIGHT_STICK, _) => &[MOUSE_MIDDLE],
            (LEFT_SHOULDER, _) => &[WHEEL_DOWN],
            (RIGHT_SHOULDER, false) => &[WHEEL_UP],
            (RIGHT_SHOULDER, true) => &[MOUSE_LEFT, WHEEL_UP],
            _ => &[],
        });
        is
    }

    /// [`super::keys_of_buttons`] for these keys. `seat`: the driving keys go on by themselves. `car`: its last line, where
    /// gas, brake and their switch are on the keys that they come with.
    pub(super) fn of_buttons(&self, seat: bool, car: String) -> Vec<(&'static str, String)> {
        // As many as have room, and how many more there are.
        let line = |is: Vec<Place>| {
            let names = self.names(&self.keys(false, is));
            let text = |n: usize| names[..n].join(", ") + &if n < names.len() { format!(", +{}", names.len() - n) } else { String::new() };
            let Some(mut names) = (1..=names.len()).rev().map(text).find(|t| t.chars().count() <= ROOM) else { return "no key".to_owned() };
            // A word begins with a capital, and a sign stays as it is on its key.
            if let Some(first) = names.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            names
        };
        let of = |button| line(self.table(false, button));
        // The mouse's button first, as it is written there without keys of one's own.
        let trigger = |button| line(self.table(false, button).into_iter().rev().collect());
        let arrows = if ARROWS.iter().all(|&a| self.keys(false, [a]) == [a]) { "Arrow keys".to_owned() } else { line(ARROWS.to_vec()) };
        let car = if [b'G', b'W', b'S'].iter().all(|&key| self.keys(true, [key]).first() == Some(&key)) {
            car
        } else {
            let text = |on| {
                let first = |car, is: &[Place]| self.keys(car, is.iter().copied()).first().and_then(|&p| self.name(p, on));
                let part = |is, what| first(true, is).map(|key| format!("{key} {what}"));
                let both: Vec<_> = [part(b"WO", "gas"), part(b"SU", "brake")].into_iter().flatten().collect();
                let both = if both.is_empty() { "no key".to_owned() } else { both.join(", ") };
                match first(false, &[b'G', 0x74]) {
                    Some(switch) if !seat => format!("{switch}: {both}"),
                    _ => both,
                }
            };
            Some(text(On::Line)).filter(|t| t.chars().count() <= ROOM).unwrap_or_else(|| text(On::Guide).chars().take(ROOM).collect())
        };
        vec![
            ("A", of(A)),
            ("B", of(B)),
            ("X", of(X)),
            ("Y", of(Y)),
            ("LS", of(LEFT_STICK)),
            ("RS", of(RIGHT_STICK)),
            ("D-pad", arrows),
            ("LB", of(LEFT_SHOULDER)),
            ("RB", of(RIGHT_SHOULDER)),
            ("LT", trigger(LEFT_TRIGGER)),
            ("RT", trigger(RIGHT_TRIGGER)),
            ("View", of(VIEW)),
            ("Menu", of(MENU)),
            ("In a car", car),
        ]
    }

    /// [`super::keys_for_prompts`] for these keys, and for what counts now: the walking keys, or (`car`) the driving keys. So a
    /// key is here too that is another button in the other of the two.
    pub(super) fn for_prompts(&self, car: bool) -> Vec<(&'static str, String)> {
        const BUTTONS: [(&str, u32); 12] = [
            ("a", A), ("b", B), ("x", X), ("y", Y), ("lb", LEFT_SHOULDER), ("rb", RIGHT_SHOULDER), ("view", VIEW), ("menu", MENU),
            ("ls", LEFT_STICK), ("rs", RIGHT_STICK), ("lt", LEFT_TRIGGER), ("rt", RIGHT_TRIGGER),
        ];
        const CROSS: [(&str, u32); 4] = [("up", UP), ("down", DOWN), ("left", LEFT), ("right", RIGHT)];
        // Of several keys the one that players look for.
        const FIRST: [Place; 11] = [SPACE, ENTER, b'C', b'R', b'F', TAB, b'Q', b'V', ESCAPE, LEFT_SHIFT, b'Z'];
        let key = |button| {
            let table = self.table(car, button);
            let mut keys = self.keys(car, FIRST.into_iter().filter(|p| table.contains(p)));
            keys.extend(self.keys(car, table));
            // A key of the keyboard before one of the mouse, unless it is for aiming or shooting.
            let mouse = !car && matches!(button, LEFT_TRIGGER | RIGHT_TRIGGER);
            keys.sort_by_key(|&p| is_mouse(p) != mouse);
            keys.into_iter().find_map(|p| self.name(p, On::Cap))
        };
        // The game's own picture of a direction is right as long as the arrow key is it.
        let moved = CROSS.iter().filter(|c| self.table(car, c.1).iter().all(|arrow| !self.keys(car, [*arrow]).contains(arrow)));
        BUTTONS.iter().chain(moved).filter_map(|&(word, button)| Some((word, key(button)?))).collect()
    }

    /// The keys of the button guide (tools/metal/bridge/input-guide.h): A, B, X, Y, LB, RB, LT, RT, a tab between them.
    pub(super) fn for_guide(&self, car: bool) -> String {
        const BUTTONS: [u32; 8] = [A, B, X, Y, LEFT_SHOULDER, RIGHT_SHOULDER, LEFT_TRIGGER, RIGHT_TRIGGER];
        // The ones that stand there without keys of one's own.
        const FIRST: &[Place] = &[LEFT_SHIFT, SPACE, b'C', b'R', b'F', TAB, b'Q'];
        BUTTONS
            .map(|button| {
                let table = self.table(car, button);
                let mut keys = self.keys(car, FIRST.iter().copied().filter(|p| table.contains(p)));
                keys.extend(self.keys(car, table));
                keys.into_iter().find_map(|p| self.name(p, On::Guide)).unwrap_or_else(|| "–".to_owned())
            })
            .join("\t")
    }

    /// [`Driving::lines`] for these keys.
    pub(super) fn driving(&self, driving: &Driving) -> [String; 2] {
        let part = |is: &[Place], what| self.first(true, is.iter().copied()).map(|key| format!("{key} {what}"));
        let parts = [part(b"WO", "gas"), part(b"SU", "brake"), part(&[SPACE], "handbrake"), part(&[MOUSE_LEFT, b'Q', WHEEL_UP], "shoots")];
        let parts = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let keys = if parts.is_empty() { "Driving keys".to_owned() } else { format!("Driving keys: {parts}") };
        let switch = self.first(driving.on(), [b'G', 0x74]);
        let or = |empty: &str, some: &dyn Fn(&str) -> String| switch.as_deref().map_or_else(|| empty.to_owned(), some);
        match (driving.on(), driving.own) {
            (true, None) => [keys, or("They go on and off by themselves", &|g| format!("They go on and off by themselves, and {g} switches them by hand"))],
            (true, _) => {
                let back = match (&switch, self.first(true, *b"F")) {
                    (Some(g), Some(f)) => format!("{g} or getting out ({f}) brings the walking keys back"),
                    (Some(key), None) => format!("{key} brings the walking keys back"),
                    (None, Some(f)) => format!("Getting out ({f}) brings the walking keys back"),
                    (None, None) => String::new(),
                };
                [keys, back]
            }
            (false, _) if driving.seat.place() == crate::seat::Place::Wheel => ["Walking keys".to_owned(), or("", &|g| format!("{g} brings the driving keys back"))],
            (false, _) => ["Walking keys".to_owned(), String::new()],
        }
    }

    /// For who gets into a car where this run cannot see it.
    pub(super) fn getting_in(&self) -> [String; 2] {
        let part = |is: &[Place], what| self.first(true, is.iter().copied()).map(|key| format!("{key} {what}"));
        let parts = [part(b"WO", "is gas"), part(b"SU", "brakes"), part(&[SPACE], "is the handbrake")];
        let parts = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let Some(switch) = self.first(false, [b'G', 0x74]) else { return Default::default() };
        // Without it the walking keys: a shot is gas there, and aiming brakes.
        let any = |is: [Place; 2], what| {
            let names: Vec<_> = self.keys(false, is).into_iter().filter_map(|p| self.english(p)).collect();
            (!names.is_empty()).then(|| format!("{} {what}", names.join(" or ")))
        };
        let without = [any([MOUSE_LEFT, b'O'], "is gas"), any([MOUSE_RIGHT, b'U'], "brakes")].into_iter().flatten().collect::<Vec<_>>().join(", ");
        [
            if parts.is_empty() { String::new() } else { format!("In a car press {switch}: {parts}") },
            if without.is_empty() { String::new() } else { format!("Without {switch} {without}") },
        ]
    }
}

/// What stands on a key that types `sign`, unless that would be another key's: the capital of a sharp s is an S twice, and that
/// of a Turkish i without its dot is the I.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn capital(sign: char) -> char {
    let mut capital = sign.to_uppercase();
    match (capital.next(), capital.next()) {
        (Some(one), None) if !one.is_ascii() => one,
        _ => sign,
    }
}

fn us(place: Place) -> Option<char> {
    if place.is_ascii_uppercase() || place.is_ascii_digit() {
        return Some(char::from(place));
    }
    SIGNS.iter().find(|s| s.0 == place).map(|s| s.1)
}

#[cfg(test)]
mod tests {
    use super::super::{Driving, keys_for_prompts, keys_of_buttons};
    use super::*;

    /// Scan codes of a keyboard whose rows have these letters, `.` where none is.
    fn at(rows: [&'static str; 3]) -> impl Fn(u8) -> u32 {
        move |vk| {
            let row = |(first, row): (u32, &str)| Some(first + row.find(char::from(vk))? as u32);
            [0x10, 0x1E, 0x2C].into_iter().zip(rows).find_map(row).unwrap_or(match vk {
                b'1'..=b'9' => u32::from(vk - b'1') + 2,
                b'0' => 0x0B,
                0xBD => 0x0C,
                // The German O with dots.
                0xC0 if rows == GERMAN => 0x27,
                _ => 0x7F,
            })
        }
    }
    const US: [&str; 3] = ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"];
    const GERMAN: [&str; 3] = ["QWERTZUIOP", "ASDFGHJKL", "YXCVBNM"];
    const FRENCH: [&str; 3] = ["AZERTYUIOP", "QSDFGHJKLM", "WXCVBN"];
    /// None of the letters that are meant.
    const OTHER: [&str; 3] = ["..........", ".........", "......."];

    fn with<T>(text: &str, classic: bool, mouse: bool, rows: [&'static str; 3], ask: impl FnOnce(&Labels) -> T) -> T {
        let (bindings, strange) = Bindings::parse(text);
        assert_eq!(strange, [""; 0]);
        let sign = |vk| (vk == 0xC0).then_some('\u{d6}');
        ask(&Labels { bindings: &bindings, classic, mouse, scan_code: &at(rows), sign: &sign, all: OnceCell::new() })
    }

    /// The hints, and that each of them names a key that is this button now.
    fn prompts(text: &str, classic: bool, car: bool, rows: [&'static str; 3]) -> Vec<(&'static str, String)> {
        const PAD: [(&str, u32); 14] = [
            ("a", A), ("b", B), ("x", X), ("y", Y), ("lb", LEFT_SHOULDER), ("rb", RIGHT_SHOULDER), ("view", VIEW), ("menu", MENU), ("ls", LEFT_STICK),
            ("rs", RIGHT_STICK), ("up", UP), ("down", DOWN), ("left", LEFT), ("right", RIGHT),
        ];
        with(text, classic, true, rows, |own| {
            let hints = own.for_prompts(car);
            for (word, name) in &hints {
                let presses = |p: Place| {
                    let pad = own.bindings.alone(car, classic, p);
                    match *word {
                        "lt" => pad.left_trigger > 0.0,
                        "rt" => pad.right_trigger > 0.0,
                        _ => pad.buttons & PAD.iter().find(|b| b.0 == *word).unwrap().1 != 0,
                    }
                };
                assert!((1..=u8::MAX).any(|p| presses(p) && own.name(p, On::Cap).as_ref() == Some(name)), "{text} {classic} {car}: {word} {name}");
            }
            hints
        })
    }

    /// For the keys as they come every one of these says what stood there before, word for word. (Then nobody asks here.)
    #[test]
    fn the_keys_as_they_come_have_the_names_they_had() {
        for (classic, rows) in [false, true].into_iter().flat_map(|c| [US, GERMAN, FRENCH, OTHER].map(|r| (c, r))) {
            for (mouse, seat) in [(true, true), (true, false), (false, true), (false, false)] {
                let was = keys_of_buttons(classic, mouse, seat, at(rows));
                let car = was.last().unwrap().1.clone();
                assert_eq!(with("", classic, mouse, rows, |own| own.of_buttons(seat, car)), was, "{classic} {mouse} {rows:?}");
            }
        }
        let guide = |classic, car| with("", classic, true, US, |own| own.for_guide(car));
        assert_eq!(guide(false, false), "Space\tC\tR\tF\tTab\tQ\tU\tO");
        assert_eq!(guide(false, true), "Space\tC\tR\tF\tTab\tQ\tS\tW");
        assert_eq!(guide(true, false), "Shift\tR\tSpace\tF\tTab\tQ\tU\tO");
        assert_eq!(guide(true, true), "Space\tR\tC\tF\tTab\tQ\tS\tW");
        // The game's hints know one thing more than they do without keys of one's own: what counts now.
        let hints = |classic, car| prompts("", classic, car, US).into_iter().map(|(word, key)| format!("{word} {key}")).collect::<Vec<_>>().join(", ");
        assert_eq!(hints(false, false), "a Space, b C, x R, y F, lb Tab, rb Q, view V, menu Esc, ls Shift, rs Z, lt Right mouse, rt Left mouse");
        assert_eq!(hints(false, true), "a Space, b C, x R, y F, lb Tab, rb Q, view V, menu Esc, ls Shift, rs Z, lt S, rt W");
        assert_eq!(hints(true, false), "a Return, b R, x Space, y F, lb Tab, rb Q, view V, menu Esc, ls C, rs Z, lt Right mouse, rt Left mouse");
        assert_eq!(hints(true, true), "a Space, b R, x C, y F, lb Tab, rb Q, view V, menu Esc, ls Shift, rs Z, lt S, rt W");
        // Where a US keyboard has Q and Z, a Dvorak one has signs that are not known here: no hint names a key by them.
        let hints = prompts("", false, false, ["...PYFGCRL", "AOEUIDHTNS", ".QJKXBMWVZ"]).into_iter().map(|(word, key)| format!("{word} {key}")).collect::<Vec<_>>().join(", ");
        assert_eq!(hints, "a Space, b J, x P, y U, lb Tab, rb Wheel up, view K, menu Esc, ls Shift, rs Middle mouse, lt Right mouse, rt Left mouse");
        for (classic, rows) in [false, true].into_iter().flat_map(|c| [US, GERMAN, FRENCH, OTHER].map(|r| (c, r))) {
            let both = [false, true].map(|car| prompts("", classic, car, rows));
            for (word, key) in keys_for_prompts(classic, at(rows)).into_iter().filter(|k| !["lt", "rt"].contains(&k.0)) {
                assert!(both.iter().any(|now| now.contains(&(word, key.clone()))), "{word} {key} {classic} {rows:?}");
            }
        }
        for (mouse, own, seat) in [(true, None, false), (true, Some(true), false), (false, Some(true), false), (true, Some(false), true), (true, None, true)] {
            let mut driving = Driving { own, ..Driving::default() };
            if seat {
                let look = crate::seat::Look::Wheel(Some(3));
                (0..200).for_each(|n| driving.sit(look, n * 8_000));
                driving.own = own;
            }
            assert_eq!(with("", false, mouse, US, |own| own.driving(&driving)), driving.lines(mouse), "{mouse} {own:?} {seat}");
        }
    }

    #[test]
    fn a_changed_key_is_named_everywhere_and_the_old_one_nowhere() {
        let text = "foot.jump=Mouse4,X\ncar.handbrake=X\nfoot.crouch=Semicolon\ncar.lights=Semicolon\nfoot.hit=7\ncar.hit=8\nfoot.aim=I\ncar.brake=ArrowDown\n\
            car.gas=MouseRight\nboth.driving=T\nfoot.use=\ncar.out=\nboth.camup=\nboth.down=1\ncar.shoot=B";
        let hints = |car, rows| prompts(text, false, car, rows).into_iter().map(|(word, key)| format!("{word} {key}")).collect::<Vec<_>>().join(", ");
        assert_eq!(hints(false, US), "a X, b ;, x 7, lb Tab, rb Q, view V, menu Esc, ls Shift, rs Z, lt I, rt Left mouse, down 1");
        assert_eq!(hints(true, GERMAN), "a X, b \u{d6}, x 8, lb Tab, rb B, view V, menu Esc, ls Shift, rs Y, lt Down, rt Right mouse, down 1");
        let foot = with(text, false, true, GERMAN, |own| own.of_buttons(false, "old".into()));
        let of = |button| foot.iter().find(|k| k.0 == button).unwrap().1.as_str();
        assert_eq!((of("A"), of("B"), of("X"), of("Y")), ("Mouse button 4, X, Return", "\u{d6}, Delete", "7", "no key"));
        assert_eq!((of("LT"), of("RT"), of("D-pad")), ("I", "Left mouse button, O", "Arrow up, 1, +2"));
        assert_eq!(of("In a car"), "T: RMB gas, \u{2193} brake");
        assert_eq!(with(text, false, true, US, |own| own.for_guide(true)), "X\t;\t8\t\u{2013}\tTab\tB\t\u{2193}\tRMB");
        assert_eq!(with(text, false, false, US, |own| own.for_guide(true)), "X\t;\t8\t\u{2013}\tTab\tB\t\u{2193}\t\u{2013}");
        let on = Driving { own: Some(true), ..Driving::default() };
        assert_eq!(with(text, false, true, US, |own| own.driving(&on)), [
            "Driving keys: right mouse button gas, arrow down brake, X handbrake, B shoots",
            "T brings the walking keys back"
        ]);
        assert_eq!(with(text, false, true, US, |own| own.getting_in()), [
            "In a car press T: right mouse button is gas, arrow down brakes, X is the handbrake",
            "Without T left mouse button or O is gas, I brakes"
        ]);
        let run = |text| with(text, false, true, US, |own| own.of_buttons(false, String::new())).into_iter().find(|k| k.0 == "LS").unwrap().1;
        assert_eq!([run("foot.jump=X"), run("foot.run=LeftShift"), run("foot.run=B,RightShift")], ["Shift", "Left Shift", "B, right Shift"]);
        assert_eq!(run("foot.run=LeftShift,RightControl,PageDown,Insert"), "Left Shift, +3");
        // With the mouse only: what shoots from a car is on the shoulder button, and the left mouse button is.
        assert_eq!(with("car.shoot=Mouse5", false, true, US, |own| own.for_guide(true)), "Space\tC\tR\tF\tTab\tM5\tS\tW");
        // The notices only have the letters of English.
        assert_eq!(with("car.gas=Semicolon", false, true, GERMAN, |own| own.getting_in())[0], "In a car press G: US ; is gas, S brakes, Space is the handbrake");
        // Without a key for the driving keys nobody is told to press one.
        assert_eq!(with("both.driving=", false, true, US, |own| own.getting_in()), ["", ""]);
        assert_eq!(with("both.driving=\ncar.out=", false, true, US, |own| own.driving(&on))[1], "");
        let mut by_themselves = Driving::default();
        (0..200).for_each(|n| by_themselves.sit(crate::seat::Look::Wheel(Some(3)), n * 8_000));
        assert_eq!(with("both.driving=", false, true, US, |own| own.driving(&by_themselves))[1], "They go on and off by themselves");
        assert_eq!(with("both.driving=1", false, true, US, |own| own.driving(&by_themselves))[1], "They go on and off by themselves, and 1 switches them by hand");
    }

    /// On foot and at the wheel the same button may be on two keys. The game asks again when these change places.
    #[test]
    fn a_hint_shows_the_key_that_counts_now() {
        for (text, word, foot, car) in [
            ("foot.jump=X", "a", Some("X"), Some("Space")),
            ("foot.jump=X\ncar.handbrake=", "a", Some("X"), Some("Return")),
            // A key of the keyboard before one of the mouse, whichever comes first, and the other way round where the mouse shoots.
            ("foot.jump=Mouse4,X\ncar.handbrake=Mouse5", "a", Some("X"), Some("Return")),
            ("foot.aim=I,Mouse4\ncar.brake=Mouse4,I\nboth.camup=", "lt", Some("M4"), Some("I")),
            ("foot.shoot=Mouse4\ncar.gas=Mouse4", "rt", Some("M4"), Some("M4")),
            ("foot.shoot=N\ncar.gas=ArrowUp", "rt", Some("N"), Some("Up")),
            ("foot.use=", "y", None, Some("F")),
            ("foot.behind=Mouse5\ncar.behind=MouseMiddle", "rs", Some("M5"), Some("Middle mouse")),
            ("foot.cover=WheelUp\nfoot.wheel=WheelDown", "rb", Some("Wheel up"), Some("Q")),
            ("foot.cover=WheelUp\ncar.wheel=WheelDown", "lb", Some("Tab"), Some("Wheel down")),
            ("foot.cover=WheelUp,NumMultiply,Num7\ncar.shoot=Num7,NumMultiply", "rb", Some("Num*"), Some("Num7")),
            ("both.pause=1", "menu", Some("1"), Some("1")),
            ("both.map=F13", "view", Some("F13"), Some("F13")),
            // The picture of a direction is right as long as its arrow key does it.
            ("both.phone=1,ArrowUp", "up", None, None),
            ("both.phone=1", "up", Some("1"), Some("1")),
            ("both.dleft=ArrowRight\nboth.dright=ArrowLeft", "left", Some("Right"), Some("Right")),
            ("both.dleft=ArrowRight\nboth.dright=ArrowLeft", "right", Some("Left"), Some("Left")),
            ("both.down=\ncar.brake=ArrowDown", "down", None, None),
        ] {
            let key = |car| prompts(text, false, car, US).into_iter().find(|k| k.0 == word).map(|k| k.1);
            assert_eq!([key(false).as_deref(), key(true).as_deref()], [foot, car], "{text}: {word}");
        }
        // Without the mouse nobody is told to use it.
        assert_eq!(with("foot.jump=Mouse4", false, false, US, |own| own.for_prompts(false)).iter().map(|k| k.1.as_str()).collect::<Vec<_>>().join(" "), "Return C R F Tab Q V Esc Shift Z U O");
    }

    /// A thread of the title's asks for the hints.
    #[test]
    fn each_key_of_the_keyboard_is_looked_for_once() {
        let asked = std::cell::Cell::new(0);
        let count = |vk| {
            asked.set(asked.get() + 1);
            at(FRENCH)(vk)
        };
        let bindings = Bindings::parse("foot.jump=1\nfoot.hit=Slash\nfoot.use=N").0;
        let own = Labels { bindings: &bindings, classic: false, mouse: true, scan_code: &count, sign: &|_| None, all: OnceCell::new() };
        assert!([false, true].iter().all(|&car| own.for_prompts(car).len() == 12));
        assert_eq!(asked.get(), 26 + 10 + SIGNS.len());
    }

    /// No key is called by another key's name.
    #[test]
    fn a_sign_without_a_capital_of_its_own_stays_itself() {
        let named = [('\u{f6}', '\u{d6}'), ('\u{e9}', '\u{c9}'), ('\u{436}', '\u{416}'), ('\u{df}', '\u{df}'), ('\u{131}', '\u{131}'), ('\u{149}', '\u{149}'), ('-', '-'), ('\u{b4}', '\u{b4}')];
        for (sign, name) in named {
            assert_eq!(capital(sign), name, "{sign}");
        }
        let sharp_s = |vk| (vk == 0xBD).then(|| capital('\u{df}'));
        let bindings = Bindings::parse("foot.jump=Minus").0;
        let own = Labels { bindings: &bindings, classic: false, mouse: true, scan_code: &at(GERMAN), sign: &sharp_s, all: OnceCell::new() };
        assert_eq!(own.of_buttons(true, String::new())[0].1, "\u{df}, Return");
    }

    /// Whatever is put on whatever, a line has room on the page Controls and nothing breaks.
    #[test]
    fn every_name_has_room() {
        let names = ["LeftShift,RightControl,RightAlt,PageDown", "MouseMiddle,Mouse5,WheelDown", "Delete", "NumMultiply,F19", "CapsLock,IntlBackslash", ""];
        for names in names {
            let text: String = ACTIONS.iter().map(|a| format!("{}={names}\n", a.0)).collect();
            for (rows, seat) in [(US, true), (OTHER, false)] {
                for (button, keys) in with(&text, true, true, rows, |own| own.of_buttons(seat, String::new())) {
                    assert!((1..=ROOM).contains(&keys.chars().count()), "{button}: {keys}");
                }
                assert_eq!(with(&text, true, true, rows, |own| own.for_guide(true)).split('\t').count(), 8);
                with(&text, true, true, rows, |own| (own.getting_in(), own.driving(&Driving::default())));
                for car in [false, true] {
                    prompts(&text, true, car, rows);
                }
            }
        }
    }
}
