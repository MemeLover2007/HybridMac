// SPDX-License-Identifier: GPL-3.0-or-later
//! mac: a player's own settings for each kind of controller (`WINMAC_PAD_SETTINGS`, a text file that HybridMac's window
//! writes): which button does what, on foot and in a car, where the sticks rest and how far they go, how strong rumble and
//! triggers are, and the light.
//!
//! They count between a controller's reading and everything that is done with it for the title ([`super::State::poll`]).
//! The settings menu (F10) and the chord for first person come before that and always go by the buttons themselves, so
//! nobody can lock themselves out. A controller of a kind nobody has changed anything for goes through untouched.
//!
//! A button keeps what it does from the moment it is pressed until it is let go: neither a change of the settings nor
//! getting into a car makes a held button press something else, and nothing stays pressed.
//!
//! The file has a line for each thing that is not as it comes: `dualsense.both.R1=RT`, `dualsense.vibration=80`. It may
//! change while the title runs: a thread of its own looks once a second, the input's poll only sees that there is
//! something new.
//!
//! [`pad_prompts`] says for the title's own hints which button of which controller presses what right now.
#![cfg_attr(not(windows), allow(dead_code))]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use super::mac::dead_zone;
use super::{
    A, B, DOWN, KeyState, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PADS, PadState, RIGHT, RIGHT_SHOULDER, RIGHT_STICK, UP, VIEW, X, Y, lock,
};
use crate::seat::{Keeper, Place};

/// What macOS says a controller is. Each kind has its own settings and its own signs on the buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    DualSense,
    DualShock4,
    Xbox,
    Nintendo,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::DualSense, Kind::DualShock4, Kind::Xbox, Kind::Nintendo, Kind::Other];
    const WORDS: [&str; 5] = ["dualsense", "dualshock4", "xbox", "nintendo", "other"];

    pub fn word(self) -> &'static str {
        Self::WORDS[self as usize]
    }

    /// As the bridge counts them (`ds_kind` in tools/macos/dualsense.m), from 1; 0: it does not say.
    pub(super) fn from_number(number: u32) -> Option<Kind> {
        Self::ALL.get((number as usize).checked_sub(1)?).copied()
    }

    /// Of the controllers in Wine's list of them (device paths, as `controller::Listed::from_paths` has them): the kind
    /// that all of them are.
    pub(super) fn from_paths(list: &[u16]) -> Option<Kind> {
        let kinds = list.split(|&c| c == 0).filter(|p| !p.is_empty()).map(|path| {
            let path = String::from_utf16_lossy(path).to_ascii_uppercase();
            let is = |ids: &[&str]| ids.iter().any(|id| path.contains(id));
            if is(&["VID_054C&PID_0CE6", "VID_054C&PID_0DF2"]) {
                Kind::DualSense
            } else if is(&["VID_054C&PID_05C4", "VID_054C&PID_09CC", "VID_054C&PID_0BA0"]) {
                Kind::DualShock4
            } else if is(&["VID_045E&"]) {
                Kind::Xbox
            } else if is(&["VID_057E&"]) {
                Kind::Nintendo
            } else {
                Kind::Other
            }
        });
        let mut kinds: Vec<_> = kinds.collect();
        kinds.dedup();
        if let [kind] = kinds[..] { Some(kind) } else { None }
    }

    /// Whether a controller of this kind can have it at all.
    fn has(self, input: Input) -> bool {
        input != Input::Touchpad || matches!(self, Kind::DualSense | Kind::DualShock4)
    }
}

/// A button of the controller, by its place: `South` is the lowest of the four, whatever is printed on it. `Create` is the
/// small one on the left (View, Share, minus), `Options` the one on the right (Menu, plus).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    South,
    East,
    West,
    North,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
    Up,
    Down,
    Left,
    Right,
    Create,
    Options,
    Touchpad,
    Share,
    Paddle1,
    Paddle2,
    Paddle3,
    Paddle4,
}

const INPUTS: usize = 22;

impl Input {
    pub const ALL: [Input; INPUTS] = {
        use Input::*;
        [
            South, East, West, North, L1, R1, L2, R2, L3, R3, Up, Down, Left, Right, Create, Options, Touchpad, Share, Paddle1, Paddle2,
            Paddle3, Paddle4,
        ]
    };
    /// The names in the file. The window has the same (tools/starter/kern/controller.py, `KNOEPFE`), and a test compares them.
    const WORDS: [&str; INPUTS] = [
        "South", "East", "West", "North", "L1", "R1", "L2", "R2", "L3", "R3", "Up", "Down", "Left", "Right", "Create", "Options", "Touchpad",
        "Share", "Paddle1", "Paddle2", "Paddle3", "Paddle4",
    ];

    pub fn word(self) -> &'static str {
        Self::WORDS[self as usize]
    }
}

/// The title's buttons: the name in the file, the one [`pad_prompts`] has, and the bit in a pad's state. The two triggers
/// have none.
const BUTTONS: [(&str, &str, u32); 16] = [
    ("A", "a", A),
    ("B", "b", B),
    ("X", "x", X),
    ("Y", "y", Y),
    ("LB", "lb", LEFT_SHOULDER),
    ("RB", "rb", RIGHT_SHOULDER),
    ("LT", "lt", 0),
    ("RT", "rt", 0),
    ("LS", "ls", LEFT_STICK),
    ("RS", "rs", RIGHT_STICK),
    ("Up", "up", UP),
    ("Down", "down", DOWN),
    ("Left", "left", LEFT),
    ("Right", "right", RIGHT),
    ("View", "view", VIEW),
    ("Menu", "menu", MENU),
];
const LT: u8 = 6;
const RT: u8 = 7;
/// Every bit of [`BUTTONS`].
const KNOWN: u32 = {
    let (mut all, mut i) = (0, 0);
    while i < BUTTONS.len() {
        all |= BUTTONS[i].2;
        i += 1;
    }
    all
};

/// For each [`Input`] what it does: a place in [`BUTTONS`], or [`NOTHING`].
type Map = [u8; INPUTS];
const NOTHING: u8 = u8::MAX;
/// As it comes: every button the one in the same place, a touchpad's click View.
const FACTORY: Map = [0, 1, 2, 3, 4, 5, LT, RT, 8, 9, 10, 11, 12, 13, 14, 15, 14, NOTHING, NOTHING, NOTHING, NOTHING, NOTHING];

/// Where the player is, for the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum At {
    #[default]
    Foot,
    Car,
    /// In a menu of the title's, or on its map: neither what is for walking counts there nor what is for driving.
    Menu,
}

impl At {
    /// The same answer that switches the driving keys (`super::Driving`).
    pub(super) fn of(seat: &Keeper) -> At {
        match seat.place() {
            _ if seat.menu() => At::Menu,
            Place::Wheel => At::Car,
            _ => At::Foot,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Light {
    /// As it is without the settings.
    #[default]
    Auto,
    Off,
    Colour([f32; 3]),
}

/// What is set for one kind of controller.
#[derive(Clone, Debug, PartialEq)]
struct Own {
    /// What a button does everywhere, on foot, and in a car; `None`: nothing is said.
    buttons: [[Option<u8>; INPUTS]; 3],
    swap: bool,
    invert: bool,
    /// Each stick's dead zone; `None`: the one for all controllers (`WINMAC_STICK_DEADZONE`).
    dead: [Option<f32>; 2],
    /// Where the axes rest (left x and y, right x and y), and how far each stick goes.
    rest: [f32; 4],
    reach: [f32; 2],
    out: Out,
}

/// What goes to a controller of one kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Out {
    /// Shares of what the title wants: its rumble, and the triggers' own.
    pub(super) vibration: f32,
    pub(super) buzz: f32,
    /// How strong the resistance is that a DualSense's triggers have while the game wants one (`super::triggers`). None of
    /// it is there all the time.
    pub(super) resist: [f32; 2],
    pub(super) light: Light,
    /// The switches for all of the rumble, and for all that the triggers do. What is set above stays as it is.
    pub(super) rumbles: bool,
    pub(super) triggers: bool,
}

/// How strong a DualSense's triggers are as they come, in percent of what the title says. The starter reads the same file
/// (`controller.py`): the numbers stand there and nowhere else.
const TRIGGERS: &str = include_str!("../../../../tools/starter/kern/trigger.json");
pub(super) const RESIST: f32 = share_in(TRIGGERS, "\"resist\":");
pub(super) const BUZZ: f32 = share_in(TRIGGERS, "\"buzz\":");

/// The share after `name` in `text`. Without one, or with one over 100, nothing is built.
pub(super) const fn share_in(text: &str, name: &str) -> f32 {
    let (text, name) = (text.as_bytes(), name.as_bytes());
    let (mut at, mut same) = (0, 0);
    while same < name.len() {
        same = if text[at] == name[same] { same + 1 } else { 0 };
        at += 1;
    }
    while !text[at].is_ascii_digit() {
        at += 1;
    }
    let mut percent = 0;
    while text[at].is_ascii_digit() {
        percent = percent * 10 + (text[at] - b'0') as u32;
        at += 1;
    }
    assert!(percent <= 100);
    percent as f32 / 100.0
}

impl Default for Out {
    fn default() -> Self {
        Out { vibration: 1.0, buzz: BUZZ, resist: [RESIST; 2], light: Light::Auto, rumbles: true, triggers: true }
    }
}

impl Out {
    /// With nothing left of what is switched off.
    fn switched(mut self) -> Out {
        if !self.rumbles {
            self.vibration = 0.0;
        }
        if !self.triggers {
            (self.buzz, self.resist) = (0.0, [0.0; 2]);
        }
        self
    }

    /// Low and high frequency, left and right trigger, as the player wants them.
    pub(super) fn rumble(&self, [low, high, left, right]: [f32; 4]) -> [f32; 4] {
        if (self.vibration, self.buzz) == (1.0, 1.0) {
            return [low, high, left, right];
        }
        [low * self.vibration, high * self.vibration, left * self.buzz, right * self.buzz]
    }
}

impl Default for Own {
    fn default() -> Self {
        Own {
            buttons: [[None; INPUTS]; 3],
            swap: false,
            invert: false,
            dead: [None; 2],
            rest: [0.0; 4],
            reach: [1.0; 2],
            out: Out::default(),
        }
    }
}

impl Own {
    fn map(&self, at: At) -> Map {
        let [both, foot, car] = &self.buttons;
        std::array::from_fn(|i| {
            let here = match at {
                At::Foot => foot[i],
                At::Car => car[i],
                At::Menu => None,
            };
            here.or(both[i]).unwrap_or(FACTORY[i])
        })
    }

    /// Takes one `key=value` of this kind. `None`: it means nothing.
    fn set(&mut self, key: &str, value: &str) -> Option<()> {
        let number = |text: &str, from: f32, to: f32| text.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(from, to));
        let share = || number(value, 0.0, 100.0).map(|v| v / 100.0);
        let yes = || match value {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        };
        match key.split_once('.') {
            Some((place @ ("both" | "foot" | "car"), button)) => {
                let input = Input::WORDS.iter().position(|w| *w == button)?;
                let does = match value {
                    "" => NOTHING,
                    _ => BUTTONS.iter().position(|b| b.0 == value)? as u8,
                };
                self.buttons[["both", "foot", "car"].iter().position(|p| *p == place)?][input] = Some(does);
            }
            Some(("dead", side)) => self.dead[left_or_right(side)?] = if value.is_empty() { None } else { Some(number(value, 0.0, 0.4)?) },
            Some(("resist", side)) => self.out.resist[left_or_right(side)?] = share()?,
            Some(_) => return None,
            None => match key {
                "swap" => self.swap = yes()?,
                "invert" => self.invert = yes()?,
                "rest" => self.rest = numbers(value, |v| number(v, -0.3, 0.3))?,
                "reach" => self.reach = numbers(value, |v| number(v, 0.5, 1.0))?,
                "vibration" => self.out.vibration = share()?,
                "buzz" => self.out.buzz = share()?,
                "rumble" => self.out.rumbles = yes()?,
                "trigger" => self.out.triggers = yes()?,
                "light" => {
                    self.out.light = match value {
                        "auto" => Light::Auto,
                        "off" => Light::Off,
                        _ => Light::Colour(colour(value)?),
                    }
                }
                _ => return None,
            },
        }
        Some(())
    }

    /// The sticks are to be worked out anew from what the controller says.
    fn calibrated(&self) -> bool {
        self.dead != [None; 2] || self.rest != [0.0; 4] || self.reach != [1.0; 2]
    }

    /// `pad`'s sticks. `raw`: before the dead zone of all controllers, `zone`.
    fn sticks(&self, raw: &PadState, mut pad: PadState, zone: f32) -> PadState {
        if self.calibrated() {
            let stick = |side: usize, x: f32, y: f32| {
                let axis = |v: f32, rest: f32| {
                    let from_rest = v - rest;
                    (from_rest / (if from_rest < 0.0 { 1.0 + rest } else { 1.0 - rest }) / self.reach[side]).clamp(-1.0, 1.0)
                };
                let (x, y) = (axis(x, self.rest[2 * side]), axis(y, self.rest[2 * side + 1]));
                // Without one the corners stay corners, as `super::mac::Mac::dead_zones` has it.
                let zone = self.dead[side].unwrap_or(zone);
                if zone > 0.0 { dead_zone(x, y, zone) } else { (x, y) }
            };
            (pad.left_x, pad.left_y) = stick(0, raw.left_x, raw.left_y);
            (pad.right_x, pad.right_y) = stick(1, raw.right_x, raw.right_y);
        }
        if self.swap {
            (pad.left_x, pad.left_y, pad.right_x, pad.right_y) = (pad.right_x, pad.right_y, pad.left_x, pad.left_y);
        }
        if self.invert {
            pad.right_y = -pad.right_y;
        }
        pad
    }
}

fn left_or_right(side: &str) -> Option<usize> {
    ["left", "right"].iter().position(|s| *s == side)
}

fn numbers<const N: usize>(value: &str, number: impl Fn(&str) -> Option<f32>) -> Option<[f32; N]> {
    let all: Option<Vec<f32>> = value.split(',').map(number).collect();
    all?.try_into().ok()
}

/// `#RRGGBB`
fn colour(value: &str) -> Option<[f32; 3]> {
    let digits = value.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let all = u32::from_str_radix(digits, 16).ok()?;
    Some([16, 8, 0].map(|shift| ((all >> shift) & 0xFF) as f32 / 255.0))
}

/// The settings of every kind, and what they make of the buttons.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Settings {
    kinds: [Own; 5],
    maps: [[Map; 3]; 5],
}

impl Default for Settings {
    fn default() -> Self {
        Settings::of(Default::default())
    }
}

impl Settings {
    fn of(kinds: [Own; 5]) -> Self {
        let maps = std::array::from_fn(|kind: usize| [At::Foot, At::Car, At::Menu].map(|at| kinds[kind].map(at)));
        Settings { kinds, maps }
    }

    /// The file's `text`, and what in it means nothing.
    fn parse(text: &str) -> (Self, Vec<String>) {
        let mut kinds: [Own; 5] = Default::default();
        let mut strange = Vec::new();
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let known = line.split_once('=').and_then(|(name, value)| {
                let (kind, key) = name.trim().split_once('.')?;
                kinds[Kind::WORDS.iter().position(|w| *w == kind)?].set(key, value.trim())
            });
            if known.is_none() {
                // A line of a broken file may be anything of any length.
                strange.push(line.chars().filter(|c| !c.is_control()).take(40).collect());
            }
        }
        (Settings::of(kinds), strange)
    }

    /// Whether nothing at all is set.
    fn plain(&self) -> bool {
        self.kinds.iter().all(|k| *k == Own::default())
    }

    /// Whether a button that the title's pad has no place for does something.
    fn extras(&self) -> bool {
        self.maps.iter().flatten().any(|map| map[Input::Share as usize..].iter().any(|&does| does != NOTHING))
    }

    fn line(&self) -> String {
        let kinds = Kind::ALL.iter().filter(|&&k| self.kinds[k as usize] != Own::default());
        let kinds: Vec<_> = kinds
            .map(|&kind| {
                let own = &self.kinds[kind as usize];
                let out = own.out.switched();
                let buttons = (0..INPUTS).filter(|&i| self.maps[kind as usize].iter().any(|map| map[i] != FACTORY[i])).count();
                format!(
                    "{}: {buttons} buttons of your own, sticks {}, rumble {:.0} %, triggers {:.0} % and {:.0} % hard and {:.0} % buzz, light {}",
                    kind.word(),
                    if own.calibrated() || own.swap || own.invert { "yours" } else { "as they come" },
                    out.vibration * 100.0,
                    out.resist[0] * 100.0,
                    out.resist[1] * 100.0,
                    out.buzz * 100.0,
                    match out.light {
                        Light::Auto => "as it comes",
                        Light::Off => "off",
                        Light::Colour(_) => "yours",
                    }
                )
            })
            .collect();
        if kinds.is_empty() { "as they come".to_owned() } else { kinds.join("; ") }
    }
}

/// What a controller says beside the title's pad.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Extra {
    /// `None`: nobody knows, and it counts as [`Kind::Other`].
    pub(super) kind: Option<Kind>,
    /// Pressed: `CREATE`, `TOUCHPAD`, and from `SHARE` on the ones after it in [`Input`].
    pub(super) more: u32,
}

impl Extra {
    /// The bits of tools/macos/dualsense.m. View in the pad's state is one of these two, or both.
    pub(super) const CREATE: u32 = 1;
    pub(super) const TOUCHPAD: u32 = 2;
    const SHARE: u32 = 4;
    /// The buttons that the title's pad has no place for.
    const NEW: u32 = 31 * Self::SHARE;
}

/// What is pressed, a bit for each [`Input`]; the triggers are not among them.
fn pressed(pad: &PadState, more: u32) -> u32 {
    let mut all = 0;
    for (i, &(_, _, bit)) in BUTTONS.iter().enumerate() {
        if bit != 0 && pad.buttons & bit != 0 {
            all |= 1 << i;
        }
    }
    const CREATE: u32 = 1 << Input::Create as u32;
    if all & CREATE != 0 && more & Extra::TOUCHPAD != 0 {
        // The touchpad's click is View as well. Where nobody says which of the two it is, it is the button.
        all |= 1 << Input::Touchpad as u32;
        if more & Extra::CREATE == 0 {
            all &= !CREATE;
        }
    }
    all | (more & Extra::NEW) / Extra::SHARE << Input::Share as u32
}

/// One slot's buttons.
#[derive(Clone, Copy, Debug)]
struct Slot {
    kind: Option<Kind>,
    /// What each does: as it is now, or for one that is held what it did when it was pressed.
    does: Map,
    down: u32,
    /// Triggers that do what a button does, and are pulled far enough.
    pulled: [bool; 2],
}

impl Default for Slot {
    fn default() -> Self {
        Slot { kind: None, does: FACTORY, down: 0, pulled: [false; 2] }
    }
}

/// A switch that goes on at `on` and off below `off`.
fn over(value: f32, was: bool, on: f32, off: f32) -> bool {
    value >= if was { off } else { on }
}

impl Slot {
    /// `pad` with its buttons and triggers as `map` has them.
    fn turn(&mut self, mut pad: PadState, more: u32, map: &Map) -> PadState {
        let pressed = pressed(&pad, more);
        let pull = [pad.left_trigger, pad.right_trigger];
        let (mut buttons, mut triggers, mut own) = (pad.buttons & !KNOWN, [0.0_f32; 2], false);
        for i in 0..INPUTS {
            let bit = 1 << i;
            let was = self.down & bit != 0;
            if !was {
                self.does[i] = map[i];
            }
            let does = self.does[i];
            own |= does != FACTORY[i];
            let trigger = (Input::L2 as usize..=Input::R2 as usize).contains(&i).then(|| i - Input::L2 as usize);
            let (down, on, value) = match trigger {
                Some(side) => {
                    self.pulled[side] = over(pull[side], self.pulled[side], 0.5, 0.4);
                    (over(pull[side], was, 0.3, 0.2), self.pulled[side], pull[side])
                }
                None => (pressed & bit != 0, pressed & bit != 0, if pressed & bit != 0 { 1.0 } else { 0.0 }),
            };
            self.down = if down { self.down | bit } else { self.down & !bit };
            match does {
                NOTHING => {}
                LT | RT => {
                    let side = usize::from(does - LT);
                    triggers[side] = triggers[side].max(value);
                }
                _ if on => buttons |= BUTTONS[usize::from(does)].2,
                _ => {}
            }
        }
        // As it comes it is the controller's own reading, to the last bit.
        if own {
            (pad.buttons, pad.left_trigger, pad.right_trigger) = (buttons, triggers[0], triggers[1]);
        }
        pad
    }
}

/// What was used last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Used {
    Pad,
    /// Keyboard, mouse or trackpad.
    Keys,
}

/// For the title's own hints: what presses its buttons now.
#[derive(Clone, Debug, PartialEq)]
pub struct PadPrompts {
    /// `None`: nothing was used yet.
    pub used: Option<Used>,
    /// The controller that was used last, or the one that is there. `None`: none is, or nobody knows what it is.
    pub kind: Option<Kind>,
    /// The title's buttons (`a`, `lb`, `up`, `view` and so on), and the button of the controller that presses each where the
    /// player is now. `None`: none does.
    pub buttons: [(&'static str, Option<Input>); 16],
}

impl Default for PadPrompts {
    fn default() -> Self {
        PadPrompts { used: None, kind: None, buttons: presses(&FACTORY, Kind::Other) }
    }
}

/// Of several buttons that do the same the one that does it as it comes, and else the first. For View that is the touchpad
/// where there is one: it is the picture the title's hints have always had for it.
fn presses(map: &Map, kind: Kind) -> [(&'static str, Option<Input>); 16] {
    std::array::from_fn(|button| {
        let does = |i: &Input| usize::from(map[*i as usize]) == button && kind.has(*i);
        let touchpad = Some(Input::Touchpad).filter(|i| BUTTONS[button].2 == VIEW && does(i));
        let own = touchpad.or(Some(Input::ALL[button]).filter(does));
        (BUTTONS[button].1, own.or_else(|| Input::ALL.into_iter().find(does)))
    })
}

static PROMPTS: LazyLock<Mutex<PadPrompts>> = LazyLock::new(Mutex::default);
static PROMPTS_EDITION: AtomicU32 = AtomicU32::new(0);

/// What presses the title's buttons now. Any thread may ask: it waits for a copy at most.
pub fn pad_prompts() -> PadPrompts {
    lock(&PROMPTS).clone()
}

/// Goes up whenever [`pad_prompts`] says something else than before. Costs one load.
pub fn pad_prompts_edition() -> u32 {
    PROMPTS_EDITION.load(Ordering::Acquire)
}

/// Which of controller and keyboard was used last. Used is what goes down, or a stick that goes a good way: what is held
/// says nothing new, nor does the noise of a stick, and a mouse has to be moved for a moment and not only be bumped.
#[derive(Debug, Default)]
struct Last {
    used: Option<Used>,
    slot: Option<usize>,
    pads: [u32; PADS],
    keys: Vec<u8>,
    mouse: u32,
    /// Since when (µs) the mouse moves the camera.
    moves: Option<u64>,
}

impl Last {
    const MOVES: u64 = 100_000;

    fn step(&mut self, pads: &[Option<PadState>; PADS], more: [u32; PADS], keys: &[KeyState], mouse: &PadState, now: u64) {
        let mut pad = false;
        for (slot, now) in pads.iter().enumerate() {
            let was = self.pads[slot];
            let on = |bit: u32, value: f32, on: f32, off: f32| if over(value, was & 1 << bit != 0, on, off) { 1 << bit } else { 0 };
            let is = now.map_or(0, |p| {
                pressed(&p, more[slot])
                    | on(24, p.left_trigger, 0.5, 0.3)
                    | on(25, p.right_trigger, 0.5, 0.3)
                    | on(26, p.left_x.hypot(p.left_y), 0.6, 0.4)
                    | on(27, p.right_x.hypot(p.right_y), 0.6, 0.4)
            });
            if is & !was != 0 {
                pad = true;
                self.slot = Some(slot);
            }
            self.pads[slot] = is;
        }
        let mut typed = keys.iter().any(|k| !self.keys.contains(&k.virtual_key));
        self.keys = keys.iter().map(|k| k.virtual_key).collect();
        let clicks = mouse.buttons | u32::from(mouse.left_trigger > 0.0) << 30 | u32::from(mouse.right_trigger > 0.0) << 31;
        typed |= clicks & !self.mouse != 0;
        self.mouse = clicks;
        self.moves = (mouse.right_x.hypot(mouse.right_y) >= 0.3).then(|| self.moves.unwrap_or(now));
        typed |= self.moves.is_some_and(|since| now.saturating_sub(since) >= Self::MOVES);
        self.used = match (pad, typed) {
            (true, false) => Some(Used::Pad),
            (false, true) => Some(Used::Keys),
            (true, true) => self.used.or(Some(Used::Pad)),
            (false, false) => self.used,
        };
    }
}

/// The host slots' controllers with the player's settings: `super::State`'s.
#[derive(Default)]
pub(super) struct PadMap {
    settings: Arc<Settings>,
    edition: u32,
    extra: [Extra; PADS],
    /// Buttons the title's pad has no place for, held on from the settings menu: nothing until they are let go.
    held_on: [u32; PADS],
    slots: [Slot; PADS],
    at: At,
    last: Last,
    prompts: PadPrompts,
}

impl PadMap {
    /// Before each poll. `taken`: the settings menu has the input.
    pub(super) fn look(&mut self, extra: [Extra; PADS], taken: bool) {
        let edition = settings_edition();
        if edition != self.edition {
            self.edition = edition;
            self.settings = settings();
        }
        for (slot, extra) in extra.into_iter().enumerate() {
            let held_on = &mut self.held_on[slot];
            *held_on = if taken { u32::MAX } else { *held_on & extra.more } & Extra::NEW;
            self.extra[slot] = Extra { more: extra.more & !*held_on, ..extra };
        }
    }

    /// Which of the title's triggers L2 and R2 of the controller in slot 0 are where the player is now: 0 left, 1 right.
    pub(super) fn pulls(&self) -> [Option<usize>; 2] {
        let map = &self.settings.maps[self.extra[0].kind.unwrap_or(Kind::Other) as usize][self.at as usize];
        [Input::L2, Input::R2].map(|input| [LT, RT].iter().position(|&trigger| trigger == map[input as usize]))
    }

    /// Whether a button that the title's pad has no place for is pressed and does something: a sign of life.
    pub(super) fn pressed(&self, slot: usize) -> bool {
        let Extra { kind, more } = self.extra[slot];
        more & Extra::NEW != 0 && self.settings.maps[kind.unwrap_or(Kind::Other) as usize].iter().any(|map| {
            let pressed = pressed(&PadState::default(), more);
            (0..INPUTS).any(|i| pressed & 1 << i != 0 && map[i] != NOTHING)
        })
    }

    /// `pads`, which have been through the dead zone of all controllers (`zone`), with the settings; `raw`: before it.
    pub(super) fn apply(&mut self, raw: &[Option<PadState>; PADS], pads: &mut [Option<PadState>; PADS], zone: f32, at: At) {
        self.at = at;
        for (slot, pad) in pads.iter_mut().enumerate() {
            let state = &mut self.slots[slot];
            let (Some(pad), Some(raw)) = (pad.as_mut(), &raw[slot]) else {
                *state = Slot::default();
                continue;
            };
            let Extra { kind, more } = self.extra[slot];
            let kind = kind.unwrap_or(Kind::Other);
            if state.kind != Some(kind) {
                *state = Slot { kind: Some(kind), ..Slot::default() };
            }
            *pad = self.settings.kinds[kind as usize].sticks(raw, *pad, zone);
            *pad = state.turn(*pad, more, &self.settings.maps[kind as usize][at as usize]);
        }
    }

    /// What was used last, and for which kind of controller the title's hints are.
    pub(super) fn used(&self) -> (Option<Used>, Option<Kind>) {
        (self.prompts.used, self.prompts.kind)
    }

    /// After [`PadMap::apply`], for the title's hints. `raw`: what the controllers themselves say; `there`: the slots with
    /// one.
    pub(super) fn told(&mut self, raw: &[Option<PadState>; PADS], there: [bool; PADS], keys: &[KeyState], mouse: &PadState, now: u64) {
        self.last.step(raw, self.extra.map(|e| e.more), keys, mouse, now);
        let slot = self.last.slot.filter(|&s| there[s]).or_else(|| there.iter().position(|&t| t));
        let kind = slot.and_then(|slot| self.extra[slot].kind);
        let map = slot.map_or(&FACTORY, |_| &self.settings.maps[kind.unwrap_or(Kind::Other) as usize][self.at as usize]);
        let new = PadPrompts { used: self.last.used, kind, buttons: presses(map, kind.unwrap_or(Kind::Other)) };
        if new != self.prompts {
            if new.used != self.prompts.used || new.kind != self.prompts.kind {
                tracing::debug!(used = ?new.used, kind = ?new.kind, "input: for the game's hints");
            }
            self.prompts = new.clone();
            *lock(&PROMPTS) = new;
            PROMPTS_EDITION.fetch_add(1, Ordering::Release);
        }
    }

    /// Whether the title's A, B, X, Y, LB, RB, LT and RT are where the legend in the picture has them (`super::guide`).
    pub(super) fn as_printed(&self) -> bool {
        self.prompts.buttons.iter().zip(Input::ALL).take(8).all(|(button, place)| button.1 == Some(place))
    }

    #[cfg(test)]
    fn with(text: &str) -> PadMap {
        let (settings, strange) = Settings::parse(text);
        assert_eq!(strange, [""; 0]);
        PadMap { settings: Arc::new(settings), edition: settings_edition(), ..PadMap::default() }
    }
}

/// One more with every change of the settings.
static EDITION: AtomicU32 = AtomicU32::new(0);
static NOW: LazyLock<Mutex<Arc<Settings>>> = LazyLock::new(|| {
    let path = std::env::var_os("WINMAC_PAD_SETTINGS").filter(|p| !p.is_empty());
    let Some(mut file) = path.map(|p| File::new(Path::new(&p))) else {
        return Mutex::default();
    };
    let first = file.news().unwrap_or_default();
    EDITION.fetch_add(u32::from(!first.plain()), Ordering::Release);
    let look = move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if let Some(new) = file.news() {
                *lock(&NOW) = new;
                EDITION.fetch_add(1, Ordering::Release);
            }
        }
    };
    if let Err(error) = std::thread::Builder::new().name("pad settings".into()).spawn(look) {
        tracing::warn!(%error, "WINMAC_PAD_SETTINGS: no thread; a change counts from the next start on");
    }
    Mutex::new(first)
});

pub(super) fn settings_edition() -> u32 {
    EDITION.load(Ordering::Acquire)
}

/// The settings now. The first call reads the file.
pub(super) fn settings() -> Arc<Settings> {
    lock(&NOW).clone()
}

/// What goes to a controller of this kind.
pub(super) fn out(kind: Option<Kind>) -> Out {
    settings().kinds[kind.unwrap_or(Kind::Other) as usize].out.switched()
}

/// Whether anything is set, and whether a button does something that the title's pad has no place for.
pub(super) fn in_use() -> [bool; 2] {
    if settings_edition() == 0 {
        return [false; 2];
    }
    let settings = settings();
    [!settings.plain(), settings.extras()]
}

/// The file, and what was last seen of it.
struct File {
    path: PathBuf,
    seen: Option<(Option<SystemTime>, u64)>,
    last: Arc<Settings>,
}

impl File {
    const LONGEST: u64 = 64 << 10;

    fn new(path: &Path) -> Self {
        File { path: path.to_owned(), seen: None, last: Arc::default() }
    }

    /// Other settings than the last time; reads only when the file is another one. Without the file, or with one that is
    /// none, everything is as it comes.
    fn news(&mut self) -> Option<Arc<Settings>> {
        let seen = std::fs::metadata(&self.path).ok().filter(|m| m.is_file()).map(|m| (m.modified().ok(), m.len()));
        if seen == self.seen {
            return None;
        }
        self.seen = seen;
        let new = Arc::new(if seen.is_some() { self.read() } else { Settings::default() });
        if new == self.last {
            return None;
        }
        self.last = new.clone();
        tracing::info!("controller settings: {}", new.line());
        Some(new)
    }

    fn read(&self) -> Settings {
        let mut bytes = Vec::new();
        let read = std::fs::File::open(&self.path).and_then(|f| f.take(Self::LONGEST + 1).read_to_end(&mut bytes));
        let text = match read {
            Err(error) => Err(error.to_string()),
            Ok(_) if bytes.len() as u64 > Self::LONGEST => Err("longer than 64 KB".to_owned()),
            Ok(_) => std::str::from_utf8(&bytes).map_err(|error| error.to_string()),
        };
        match text.map(Settings::parse) {
            Ok((settings, strange)) => {
                if !strange.is_empty() {
                    tracing::warn!(count = strange.len(), "WINMAC_PAD_SETTINGS: not known, left out: {}", strange[..strange.len().min(5)].join(", "));
                }
                settings
            }
            Err(error) => {
                tracing::warn!(error, "WINMAC_PAD_SETTINGS: the file cannot be read, the controller is as it comes");
                Settings::default()
            }
        }
    }
}

#[cfg(test)]
#[path = "gameinput_padmap_tests.rs"]
mod tests;
