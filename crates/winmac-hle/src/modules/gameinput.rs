//! `gameinput.dll`: input devices from the host. Gamepads come from XInput
//! (host slots 0-3); while none is connected, the keyboard drives one
//! stand-in gamepad (`FALLBACK_BUTTONS`); with `WINMAC_ONE_PAD` that one takes
//! them all in. The keyboard is a device of its own too. A poll thread turns
//! host state into readings (a new one per change) and runs device callbacks
//! on connect and disconnect.
#![allow(non_snake_case)]
// Title code calls these through the objects, passing pointers the real API
// would trust.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use super::lock;
use super::xasync::{E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL};
use super::xgameruntime::{HRESULT, S_OK};
use crate::seat::{Keeper, Look, Place};
use crate::{HleExport, HleModule};

// macOS port: input switches of our own (`WINMAC_INPUT_*`), off by default.
#[path = "gameinput_mac.rs"]
mod mac;
// macOS port: when the one pad of `WINMAC_ONE_PAD` is there.
#[path = "gameinput_onepad.rs"]
mod onepad;
// macOS port: the keyboard, mouse and trackpad controls now (the settings menu's Controls page over the launcher's).
#[path = "gameinput_controls.rs"]
pub(crate) mod controls;
// macOS port: the way of the mouse is the angle of the camera (`WINMAC_MOUSE_CURVE`).
#[path = "gameinput_look.rs"]
mod look;
// macOS port: arrow keys that are nothing but a controller's left stick (`WINMAC_PAD_ECHO`).
#[path = "gameinput_echo.rs"]
mod echo;
// macOS port: `WINMAC_KEYS=menu:<key>`, presses at the start screens by state.
#[cfg(any(windows, test))]
#[path = "gameinput_menu.rs"]
mod menu;
// macOS port: artificial controllers for test runs (`WINMAC_PAD_SCRIPT`), and the timed entries of `WINMAC_KEYS`.
#[cfg(any(windows, test))]
#[path = "gameinput_script.rs"]
mod script;
// macOS port: native DualSense via GameController + CoreHaptics (`WINMAC_DUALSENSE=1`).
#[path = "gameinput_dualsense.rs"]
mod dualsense;
#[path = "gameinput_guide.rs"]
mod guide;
// macOS port: keys of one's own (`WINMAC_KEY_BINDINGS`), and what the layer calls them.
#[path = "gameinput_bindings.rs"]
mod bindings;
#[path = "gameinput_labels.rs"]
mod labels;
#[path = "gameinput_view.rs"]
mod view;
#[path = "gameinput_map.rs"]
mod map;
// macOS port: which way host pads take, native or XInput (`WINMAC_CONTROLLER`).
#[path = "gameinput_controller.rs"]
mod controller;
// macOS port: a player's own settings for a controller (`WINMAC_PAD_SETTINGS`), and what presses the title's buttons now.
#[path = "gameinput_padmap.rs"]
mod padmap;
pub use padmap::{Input as PadInput, Kind as PadKind, PadPrompts, Used as LastUsed, pad_prompts, pad_prompts_edition};
// macOS port: what the two triggers of a DualSense do (`WINMAC_DUALSENSE_TRIGGERS`).
#[path = "gameinput_triggers.rs"]
pub mod triggers;

/// A `WINMAC_KEYS` key: a letter, a digit, or `Enter`, `Esc`, `Tab`, `Back`,
/// `Up`, `Down`, `Left`, `Right` (the stand-in pad's table maps them to
/// buttons).
#[cfg(any(windows, test))]
fn virtual_key(name: &str) -> Option<u8> {
    Some(match name.trim() {
        "Enter" => 0x0D,
        "Esc" => 0x1B,
        "Tab" => 0x09,
        "Back" => 0x08,
        "Up" => 0x26,
        "Down" => 0x28,
        "Left" => 0x25,
        "Right" => 0x27,
        // The settings menu's key (`crate::settings`), for a scripted run.
        "F10" => 0x79,
        // First person (`crate::first_person`), for one too.
        "F7" => 0x76,
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => k.as_bytes()[0].to_ascii_uppercase(),
        _ => return None,
    })
}

impl PadState {
    /// Whether anything on the pad is pressed or held off its rest.
    fn pressed(&self) -> bool {
        self.buttons != 0
            || [self.left_trigger, self.right_trigger, self.left_x, self.left_y, self.right_x, self.right_y]
                .iter()
                .any(|v| v.abs() > 0.25)
    }
}

/// The settings menu's share of a poll (`crate::settings`): the actions
/// held on the host's pads and keyboard. While the menu takes the input
/// The title gets pads at rest and no keys (the third value says so).
///
fn menu_input(pads: [Option<PadState>; PADS], keys: Vec<KeyState>, extra: &[padmap::Extra; PADS]) -> ([Option<PadState>; PADS], Vec<KeyState>, bool) {
    if crate::settings::input(&held_for_menu(&pads, &keys, extra)) {
        (pads.map(|p| p.map(|_| PadState::default())), Vec::new(), true)
    } else {
        (pads, keys, false)
    }
}

/// The menu's actions that the keyboard holds, and those of each pad: its last line names the buttons of who pressed something last.
///
/// One thing of a Mac's: F10 is a
/// media key on a Mac's keyboard unless fn is held, so the pad's View and
/// Menu buttons pressed together show and hide the menu too.
fn held_for_menu(pads: &[Option<PadState>; PADS], keys: &[KeyState], extra: &[padmap::Extra; PADS]) -> [(u32, crate::settings::Hand); PADS + 1] {
    use crate::settings::{self as menu, Hand};
    // Virtual keys: F10, the arrows, Enter, Escape, Tab, Page Up, Page Down.
    const KEYS: [(u8, u32); 10] = [
        (0x79, menu::TOGGLE),
        (0x26, menu::UP),
        (0x28, menu::DOWN),
        (0x25, menu::LEFT),
        (0x27, menu::RIGHT),
        (0x0D, menu::CONFIRM),
        (0x1B, menu::BACK),
        (0x09, menu::NEXT_PAGE),
        (0x21, menu::PREV_PAGE),
        (0x22, menu::NEXT_PAGE),
    ];
    const BUTTONS: [(u32, u32); 8] = [
        (UP, menu::UP),
        (DOWN, menu::DOWN),
        (LEFT, menu::LEFT),
        (RIGHT, menu::RIGHT),
        (A, menu::CONFIRM),
        (B, menu::BACK),
        (LEFT_SHOULDER, menu::PREV_PAGE),
        (RIGHT_SHOULDER, menu::NEXT_PAGE),
    ];
    let held = KEYS
        .iter()
        .filter(|(vk, _)| keys.iter().any(|k| k.virtual_key == *vk))
        .fold(0, |all, (_, action)| all | action);
    let mut by = [(held, Hand::Keys); PADS + 1];
    for ((pad, extra), by) in pads.iter().zip(extra).zip(&mut by[1..]) {
        let hand = match extra.kind {
            Some(PadKind::DualSense | PadKind::DualShock4) => Hand::PlayStation,
            Some(PadKind::Xbox) => Hand::Xbox,
            Some(PadKind::Nintendo) => Hand::Nintendo,
            Some(PadKind::Other) | None => Hand::Any,
        };
        *by = (0, hand);
        let Some(pad) = pad else { continue };
        let mut held = BUTTONS.iter().filter(|(bit, _)| pad.buttons & bit != 0).fold(0, |all, (_, action)| all | action);
        // mac: View and Menu together.
        if pad.buttons & (VIEW | MENU) == VIEW | MENU {
            held |= menu::TOGGLE;
        }
        // The left stick as a d-pad.
        for (on, action) in [(pad.left_y > 0.5, menu::UP), (pad.left_y < -0.5, menu::DOWN), (pad.left_x < -0.5, menu::LEFT), (pad.left_x > 0.5, menu::RIGHT)] {
            if on {
                held |= action;
            }
        }
        by.0 = held;
    }
    by
}

/// The documented errors.
pub const DEVICE_DISCONNECTED: HRESULT = 0x838A_0001_u32 as i32;
pub const DEVICE_NOT_FOUND: HRESULT = 0x838A_0002_u32 as i32;
pub const READING_NOT_FOUND: HRESULT = 0x838A_0003_u32 as i32;
pub const REFERENCE_TOO_OLD: HRESULT = 0x838A_0004_u32 as i32;

/// Input kinds (bits) our devices have.
const KEYBOARD_KIND: u32 = 0x10;
const GAMEPAD_KIND: u32 = 0x4_0000;
/// Device status of a connected device: connected, input enabled.
const STATUS_CONNECTED: u32 = 0x3;
const ASYNC_ENUMERATION: u32 = 1;

/// Gamepad buttons; the title maps each bit to one of its pad buttons.
const MENU: u32 = 0x1;
const VIEW: u32 = 0x2;
const A: u32 = 0x4;
const B: u32 = 0x8;
const X: u32 = 0x10;
const Y: u32 = 0x20;
const UP: u32 = 0x40;
const DOWN: u32 = 0x80;
const LEFT: u32 = 0x100;
const RIGHT: u32 = 0x200;
const LEFT_SHOULDER: u32 = 0x400;
const RIGHT_SHOULDER: u32 = 0x800;
const LEFT_STICK: u32 = 0x1000;
const RIGHT_STICK: u32 = 0x2000;

/// Devices: host pad slots, the keyboard's stand-in pad, the keyboard.
const PADS: usize = 4;
const FALLBACK: usize = PADS;
const KEYBOARD: usize = PADS + 1;
const DEVICES: usize = PADS + 2;

/// Readings kept per device for next/previous lookups.
const HISTORY: usize = 256;
const POLL: Duration = Duration::from_millis(8);
fn input_fresh() -> bool {
    #[cfg(windows)]
    return winmac_gpu::input_fresh();
    #[cfg(not(windows))]
    false
}
/// mac: so long the title waits at most for a reading made for it (`Hub::freshen`); it is there after a small part of that.
const PATIENCE: Duration = Duration::from_millis(2);

/// The keyboard's stand-in gamepad (virtual key, button); `docs/macos.md`
/// lists it under Controls.
/// Sticks: W/A/S/D left, I/J/K/L right; triggers Z and C.
const FALLBACK_BUTTONS: [(u8, u32); 14] = [
    (0x1B, MENU), // Esc
    (0x09, VIEW), // Tab
    (0x0D, A),    // Enter
    (0x08, B),    // Backspace
    (b'X', X),
    (b'Y', Y),
    (0x26, UP), // arrows
    (0x28, DOWN),
    (0x25, LEFT),
    (0x27, RIGHT),
    (b'Q', LEFT_SHOULDER),
    (b'E', RIGHT_SHOULDER),
    (b'F', LEFT_STICK),
    (b'H', RIGHT_STICK),
];

/// PC stand-in gamepad layout (`WINMAC_KEYMAP=pc`, set by the launcher). The title only knows buttons, and what a
/// button does is up to the control scheme chosen in the title: these keys do what is said here under its scheme
/// "Default", and `PC_CLASSIC` under "Classic".
/// W/A/S/D move / steer (Left Alt walks), left button = RT, right button = LT, middle button = R3; I/J/K/L still swing
/// the camera, and beside them O = RT and U = LT, so that gas, brake, shooting and aiming need no mouse.
/// Scripted keys (`WINMAC_KEYS`) keep the table above, so run scripts mean what they did.
const PC_BUTTONS: [(u8, u32); 21] = [
    (0x1B, MENU),           // Esc -> Pause
    (b'P', MENU),           // P -> Pause
    (b'V', VIEW),           // V -> Map
    (b'M', VIEW),           // M -> Map
    (0xA0, LEFT_STICK),     // Left Shift -> Sprint / Horn (L3)
    (0xA1, LEFT_STICK),     // Right Shift -> Sprint / Horn (L3)
    (0x20, A),              // Space -> Jump / Handbrake
    (0x0D, A),              // Enter -> Confirm
    (0xA2, B),              // Left Ctrl -> Crouch / Headlights
    (b'C', B),              // C -> Crouch / Headlights
    (0x08, B),              // Backspace -> Cancel
    (b'R', X),              // R -> Hit
    (b'F', Y),              // F -> Enter / Exit vehicle
    (b'E', Y),              // E -> Interact
    (0x09, LEFT_SHOULDER),  // Tab -> Weapon wheel
    (b'Q', RIGHT_SHOULDER), // Q -> Cover
    (b'Z', RIGHT_STICK),    // Z -> Look behind (R3)
    (0x26, UP),             // Arrows -> D-Pad
    (0x28, DOWN),
    (0x25, LEFT),
    (0x27, RIGHT),
];

/// mac: where the title's scheme "Classic" has the same actions on other buttons (F10, Controls page).
const PC_CLASSIC: [(u8, u32); 6] = [
    (0xA0, A), // Shift -> Sprint
    (0xA1, A),
    (0x20, X),          // Space -> Jump
    (0xA2, LEFT_STICK), // Left Ctrl, C -> Crouch
    (b'C', LEFT_STICK),
    (b'R', B), // R -> Hit
];

/// The PC layout's keys and buttons for the title's control scheme, on foot or with the driving keys.
fn pc_buttons(classic: bool, driving: bool) -> impl Iterator<Item = (u8, u32)> {
    let moved: &[(u8, u32)] = match (classic, driving) {
        (false, false) => &[],
        (true, false) => &PC_CLASSIC,
        // In a car E is the horn, as in other games, and not another way out. "Classic" has the handbrake and the horn
        // where "Default" has them, and only the headlights and hitting the other way round.
        (false, true) => &[(b'E', LEFT_STICK)],
        (true, true) => &[(b'E', LEFT_STICK), (0xA2, X), (b'C', X), (b'R', B)],
    };
    PC_BUTTONS.into_iter().map(move |(vk, bit)| (vk, moved.iter().find(|k| k.0 == vk).map_or(bit, |k| k.1)))
}

/// mac: a pad's buttons and the PC layout's keys for them on foot, for the Controls page: the title's own hints only
/// show the buttons, or one key of each. With the letters of this Mac's keyboard. Empty without that layout.
pub(crate) fn button_keys() -> Vec<(&'static str, String)> {
    if !pc_keymap_enabled() {
        return Vec::new();
    }
    let seat = crate::seat::available();
    let keys = keys_of_buttons(controls::classic_scheme(), mouse_plays(), seat, scan_code);
    let own = bindings::current();
    if own.own() { with_labels(&own, |own| own.of_buttons(seat, keys.last().map_or_else(String::new, |k| k.1.clone()))) } else { keys }
}

/// `ask` about keys of one's own, with the words of this Mac's keyboard.
fn with_labels<T>(bindings: &bindings::Bindings, ask: impl FnOnce(&labels::Labels) -> T) -> T {
    ask(&labels::Labels { bindings, classic: controls::classic_scheme(), mouse: mouse_plays(), scan_code: &scan_code, sign: &sign, all: Default::default() })
}

/// What is written on the key `vk`, without Shift: only asked for those with a sign.
fn sign(vk: u8) -> Option<char> {
    #[cfg(windows)]
    return host::sign(vk);
    #[cfg(not(windows))]
    {
        let _ = vk;
        None
    }
}

/// Where the key with this letter lies.
fn scan_code(vk: u8) -> u32 {
    #[cfg(windows)]
    return host::key_state(vk).scan_code;
    #[cfg(not(windows))]
    KeyState { virtual_key: vk, ..Default::default() }.scan_code
}

/// mac: for the game's own hints drawn as keys (`apps/winmac` `prompts.rs`): a key for each button of the pad, with the
/// letter that this Mac's keyboard has on it. Empty without the PC layout. With keys of one's own they are those that count
/// now, on foot or at the wheel, and `up`, `down`, `left` and `right` are there too where an arrow key is not it any more.
pub fn prompt_keys() -> Vec<(&'static str, String)> {
    if !pc_keymap_enabled() {
        return Vec::new();
    }
    let own = bindings::current();
    if own.own() { with_labels(&own, |own| own.for_prompts(bindings::driving())) } else { keys_for_prompts(controls::classic_scheme(), scan_code) }
}

/// Goes up whenever [`prompt_keys`] may say something else than before: with every change of the player's own keys
/// (`WINMAC_KEY_BINDINGS`) and of the control scheme on the page Controls, and with such keys whenever the driving keys go on
/// or off. Costs one load.
pub fn prompt_keys_edition() -> u32 {
    bindings::edition()
}

/// Only a key that presses its button on foot and with the driving keys too: the game draws a hint once and does not know
/// which are on. Under "Classic" the keys of X and of the left stick change places in a car, so those two are left out.
/// `scan_code` says where the key with a letter lies.
fn keys_for_prompts(classic: bool, scan_code: impl Fn(u8) -> u32) -> Vec<(&'static str, String)> {
    const BUTTONS: [(&str, u32); 10] = [
        ("a", A), ("b", B), ("x", X), ("y", Y), ("lb", LEFT_SHOULDER), ("rb", RIGHT_SHOULDER), ("view", VIEW), ("menu", MENU),
        ("ls", LEFT_STICK), ("rs", RIGHT_STICK),
    ];
    // Of several keys the one that players look for.
    const KEYS: [(u8, &str); 11] = [
        (0x20, "Space"), (0x0D, "Return"), (b'C', ""), (b'R', ""), (b'F', ""), (0x09, "Tab"), (b'Q', ""), (b'V', ""), (0x1B, "Esc"),
        (0xA0, "Shift"), (b'Z', ""),
    ];
    let letter = |us| letter_there(us, &scan_code).map(|vk| char::from(vk).to_string());
    let presses = |vk, button| [false, true].iter().all(|&driving| pc_buttons(classic, driving).any(|k| k == (vk, button)));
    let key = |button| {
        let &(vk, name) = KEYS.iter().find(|k| presses(k.0, button))?;
        if name.is_empty() { letter(vk) } else { Some(name.to_owned()) }
    };
    let mut all: Vec<_> = BUTTONS.iter().filter_map(|&(word, button)| Some((word, key(button)?))).collect();
    // Both triggers have a mouse button too, but in a car that is another button.
    all.extend([("lt", b'U'), ("rt", b'O')].into_iter().filter_map(|(word, vk)| Some((word, letter(vk)?))));
    all
}

/// The letter on the key that lies where a US keyboard has `us`, because the PC layout goes by the place ([`us_key`]): Y for
/// Z on a German one. `None` when no letter stands there.
fn letter_there(us: u8, scan_code: impl Fn(u8) -> u32) -> Option<u8> {
    (b'A'..=b'Z').find(|&vk| us_key(&KeyState { scan_code: scan_code(vk), virtual_key: vk, ..Default::default() }) == us)
}

/// `mouse`: with what the mouse does. `seat`: the driving keys go on by themselves.
pub(crate) fn keys_of_buttons(classic: bool, mouse: bool, seat: bool, scan_code: impl Fn(u8) -> u32) -> Vec<(&'static str, String)> {
    const NAMES: [(u8, &str); 8] =
        [(0x1B, "Esc"), (0xA0, "Shift"), (0xA1, "Shift"), (0x20, "Space"), (0x0D, "Return"), (0xA2, "Control"), (0x08, "Delete"), (0x09, "Tab")];
    // Where this keyboard has a sign, the place is named by the letter of a US one.
    let letter = |us: u8| letter_there(us, &scan_code).map_or_else(|| format!("US {}", char::from(us)), |vk| char::from(vk).to_string());
    let keys = |button: u32| {
        let mut names: Vec<String> = Vec::new();
        for (vk, _) in pc_buttons(classic, false).filter(|k| k.1 == button) {
            let name = NAMES.iter().find(|n| n.0 == vk).map_or_else(|| letter(vk), |n| n.1.to_owned());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names.join(", ")
    };
    let in_a_car = match [b'G', b'W', b'S'].map(|us| letter_there(us, &scan_code).map(char::from)) {
        [_, Some(gas), Some(brake)] if seat => format!("{gas} gas, {brake} brake"),
        _ if seat => "US W gas, US S brake".to_owned(),
        [Some(switch), Some(gas), Some(brake)] => format!("{switch}: {gas} gas, {brake} brake"),
        _ => "US G: W gas, S brake".to_owned(),
    };
    let and = |keys: String, wheel: &str| if mouse { format!("{keys}, mouse wheel {wheel}") } else { keys };
    let or = |button: &str, key: u8| if mouse { format!("{button} mouse button, {}", letter(key)) } else { letter(key) };
    vec![
        ("A", keys(A)),
        ("B", keys(B)),
        ("X", keys(X)),
        ("Y", keys(Y)),
        ("LS", keys(LEFT_STICK)),
        ("RS", keys(RIGHT_STICK) + if mouse { ", middle mouse button" } else { "" }),
        ("D-pad", "Arrow keys".to_owned()),
        ("LB", and(keys(LEFT_SHOULDER), "down")),
        ("RB", and(keys(RIGHT_SHOULDER), "up")),
        ("LT", or("Right", b'U')),
        ("RT", or("Left", b'O')),
        ("View", keys(VIEW)),
        ("Menu", keys(MENU)),
        ("In a car", in_a_car),
    ]
}

/// mac: the key a US keyboard has where `k` is. The PC layout is about where the fingers rest: on a French keyboard
/// the letters W, A, S and D are apart, on a German one Y and Z are swapped.
fn us_key(k: &KeyState) -> u8 {
    const ROWS: [(u32, &[u8]); 3] = [(0x10, b"QWERTYUIOP"), (0x1E, b"ASDFGHJKL"), (0x2C, b"ZXCVBNM")];
    // Letters, digits and signs only: Wine gives the volume and media keys scan codes of letters.
    if !matches!(k.virtual_key, b'0'..=b'Z' | 0xBA..=0xE2) {
        return k.virtual_key;
    }
    match ROWS.iter().find_map(|&(first, row)| row.get(k.scan_code.checked_sub(first)? as usize)) {
        Some(&letter) => letter,
        // A letter where a US keyboard has a sign (the French M): not the letter meant.
        None if (1..0x60).contains(&k.scan_code) => 0,
        None => k.virtual_key,
    }
}

/// mac: whether the title gets the keys typed into `window`, one of ours. Not those of its text entry
/// (`super::xgameui`): there Space, Esc and the letters are the text, and no buttons.
#[cfg_attr(not(windows), allow(dead_code))]
fn keys_for_title(window: usize) -> bool {
    super::xgameui::ENTRY.load(Ordering::Relaxed) != window
}

/// Which table the host's keys go through.
#[derive(Clone, Copy)]
enum Keymap {
    Legacy,
    Pc { classic: bool, driving: bool },
}

/// mac: the driving keys: W and S are gas and brake (RT, LT), and the left mouse button shoots as it does in a car (RB).
/// Where this run can see who sits at the wheel (`crate::seat`), they go on and off by themselves. G and F5 switch them by
/// hand all the same, and what they say counts until the player sits somewhere else. Where it cannot, nothing the title
/// gives away says that the player sits in a car: only G switches them on, and the key for getting out ends them, or W
/// would shoot on foot.
#[derive(Default)]
struct Driving {
    /// Where the player sits, and the last place that was known.
    seat: Keeper,
    place: Place,
    /// What the player said by hand, where the seat says something else.
    own: Option<bool>,
    /// When the keys went on by themselves, until G is pressed.
    since: Option<u64>,
    /// At the wheel the key for getting out was pressed.
    left: Option<u64>,
    /// G and the key for getting out were down at the last poll.
    held: bool,
    out: bool,
    /// Something was pressed on a controller at the last poll.
    pad_held: bool,
    /// The last look that found the player anywhere found them at the controls of something that flies.
    flies: bool,
}

impl Driving {
    /// Who is still at the wheel so long after the key for getting out stays there.
    const STAYS: u64 = 3_000_000;
    /// Whoever is used to press G in a car does it that soon. It is not to switch off then what is on already.
    const HABIT: u64 = 5_000_000;

    /// Whether the keys are the driving keys. In the title's menus and on its map W is up, unless the player wants it otherwise.
    fn on(&self) -> bool {
        self.own.unwrap_or(self.by_the_seat())
    }

    fn by_the_seat(&self) -> bool {
        self.seat.place() == Place::Wheel && self.left.is_none() && !self.seat.menu()
    }

    /// The driving keys are on, but the player may be on foot by now, where gas is a shot: nothing pulls a trigger then.
    fn quiet(&self) -> bool {
        self.on() && self.seat.foot()
    }

    /// Whether the seat says anything: then nobody has to know of G.
    fn sees(&self) -> bool {
        self.place != Place::Unknown
    }

    /// One look at the seat.
    fn sit(&mut self, look: Look, now: u64) {
        if look.place().is_some() {
            self.flies = matches!(look, Look::Cockpit(_));
        }
        if self.seat.step(look, now) {
            let place = self.seat.place();
            // Without an answer the player's word counts on, and so it does when the same place is found again.
            if place != Place::Unknown && place != self.place {
                (self.place, self.own) = (place, None);
            }
            (self.left, self.since) = (None, (place == Place::Wheel).then_some(now));
        }
        if self.left.is_some_and(|left| now.saturating_sub(left) >= Self::STAYS) {
            self.left = None;
        }
    }

    /// `switch`: G or F5 is down, `out`: the key for getting out. True when the player is to be told which keys are on.
    fn step(&mut self, switch: bool, out: bool, now: u64) -> bool {
        let (was, own) = (self.on(), self.own);
        let (switched, pressed) = (switch && !self.held, out && !self.out);
        (self.held, self.out) = (switch, out);
        // What G switched on ends with that key wherever it is pressed: should the title seem to be in a menu while it is
        // played, W would shoot on foot.
        if out && self.own == Some(true) {
            self.own = None;
        }
        // At the wheel it is another button in a menu, and nobody has got out by it.
        if out && pressed && self.seat.place() == Place::Wheel && !self.seat.menu() {
            self.left = Some(now);
        }
        if switched && !out {
            if was && own.is_none() && self.since.take().is_some_and(|since| now.saturating_sub(since) < Self::HABIT) {
                return true;
            }
            self.own = (self.by_the_seat() == was).then_some(!was);
        }
        self.on() != was && (switched || own.is_some())
    }

    /// Whoever takes up a controller wants W to walk when back at the keyboard. One that hangs with something pressed
    /// ends the driving keys once and not for good. At the wheel they are not the player's word and stay.
    fn pad(&mut self, pressed: bool) {
        if pressed && !self.pad_held && self.own == Some(true) {
            self.own = None;
        }
        self.pad_held = pressed;
    }

    /// `mouse`: whether it plays ([`mouse_plays`]).
    fn lines(&self, mouse: bool) -> [&'static str; 2] {
        let keys = match mouse {
            true => "Driving keys: W gas, S brake, Space handbrake, left mouse button shoots",
            false => "Driving keys: W gas, S brake, Space handbrake, Q shoots",
        };
        match (self.on(), self.own) {
            (true, None) => [keys, "They go on and off by themselves, and G switches them by hand"],
            (true, _) => [keys, "G or getting out (F) brings the walking keys back"],
            (false, _) if self.seat.place() == Place::Wheel => ["Walking keys", "G brings the driving keys back"],
            (false, _) => ["Walking keys", ""],
        }
    }
}

const KEYS_ARE_THERE: &str = "F10 (fn+F10) shows which key is which button";

/// mac: once, in the first world drawn in HDR (`winmac_gpu::hdr::hint_due`).
const HDR_IS_ON: [&str; 2] = ["HDR is on", "How bright it gets you choose in the game: Pause, Settings, Display, HDR"];

/// mac: what became of a photo of the title's photo mode (`winmac_gpu::photo`).
fn photo_line(news: Result<(), winmac_gpu::photo::No>) -> &'static str {
    use winmac_gpu::photo::No;
    match news {
        Ok(()) => "Photo saved in Pictures > HybridMac",
        Err(No::Allowed) => "The photo was not saved: HybridMac may not write to Pictures > HybridMac",
        Err(No::Room) => "The photo was not saved: the disk of this Mac is full",
        Err(No::Here | No::Picture | No::Broken) => "The photo was not saved. Please take it again",
    }
}

/// mac: lines at the top of the picture for a few seconds.
#[derive(Default)]
struct Notice {
    /// When it goes; 0 with none.
    until: u64,
}

impl Notice {
    fn say(&mut self, lines: &[&str], now: u64) {
        use winmac_gpu::overlay::{Band, Panel, Row, Span, Tone, show_at_top};
        let lines: Vec<&str> = lines.iter().copied().filter(|l| !l.is_empty()).collect();
        if lines.is_empty() {
            return;
        }
        let row = |text: &&str| Row { band: Band::Plain, spans: vec![Span { column: 0, text: (*text).to_owned(), tone: Tone::Text }] };
        let columns = lines.iter().map(|l| l.len()).max().unwrap_or(0) as u16;
        show_at_top(Panel { columns, rows: lines.iter().map(row).collect() });
        self.until = now + 5_000_000;
        tracing::info!("notice: {}", lines.join(" / "));
    }

    fn step(&mut self, now: u64) {
        if self.until != 0 && now >= self.until {
            self.until = 0;
            winmac_gpu::overlay::hide_top();
        }
    }
}

fn pc_keymap_enabled() -> bool {
    static PC: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PC.get_or_init(|| {
        let pc = std::env::var("WINMAC_KEYMAP")
            .ok()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("pc"));
        if pc {
            tracing::info!("keyboard: PC layout (WINMAC_KEYMAP=pc): WASD, Shift sprint, Space jump, F vehicle, mouse look");
        }
        pc
    })
}

/// mac: what a value of `WINMAC_MOUSE_PAD` says: whether the mouse plays. With `pointer` it does not, but a click into the
/// picture hides the pointer all the same (metal-bridge.sh), and F8 gives it back. With 0 the pointer is left alone too.
fn mouse_plays_says(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim(), "0" | "off" | "false" | "pointer"))
}

/// mac: whether the mouse and the trackpad play (`WINMAC_MOUSE_PAD`, on without it).
fn mouse_plays() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| mouse_plays_says(std::env::var("WINMAC_MOUSE_PAD").ok().as_deref()))
}

fn steer_ramp_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("WINMAC_STEER_RAMP")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "0" | "off" | "false"))
    })
}

/// Smoothly ramps digital keyboard steering `left_x` toward `target` so tapping
/// A/D in vehicles gives controllable lane corrections instead of instant 100%
/// full-lock snaps (~110 ms to full lock, ~60 ms to recenter).
fn ramp_steer(cur: f32, target: f32, dt_s: f32) -> f32 {
    if !dt_s.is_finite() || dt_s <= 0.0 {
        return target;
    }
    let rate = if target.abs() > cur.abs() && (cur == 0.0 || target.signum() == cur.signum()) {
        1.0 / 0.11 // ramp up in ~110 ms
    } else {
        1.0 / 0.06 // snap back / counter-steer in ~60 ms
    };
    let step = rate * dt_s;
    let delta = target - cur;
    if delta.abs() <= step {
        target
    } else {
        (cur + delta.signum() * step).clamp(-1.0, 1.0)
    }
}

/// Default radial deadzone compensation for mouse-to-right-stick (`WINMAC_MOUSE_DEADZONE`).
#[cfg(any(windows, test))]
const DEFAULT_MOUSE_DEADZONE: f64 = 0.16;

/// Reference mouse velocity (px/s) that maps to full `1.0` stick deflection at `sens = 1.0`.
#[cfg(any(windows, test))]
const MOUSE_FULL_SPEED_PX_PER_SEC: f64 = 700.0;

/// mac: the mouse's speed: its motion over the last 40 ms, or over a frame of the title's where that is longer, so that
/// each step of the hand counts in a frame and the camera stops when the hand does. (A smoothing that fades, as before,
/// turned on for 160 ms after the hand had stopped, and at 15 frames a second a short flick turned a third to nearly
/// double of what it should.)
#[cfg(any(windows, test))]
#[derive(Default)]
struct MouseSpeed {
    /// Per poll: its end and length (microseconds) and the motion in it.
    polls: VecDeque<(u64, u64, f64, f64)>,
    /// More than slow, fine aiming since the hand last rested.
    fast: bool,
}

#[cfg(any(windows, test))]
impl MouseSpeed {
    const SPAN: u64 = 40_000;
    const LONGEST: u64 = 100_000;

    /// The speed (px/s) at `now`, after `dx`, `dy` since the last call, for a title that reads every `frame`.
    fn step(&mut self, now: u64, dx: f64, dy: f64, frame: u64) -> (f64, f64) {
        let took = self.polls.back().map_or(8_000, |p| now.saturating_sub(p.0)).clamp(1_000, Self::LONGEST);
        self.polls.push_back((now, took, dx, dy));
        while self.polls.front().is_some_and(|p| p.0 + 2 * Self::LONGEST < now) {
            self.polls.pop_front();
        }
        // The motion of the last `span`, of a poll it cuts its share.
        let over = |span: u64| {
            self.polls.iter().fold((0.0, 0.0), |(x, y), &(end, took, dx, dy)| {
                let share = (end + span).saturating_sub(now).min(took) as f64 / took as f64;
                (x + dx * share, y + dy * share)
            })
        };
        let mut span = 2 * frame.clamp(Self::SPAN, Self::LONGEST);
        let (mut x, mut y) = over(span);
        // Up to three steps in twice the time are slow, fine aiming, which would come and go over once the time.
        self.fast |= x.hypot(y) > 3.0;
        if self.fast {
            span /= 2;
            (x, y) = over(span);
            if (x, y) == (0.0, 0.0) {
                // At rest: the last steps of a fast motion are not to come back as a slow one.
                self.polls.drain(..self.polls.len() - 1);
                self.fast = false;
            }
        }
        let seconds = span as f64 * 1e-6;
        (x / seconds, y / seconds)
    }
}

/// Converts the mouse's velocity `(vx, vy)` in px/sec into radial
/// deadzone-compensated right-stick axes `[-1, 1]` with a responsive curve
/// (`gamma = 0.80`) so small micro-aim adjustments immediately clear console
/// stick deadzones while remaining FPS-independent.
#[cfg(any(windows, test))]
fn mouse_velocity_stick(vx: f64, vy: f64, sens_mul: f64, deadzone: f64) -> (f32, f32) {
    let speed = vx.hypot(vy);
    if !speed.is_finite() || speed < 2.0 {
        return (0.0, 0.0);
    }
    let norm = (speed * sens_mul / MOUSE_FULL_SPEED_PX_PER_SEC).clamp(0.0, 1.0);
    let dz = deadzone.clamp(0.0, 0.45);
    let mag = (dz + (1.0 - dz) * norm.powf(0.80)).min(1.0);
    let ux = vx / speed;
    let uy = -vy / speed; // mouse up (-dy) -> stick up (+right_y)
    ((ux * mag).clamp(-1.0, 1.0) as f32, (uy * mag).clamp(-1.0, 1.0) as f32)
}

/// Maps the wheel's notches to `LEFT_SHOULDER` (down, positive) / `RIGHT_SHOULDER`
/// (up), inserting a released poll between repeated presses so each scroll
/// notch registers cleanly.
#[cfg(any(windows, test))]
fn scroll_pulse(scroll_y: f64, pending: &mut u32, last: &mut u32) -> u32 {
    if scroll_y > 0.0 {
        *pending |= LEFT_SHOULDER;
    } else if scroll_y < 0.0 {
        *pending |= RIGHT_SHOULDER;
    }
    let out = *pending & !*last;
    *pending &= !out;
    *last = out;
    out
}

/// A gamepad reading: triggers 0 to 1, sticks -1 to 1 (up positive).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PadState {
    buttons: u32,
    left_trigger: f32,
    right_trigger: f32,
    left_x: f32,
    left_y: f32,
    right_x: f32,
    right_y: f32,
}

/// One key held down: scan code (0xE0xx when extended), character, key.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct KeyState {
    scan_code: u32,
    code_point: u32,
    virtual_key: u8,
    dead_key: bool,
}

const _: () = assert!(size_of::<KeyState>() == 12 && size_of::<PadState>() == 28);

/// Host input, or a fake in tests.
trait Source: Send {
    /// The pad in host slot `slot`, `None` when the slot is empty.
    fn pad(&mut self, slot: usize) -> Option<PadState>;
    /// macOS port: after all slots, a pad the host lost into the first one (`WINMAC_PAD_RESCUE`).
    fn rescue(&mut self, _pads: &mut [Option<PadState>; PADS]) {}
    /// mac: what the pad in host slot `slot` is, and its buttons that the title's pad has no place for; asked after `rescue`.
    fn extra(&self, _slot: usize) -> padmap::Extra {
        padmap::Extra::default()
    }
    /// mac: whether host slot 0 is a DualSense by the native way: only there can a trigger do anything (`triggers`).
    fn adaptive(&self) -> bool {
        false
    }
    /// Keys held down; none while the title's window lacks focus.
    fn keys(&mut self) -> Vec<KeyState>;
    /// Scripted diagnostic keys (`WINMAC_KEYS`), independent of focus.
    #[cfg(any(test, feature = "diagnostics"))]
    fn scripted_keys(&mut self) -> Vec<KeyState> {
        Vec::new()
    }
    /// The scripted keys (`WINMAC_KEYS`) among the last `keys`: the PC layout leaves them on the old table.
    fn script_keys(&mut self) -> Vec<u8> {
        Vec::new()
    }
    /// Virtual-gamepad input from the host mouse (right stick look + triggers).
    fn mouse_pad(&mut self) -> PadState {
        PadState::default()
    }
    /// mac: the buttons at the side of the mouse (8 the fourth, 16 the fifth), which are nothing without keys of one's own;
    /// asked after `mouse_pad`.
    fn mouse_sides(&self) -> u32 {
        0
    }
    /// mac: whether a click has hidden the pointer; asked after `mouse_pad`.
    fn pointer_hidden(&self) -> bool {
        false
    }
    /// mac: the title reads its pad every `_us` microseconds now; said before `mouse_pad`.
    fn frame(&mut self, _us: u64) {}
    /// mac: what the player does as the mouse is read; said before `mouse_pad`.
    fn look_at(&mut self, _at: look::At) {}
    /// mac: where the player sits right now, `None` where this run cannot see it.
    fn seat(&mut self) -> Option<Look> {
        None
    }
    /// Motor speeds: low frequency (left), high frequency (right).
    fn rumble(&mut self, slot: usize, low: u16, high: u16);
    /// Four-motor GameInput rumble (`low`, `high`, `left_trigger`, `right_trigger` in `0..=1`).
    /// Defaults to two-motor XInput conversion so existing sources and test fakes stay unchanged.
    fn rumble4(&mut self, slot: usize, low: f32, high: f32, _left_trigger: f32, _right_trigger: f32) {
        let speed = |level: f32| (level.clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16;
        self.rumble(slot, speed(low), speed(high));
    }
}

/// The stand-in pad from `keys`, as `map` has them.
fn fallback_with(keys: &[KeyState], map: Keymap) -> PadState {
    let on = |vk: u8| -> f32 {
        let is = |k: &KeyState| vk == if matches!(map, Keymap::Legacy) { k.virtual_key } else { us_key(k) };
        if keys.iter().any(is) {
            1.0
        } else {
            0.0
        }
    };
    if let Keymap::Pc { classic, driving } = map {
        let walk_scale = if on(0xA4) != 0.0 { 0.42 } else { 1.0 }; // Left Alt -> walk
        let (gas, brake) = if driving { (on(b'W'), on(b'S')) } else { (0.0, 0.0) };
        PadState {
            buttons: pc_buttons(classic, driving)
                .filter(|(vk, _)| on(*vk) != 0.0)
                .fold(0, |all, (_, bit)| all | bit),
            left_trigger: on(b'U').max(brake),
            right_trigger: on(b'O').max(gas),
            left_x: (on(b'D') - on(b'A')) * walk_scale,
            left_y: if driving { 0.0 } else { (on(b'W') - on(b'S')) * walk_scale },
            right_x: on(b'L') - on(b'J'),
            right_y: on(b'I') - on(b'K'),
        }
    } else {
        PadState {
            buttons: FALLBACK_BUTTONS
                .iter()
                .filter(|(vk, _)| on(*vk) != 0.0)
                .fold(0, |all, (_, bit)| all | bit),
            left_trigger: on(b'Z'),
            right_trigger: on(b'C'),
            left_x: on(b'D') - on(b'A'),
            left_y: on(b'W') - on(b'S'),
            right_x: on(b'L') - on(b'J'),
            right_y: on(b'I') - on(b'K'),
        }
    }
}

/// The stand-in pad of the old table (scripted keys, the diagnostics build's merges, tests).
fn fallback(keys: &[KeyState]) -> PadState {
    fallback_with(keys, Keymap::Legacy)
}

/// Combines `extra` (from mouse look or `WINMAC_KEYS`) onto `base`.
fn merge_pad(base: PadState, extra: PadState) -> PadState {
    PadState {
        buttons: base.buttons | extra.buttons,
        left_trigger: base.left_trigger.max(extra.left_trigger),
        right_trigger: base.right_trigger.max(extra.right_trigger),
        left_x: (base.left_x + extra.left_x).clamp(-1.0, 1.0),
        left_y: (base.left_y + extra.left_y).clamp(-1.0, 1.0),
        right_x: (base.right_x + extra.right_x).clamp(-1.0, 1.0),
        right_y: (base.right_y + extra.right_y).clamp(-1.0, 1.0),
    }
}

/// Applies `scripted` keys to the first connected host pad, so `WINMAC_KEYS`
/// works even when an XInput or virtual controller disables `FALLBACK`.
#[cfg(any(test, feature = "diagnostics"))]
fn merge_scripted(pads: &mut [Option<PadState>; PADS], scripted: &[KeyState]) {
    if scripted.is_empty() {
        return;
    }
    let extra = fallback(scripted);
    if let Some(pad) = pads.iter_mut().flatten().next() {
        *pad = merge_pad(*pad, extra);
    }
}

#[repr(C)]
struct Table<const N: usize>([*const (); N]);
// SAFETY: function addresses only.
unsafe impl<const N: usize> Sync for Table<N> {}

/// The input object; one per hub.
#[repr(C)]
pub struct Object {
    vtable: &'static Table<22>,
    hub: *const Hub,
}

#[repr(C)]
pub struct Device {
    vtable: &'static Table<21>,
    hub: *const Hub,
    index: usize,
    info: DeviceInfo,
}

/// What a device says about itself. The title reads `id` (+0x20); the rest
/// follows the public layout and is zero where we have nothing to say.
#[repr(C)]
#[derive(Default)]
#[allow(dead_code)] // read by title code
struct DeviceInfo {
    size: u32,
    vendor: u16,
    product: u16,
    revision: u16,
    interface: u8,
    collection: u8,
    usage: [u16; 2],
    versions: [u16; 8],
    id: [u8; 32],
    root_id: [u8; 32],
    family: i32,
    capabilities: u32,
    supported_input: u32,
    rumble_motors: u32,
    /// Counts and optional detail pointers.
    rest: [u64; 26],
}

const _: () = assert!(std::mem::offset_of!(DeviceInfo, id) == 0x20);

fn kind(index: usize) -> u32 {
    if index == KEYBOARD {
        KEYBOARD_KIND
    } else {
        GAMEPAD_KIND
    }
}

impl Device {
    fn new(index: usize, one_pad: bool, trigger_rumble: bool) -> Device {
        let mut id = [0; 32];
        id[..6].copy_from_slice(b"winmac");
        id[31] = index as u8 + 1;
        let info = DeviceInfo {
            size: size_of::<DeviceInfo>() as u32,
            id,
            root_id: id,
            supported_input: kind(index),
            // Low + high frequency (0x3), plus L2/R2 impulse triggers (0xF) when native DualSense is enabled.
            // macOS port: the one pad's too (`WINMAC_ONE_PAD`).
            rumble_motors: if index < PADS || one_pad && index == FALLBACK {
                if trigger_rumble { 0xF } else { 0x3 }
            } else {
                0
            },
            ..Default::default()
        };
        Device {
            vtable: &DEVICE,
            hub: std::ptr::null(),
            index,
            info,
        }
    }

    fn hub(&self) -> &'static Hub {
        // SAFETY: set by `Hub::new`; hubs are never freed.
        unsafe { &*self.hub }
    }
}

#[derive(PartialEq)]
enum Value {
    Pad(PadState),
    Keys(Vec<KeyState>),
}

#[repr(C)]
pub struct Reading {
    vtable: &'static Table<25>,
    refs: AtomicU32,
    device: *const Device,
    sequence: u64,
    timestamp: u64,
    value: Value,
}

impl Reading {
    fn kind(&self) -> u32 {
        match self.value {
            Value::Pad(_) => GAMEPAD_KIND,
            Value::Keys(_) => KEYBOARD_KIND,
        }
    }
}

/// A counted reference to a reading.
struct Ref(NonNull<Reading>);

impl Ref {
    fn new(reading: Reading) -> Ref {
        Ref(NonNull::from(Box::leak(Box::new(reading))))
    }

    /// Another reference, for the title.
    fn share(&self) -> *const Reading {
        reading_add_ref(self.0.as_ptr());
        self.0.as_ptr()
    }
}

impl Deref for Ref {
    type Target = Reading;
    fn deref(&self) -> &Reading {
        // SAFETY: we hold a reference, so it is alive.
        unsafe { self.0.as_ref() }
    }
}

impl Drop for Ref {
    fn drop(&mut self) {
        reading_release(self.0.as_ptr());
    }
}

type DeviceCallback = extern "system" fn(u64, *mut c_void, *const Device, u64, u32, u32);

#[derive(Clone, Copy)]
struct Registration {
    token: u64,
    /// One device's address, or 0 for any.
    device: usize,
    kind: u32,
    status: u32,
    context: usize,
    callback: DeviceCallback,
}

impl Registration {
    fn matches(&self, devices: &[Device; DEVICES], index: usize) -> bool {
        kind(index) & self.kind != 0
            && (self.device == 0 || self.device == &devices[index] as *const Device as usize)
    }

    fn event(&self, device: usize, timestamp: u64, current: u32, previous: u32) -> Event {
        Event {
            registration: *self,
            device,
            timestamp,
            current,
            previous,
        }
    }
}

struct Event {
    registration: Registration,
    device: usize,
    timestamp: u64,
    current: u32,
    previous: u32,
}

#[derive(Default)]
struct Slot {
    connected: bool,
    sequence: u64,
    history: VecDeque<Ref>,
}

struct State {
    slots: [Slot; DEVICES],
    /// Host slots that have reported non-rest input on their current connection.
    seen_input: [bool; PADS],
    callbacks: Vec<Registration>,
    /// Asynchronous enumerations, delivered by the next poll.
    pending: Vec<Event>,
    /// Device callbacks running now: token and thread.
    running: Vec<(u64, ThreadId)>,
    /// macOS port: our input switches.
    mac: mac::Mac,
    /// Smoothed keyboard steering axis (`left_x`) and previous poll timestamp (`WINMAC_STEER_RAMP`).
    steer_x: f32,
    last_steer_us: u64,
    driving: Driving,
    notice: Notice,
    guide: Option<guide::Guide>,
    /// The keyboard's player was told: with the first key how to begin, with the mouse how the pointer comes back, at the
    /// wheel, or with the key for getting in, how to drive.
    told: [bool; 3],
    /// mac: whether the mouse plays ([`mouse_plays`]).
    mouse: bool,
    /// Per-device post-F10 menu release guard.
    menu_release: dualsense::MenuRelease,
    view: view::ViewKeys,
    /// Keys of one's own (`WINMAC_KEY_BINDINGS`).
    own: bindings::Own,
    /// The controllers with the player's own settings (`WINMAC_PAD_SETTINGS`).
    padmap: padmap::PadMap,
    triggers: triggers::Triggers,
    /// The mouse on the title's map (`WINMAC_MAP_MOUSE`), and whether the map is there in this poll.
    map: map::MapMouse,
    on_map: bool,
    /// How near the title's camera has come as the player aims, for the mouse look.
    eye: look::Eye,
    echo: echo::Echo,
}

pub struct Hub {
    object: Object,
    devices: [Device; DEVICES],
    /// Apart from the state: XInput can be slow, and the title reads
    /// readings every frame.
    source: Mutex<Box<dyn Source>>,
    /// macOS port: the title sees one pad (`WINMAC_ONE_PAD`, gameinput_mac.rs).
    one_pad: bool,
    state: Mutex<State>,
    /// A device callback returned.
    returned: Condvar,
    /// mac: how many looks of the title's were announced, and up to which one the host has been read ([`Hub::freshen`]).
    wanted: Mutex<[u64; 2]>,
    want: Condvar,
    read: Condvar,
}

// SAFETY: the back pointers are set before the hub is shared and never
// change; what changes sits behind the mutex or is atomic.
unsafe impl Send for Hub {}
// SAFETY: as above.
unsafe impl Sync for Hub {}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Microseconds, the clock of every timestamp we hand out.
fn now() -> u64 {
    #[cfg(test)]
    if let Some(now) = tests::NOW.get() {
        return now;
    }
    START.elapsed().as_micros() as u64
}

impl Hub {
    fn new(source: Box<dyn Source>, one_pad: bool) -> &'static Hub {
        Self::new_with_triggers(source, one_pad, false)
    }

    fn new_with_triggers(
        source: Box<dyn Source>,
        one_pad: bool,
        trigger_rumble: bool,
    ) -> &'static Hub {
        let hub = Box::into_raw(Box::new(Hub {
            object: Object {
                vtable: &INPUT,
                hub: std::ptr::null(),
            },
            devices: std::array::from_fn(|index| Device::new(index, one_pad, trigger_rumble)),
            source: Mutex::new(source),
            one_pad,
            state: Mutex::new(State {
                slots: Default::default(),
                seen_input: [false; PADS],
                callbacks: Vec::new(),
                pending: Vec::new(),
                running: Vec::new(),
                mac: mac::Mac::default(),
                steer_x: 0.0,
                last_steer_us: 0,
                driving: Driving::default(),
                notice: Notice::default(),
                guide: guide::Guide::from_env(),
                told: [false; 3],
                mouse: mouse_plays(),
                menu_release: dualsense::MenuRelease::default(),
                view: view::ViewKeys::default(),
                own: bindings::Own::default(),
                padmap: padmap::PadMap::default(),
                triggers: triggers::Triggers::default(),
                map: map::MapMouse::default(),
                on_map: false,
                eye: look::Eye::default(),
                echo: echo::Echo::from_env(),
            }),
            returned: Condvar::new(),
            wanted: Mutex::new([0; 2]),
            want: Condvar::new(),
            read: Condvar::new(),
        }));
        // SAFETY: just allocated and never freed; nothing else sees it yet.
        unsafe {
            (*hub).object.hub = hub;
            for device in &mut (*hub).devices {
                device.hub = hub;
            }
            &*hub
        }
    }

    /// A hub over the host's input, polled from now on.
    fn start(source: Box<dyn Source>) -> &'static Hub {
        let hub = Hub::new_with_triggers(source, mac::one_pad_from_env(), dualsense::enabled());
        hub.state().mac = mac::Mac::from_env();
        // Its first reading of the file, before anybody asks for a key.
        drop(bindings::current());
        // Its first reading of the file, before the first poll.
        drop(padmap::settings());
        hub.poll();
        std::thread::spawn(move || {
            // mac: a panic in one poll (the settings menu's, on 9 Dec 2026) ended this thread, and with it every
            // input the title got; a poll that panics is logged and the next one runs.
            let mut panics = 0u32;
            loop {
                let wanted = hub.until_wanted();
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| hub.poll())).is_err() {
                    panics += 1;
                    if panics <= 5 {
                        tracing::error!(panics, "input: a poll panicked; input goes on with the next poll");
                    }
                }
                lock(&hub.wanted)[1] = wanted;
                hub.read.notify_all();
            }
        });
        hub
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// The poll thread's wait for the next poll: `POLL`, or until the title is about to look. The number of the look it is for.
    fn until_wanted(&self) -> u64 {
        let wanted = lock(&self.wanted);
        self.want.wait_timeout_while(wanted, POLL, |w| w[0] == w[1]).unwrap_or_else(|e| e.into_inner()).0[0]
    }

    /// mac: the title is about to look (`WINMAC_INPUT_FRESH`): has the host read now. By the poll thread, for it also runs the title's callbacks.
    fn freshen(&self) {
        let mut wanted = lock(&self.wanted);
        wanted[0] += 1;
        let mine = wanted[0];
        self.want.notify_one();
        let _ = self.read.wait_timeout_while(wanted, PATIENCE, |w| w[1] < mine);
    }

    /// Reads the host once; device callbacks run on the calling thread.
    fn poll(&self) {
        let at = self.state().mouse_at(now());
        let frame = self.state().mac.frame();
        let extra: [padmap::Extra; PADS];
        let adaptive;
        let (pads, keys, script_keys, mouse, sides, hidden, seat, scripted) = {
            let mut source = lock(&self.source);
            let mut pads: [_; PADS] = std::array::from_fn(|slot| source.pad(slot));
            source.rescue(&mut pads);
            extra = std::array::from_fn(|slot| source.extra(slot));
            adaptive = source.adaptive();
            let keys = source.keys();
            let script_keys = source.script_keys();
            source.look_at(at);
            source.frame(frame);
            let mouse = source.mouse_pad();
            let sides = source.mouse_sides();
            let hidden = source.pointer_hidden();
            let seat = source.seat();
            #[cfg(any(test, feature = "diagnostics"))]
            let scripted = source.scripted_keys();
            #[cfg(not(any(test, feature = "diagnostics")))]
            let scripted: [KeyState; 0] = [];
            (pads, keys, script_keys, mouse, sides, hidden, seat, scripted)
        };
        let keys = self.state().without_echo(&pads, keys, &script_keys);
        // The settings menu's share: while it takes the input
        // The title gets pads at rest and no keys.
        let (mut pads, mut keys, taken) = menu_input(pads, keys, &extra);
        let scripted: &[KeyState] = if taken { &[] } else { &scripted };
        let mut mouse = if taken { PadState::default() } else { mouse };
        let (events, triggers) = {
            let mut state = self.state();
            state.pointer(hidden, now());
            if let Some(look) = seat {
                state.driving.sit(look, now());
            }
            state.menu_release.filter(taken, &mut pads, &mut keys, &mut mouse);
            let sides = state.own.sides(taken, sides);
            state.padmap.look(extra, taken);
            // Where the title's choice of camera is not known, the chord stays the title's.
            if crate::first_person::available() {
                for _ in 0..state.view.filter(taken, &mut pads, &keys) {
                    crate::first_person::toggle();
                }
            }
            let printed = state.padmap.as_printed();
            if let Some(guide) = &mut state.guide {
                guide.moved = !printed;
                guide.shortcut(&keys, &script_keys, taken);
            }
            let events = state.poll(&self.devices, self.one_pad, pads, keys, &script_keys, mouse, sides, scripted);
            let used = state.padmap.used();
            let driving = state.driving.on();
            let own = state.own.bindings.clone();
            bindings::drives(driving && !state.on_map, own.own());
            if let Some(guide) = &mut state.guide {
                guide.send(pads.iter().any(Option::is_some), used, taken, driving, &own);
            }
            (events, state.triggers(adaptive && !taken))
        };
        if let Some([left, right]) = triggers
            && !triggers::tell(left, right)
        {
            self.state().triggers.deaf();
        }
        self.deliver(events);
    }

    /// Runs callbacks, never under our lock: they call back into us. One
    /// unregistered since the event was taken does not run, and
    /// `UnregisterCallback` waits for one that runs.
    fn deliver(&self, events: Vec<Event>) {
        let me = std::thread::current().id();
        for e in events {
            let r = e.registration;
            {
                let mut state = self.state();
                if !state.callbacks.iter().any(|c| c.token == r.token) {
                    continue;
                }
                state.running.push((r.token, me));
            }
            (r.callback)(
                r.token,
                r.context as *mut c_void,
                &self.devices[e.device],
                e.timestamp,
                e.current,
                e.previous,
            );
            let mut state = self.state();
            if let Some(i) = state.running.iter().position(|&x| x == (r.token, me)) {
                state.running.swap_remove(i);
            }
            self.returned.notify_all();
        }
    }

    fn index(&self, device: *const Device) -> Option<usize> {
        self.devices.iter().position(|d| std::ptr::eq(d, device))
    }
}

impl State {
    /// After a poll: what the bridge is to be told of the triggers of the DualSense in slot 0. `there`: it is one, and the
    /// title has it.
    fn triggers(&mut self, there: bool) -> Option<[u64; 2]> {
        let there = there && triggers::is_heard();
        let seat = &self.driving.seat;
        let mut seen = triggers::Seen { there, place: seat.place(), leaves: seat.foot(), menu: seat.menu(), ..Default::default() };
        if there {
            let pad = self.mac.one_pad.raw[0].unwrap_or_default();
            let out = padmap::out(Some(PadKind::DualSense));
            (seen.pulled, seen.is) = ([pad.left_trigger, pad.right_trigger], self.padmap.pulls());
            (seen.resist, seen.buzz) = (out.resist, out.buzz);
        }
        self.triggers.poll(&seen, now())
    }

    fn poll(
        &mut self,
        devices: &[Device; DEVICES],
        one_pad: bool,
        pads: [Option<PadState>; PADS],
        keys: Vec<KeyState>,
        script_keys: &[u8],
        mouse: PadState,
        sides: u32,
        scripted: &[KeyState],
    ) -> Vec<Event> {
        let now = now();
        self.notice.step(now);
        if self.notice.until == 0 && winmac_gpu::hdr::hint_due() {
            self.notice.say(&HDR_IS_ON, now);
        }
        if let Some(news) = winmac_gpu::photo::news() {
            self.notice.say(&[photo_line(news)], now);
        }
        let mut events = std::mem::take(&mut self.pending);
        let there = pads.map(|pad| pad.is_some());
        // A wireless receiver answers for a switched-off pad with an all-zero
        // report; ignore a slot until its current connection reports input.
        let mut pads: [Option<PadState>; PADS] = std::array::from_fn(|slot| {
            let Some(pad) = pads[slot] else {
                self.seen_input[slot] = false;
                return None;
            };
            if pad != PadState::default() || self.padmap.pressed(slot) {
                self.seen_input[slot] = true;
            }
            self.seen_input[slot].then_some(pad)
        });
        self.mac.one_pad.raw = pads;
        self.mac.dead_zones(&mut pads);
        let (raw, at) = (self.mac.one_pad.raw, padmap::At::of(&self.driving.seat));
        self.padmap.apply(&raw, &mut pads, self.mac.zone(), at);
        self.padmap.told(&raw, there, &keys, &mouse, now);
        self.driving.pad(pads.iter().flatten().any(PadState::pressed));
        // The mouse counts where the keys do, not beside a pad that keeps them out.
        let open = crate::seat::map_open(now);
        let zoom = map::mode(open).filter(|_| pc_keymap_enabled());
        self.on_map = zoom.is_some() && self.map.step(open, winmac_gpu::queue::last_presented());
        self.own.look(|| bindings::held(&keys, script_keys, &mouse, sides));
        if self.own.on() {
            // On the map the mouse stays what it is there: only the buttons at its side are asked.
            let mouse = if self.on_map { PadState::default() } else { mouse };
            self.own.hold(bindings::held(&keys, script_keys, &mouse, sides));
        }
        let mouse = match zoom {
            _ if !one_pad && pads.iter().any(Option::is_some) => mouse,
            Some(zoom) if self.on_map => self.map.pad(mouse, zoom, now),
            _ => self.mouse_on_pad(mouse, now, pc_keymap_enabled()),
        };
        if one_pad {
            return self.poll_one_pad(devices, there, pads, keys, script_keys, mouse, scripted, now, events);
        }
        #[cfg(any(test, feature = "diagnostics"))]
        merge_scripted(&mut pads, scripted);
        #[cfg(not(any(test, feature = "diagnostics")))]
        let _ = (&mut pads, scripted);
        let any_pad = pads.iter().any(Option::is_some);
        for (slot, pad) in pads.into_iter().enumerate() {
            let pad = self.mac.latch(slot, pad, now);
            self.update(devices, slot, pad.map(Value::Pad), now, &mut events);
        }
        let fallback = (!any_pad).then(|| {
            let base = merge_pad(self.keyboard_pad(&keys, script_keys, now), mouse);
            #[cfg(any(test, feature = "diagnostics"))]
            if !scripted.is_empty() {
                return merge_pad(base, fallback(scripted));
            }
            base
        });
        let fallback = self.mac.latch(FALLBACK, fallback, now);
        self.update(
            devices,
            FALLBACK,
            fallback.map(Value::Pad),
            now,
            &mut events,
        );
        self.update(devices, KEYBOARD, Some(Value::Keys(keys)), now, &mut events);
        events
    }

    /// macOS port: [`State::poll`] with `WINMAC_ONE_PAD` (gameinput_mac.rs):
    /// the host slots stay empty and the keyboard's stand-in takes the keys,
    /// scripted keys and every host pad. `there`: the slots with a pad, also
    /// one that has not said anything yet.
    fn poll_one_pad(
        &mut self,
        devices: &[Device; DEVICES],
        there: [bool; PADS],
        mut pads: [Option<PadState>; PADS],
        keys: Vec<KeyState>,
        script_keys: &[u8],
        mouse: PadState,
        scripted: &[KeyState],
        now: u64,
        mut events: Vec<Event>,
    ) -> Vec<Event> {
        for slot in 0..PADS {
            let _ = self.mac.latch(slot, None, now);
            self.update(devices, slot, None, now, &mut events);
        }
        let typed = self.keyboard_pad(&keys, script_keys, now);
        let base = merge_pad(typed, mouse);
        #[cfg(any(test, feature = "diagnostics"))]
        let base = if scripted.is_empty() {
            base
        } else {
            merge_pad(base, fallback(scripted))
        };
        #[cfg(not(any(test, feature = "diagnostics")))]
        let _ = scripted;
        // A mouse that only moves is nobody playing. On the map it is the left stick.
        let mut pressed = PadState { right_x: typed.right_x, right_y: typed.right_y, ..base };
        if self.on_map {
            (pressed.left_x, pressed.left_y) = (typed.left_x, typed.left_y);
        }
        let shown = self.mac.one_pad.step(pressed, there, &mut pads, now);
        if self.mac.one_pad.anew(now) {
            let _ = self.mac.latch(FALLBACK, None, now);
        }
        let pad = (shown != onepad::Shown::Gone).then(|| mac::one_pad(base, &pads));
        let pad = self.mac.latch(FALLBACK, pad, now).map(|pad| if shown == onepad::Shown::Rest { PadState::default() } else { pad });
        self.update(devices, FALLBACK, pad.map(Value::Pad), now, &mut events);
        self.update(devices, KEYBOARD, Some(Value::Keys(keys)), now, &mut events);
        events
    }

    /// The keyboard's stand-in pad: the PC layout (`WINMAC_KEYMAP=pc`) for the host's keys, with its steering
    /// ramp, and the old table for the scripted keys among them (`script_keys`), so run scripts mean what they did.
    fn keyboard_pad(&mut self, keys: &[KeyState], script_keys: &[u8], now: u64) -> PadState {
        self.keyboard_pad_as(keys, script_keys, now, pc_keymap_enabled().then(controls::classic_scheme))
    }

    /// `pc`: with the PC layout, whether it is for the title's scheme "Classic".
    fn keyboard_pad_as(&mut self, keys: &[KeyState], script_keys: &[u8], now: u64, pc: Option<bool>) -> PadState {
        let (scripted, host): (Vec<KeyState>, Vec<KeyState>) =
            keys.iter().partition(|k| script_keys.contains(&k.virtual_key));
        let Some(classic) = pc else {
            let kb = fallback(&host);
            return if scripted.is_empty() { kb } else { merge_pad(kb, fallback(&scripted)) };
        };
        const F5: u8 = 0x74;
        // With keys of one's own: the ones that are there for the same (`bindings`).
        let own = self.own.on();
        let mut host = if own { self.own.keys(self.driving.on() && !self.on_map) } else { host };
        let on = |key: u8| host.iter().any(|k| us_key(k) == key);
        // What is only good to know waits for the lines before it, and the very first key has its own below.
        let idle = self.told[0] && !self.told[2] && self.notice.until == 0;
        if self.driving.step(on(b'G') || on(F5), on(b'F'), now) {
            self.told[2] = true;
            self.say_driving(now);
        } else if idle && !self.driving.sees() && on(b'F') {
            self.told[2] = true;
            let without = if self.mouse { "Without G the left mouse button or O is gas, the right one or U brakes" } else { "Without G O is gas and U brakes" };
            if self.own.bindings.own() {
                let lines = with_labels(&self.own.bindings, |own| own.getting_in());
                self.notice.say(&lines.each_ref().map(String::as_str), now);
            } else {
                self.notice.say(&["In a car press G: W is gas, S brakes, Space is the handbrake", without], now);
            }
        }
        // On the map W moves the crosshair, also where G has put the gas on it.
        let driving = self.driving.on() && !self.on_map;
        if own {
            host = self.own.keys(driving);
        }
        let host = if self.driving.quiet() { host.into_iter().filter(|k| !matches!(us_key(k), b'W' | b'S')).collect() } else { host };
        let mut kb = fallback_with(&host, Keymap::Pc { classic, driving });
        // They went on by themselves: once a run the first one who has a key down then is told what the keys do now.
        if idle && driving && !self.told[2] && kb != PadState::default() {
            self.told[2] = true;
            self.say_driving(now);
        }
        if !self.told[0] && kb != PadState::default() {
            self.told[0] = true;
            let lines = ["Click into the game once, then the mouse moves the camera", KEYS_ARE_THERE];
            self.notice.say(&lines[usize::from(!self.mouse)..], now);
        }
        if steer_ramp_enabled() {
            let dt_s = if self.last_steer_us != 0 {
                (now.saturating_sub(self.last_steer_us) as f32 * 1e-6).clamp(0.001, 0.1)
            } else {
                0.008
            };
            self.steer_x = ramp_steer(self.steer_x, kb.left_x, dt_s);
            kb.left_x = self.steer_x;
        } else {
            self.steer_x = kb.left_x;
        }
        self.last_steer_us = now;
        let pad = if scripted.is_empty() { kb } else { merge_pad(kb, fallback(&scripted)) };
        // To the map: its own button, or by the pause menu.
        self.map.asks = pad.buttons & (VIEW | MENU) != 0;
        pad
    }

    /// Which keys are on.
    fn say_driving(&mut self, now: u64) {
        if self.own.bindings.own() {
            let lines = with_labels(&self.own.bindings, |own| own.driving(&self.driving));
            self.notice.say(&lines.each_ref().map(String::as_str), now);
        } else {
            self.notice.say(&self.driving.lines(self.mouse), now);
        }
    }

    /// mac: the mouse on the stand-in pad. With the driving keys its left button shoots as it does in a car, and the right
    /// one does nothing. Comes before the keys: who has clicked is not told to click. `pc`: with the PC layout.
    fn mouse_on_pad(&mut self, mut mouse: PadState, now: u64, pc: bool) -> PadState {
        let own = pc && self.own.on();
        let clicked = own && (mouse != PadState::default() || self.own.on_mouse());
        if own {
            mouse = self.own.mouse(mouse, self.driving.on());
        }
        if self.driving.on() {
            if mouse.right_trigger > 0.0 && !self.driving.quiet() {
                mouse.buttons |= RIGHT_SHOULDER;
            }
            (mouse.left_trigger, mouse.right_trigger) = (0.0, 0.0);
        }
        if pc && !self.told[1] && (mouse != PadState::default() || clicked) {
            (self.told[0], self.told[1]) = (true, true);
            self.notice.say(&["The mouse moves the camera, and F8 (fn+F8) gives the pointer back", KEYS_ARE_THERE], now);
        }
        mouse
    }

    /// mac: a click into the picture has hidden the pointer (`hidden`). Where the mouse plays, its first move says how the
    /// pointer comes back. Where it does not, nothing else would.
    fn pointer(&mut self, hidden: bool, now: u64) {
        if hidden && !self.mouse && !self.told[1] {
            self.told[1] = true;
            self.notice.say(&["The mouse does nothing here, and F8 (fn+F8) gives the pointer back"], now);
        }
    }

    /// Records a device's state: a reading when it changed, callbacks when
    /// the device came or went.
    fn update(
        &mut self,
        devices: &[Device; DEVICES],
        index: usize,
        value: Option<Value>,
        now: u64,
        events: &mut Vec<Event>,
    ) {
        let slot = &mut self.slots[index];
        let was = slot.connected;
        slot.connected = value.is_some();
        if let Some(value) = value
            && (!was || slot.history.back().is_none_or(|r| r.value != value))
        {
            slot.sequence += 1;
            if slot.history.len() == HISTORY {
                slot.history.pop_front();
            }
            slot.history.push_back(Ref::new(Reading {
                vtable: &READING,
                refs: AtomicU32::new(1),
                device: &devices[index],
                sequence: slot.sequence,
                timestamp: now,
                value,
            }));
        }
        if was != slot.connected {
            tracing::info!(device = index, connected = !was, "input device");
            let (current, previous) = if was {
                (0, STATUS_CONNECTED)
            } else {
                (STATUS_CONNECTED, 0)
            };
            events.extend(
                self.callbacks
                    .iter()
                    .filter(|r| r.matches(devices, index) && r.status & STATUS_CONNECTED != 0)
                    .map(|r| r.event(index, now, current, previous)),
            );
        }
    }
}

#[cfg(windows)]
fn host() -> Box<dyn Source> {
    Box::new(host::Host::default())
}

#[cfg(not(windows))]
fn host() -> Box<dyn Source> {
    struct Nothing;
    impl Source for Nothing {
        fn pad(&mut self, _: usize) -> Option<PadState> {
            None
        }
        fn keys(&mut self) -> Vec<KeyState> {
            Vec::new()
        }
        fn rumble(&mut self, _: usize, _: u16, _: u16) {}
    }
    Box::new(Nothing)
}

static HUB: LazyLock<&'static Hub> = LazyLock::new(|| Hub::start(host()));

type This = *const Object;
type Out = *mut *const c_void;

/// The DLL's only export (ordinal 1): the input object, static and shared.
pub extern "system" fn GameInputCreate(out: *mut This) -> HRESULT {
    tracing::info!("GameInputCreate");
    if out.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: checked non-null; the title passes room for a pointer.
    unsafe { out.write(&HUB.object) };
    S_OK
}

fn hub(this: This) -> &'static Hub {
    // SAFETY: `this` is a hub's object; hubs are never freed.
    unsafe { &*(*this).hub }
}

/// Clears a COM out pointer and returns `hr`.
fn fail(out: Out, hr: HRESULT) -> HRESULT {
    if !out.is_null() {
        // SAFETY: checked non-null; the title passes room for a pointer.
        unsafe { out.write(std::ptr::null()) };
    }
    hr
}

/// Gives the title a reference to `reading`, or fails as with none.
fn hand(out: Out, reading: Option<&Ref>) -> HRESULT {
    match reading {
        _ if out.is_null() => E_INVALIDARG,
        Some(reading) => {
            // SAFETY: checked non-null; the title passes room for a pointer.
            unsafe { out.write(reading.share().cast()) };
            S_OK
        }
        None => fail(out, READING_NOT_FOUND),
    }
}

extern "system" fn no_interface(_: *const c_void, _iid: *const c_void, out: Out) -> HRESULT {
    tracing::warn!("input QueryInterface not implemented");
    fail(out, E_NOINTERFACE)
}
/// The input object and devices live as long as the process.
extern "system" fn add_ref(_: *const c_void) -> u32 {
    1
}

extern "system" fn timestamp(_: This) -> u64 {
    now()
}

extern "system" fn current_reading(
    this: This,
    kind: u32,
    device: *const Device,
    out: Out,
) -> HRESULT {
    let hub = hub(this);
    // mac: `WINMAC_ANTI_LAG`: the title begins a picture with this and is held here, before it knows any input.
    winmac_gpu::anti_lag::looks(input_fresh().then_some(|| hub.freshen()));
    super::sound_picture::looked();
    let mut state = hub.state();
    let newest = |i: usize| {
        state.slots[i]
            .history
            .back()
            .filter(|r| r.kind() & kind != 0)
    };
    let found = if device.is_null() {
        (0..DEVICES)
            .filter(|&i| state.slots[i].connected)
            .filter_map(newest)
            .max_by_key(|r| r.timestamp)
    } else {
        match hub.index(device) {
            None => return fail(out, E_INVALIDARG),
            Some(i) if !state.slots[i].connected => return fail(out, DEVICE_DISCONNECTED),
            Some(i) => newest(i),
        }
    };
    tracing::trace!(
        kind = format_args!("{kind:#x}"),
        device = ?hub.index(device),
        sequence = found.map(|r| r.sequence),
        "current reading"
    );
    let handed = found.and_then(|r| hub.index(r.device));
    let hr = hand(out, found);
    if hr == S_OK
        && let Some(index) = handed
    {
        state.mac.handed(index, now());
    }
    hr
}

/// The reading after (`forward`) or before `reference`: on `device`, or with
/// none given on any device, in time order (ties by device, then sequence).
fn relative(
    this: This,
    reference: *const Reading,
    kind: u32,
    device: *const Device,
    out: Out,
    forward: bool,
) -> HRESULT {
    if reference.is_null() {
        return fail(out, E_INVALIDARG);
    }
    let hub = hub(this);
    // SAFETY: a reading we handed out and the title still holds.
    let reference = unsafe { &*reference };
    let Some(index) = hub.index(reference.device) else {
        return fail(out, E_INVALIDARG);
    };
    if !device.is_null() && !std::ptr::eq(device, reference.device) {
        return fail(out, E_INVALIDARG);
    }
    let state = hub.state();
    // The documentation's own loop lets go of its pad on every error but
    // READING_NOT_FOUND: that one also means a pad nobody touches.
    if !device.is_null() && !state.slots[index].connected {
        return fail(out, DEVICE_DISCONNECTED);
    }
    if state.slots[index]
        .history
        .front()
        .is_none_or(|oldest| reference.sequence < oldest.sequence)
    {
        return fail(out, REFERENCE_TOO_OLD);
    }
    // On one device this order is its sequence order.
    let at = (reference.timestamp, index, reference.sequence);
    let devices = if device.is_null() {
        0..DEVICES
    } else {
        index..index + 1
    };
    let candidates = devices
        .flat_map(|i| {
            let history = &state.slots[i].history;
            history
                .iter()
                .map(move |r| ((r.timestamp, i, r.sequence), r))
        })
        .filter(|(_, r)| r.kind() & kind != 0);
    let found = if forward {
        candidates
            .filter(|(key, _)| *key > at)
            .min_by_key(|(key, _)| *key)
    } else {
        candidates
            .filter(|(key, _)| *key < at)
            .max_by_key(|(key, _)| *key)
    };
    hand(out, found.map(|(_, r)| r))
}
extern "system" fn next_reading(
    this: This,
    reference: *const Reading,
    kind: u32,
    device: *const Device,
    out: Out,
) -> HRESULT {
    relative(this, reference, kind, device, out, true)
}
extern "system" fn previous_reading(
    this: This,
    reference: *const Reading,
    kind: u32,
    device: *const Device,
    out: Out,
) -> HRESULT {
    relative(this, reference, kind, device, out, false)
}
/// The device's reading at `time`, among those still kept.
extern "system" fn temporal_reading(
    this: This,
    time: u64,
    device: *const Device,
    out: Out,
) -> HRESULT {
    let hub = hub(this);
    let Some(index) = hub.index(device) else {
        return fail(out, E_INVALIDARG);
    };
    let mut state = hub.state();
    let history = &state.slots[index].history;
    let reads_latest = history.back().is_some_and(|r| r.timestamp <= time);
    let hr = hand(out, history.iter().rev().find(|r| r.timestamp <= time));
    // Reading an older snapshot does not acknowledge the pending latch.
    if hr == S_OK && reads_latest {
        state.mac.handed(index, now());
    }
    hr
}

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

fn token(out: *mut u64) -> HRESULT {
    if !out.is_null() {
        // SAFETY: checked non-null.
        unsafe { out.write(NEXT_TOKEN.fetch_add(1, Ordering::Relaxed)) };
    }
    S_OK
}

// shortcut: reading callbacks never run; the title registers none
// (it polls).
extern "system" fn register_reading(
    _: This,
    _device: *const c_void,
    _kind: u32,
    _threshold: f32,
    _context: *mut c_void,
    _callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    tracing::warn!("input reading callbacks are never called");
    token(out)
}

/// Device callbacks run on our poll thread when a device comes or goes.
/// Enumeration reports the devices already there: blocking on the caller's
/// thread before we return (the title registers holding a lock its callback
/// takes again), asynchronous on the next poll.
extern "system" fn register_device(
    this: This,
    device: *const Device,
    kind: u32,
    status: u32,
    enumeration: u32,
    context: *mut c_void,
    callback: Option<DeviceCallback>,
    out: *mut u64,
) -> HRESULT {
    let Some(callback) = callback else {
        return E_INVALIDARG;
    };
    let hub = hub(this);
    let registration = Registration {
        token: NEXT_TOKEN.fetch_add(1, Ordering::Relaxed),
        device: device as usize,
        kind,
        status,
        context: context as usize,
        callback,
    };
    let mut found = Vec::new();
    {
        let mut state = hub.state();
        if enumeration != 0 && status & STATUS_CONNECTED != 0 {
            let now = now();
            found = (0..DEVICES)
                .filter(|&i| state.slots[i].connected && registration.matches(&hub.devices, i))
                .map(|i| registration.event(i, now, STATUS_CONNECTED, 0))
                .collect();
        }
        tracing::info!(
            kind = format_args!("{kind:#x}"),
            enumeration,
            devices = found.len(),
            "input device callback"
        );
        state.callbacks.push(registration);
        if enumeration == ASYNC_ENUMERATION {
            state.pending.append(&mut found);
        }
    }
    if !out.is_null() {
        // SAFETY: checked non-null.
        unsafe { out.write(registration.token) };
    }
    hub.deliver(found);
    S_OK
}
/// Guide button and keyboard layout callbacks: neither ever changes here.
extern "system" fn register_other(
    _: This,
    _device: *const c_void,
    _context: *mut c_void,
    _callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    token(out)
}

fn forget(this: This, token: u64) {
    let mut state = hub(this).state();
    state.callbacks.retain(|r| r.token != token);
    state.pending.retain(|e| e.registration.token != token);
}
extern "system" fn stop_callback(this: This, token: u64) {
    forget(this, token);
}
/// Stops the callback, then waits up to `timeout` µs for a call of it that
/// is running; false on time-out, or from inside that callback (it cannot
/// wait for itself), as documented. Either way it is never called again.
extern "system" fn unregister_callback(this: This, token: u64, timeout: u64) -> bool {
    forget(this, token);
    let hub = hub(this);
    let me = std::thread::current().id();
    let deadline = Instant::now().checked_add(Duration::from_micros(timeout));
    let mut state = hub.state();
    loop {
        let running = state.running.iter().filter(|r| r.0 == token);
        if running.clone().any(|r| r.1 == me) {
            return false;
        }
        if running.count() == 0 {
            return true;
        }
        state = match deadline {
            None => hub
                .returned
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner),
            Some(deadline) => {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    return false;
                };
                let waited = hub.returned.wait_timeout(state, left);
                waited.unwrap_or_else(PoisonError::into_inner).0
            }
        };
    }
}

/// Dispatcher and aggregate device: no title of ours asks for them.
extern "system" fn create_dispatcher(_: This, out: Out) -> HRESULT {
    tracing::warn!("input dispatcher not implemented");
    fail(out, E_NOTIMPL)
}
extern "system" fn create_aggregate(_: This, _kind: u32, out: Out) -> HRESULT {
    tracing::warn!("aggregate input device not implemented");
    fail(out, E_NOTIMPL)
}
extern "system" fn find_by_id(this: This, id: *const [u8; 32], out: Out) -> HRESULT {
    if id.is_null() || out.is_null() {
        return fail(out, E_INVALIDARG);
    }
    // SAFETY: checked non-null; the title passes a device id.
    let id = unsafe { &*id };
    match hub(this).devices.iter().find(|d| d.info.id == *id) {
        Some(device) => {
            // SAFETY: checked non-null.
            unsafe { out.write((device as *const Device).cast()) };
            S_OK
        }
        None => fail(out, DEVICE_NOT_FOUND),
    }
}
/// Lookup by object, platform handle or platform string: our devices have
/// none of these.
extern "system" fn find_device(_: This, _value: *const c_void, out: Out) -> HRESULT {
    fail(out, DEVICE_NOT_FOUND)
}
extern "system" fn enable_oem_device(
    _: This,
    _vendor: u16,
    _product: u16,
    _interface: u8,
    _collection: u8,
) -> HRESULT {
    S_OK
}
extern "system" fn set_focus_policy(_: This, _policy: u32) {}

static INPUT: Table<22> = Table([
    no_interface as *const (),        // 0x00
    add_ref as *const (),             // 0x08 AddRef
    add_ref as *const (),             // 0x10 Release
    timestamp as *const (),           // 0x18
    current_reading as *const (),     // 0x20
    next_reading as *const (),        // 0x28
    previous_reading as *const (),    // 0x30
    temporal_reading as *const (),    // 0x38
    register_reading as *const (),    // 0x40
    register_device as *const (),     // 0x48
    register_other as *const (),      // 0x50 guide button
    register_other as *const (),      // 0x58 keyboard layout
    stop_callback as *const (),       // 0x60
    unregister_callback as *const (), // 0x68
    create_dispatcher as *const (),   // 0x70
    create_aggregate as *const (),    // 0x78
    find_by_id as *const (),          // 0x80
    find_device as *const (),         // 0x88 by object
    find_device as *const (),         // 0x90 by platform handle
    find_device as *const (),         // 0x98 by platform string
    enable_oem_device as *const (),   // 0xa0
    set_focus_policy as *const (),    // 0xa8
]);

extern "system" fn device_info(this: *const Device) -> *const DeviceInfo {
    // SAFETY: one of our devices.
    unsafe { &(*this).info }
}
extern "system" fn device_status(this: *const Device) -> u32 {
    // SAFETY: one of our devices.
    let device = unsafe { &*this };
    if device.hub().state().slots[device.index].connected {
        STATUS_CONNECTED
    } else {
        0
    }
}
// shortcut: trigger motors are dropped (XInput has none). The host API that
// drives them without a redistributable is Windows.Gaming.Input (WinRT
// `Gamepad.Vibration`), which needs WinRT bindings this crate lacks outside
// diagnostics builds; the title sends trigger levels in slot 0x50.
extern "system" fn set_rumble(this: *const Device, params: *const [f32; 4]) {
    // SAFETY: one of our devices.
    let device = unsafe { &*this };
    // macOS port: the one pad is every host pad (`WINMAC_ONE_PAD`).
    let one_pad = device.hub().one_pad && device.index == FALLBACK;
    if device.index >= PADS && !one_pad {
        return;
    }
    let [low, high, left_trigger, right_trigger] = if params.is_null() {
        [0.0; 4]
    } else {
        // SAFETY: checked non-null; four motor levels.
        unsafe { *params }
    };
    triggers::motors([low, high, left_trigger, right_trigger]);
    // The host pads the one pad takes in (asking the host again here would
    // move the pad watchdog's and watch's counts).
    let hosts = if one_pad {
        device.hub().state().seen_input
    } else {
        [false; PADS]
    };
    let mut source = lock(&device.hub().source);
    if one_pad {
        for slot in (0..PADS).filter(|&slot| hosts[slot]) {
            source.rumble4(slot, low, high, left_trigger, right_trigger);
        }
    } else {
        source.rumble4(device.index, low, high, left_trigger, right_trigger);
    }
}
extern "system" fn unsupported<const SLOT: usize>(_: *const c_void) -> HRESULT {
    tracing::warn!(
        slot = format_args!("{SLOT:#x}"),
        "input device method not implemented"
    );
    E_NOTIMPL
}

static DEVICE: Table<21> = Table([
    no_interface as *const (),        // 0x00
    add_ref as *const (),             // 0x08 AddRef
    add_ref as *const (),             // 0x10 Release
    device_info as *const (),         // 0x18
    device_status as *const (),       // 0x20
    unsupported::<0x28> as *const (), // battery
    unsupported::<0x30> as *const (), // force feedback
    unsupported::<0x38> as *const (), //
    unsupported::<0x40> as *const (), //
    unsupported::<0x48> as *const (), // haptics
    set_rumble as *const (),          // 0x50
    unsupported::<0x58> as *const (), // input synchronization
    unsupported::<0x60> as *const (), //
    unsupported::<0x68> as *const (), // power off
    unsupported::<0x70> as *const (), // raw device access
    unsupported::<0x78> as *const (), //
    unsupported::<0x80> as *const (), //
    unsupported::<0x88> as *const (), //
    unsupported::<0x90> as *const (), //
    unsupported::<0x98> as *const (), //
    unsupported::<0xa0> as *const (), //
]);

fn reading<'a>(this: *const Reading) -> &'a Reading {
    // SAFETY: a reading we handed out and the title still holds.
    unsafe { &*this }
}
extern "system" fn reading_add_ref(this: *const Reading) -> u32 {
    reading(this).refs.fetch_add(1, Ordering::Relaxed) + 1
}
extern "system" fn reading_release(this: *const Reading) -> u32 {
    let left = reading(this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        // SAFETY: the last reference is gone; `Ref::new` boxed it.
        drop(unsafe { Box::from_raw(this.cast_mut()) });
    }
    left
}
extern "system" fn input_kind(this: *const Reading) -> u32 {
    reading(this).kind()
}
extern "system" fn sequence_number(this: *const Reading, kind: u32) -> u64 {
    let reading = reading(this);
    if reading.kind() & kind != 0 {
        reading.sequence
    } else {
        0
    }
}
extern "system" fn reading_timestamp(this: *const Reading) -> u64 {
    reading(this).timestamp
}
extern "system" fn reading_device(this: *const Reading, out: *mut *const Device) {
    if !out.is_null() {
        // SAFETY: checked non-null; devices need no reference.
        unsafe { out.write(reading(this).device) };
    }
}
extern "system" fn key_count(this: *const Reading) -> u32 {
    match &reading(this).value {
        Value::Keys(keys) => keys.len() as u32,
        Value::Pad(_) => 0,
    }
}
extern "system" fn key_state(this: *const Reading, count: u32, out: *mut KeyState) -> u32 {
    let Value::Keys(keys) = &reading(this).value else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    let n = keys.len().min(count as usize);
    // SAFETY: the title passes room for `count` keys.
    unsafe { std::ptr::copy_nonoverlapping(keys.as_ptr(), out, n) };
    n as u32
}
extern "system" fn gamepad_state(this: *const Reading, out: *mut PadState) -> bool {
    match &reading(this).value {
        Value::Pad(state) if !out.is_null() => {
            // SAFETY: checked non-null.
            unsafe { out.write(*state) };
            true
        }
        _ => false,
    }
}
/// Kinds our devices do not have: no count, no state.
extern "system" fn nothing(_: *const c_void) -> usize {
    0
}

static READING: Table<25> = Table([
    no_interface as *const (),      // 0x00
    reading_add_ref as *const (),   // 0x08
    reading_release as *const (),   // 0x10
    input_kind as *const (),        // 0x18
    sequence_number as *const (),   // 0x20
    reading_timestamp as *const (), // 0x28
    reading_device as *const (),    // 0x30
    nothing as *const (),           // 0x38 raw report
    nothing as *const (),           // 0x40 controller axes, buttons, switches
    nothing as *const (),           // 0x48
    nothing as *const (),           // 0x50
    nothing as *const (),           // 0x58
    nothing as *const (),           // 0x60
    nothing as *const (),           // 0x68
    key_count as *const (),         // 0x70
    key_state as *const (),         // 0x78
    nothing as *const (),           // 0x80 mouse
    nothing as *const (),           // 0x88 touch
    nothing as *const (),           // 0x90
    nothing as *const (),           // 0x98 motion
    nothing as *const (),           // 0xa0 arcade stick
    nothing as *const (),           // 0xa8 flight stick
    gamepad_state as *const (),     // 0xb0
    nothing as *const (),           // 0xb8 racing wheel
    nothing as *const (),           // 0xc0 UI navigation
]);

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "gameinput",
        dlls: &["gameinput.dll"],
        // Titles import it by ordinal only.
        exports: vec![HleExport {
            name: "#1",
            address: GameInputCreate as *const () as usize,
        }],
    }
}

/// Host input: XInput pads, the keyboard while our process has focus.
#[cfg(windows)]
mod host {
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetLastInputInfo, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, LASTINPUTINFO, MAPVK_VK_TO_VSC_EX,
        MAPVK_VK_TO_CHAR, MapVirtualKeyW, keybd_event,
    };
    use windows_sys::Win32::UI::Input::XboxController::{
        XINPUT_GAMEPAD, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK,
        XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
        XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB,
        XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START,
        XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y, XINPUT_STATE, XINPUT_VIBRATION, XInputGetState,
        XInputSetState,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, SetCursorPos,
    };

    use super::controller::{Choice, Way, choice};
    use super::dualsense::Route;
    use super::*;

    /// Asking XInput about an empty slot is slow; look again this often.
    const EMPTY_SLOT_RECHECK: Duration = Duration::from_secs(1);

    const BUTTONS: [(u16, u32); 14] = [
        (XINPUT_GAMEPAD_START, MENU),
        (XINPUT_GAMEPAD_BACK, VIEW),
        (XINPUT_GAMEPAD_A, A),
        (XINPUT_GAMEPAD_B, B),
        (XINPUT_GAMEPAD_X, X),
        (XINPUT_GAMEPAD_Y, Y),
        (XINPUT_GAMEPAD_DPAD_UP, UP),
        (XINPUT_GAMEPAD_DPAD_DOWN, DOWN),
        (XINPUT_GAMEPAD_DPAD_LEFT, LEFT),
        (XINPUT_GAMEPAD_DPAD_RIGHT, RIGHT),
        (XINPUT_GAMEPAD_LEFT_SHOULDER, LEFT_SHOULDER),
        (XINPUT_GAMEPAD_RIGHT_SHOULDER, RIGHT_SHOULDER),
        (XINPUT_GAMEPAD_LEFT_THUMB, LEFT_STICK),
        (XINPUT_GAMEPAD_RIGHT_THUMB, RIGHT_STICK),
    ];

    /// Raw values, no dead zone: titles apply their own.
    pub(super) fn convert(pad: &XINPUT_GAMEPAD) -> PadState {
        let stick = |v: i16| (f32::from(v) / 32767.0).max(-1.0);
        PadState {
            buttons: BUTTONS
                .iter()
                .filter(|(host, _)| pad.wButtons & host != 0)
                .fold(0, |all, (_, bit)| all | bit),
            left_trigger: f32::from(pad.bLeftTrigger) / 255.0,
            right_trigger: f32::from(pad.bRightTrigger) / 255.0,
            left_x: stick(pad.sThumbLX),
            left_y: stick(pad.sThumbLY),
            right_x: stick(pad.sThumbRX),
            right_y: stick(pad.sThumbRY),
        }
    }

    /// The triggers `(right, left)` of a poll's buttons: the left button (bit 0) is RT, the right button (bit 1)
    /// LT, each a full press.
    fn mouse_triggers(m: &winmac_gpu::MetalMouse) -> (f32, f32) {
        (f32::from(u8::from(m.buttons & 1 != 0)), f32::from(u8::from(m.buttons & 2 != 0)))
    }

    #[derive(Default)]
    struct MousePad {
        locked: bool,
        toggle_held: bool,
        last_pos: Option<(i32, i32)>,
        wheel: u32,
        last_wheel: u32,
        speed: MouseSpeed,
        /// The buttons at its side ([`Source::mouse_sides`]).
        sides: u32,
        /// How often the title reads its pad (µs).
        frame: u64,
        was_captured: bool,
        /// Where the way of the mouse is the angle of the camera (`WINMAC_MOUSE_CURVE`).
        turn: look::Turn,
    }

    impl MousePad {
        /// `WINMAC_MOUSE_PAD` ([`mouse_plays`]): mouse look and buttons on the
        /// keyboard's stand-in pad.
        fn enabled() -> bool {
            static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            *ON.get_or_init(|| {
                let on = mouse_plays();
                if on {
                    tracing::info!(
                        sens = Self::sensitivity(),
                        deadzone = Self::deadzone(),
                        keymap = if pc_keymap_enabled() { "pc" } else { "legacy" },
                        "mouse-to-gamepad look enabled (WINMAC_MOUSE_PAD): click game window to capture cursor, LMB=RT, RMB=LT, MMB=R3, Scroll=LB/RB, F8 or Option+Esc releases"
                    );
                } else {
                    tracing::info!("the mouse does nothing in the game (WINMAC_MOUSE_PAD); with \"WINMAC_MOUSE_PAD=pointer\" a click still hides the pointer");
                }
                on
            })
        }

        fn sensitivity() -> f64 {
            static SENS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
            *SENS.get_or_init(|| {
                std::env::var("WINMAC_MOUSE_SENS")
                    .ok()
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .map(|v| {
                        // Support legacy tiny values (e.g. 0.025) as relative multiplier around 0.025.
                        if v < 0.1 {
                            (v / 0.025).clamp(0.1, 8.0)
                        } else {
                            v.clamp(0.1, 8.0)
                        }
                    })
                    .unwrap_or(1.0)
            })
        }

        fn deadzone() -> f64 {
            static DZ: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
            *DZ.get_or_init(|| {
                std::env::var("WINMAC_MOUSE_DEADZONE")
                    .ok()
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .map(|v| v.clamp(0.0, 0.45))
                    .unwrap_or(DEFAULT_MOUSE_DEADZONE)
            })
        }

        fn look(&mut self, dx: f64, dy: f64) -> (f32, f32) {
            let sens = super::controls::mouse_speed(Self::sensitivity());
            if let Some(stick) = self.turn.step(&mut self.speed, now(), [dx, dy], self.frame, sens) {
                return stick;
            }
            let (vx, vy) = self.speed.step(now(), dx, dy, self.frame);
            mouse_velocity_stick(vx, vy, sens, Self::deadzone())
        }

        fn poll(&mut self) -> PadState {
            let on = Self::enabled();
            self.sides = 0;
            // Prefer native macOS AppKit relative mouse deltas + click-to-capture
            // + scroll wheel via the Metal bridge when active.
            if let Some(m) = winmac_gpu::metal_poll_mouse() {
                if m.captured != self.was_captured {
                    self.was_captured = m.captured;
                    tracing::info!(captured = m.captured, "mouse look: cursor capture");
                }
                if !m.captured || !on {
                    self.wheel = 0;
                    self.last_wheel = 0;
                    self.speed = MouseSpeed::default();
                    return PadState::default();
                }
                let (right_x, right_y) = self.look(m.dx, m.dy);
                let mut btns = scroll_pulse(m.scroll_y, &mut self.wheel, &mut self.last_wheel);
                if m.buttons & 4 != 0 {
                    btns |= RIGHT_STICK; // MMB -> R3 (look behind / zoom)
                }
                self.sides = m.buttons & (8 | 16);
                let (right_trigger, left_trigger) = mouse_triggers(&m);
                return PadState {
                    buttons: btns,
                    right_trigger, // LMB -> RT
                    left_trigger,  // RMB -> LT
                    right_x,
                    right_y,
                    ..Default::default()
                };
            }
            // mac: under the Metal backend the bridge is the mouse's only source (before its window's monitor
            // is in, nothing); the Win32 cursor below is for the D3D12 host.
            if !on || std::env::var("WINMAC_GPU").is_ok_and(|v| v.eq_ignore_ascii_case("metal")) {
                return PadState::default();
            }
            let Some(hwnd) = focused_window() else {
                self.locked = false;
                self.toggle_held = false;
                self.last_pos = None;
                self.speed = MouseSpeed::default();
                return PadState::default();
            };
            let mut rect = RECT::default();
            let mut tl = POINT { x: 0, y: 0 };
            let mut br = POINT { x: 0, y: 0 };
            let mut pt = POINT { x: 0, y: 0 };
            // SAFETY: plain Win32 window/cursor queries on valid pointers.
            let ok = unsafe {
                if GetClientRect(hwnd, &mut rect) == 0 {
                    false
                } else {
                    br.x = rect.right;
                    br.y = rect.bottom;
                    ClientToScreen(hwnd, &mut tl) != 0
                        && ClientToScreen(hwnd, &mut br) != 0
                        && GetCursorPos(&mut pt) != 0
                }
            };
            if !ok || br.x <= tl.x || br.y <= tl.y {
                self.last_pos = None;
                return PadState::default();
            }
            let in_client = pt.x >= tl.x && pt.x < br.x && pt.y >= tl.y && pt.y < br.y;
            let cx = tl.x + (br.x - tl.x) / 2;
            let cy = tl.y + (br.y - tl.y) / 2;

            // SAFETY: plain key-state queries.
            let key_down = |vk: i32| unsafe { GetAsyncKeyState(vk) } < 0;
            let f8 = key_down(0x77); // VK_F8
            let mbtn = in_client && key_down(0x04); // VK_MBUTTON
            let esc = key_down(0x1B); // VK_ESCAPE

            let toggle_now = f8 || mbtn;
            if toggle_now && !self.toggle_held {
                self.locked = !self.locked;
                if self.locked {
                    // SAFETY: centers cursor inside our focused client area.
                    unsafe { SetCursorPos(cx, cy) };
                    self.last_pos = Some((cx, cy));
                } else {
                    self.last_pos = None;
                }
            }
            self.toggle_held = toggle_now;
            if esc && self.locked {
                self.locked = false;
                self.last_pos = None;
            }

            let (dx, dy) = if self.locked {
                let d = (pt.x - cx, pt.y - cy);
                if d != (0, 0) {
                    // SAFETY: re-centers cursor for continuous 360-degree look.
                    unsafe { SetCursorPos(cx, cy) };
                }
                self.last_pos = Some((cx, cy));
                d
            } else if in_client {
                let d = self
                    .last_pos
                    .map_or((0, 0), |(lx, ly)| (pt.x - lx, pt.y - ly));
                self.last_pos = Some((pt.x, pt.y));
                d
            } else {
                self.last_pos = None;
                self.speed = MouseSpeed::default();
                return PadState::default();
            };

            let (right_x, right_y) = self.look(f64::from(dx), f64::from(dy));
            let right_trigger = if key_down(0x01) { 1.0 } else { 0.0 }; // VK_LBUTTON -> RT
            let left_trigger = if key_down(0x02) { 1.0 } else { 0.0 }; // VK_RBUTTON -> LT
            PadState {
                left_trigger,
                right_trigger,
                right_x,
                right_y,
                ..Default::default()
            }
        }
    }

    #[derive(Default)]
    pub(super) struct Host {
        /// macOS port: `WINMAC_PAD_SCRIPT`.
        pad_script: super::script::PadScript,
        empty_until: [Option<Instant>; PADS],
        /// macOS port: `WINMAC_INPUT_REFOCUS`.
        refocus: super::mac::Refocus,
        /// macOS port: `WINMAC_INPUT_WATCH`.
        watch: super::mac::Watch,
        /// macOS port: `WINMAC_PAD_REARM`.
        rearm: super::mac::PadRearm,
        /// Virtual-gamepad right stick and triggers from host mouse.
        mouse: MousePad,
        /// Native macOS DualSense slot-0 router (`WINMAC_DUALSENSE=1`).
        pub(super) native: super::dualsense::NativePad,
        /// The scripted keys in the last `keys`.
        script: Vec<u8>,
        /// macOS port: `WINMAC_CONTROLLER=auto`: the way awake, and Wine's pads.
        auto: super::controller::Auto,
        pads: super::controller::Pads,
        /// macOS port: `WINMAC_CONTROLLER`: which polls read the keyboard.
        key_gate: super::controller::KeyGate,
        /// macOS port: `WINMAC_PAD_RESCUE`: the decisions, and the native way once it was needed.
        rescue: super::controller::Rescue,
        rescuer: Option<super::dualsense::NativePad>,
        /// macOS port: XInput's rumble as the title asked for it, and the settings that it goes by (`WINMAC_PAD_SETTINGS`).
        asked: [[f32; 2]; PADS],
        settings: u32,
    }

    /// macOS port: `WINMAC_HOST_PADS=0` leaves every XInput slot empty, so
    /// only the keyboard's stand-in pad exists (bench runs: a controller
    /// waking over Bluetooth took over from the scripted keys and paused
    /// The title, queue89 29 Nov).
    fn host_pads() -> bool {
        static HOST_PADS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *HOST_PADS.get_or_init(|| std::env::var("WINMAC_HOST_PADS").as_deref() != Ok("0"))
    }

    /// The tick of the host's last keyboard or mouse input (Wine keeps it; reports of pads do not count).
    pub(super) fn last_input() -> Option<u32> {
        let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: a structure with its size set.
        (unsafe { GetLastInputInfo(&mut info) } != 0).then_some(info.dwTime)
    }

    impl Host {
        /// `WINMAC_CONTROLLER=auto`, once a poll: the way that is awake.
        fn choose(&mut self, native: bool) {
            let now = now();
            let (listed, changes) = if self.auto.wants_list(native) { self.pads.poll(now) } else { self.pads.last() };
            let was = self.auto.way();
            let order = self.auto.step(native, listed, changes, now);
            if self.auto.way() == Way::XInput && was != Way::XInput {
                self.empty_until = [None; PADS];
            }
            if let Some(order) = order {
                self.rearm.order(order, now);
            }
        }

        /// Before slot 0 is read, with settings of the player's own: what XInput's pads are is said by Wine's list alone, and
        /// a change of the settings counts for what rumbles already.
        fn own_settings(&mut self) {
            if choice() == Choice::Xbox && super::padmap::in_use()[0] && self.xinput() {
                self.pads.poll(now());
            }
            let settings = super::padmap::settings_edition();
            if std::mem::replace(&mut self.settings, settings) != settings {
                for slot in 0..PADS {
                    if self.asked[slot] != [0.0; 2] {
                        self.rumble_as_wanted(slot);
                    }
                }
            }
        }

        fn rumble_as_wanted(&mut self, slot: usize) {
            let speed = |level: f32| (level.clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16;
            let [low, high] = self.asked[slot];
            let [low, high, ..] = super::padmap::out(self.pads.kind()).rumble([low, high, 0.0, 0.0]);
            self.rumble(slot, speed(low), speed(high));
        }

        /// Whether XInput may be called at all.
        fn xinput(&self) -> bool {
            !self.pad_script.on() && super::controller::xinput_on(choice(), self.auto.way(), host_pads())
        }
    }

    pub(super) fn key_state(vk: u8) -> KeyState {
        KeyState {
            // SAFETY: plain query.
            scan_code: unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC_EX) },
            virtual_key: vk,
            // shortcut: no characters (code point 0); the
            // title reads scan codes and virtual keys only.
            ..Default::default()
        }
    }

    /// What is written on the key `vk`; the highest bit says that it only puts an accent on the next letter.
    pub(super) fn sign(vk: u8) -> Option<char> {
        // SAFETY: plain query.
        let sign = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_CHAR) } & 0x7FFF_FFFF;
        char::from_u32(sign).filter(|c| !c.is_control() && !c.is_whitespace()).map(super::labels::capital)
    }

    /// macOS port: tells Wine that `vk` was let go.
    fn let_go(vk: u8) {
        // Wine goes by this flag, not by the key, for the right Shift, Ctrl and Alt.
        let right = if matches!(vk, 0xA1 | 0xA3 | 0xA5) { KEYEVENTF_EXTENDEDKEY } else { 0 };
        // SAFETY: a key event of our own, while no window of ours has the focus.
        unsafe { keybd_event(vk, 0, KEYEVENTF_KEYUP | right, 0) };
    }

    impl Source for Host {
        fn pad(&mut self, slot: usize) -> Option<PadState> {
            if self.pad_script.on() {
                return self.pad_script.pad(slot);
            }
            if !host_pads() {
                // macOS port: with a controller chosen, no XInput watchdog either.
                return if choice() == Choice::Unset { self.rearm.pad(slot, Some(None), now()) } else { None };
            }
            if slot == 0 {
                self.own_settings();
            }
            // macOS port: native DualSense owns slot 0 (emptying 1..PADS to prevent
            // Wine XInput double-input) and restores Wine fallback on disconnect.
            let route = self.native.poll_slot(slot);
            if choice() == Choice::Auto && slot == 0 {
                self.choose(matches!(route, Route::Native(_)));
            }
            match route {
                Route::Native(pad) => {
                    self.empty_until[slot] = None;
                    return Some(pad);
                }
                Route::Empty => return None,
                Route::Wine => {}
            }
            // macOS port: `WINMAC_CONTROLLER`: XInput is not this one's way, or not awake.
            if !self.xinput() {
                return None;
            }
            if self.empty_until[slot].is_some_and(|until| Instant::now() < until) {
                self.watch.pad(slot, None, now());
                return self.rearm.pad(slot, Some(None), now());
            }
            // macOS port: XInput is not asked while `WINMAC_PAD_REARM`
            // re-arms its reads; the slot reports what the watchdog says.
            if !self.rearm.may_ask(now()) {
                return self.rearm.pad(slot, None, now());
            }
            let mut state = XINPUT_STATE::default();
            // SAFETY: room for the state.
            let status = unsafe { XInputGetState(slot as u32, &mut state) };
            // Main XInput's initial HID enumeration has now completed (Wine's
            // setupapi `devinst_table` is initialized); unblock the pad-rearm
            // helper thread to load the second XInput module without racing.
            self.rearm.note_main_ready();
            if status != 0 {
                let _ = self.auto.awake(slot, None, None);
                self.empty_until[slot] = Some(Instant::now() + EMPTY_SLOT_RECHECK);
                self.watch.pad(slot, None, now());
                return self.rearm.pad(slot, Some(None), now());
            }
            self.empty_until[slot] = None;
            if let Some((low, high)) = self.rearm.rumble_again(slot) {
                self.rumble(slot, low, high);
            }
            let pad = convert(&state.Gamepad);
            let packet = state.dwPacketNumber;
            self.watch.pad(slot, Some((pad, packet)), now());
            let shown = self.rearm.pad(slot, Some(Some((pad, packet))), now());
            // macOS port: after a rest XInput still has the state from before it.
            self.auto.awake(slot, Some((pad, packet)), shown)
        }

        fn rescue(&mut self, pads: &mut [Option<PadState>; PADS]) {
            static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            let on = *ON.get_or_init(|| super::controller::rescue_on(choice(), std::env::var("WINMAC_PAD_RESCUE").ok().as_deref()));
            if !on || !self.xinput() {
                return;
            }
            let ask = || match self.rescuer.get_or_insert_with(super::dualsense::NativePad::any).poll_slot(0) {
                Route::Native(pad) => Some(pad),
                _ => None,
            };
            let (xinput, stood_in) = (pads.iter().any(Option::is_some), self.rescue.stands_in());
            pads[0] = pads[0].or(self.rescue.step(xinput, ask, now()));
            if stood_in && !self.rescue.stands_in() && let Some(native) = &mut self.rescuer {
                // The title's next speeds go to XInput: these would run on.
                native.rumble4(0, 0.0, 0.0, 0.0, 0.0);
            }
        }

        fn extra(&self, slot: usize) -> super::padmap::Extra {
            if self.pad_script.on() {
                return super::padmap::Extra::default();
            }
            let native = if self.rescue.stands_in() { self.rescuer.as_ref() } else { Some(&self.native) };
            let native = native.and_then(|n| n.extra(slot));
            native.unwrap_or(super::padmap::Extra { kind: self.pads.kind(), more: 0 })
        }

        fn adaptive(&self) -> bool {
            let native = if self.rescue.stands_in() { self.rescuer.as_ref() } else { Some(&self.native) };
            let extra = native.and_then(|n| n.extra(0));
            !self.pad_script.on() && extra.is_some_and(|e| e.kind == Some(super::padmap::Kind::DualSense))
        }

        fn keys(&mut self) -> Vec<KeyState> {
            // macOS port: scripted keys also in the normal build, so a test
            // run needs nobody at the keyboard (empty unless WINMAC_KEYS is set).
            let mut down = scripted();
            self.script.clone_from(&down);
            let focused = focused();
            let mut held = Vec::new();
            // macOS port: `WINMAC_HOST_KEYS=0` reads no key of the host's
            // keyboard, so only the scripted keys reach the title (bench runs:
            // keys pressed at the Mac while a scripted run had the focus walked
            // the man and swung the camera, 7 Dec). As `WINMAC_HOST_PADS=0`.
            static HOST_KEYS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            let read = focused && *HOST_KEYS.get_or_init(|| std::env::var("WINMAC_HOST_KEYS").as_deref() != Ok("0"));
            // macOS port: with `WINMAC_CONTROLLER` an idle keyboard costs next to nothing.
            let gated = choice() != Choice::Unset;
            if gated && !focused {
                self.key_gate.unfocused();
            }
            if read && (!gated || self.key_gate.reads(last_input(), now())) {
                // Left/right modifier keys only, as devices report them; no
                // mouse buttons (below 0x08).
                held = (0x08..=0xFE_u8)
                    .filter(|vk| !(0x10..=0x12).contains(vk) && !down.contains(vk))
                    // SAFETY: plain queries.
                    .filter(|&vk| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0)
                    .collect();
                self.key_gate.found(!held.is_empty());
            }
            self.refocus.filter(focused, &mut held).into_iter().for_each(let_go);
            down.extend(held);
            self.watch.keys(&down, now());
            down.into_iter().map(key_state).collect()
        }

        #[cfg(any(test, feature = "diagnostics"))]
        fn scripted_keys(&mut self) -> Vec<KeyState> {
            #[cfg(feature = "diagnostics")]
            {
                scripted().into_iter().map(key_state).collect()
            }
            #[cfg(not(feature = "diagnostics"))]
            {
                Vec::new()
            }
        }

        fn script_keys(&mut self) -> Vec<u8> {
            self.script.clone()
        }

        fn mouse_pad(&mut self) -> PadState {
            self.mouse.poll()
        }

        fn mouse_sides(&self) -> u32 {
            self.mouse.sides
        }

        fn pointer_hidden(&self) -> bool {
            self.mouse.was_captured
        }

        fn frame(&mut self, us: u64) {
            self.mouse.frame = us;
        }

        fn look_at(&mut self, at: look::At) {
            self.mouse.turn.at = at;
        }

        fn seat(&mut self) -> Option<super::Look> {
            // The old layout has no driving keys.
            if super::pc_keymap_enabled() { crate::seat::look(super::now()) } else { None }
        }

        fn rumble4(
            &mut self,
            slot: usize,
            low: f32,
            high: f32,
            left_trigger: f32,
            right_trigger: f32,
        ) {
            let speed = |level: f32| (level.clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16;
            if super::mac::rumble_dropped() {
                self.watch.rumble(slot, speed(low), speed(high), now());
                return;
            }
            let native = if self.rescue.stands_in() { self.rescuer.as_mut() } else { Some(&mut self.native) };
            let is_native = native.is_some_and(|n| n.rumble4(slot, low, high, left_trigger, right_trigger));
            self.asked[slot] = if is_native { [0.0; 2] } else { [low, high] };
            if is_native {
                self.watch.rumble(slot, speed(low), speed(high), now());
                return;
            }
            self.rumble_as_wanted(slot);
        }

        fn rumble(&mut self, slot: usize, low: u16, high: u16) {
            self.watch.rumble(slot, low, high, now());
            // macOS port: nor where XInput is not to be called (`WINMAC_CONTROLLER`): this call too starts its thread.
            if !self.xinput() {
                return;
            }
            // macOS port: `WINMAC_PAD_RUMBLE=0` drops it; not while
            // `WINMAC_PAD_REARM` re-arms XInput.
            if super::mac::rumble_dropped() || !self.rearm.rumble(slot, low, high, now()) {
                return;
            }
            let speeds = XINPUT_VIBRATION {
                wLeftMotorSpeed: low,
                wRightMotorSpeed: high,
            };
            // SAFETY: a valid vibration; an empty slot just fails.
            unsafe { XInputSetState(slot as u32, &speeds) };
        }
    }

    /// Debugging aid: `WINMAC_KEYS=<seconds>:<key>,...` holds each key for
    /// 0.2 s that long after input starts, with or without focus. A key is a
    /// letter, a digit, or `Enter`, `Esc`, `Tab`, `Back`, `Up`, `Down`,
    /// `Left`, `Right` (the stand-in pad's table maps them to buttons).
    /// In every build, so that unattended runs can get past the title's
    /// prompts; unset, it holds nothing.
    fn scripted() -> Vec<u8> {
        // macOS port: `<seconds>:<key>[:<seconds held>]`; a key is held
        // 0.2 s unless the entry says how long (a stick direction needs
        // seconds at a frame or two per second). `menu:<key>[:<every>
        // [:<draws>]]` presses at the start screens by what the frames show
        // (`menu`), alone or with timed entries.
        type Script = (Instant, Vec<super::script::Timed>, Mutex<Vec<super::menu::State>>);
        static SCRIPT: LazyLock<Script> = LazyLock::new(|| {
            let list = std::env::var("WINMAC_KEYS").unwrap_or_default();
            let mut menus = Vec::new();
            for entry in list.split(',').filter(|e| e.trim().starts_with("menu:")) {
                match super::menu::parse(entry, super::virtual_key) {
                    Some(menu) => menus.push(super::menu::State::new(menu)),
                    None => tracing::warn!(entry, "WINMAC_KEYS: a menu entry that does not parse; left out"),
                }
            }
            let keys = list.split(',').filter_map(super::script::timed).collect();
            (Instant::now(), keys, Mutex::new(menus))
        });
        let (start, keys, menus) = &*SCRIPT;
        let now = start.elapsed();
        let mut down: Vec<u8> = super::script::down(keys, now).collect();
        let mut menus = lock(menus);
        if !menus.is_empty() {
            let (frames, draws) = winmac_gpu::queue::last_presented();
            let waiting = winmac_gpu::pipeline::waiting();
            let sample = super::menu::Sample {
                frames,
                draws,
                waiting,
            };
            for menu in menus.iter_mut() {
                let (held, event) = menu.step(now.as_secs_f64(), sample);
                if let Some(event) = event {
                    tracing::info!("{}", menu.line(&event));
                }
                if held && !down.contains(&menu.menu.key) {
                    down.push(menu.menu.key);
                }
            }
        }
        down
    }

    /// Returns the foreground window if it belongs to our process and the title gets its keys.
    fn focused_window() -> Option<HWND> {
        let mut process = 0;
        // SAFETY: plain queries; a null window gives process 0.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            GetWindowThreadProcessId(hwnd, &mut process);
            (process == GetCurrentProcessId() && super::keys_for_title(hwnd as usize)).then_some(hwnd)
        }
    }

    /// The foreground window is one of ours (the title's or our fallback).
    pub(super) fn focused() -> bool {
        focused_window().is_some()
    }

    #[test]
    fn host_pads_convert_to_console_pads() {
        let pad = XINPUT_GAMEPAD {
            wButtons: XINPUT_GAMEPAD_A | XINPUT_GAMEPAD_START | XINPUT_GAMEPAD_DPAD_LEFT,
            bLeftTrigger: 255,
            sThumbLX: -32768,
            sThumbLY: 32767,
            ..Default::default()
        };
        let state = convert(&pad);
        assert_eq!(state.buttons, A | MENU | LEFT);
        assert_eq!(
            (
                state.left_trigger,
                state.left_x,
                state.left_y,
                state.right_x
            ),
            (1.0, -1.0, 1.0, 0.0)
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::HleResolver;
    use crate::HostPolicy;
    use winmac_loader::Provenance;
    use winmac_pe::ImportSymbol;

    thread_local! {
        /// This thread's `now`, once `pass` was called.
        pub(super) static NOW: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
        /// The field of view that the title tells its upscaler (`look::sees`).
        pub(super) static SEES: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    }

    /// Lets this long (µs) go by. From the first call on the time only passes this way, so a test gets through minutes
    /// at once.
    fn pass(us: u64) {
        NOW.set(Some(now() + us));
    }

    #[derive(Default)]
    struct FakeHost {
        pads: [Option<PadState>; PADS],
        keys: Vec<KeyState>,
        scripted: Vec<KeyState>,
        mouse: PadState,
        hidden: bool,
        seat: Option<Look>,
        rumble: Vec<(usize, u16, u16)>,
    }

    struct Fake(Arc<Mutex<FakeHost>>);

    impl Source for Fake {
        fn pad(&mut self, slot: usize) -> Option<PadState> {
            self.0.lock().unwrap().pads[slot]
        }
        fn keys(&mut self) -> Vec<KeyState> {
            self.0.lock().unwrap().keys.clone()
        }
        fn scripted_keys(&mut self) -> Vec<KeyState> {
            self.0.lock().unwrap().scripted.clone()
        }
        fn mouse_pad(&mut self) -> PadState {
            self.0.lock().unwrap().mouse
        }
        fn pointer_hidden(&self) -> bool {
            self.0.lock().unwrap().hidden
        }
        fn seat(&mut self) -> Option<Look> {
            self.0.lock().unwrap().seat
        }
        fn rumble(&mut self, slot: usize, low: u16, high: u16) {
            self.0.lock().unwrap().rumble.push((slot, low, high));
        }
    }

    fn fake() -> (&'static Hub, Arc<Mutex<FakeHost>>) {
        fake_with(false)
    }

    fn fake_with(one_pad: bool) -> (&'static Hub, Arc<Mutex<FakeHost>>) {
        let host = Arc::new(Mutex::new(FakeHost::default()));
        let hub = Hub::new(Box::new(Fake(Arc::clone(&host))), one_pad);
        hub.poll();
        (hub, host)
    }

    fn key(virtual_key: u8) -> KeyState {
        KeyState {
            scan_code: u32::from(virtual_key) + 0x100,
            virtual_key,
            ..Default::default()
        }
    }

    /// The menu hears who holds what: the keyboard, and each controller by the signs on it.
    #[test]
    fn the_menu_knows_who_pressed_what() {
        use crate::settings::{self as menu, Hand};
        let press = |buttons| Some(PadState { buttons, ..PadState::default() });
        let kinds = [(Some(PadKind::DualSense), Hand::PlayStation), (Some(PadKind::DualShock4), Hand::PlayStation), (Some(PadKind::Xbox), Hand::Xbox),
            (Some(PadKind::Nintendo), Hand::Nintendo), (Some(PadKind::Other), Hand::Any), (None, Hand::Any)];
        for (kind, hand) in kinds {
            let mut extra: [padmap::Extra; PADS] = std::array::from_fn(|_| padmap::Extra::default());
            extra[1].kind = kind;
            let mut pads = [None; PADS];
            pads[1] = press(A | UP | VIEW | MENU);
            let by = held_for_menu(&pads, &[key(0x1B), key(0x79), key(b'W')], &extra);
            assert_eq!((by[0], by[2]), ((menu::BACK | menu::TOGGLE, Hand::Keys), (menu::CONFIRM | menu::UP | menu::TOGGLE, hand)));
            assert!(by.iter().enumerate().all(|(i, (held, _))| *held == 0 || i == 0 || i == 2));
        }
        let stick = |left_x, left_y| held_for_menu(&std::array::from_fn(|i| (i == 0).then_some(PadState { left_x, left_y, ..PadState::default() })), &[], &std::array::from_fn(|_| padmap::Extra::default()))[1].0;
        assert_eq!([stick(0.6, 0.0), stick(-0.6, 0.0), stick(0.0, 0.6), stick(0.0, -0.6), stick(0.4, 0.4)], [menu::RIGHT, menu::LEFT, menu::UP, menu::DOWN, 0]);
    }

    fn slot<F: Copy, T>(object: *const T, offset: usize) -> F {
        // SAFETY: our objects start with their table, which has the slot.
        let f = unsafe { *(*(object as *const *const *const ())).add(offset / 8) };
        // SAFETY: the caller names the slot's signature.
        unsafe { std::mem::transmute_copy(&f) }
    }

    /// Device callbacks seen: device index, current and previous status.
    type Log = Mutex<Vec<(usize, u32, u32)>>;

    extern "system" fn record(
        _token: u64,
        context: *mut c_void,
        device: *const Device,
        _timestamp: u64,
        current: u32,
        previous: u32,
    ) {
        // SAFETY: the test passes its log and one of the hub's devices.
        let (log, index) = unsafe { (&*(context as *const Log), (*device).index) };
        log.lock().unwrap().push((index, current, previous));
    }

    fn register(hub: &Hub, kind: u32, enumeration: u32, log: &Log) -> u64 {
        type Register = extern "system" fn(
            This,
            *const Device,
            u32,
            u32,
            u32,
            *mut c_void,
            Option<DeviceCallback>,
            *mut u64,
        ) -> HRESULT;
        let mut token = 0;
        let context = log as *const Log as *mut c_void;
        let register = slot::<Register, _>(&hub.object, 0x48);
        let hr = register(
            &hub.object,
            std::ptr::null(),
            kind,
            1,
            enumeration,
            context,
            Some(record),
            &mut token,
        );
        assert_eq!(hr, S_OK);
        assert_ne!(token, 0);
        token
    }

    fn result(hr: HRESULT, out: *const c_void) -> Result<*const Reading, HRESULT> {
        if hr == S_OK {
            Ok(out.cast())
        } else {
            assert!(out.is_null());
            Err(hr)
        }
    }

    fn current(hub: &Hub, kind: u32, device: usize) -> Result<*const Reading, HRESULT> {
        type Current = extern "system" fn(This, u32, *const Device, Out) -> HRESULT;
        let mut out = std::ptr::null();
        let hr = slot::<Current, _>(&hub.object, 0x20)(
            &hub.object,
            kind,
            &hub.devices[device],
            &mut out,
        );
        result(hr, out)
    }

    fn walk(hub: &Hub, offset: usize, from: *const Reading) -> Result<*const Reading, HRESULT> {
        type Walk = extern "system" fn(This, *const Reading, u32, *const Device, Out) -> HRESULT;
        let mut out = std::ptr::null();
        let device = reading(from).device;
        let hr =
            slot::<Walk, _>(&hub.object, offset)(&hub.object, from, GAMEPAD_KIND, device, &mut out);
        result(hr, out)
    }

    fn pad(reading: *const Reading) -> PadState {
        let mut state = PadState::default();
        let get =
            slot::<extern "system" fn(*const Reading, *mut PadState) -> bool, _>(reading, 0xb0);
        assert!(get(reading, &mut state));
        state
    }

    fn stamp(reading: *const Reading) -> (u64, u64) {
        let time = slot::<extern "system" fn(*const Reading) -> u64, _>(reading, 0x28);
        let sequence = slot::<extern "system" fn(*const Reading, u32) -> u64, _>(reading, 0x20);
        (time(reading), sequence(reading, GAMEPAD_KIND))
    }

    fn release(reading: *const Reading) {
        slot::<extern "system" fn(*const Reading) -> u32, _>(reading, 0x10)(reading);
    }

    #[test]
    fn ordinal_one_resolves_to_create() {
        let r = HleResolver::new(HostPolicy::none());
        assert_eq!(
            r.classify("GameInput.dll", &ImportSymbol::Ordinal(1)),
            Some(Provenance::Hle)
        );
        assert_eq!(r.classify("GameInput.dll", &ImportSymbol::Ordinal(2)), None);
    }

    /// `WINMAC_ONE_PAD`: a host pad switched on
    /// feeds the stand-in beside the keyboard and the scripted keys, takes
    /// its rumble, and no device comes or goes.
    #[test]
    fn a_host_pad_feeds_the_one_pad_which_never_goes() {
        let (hub, host) = fake_with(true);
        let log = Log::default();
        register(hub, GAMEPAD_KIND, 2, &log);
        assert_eq!(*log.lock().unwrap(), [(FALLBACK, STATUS_CONNECTED, 0)]);
        let one = |hub: &Hub| match &hub.state().slots[FALLBACK].history.back().unwrap().value {
            Value::Pad(p) => *p,
            Value::Keys(_) => unreachable!(),
        };
        host.lock().unwrap().keys = vec![key(b'D')];
        hub.poll();
        assert_eq!(one(hub).left_x, 1.0);
        host.lock().unwrap().pads[2] = Some(PadState {
            buttons: A,
            left_y: -0.5,
            ..Default::default()
        });
        host.lock().unwrap().scripted = vec![key(b'X')];
        hub.poll();
        let p = one(hub);
        assert_eq!((p.buttons, p.left_x, p.left_y), (A | X, 1.0, -0.5));
        assert!(!hub.state().slots[2].connected);
        assert_eq!(hub.devices[FALLBACK].info.rumble_motors, 0x3);
        let device: *const Device = &hub.devices[FALLBACK];
        set_rumble(device, &[1.0, 0.0, 0.0, 0.0]);
        assert_eq!(host.lock().unwrap().rumble, [(2, u16::MAX, 0)]);
        // And off again.
        {
            let mut h = host.lock().unwrap();
            h.pads[2] = None;
            h.keys.clear();
            h.scripted.clear();
        }
        hub.poll();
        assert_eq!(one(hub), PadState::default());
        assert_eq!(log.lock().unwrap().len(), 1);
        set_rumble(device, &[1.0, 0.0, 0.0, 0.0]);
        assert_eq!(host.lock().unwrap().rumble.len(), 1);
    }

    /// Controllers as in `WINMAC_PAD_SCRIPT`, keys as in `WINMAC_KEYS`, and the mouse in the same words: `C` is a
    /// click, `L` moves it (`fallback`'s table).
    struct Scene {
        start: u64,
        pads: script::PadScript,
        keys: Vec<script::Timed>,
        mouse: Vec<script::Timed>,
    }

    impl Scene {
        fn at(&self) -> Duration {
            Duration::from_micros(now() - self.start)
        }
        fn held(&self, entries: &[script::Timed]) -> Vec<KeyState> {
            script::down(entries, self.at()).map(key).collect()
        }
    }

    impl Source for Scene {
        fn pad(&mut self, slot: usize) -> Option<PadState> {
            self.pads.at(slot, self.at())
        }
        fn keys(&mut self) -> Vec<KeyState> {
            self.held(&self.keys)
        }
        fn mouse_pad(&mut self) -> PadState {
            fallback(&self.held(&self.mouse))
        }
        fn rumble(&mut self, _: usize, _: u16, _: u16) {}
    }

    /// What a title sees that keeps to the first pad it was given and looks at it once in `polls` polls: each state
    /// that is not the one before, `gone` for a pad that is not there. `one_pad`: `WINMAC_ONE_PAD`.
    fn sees(one_pad: &str, polls: u64, [pads, keys, mouse]: [&str; 3]) -> String {
        let timed = |list: &str| list.split(',').filter_map(script::timed).collect();
        let end = [pads, keys, mouse].into_iter().flat_map(|list| list.split(',')).filter_map(|e| e.split(':').next()?.trim().parse::<f64>().ok());
        let end = end.fold(0.0, f64::max) + 5.0;
        let (one, leaves) = mac::one_pad_says(Some(one_pad));
        pass(0);
        let end = now() + (end * 1e6) as u64;
        let hub = Hub::new(Box::new(Scene { start: now(), pads: script::PadScript::parse(pads), keys: timed(keys), mouse: timed(mouse) }), one);
        hub.state().mac = mac::for_tests(leaves);
        hub.poll();
        let log = Log::default();
        register(hub, GAMEPAD_KIND, 2, &log);
        let device = log.lock().unwrap()[0].0;
        let mut states: Vec<String> = Vec::new();
        while now() < end {
            for _ in 0..polls {
                pass(8_000);
                hub.poll();
            }
            let state = current(hub, GAMEPAD_KIND, device).map(|reading| {
                let p = pad(reading);
                release(reading);
                let held = [(p.buttons & A != 0, "A"), (p.right_trigger > 0.5, "RT"), (p.left_y > 0.5, "up")];
                held.iter().filter(|h| h.0).map(|h| h.1).collect::<Vec<_>>().join("+")
            });
            let state = match state {
                Ok(held) if held.is_empty() => "rest".into(),
                Ok(held) => held,
                Err(e) => {
                    assert_eq!(e, DEVICE_DISCONNECTED);
                    "gone".into()
                }
            };
            if states.last() != Some(&state) {
                states.push(state);
            }
        }
        if one {
            // It hears of this one pad alone, and of its coming and going in turn.
            let changes: Vec<_> = (0..log.lock().unwrap().len()).map(|i| if i % 2 == 0 { (FALLBACK, STATUS_CONNECTED, 0) } else { (FALLBACK, 0, STATUS_CONNECTED) }).collect();
            assert_eq!(*log.lock().unwrap(), changes);
        }
        states.join(" ")
    }

    /// `WINMAC_ONE_PAD=leaves`: every way in which a controller was seen, or feared, to go and come back. The title
    /// has no pad while its controller is gone, nothing stays pressed, and the first press afterwards counts.
    #[test]
    fn a_controller_goes_and_comes_back() {
        let once = "rest A rest gone rest A rest";
        for (what, script, want) in [
            ("off and on again", ["0:on,1:Enter,3:off,8:on,10:Enter", "", ""], once),
            ("off with A held", ["0:on,1:Enter:9,3:off,8:on,10:Enter", "", ""], once),
            ("back in another slot", ["0:on,1:Enter,3:off,8:on:2,10:Enter", "", ""], once),
            ("the first it says is a press", ["0:on,1:Enter,3:off,8:on,8:Enter", "", ""], once),
            ("ten minutes later", ["0:on,1:Enter,3:off,603:on,605:Enter", "", ""], once),
            ("twice", ["0:on,1:Enter,3:off,8:on,10:Enter,12:off,20:on:3,22:Enter", "", ""], "rest A rest gone rest A rest gone rest A rest"),
            ("for a moment only", ["0:on,1:Enter,3:off,4:on,5:Enter", "", ""], "rest A rest A rest"),
            // The host never says that it went.
            ("its slot hangs at rest", ["0:on,1:Enter,8:on:1,10:Enter", "", ""], "rest A rest A rest"),
            ("its slot hangs with A held", ["0:on,1:Enter:600,8:on:1,10:Enter", "", ""], "rest A rest A rest"),
            ("its slot hangs with A held, and Enter is tapped", ["0:on,1:Enter:600", "8:Enter:0.008", ""], "rest A rest A rest"),
            ("its slot hangs with gas, keys go on", ["0:on,1:C:600", "10:Enter:1,14:Enter", ""], "rest RT A+RT RT rest A rest"),
            ("its slot hangs with gas, a key stays down", ["0:on,1:C:600", "10:Enter:5", ""], "rest RT A+RT rest A rest"),
            ("its slot hangs with gas, it is back in another", ["0:on,1:C:600,8:on:1,10:Enter", "", ""], "rest RT rest A rest"),
            // Another device meanwhile.
            ("Enter goes on", ["0:on,1:Enter,3:off", "8:Enter", ""], once),
            ("Enter, then the controller", ["0:on,1:Enter,3:off,12:on,14:Enter", "8:Enter", ""], "rest A rest gone rest A rest A rest"),
            ("Enter at once", ["0:on,1:Enter,3:off,12:on,14:Enter", "3.5:Enter", ""], "rest A rest A rest A rest"),
            ("a click goes on", ["0:on,1:Enter,3:off", "", "8:C"], "rest A rest gone rest RT rest"),
            ("a nudged mouse does not", ["0:on,1:Enter,3:off", "", "8:L:2"], "rest A rest gone"),
            ("the second controller goes on", ["0:on:1,0:on,1:Enter,3:off:0,8:Enter", "", ""], once),
            ("a key that hangs", ["0:on,1:Enter,3:off,8:on,10:Enter", "0.5:W:600", ""], "rest up A+up up rest gone rest up A+up up"),
            // Who is played with.
            ("begun with Enter", ["5:on,7:Enter,9:off,15:on,17:Enter", "1:Enter", ""], "rest A rest A rest gone rest A rest"),
            ("it falls asleep beside somebody who types", ["0:on,1:Enter,6:off", "3:Enter,9:Enter", ""], "rest A rest A rest A rest"),
            ("keys alone", ["", "1:Enter,9:Enter", ""], "rest A rest A rest"),
            ("gas held on the pad, a key beside it", ["0:on,1:C:2.5", "3:Enter", ""], "rest RT A+RT RT rest"),
            ("gas held for long, a key beside it, and the pad again", ["0:on,1:C:7,10:Enter", "5:Enter", ""], "rest RT A+RT RT rest A rest"),
            ("gas held for long twice, a key beside it each time", ["0:on,1:C:5,7:C:5", "4.5:Enter,10.5:Enter", ""], "rest RT A+RT RT rest RT A+RT RT rest"),
            ("gas held for long, a click beside it", ["0:on,1:C:7,10:Enter", "", "5:C"], "rest RT rest A rest"),
            ("gas held for long, another controller comes", ["0:on,1:C:9,5:on:1,6:off:1,7:Enter", "", ""], "rest RT A+RT RT rest"),
            ("gas held for long, another controller is used", ["0:on,1:C:9,1:Enter:1,1.5:on:1,6:Enter", "", ""], "rest A+RT RT A+RT RT rest"),
            ("a slot that was doubted is taken again", ["0:on,1:C:5,7:off,9:on,11:Enter", "4.5:Enter", ""], "rest RT A+RT RT rest A rest"),
        ] {
            // 31 and 5 looks a second.
            for polls in [4, 25] {
                assert_eq!(sees("leaves", polls, script), want, "{what}, a look every {polls} polls");
            }
        }
    }

    /// A stick that trembles inside the dead zone comes from a controller that is there: The gas held on it stays, however
    /// long somebody types beside it, and comes back to a slot that was taken for one that hangs.
    #[test]
    fn a_trembling_stick_is_a_sign_of_life() {
        for trembles in [true, false] {
            let gas = PadState { right_trigger: 1.0, ..Default::default() };
            let mut one = onepad::OnePad::new(true);
            let mut held = |seconds: std::ops::Range<u64>, trembles: bool| {
                let mut all = true;
                for poll in seconds.start * 125..seconds.end * 125 {
                    let left_x = if trembles { 0.01 * (poll / 125 % 2) as f32 } else { 0.0 };
                    one.raw = [Some(PadState { left_x, ..gas }), None, None, None];
                    // A key every second.
                    let typed = PadState { buttons: if poll % 125 < 9 { A } else { 0 }, ..Default::default() };
                    let mut pads = [Some(gas), None, None, None];
                    one.step(typed, [true, false, false, false], &mut pads, poll * 8_000);
                    all &= pads[0] == Some(gas);
                }
                all
            };
            assert_eq!(held(1..60, trembles), trembles);
            held(60..62, true);
            assert!(held(62..64, true));
        }
    }

    /// `1`: the same pad, always there. And without the switch, a title that keeps to its pad gets nothing any more
    /// from a controller in another slot, nor from the keyboard, once its own went.
    #[test]
    fn what_one_pad_changes() {
        let (slot, enter) = (["0:on,1:Enter,3:off,8:on:2,10:Enter", "", ""], ["0:on,1:Enter,3:off", "8:Enter", ""]);
        for script in [slot, enter] {
            assert_eq!(sees("1", 4, script), "rest A rest A rest");
            assert_eq!(sees("0", 4, script), "rest A rest gone");
        }
    }

    /// It is back as soon as a controller is, also with one that reports nothing but zeros at rest, and its motors run
    /// again.
    #[test]
    fn the_one_pad_that_came_back_rumbles() {
        let (hub, host) = fake_with(true);
        hub.state().mac = mac::for_tests(true);
        let mut show = |slot: usize, buttons: Option<u32>, us: u64| {
            host.lock().unwrap().pads[slot] = buttons.map(|buttons| PadState { buttons, ..Default::default() });
            pass(us);
            hub.poll();
            set_rumble(&hub.devices[FALLBACK], &[1.0, 0.0, 0.0, 0.0]);
            std::mem::take(&mut host.lock().unwrap().rumble)
        };
        assert_eq!(show(0, Some(A), 0), [(0, u16::MAX, 0)]);
        show(0, None, 0);
        assert_eq!(show(0, None, 2_000_000), []);
        assert!(!hub.state().slots[FALLBACK].connected);
        show(1, Some(0), 0);
        assert!(hub.state().slots[FALLBACK].connected);
        assert_eq!(show(1, Some(A), 0), [(1, u16::MAX, 0)]);
    }

    /// Off (the default), the stand-in has no motors and its rumble goes
    /// nowhere.
    #[test]
    fn without_one_pad_the_stand_in_has_no_rumble() {
        let (hub, host) = fake();
        assert_eq!(hub.devices[FALLBACK].info.rumble_motors, 0);
        host.lock().unwrap().pads[1] = Some(PadState {
            buttons: A,
            ..Default::default()
        });
        hub.poll();
        set_rumble(&hub.devices[FALLBACK], &[1.0, 0.0, 0.0, 0.0]);
        assert!(host.lock().unwrap().rumble.is_empty());
    }

    #[test]
    fn pads_connect_report_and_disconnect() {
        let (hub, host) = fake();
        let log = Log::default();
        register(hub, GAMEPAD_KIND, 2, &log);
        // Blocking enumeration ran before registration returned: with no
        // host pad the keyboard's stand-in is the only one.
        assert_eq!(*log.lock().unwrap(), [(FALLBACK, STATUS_CONNECTED, 0)]);

        host.lock().unwrap().pads[1] = Some(PadState {
            buttons: A,
            left_x: 0.5,
            ..Default::default()
        });
        hub.poll();
        assert_eq!(
            log.lock().unwrap()[1..],
            [(1, STATUS_CONNECTED, 0), (FALLBACK, 0, STATUS_CONNECTED)]
        );

        let first = current(hub, GAMEPAD_KIND, 1).unwrap();
        assert_eq!(pad(first).buttons, A);
        assert_eq!(pad(first).left_x, 0.5);
        // No change, no new reading.
        hub.poll();
        let again = current(hub, GAMEPAD_KIND, 1).unwrap();
        assert_eq!(again, first);
        release(again);

        std::thread::sleep(Duration::from_millis(2));
        host.lock().unwrap().pads[1].as_mut().unwrap().buttons = B;
        hub.poll();
        let second = current(hub, GAMEPAD_KIND, 1).unwrap();
        assert_eq!(pad(second).buttons, B);
        let (t1, s1) = stamp(first);
        let (t2, s2) = stamp(second);
        assert!(t2 > t1 && s2 == s1 + 1);
        assert!(t2 <= now());

        // The title's edge check: previous of current, and back again.
        assert_eq!(walk(hub, 0x30, second), Ok(first));
        assert_eq!(walk(hub, 0x28, first), Ok(second));
        assert_eq!(walk(hub, 0x28, second), Err(READING_NOT_FOUND));
        assert_eq!(walk(hub, 0x30, first), Err(READING_NOT_FOUND));
        for r in [first, first, second, second] {
            release(r);
        }

        host.lock().unwrap().pads[1] = None;
        hub.poll();
        assert_eq!(
            log.lock().unwrap()[3..],
            [(1, 0, STATUS_CONNECTED), (FALLBACK, STATUS_CONNECTED, 0)]
        );
        assert_eq!(current(hub, GAMEPAD_KIND, 1), Err(DEVICE_DISCONNECTED));
        // The stand-in is back, at rest.
        let rest = current(hub, GAMEPAD_KIND, FALLBACK).unwrap();
        assert_eq!(pad(rest), PadState::default());
        release(rest);
    }

    /// Documented: GetNextReading and GetPreviousReading with a device filter
    /// fail for a disconnected device. The documentation's sample loop keeps
    /// its pad as long as the error is READING_NOT_FOUND.
    #[test]
    fn walking_a_lost_pads_readings_says_that_it_is_gone() {
        let (hub, host) = fake();
        let press = |buttons: Option<u32>| {
            host.lock().unwrap().pads[0] = buttons.map(|buttons| PadState { buttons, ..Default::default() });
            hub.poll();
        };
        press(Some(A));
        let last = current(hub, GAMEPAD_KIND, 0).unwrap();
        assert_eq!(walk(hub, 0x28, last), Err(READING_NOT_FOUND));
        press(None);
        assert_eq!(walk(hub, 0x28, last), Err(DEVICE_DISCONNECTED));
        assert_eq!(walk(hub, 0x30, last), Err(DEVICE_DISCONNECTED));
        // Back on, the same reference leads to its first reading.
        press(Some(B));
        let back = walk(hub, 0x28, last).unwrap();
        assert_eq!(pad(back).buttons, B);
        for r in [last, back] {
            release(r);
        }
    }

    #[test]
    fn a_gamepad_reading_survives_255_changes_and_expires_on_the_next() {
        let (hub, host) = fake();
        host.lock().unwrap().pads[1] = Some(PadState { left_x: -1.0, ..Default::default() });
        hub.poll();
        let first = current(hub, GAMEPAD_KIND, 1).unwrap();

        // One device changes between frames while the title keeps its last reading.
        for i in 0..255 {
            let x = if i % 2 == 0 { 1.0 } else { -1.0 };
            host.lock().unwrap().pads[1].as_mut().unwrap().left_x = x;
            hub.poll();
        }
        let second = walk(hub, 0x28, first).unwrap();
        assert_eq!(stamp(second).1, stamp(first).1 + 1);
        assert_eq!(pad(second).left_x, 1.0);

        host.lock().unwrap().pads[1].as_mut().unwrap().left_x = -1.0;
        hub.poll();
        assert_eq!(walk(hub, 0x28, first), Err(REFERENCE_TOO_OLD));
        let third = walk(hub, 0x28, second).unwrap();
        assert_eq!(stamp(third).1, stamp(second).1 + 1);
        assert_eq!(pad(third).left_x, -1.0);
        for r in [first, second, third] {
            release(r);
        }
    }

    #[test]
    fn with_no_device_readings_are_walked_across_devices_in_time_order() {
        type Walk = extern "system" fn(This, *const Reading, u32, *const Device, Out) -> HRESULT;
        let any = |hub: &Hub, offset, from, kind| {
            let mut out = std::ptr::null();
            let walk = slot::<Walk, _>(&hub.object, offset);
            result(
                walk(&hub.object, from, kind, std::ptr::null(), &mut out),
                out,
            )
        };
        let both = GAMEPAD_KIND | KEYBOARD_KIND;
        let tick = || std::thread::sleep(Duration::from_millis(2));
        let (hub, host) = fake();
        // The first poll: the stand-in pad and the keyboard, at one time.
        let stand_in = current(hub, GAMEPAD_KIND, FALLBACK).unwrap();
        let no_keys = current(hub, KEYBOARD_KIND, KEYBOARD).unwrap();
        tick();
        host.lock().unwrap().pads[1] = Some(PadState {
            buttons: A,
            ..Default::default()
        });
        hub.poll();
        let pad_a = current(hub, GAMEPAD_KIND, 1).unwrap();
        tick();
        host.lock().unwrap().keys = vec![key(b'W')];
        hub.poll();
        let w = current(hub, KEYBOARD_KIND, KEYBOARD).unwrap();
        tick();
        host.lock().unwrap().pads[1].as_mut().unwrap().buttons = B;
        hub.poll();
        let pad_b = current(hub, GAMEPAD_KIND, 1).unwrap();

        let order = [stand_in, no_keys, pad_a, w, pad_b];
        for pair in order.windows(2) {
            assert_eq!(any(hub, 0x28, pair[0], both), Ok(pair[1]));
            assert_eq!(any(hub, 0x30, pair[1], both), Ok(pair[0]));
        }
        assert_eq!(any(hub, 0x30, stand_in, both), Err(READING_NOT_FOUND));
        assert_eq!(any(hub, 0x28, pad_b, both), Err(READING_NOT_FOUND));
        // Only gamepads: the keyboard's readings are skipped.
        assert_eq!(any(hub, 0x28, stand_in, GAMEPAD_KIND), Ok(pad_a));
        assert_eq!(any(hub, 0x28, pad_a, GAMEPAD_KIND), Ok(pad_b));
        assert_eq!(any(hub, 0x30, pad_a, GAMEPAD_KIND), Ok(stand_in));
        // Naming the device keeps the walk on it.
        assert_eq!(walk(hub, 0x30, pad_a), Err(READING_NOT_FOUND));
        for r in order {
            release(r);
        }
    }

    #[test]
    fn keys_feed_the_keyboard_and_the_stand_in_pad() {
        let (hub, host) = fake();
        let log = Log::default();
        register(hub, KEYBOARD_KIND, 2, &log);
        assert_eq!(*log.lock().unwrap(), [(KEYBOARD, STATUS_CONNECTED, 0)]);

        let keys = vec![key(b'W'), key(0x0D), key(b'L'), key(b'C')];
        host.lock().unwrap().keys = keys.clone();
        hub.poll();
        let r = current(hub, KEYBOARD_KIND, KEYBOARD).unwrap();
        let count = slot::<extern "system" fn(*const Reading) -> u32, _>(r, 0x70);
        let state =
            slot::<extern "system" fn(*const Reading, u32, *mut KeyState) -> u32, _>(r, 0x78);
        assert_eq!(count(r), 4);
        let mut got = [KeyState::default(); 8];
        assert_eq!(state(r, 8, got.as_mut_ptr()), 4);
        assert_eq!(got[..4], keys[..]);
        release(r);

        let r = current(hub, GAMEPAD_KIND, FALLBACK).unwrap();
        assert_eq!(
            pad(r),
            PadState {
                buttons: A,
                left_y: 1.0,
                right_x: 1.0,
                right_trigger: 1.0,
                ..Default::default()
            }
        );
        release(r);
        // A keyboard reading is no gamepad reading.
        assert_eq!(current(hub, GAMEPAD_KIND, KEYBOARD), Err(READING_NOT_FOUND));
    }

    #[test]
    fn async_enumeration_waits_for_the_poll_and_unregistering_stops_callbacks() {
        let (hub, host) = fake();
        let log = Log::default();
        let token = register(hub, GAMEPAD_KIND, ASYNC_ENUMERATION, &log);
        assert!(log.lock().unwrap().is_empty());
        hub.poll();
        assert_eq!(*log.lock().unwrap(), [(FALLBACK, STATUS_CONNECTED, 0)]);

        let unregister = slot::<extern "system" fn(This, u64, u64) -> bool, _>(&hub.object, 0x68);
        assert!(unregister(&hub.object, token, 5000));
        host.lock().unwrap().pads[0] = Some(PadState {
            buttons: A,
            ..Default::default()
        });
        hub.poll();
        assert_eq!(log.lock().unwrap().len(), 1);
    }

    #[test]
    fn unregistering_waits_for_a_running_callback() {
        use std::sync::atomic::AtomicBool;
        static INSIDE: AtomicBool = AtomicBool::new(false);
        static LEAVE: AtomicBool = AtomicBool::new(false);
        static FROM_INSIDE: AtomicU32 = AtomicU32::new(0);
        extern "system" fn slow(
            token: u64,
            context: *mut c_void,
            _: *const Device,
            _: u64,
            _: u32,
            _: u32,
        ) {
            // From inside its own callback, unregistering fails at once.
            let unregister = slot::<extern "system" fn(This, u64, u64) -> bool, _>(context, 0x68);
            if !unregister(context.cast(), token, 0) {
                FROM_INSIDE.fetch_add(1, Ordering::SeqCst);
            }
            INSIDE.store(true, Ordering::SeqCst);
            while !LEAVE.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let (hub, host) = fake();
        type Register = extern "system" fn(
            This,
            *const Device,
            u32,
            u32,
            u32,
            *mut c_void,
            Option<DeviceCallback>,
            *mut u64,
        ) -> HRESULT;
        let register = slot::<Register, _>(&hub.object, 0x48);
        let mut token = 0;
        let context = (&raw const hub.object).cast_mut().cast();
        assert_eq!(
            register(
                &hub.object,
                std::ptr::null(),
                GAMEPAD_KIND,
                1,
                0,
                context,
                Some(slow),
                &mut token
            ),
            S_OK
        );
        host.lock().unwrap().pads[1] = Some(PadState {
            buttons: A,
            ..Default::default()
        });
        let poller = std::thread::spawn(|| hub.poll());
        while !INSIDE.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let unregister = slot::<extern "system" fn(This, u64, u64) -> bool, _>(&hub.object, 0x68);
        assert!(
            !unregister(&hub.object, token, 5000),
            "times out while it runs"
        );
        let leave = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            LEAVE.store(true, Ordering::SeqCst);
        });
        let start = Instant::now();
        assert!(unregister(&hub.object, token, u64::MAX), "waits for it");
        assert!(start.elapsed() >= Duration::from_millis(40));
        assert_eq!(FROM_INSIDE.load(Ordering::SeqCst), 1);
        poller.join().unwrap();
        leave.join().unwrap();
    }

    #[test]
    fn devices_are_found_by_id_and_rumble_reaches_the_host() {
        let (hub, host) = fake();
        host.lock().unwrap().pads[2] = Some(PadState::default());
        hub.poll();
        let device = &hub.devices[2] as *const Device;
        let info = slot::<extern "system" fn(*const Device) -> *const u8, _>(device, 0x18);
        // SAFETY: the info has the id at +0x20.
        let id = unsafe { *(info(device).add(0x20) as *const [u8; 32]) };
        assert_ne!(id, [0; 32]);

        type Find = extern "system" fn(This, *const [u8; 32], Out) -> HRESULT;
        let find = slot::<Find, _>(&hub.object, 0x80);
        let mut out = std::ptr::null();
        assert_eq!(find(&hub.object, &id, &mut out), S_OK);
        assert_eq!(out, device.cast());
        assert_eq!(find(&hub.object, &[1; 32], &mut out), DEVICE_NOT_FOUND);
        assert!(out.is_null());

        type Rumble = extern "system" fn(*const Device, *const [f32; 4]);
        let rumble = slot::<Rumble, _>(device, 0x50);
        rumble(device, &[0.5, 1.0, 1.0, 1.0]);
        rumble(&hub.devices[FALLBACK], &[1.0; 4]);
        rumble(device, std::ptr::null());
        assert_eq!(host.lock().unwrap().rumble, [(2, 32767, 65535), (2, 0, 0)]);
    }

    #[test]
    fn scripted_keys_merge_into_connected_host_pad() {
        let (hub, host) = fake();
        let physical = PadState {
            buttons: B,
            left_x: -0.5,
            ..Default::default()
        };
        {
            let mut h = host.lock().unwrap();
            h.pads[1] = Some(physical);
            h.scripted = vec![key(0x0D), key(b'W'), key(b'C')];
        }
        hub.poll();

        assert_eq!(
            current(hub, GAMEPAD_KIND, FALLBACK),
            Err(DEVICE_DISCONNECTED)
        );
        let r = current(hub, GAMEPAD_KIND, 1).unwrap();
        assert_eq!(
            pad(r),
            PadState {
                buttons: B | A,
                left_x: -0.5,
                left_y: 1.0,
                right_trigger: 1.0,
                ..Default::default()
            }
        );
        release(r);

        host.lock().unwrap().scripted.clear();
        hub.poll();
        let r = current(hub, GAMEPAD_KIND, 1).unwrap();
        assert_eq!(pad(r), physical);
        release(r);
    }

    #[test]
    fn latch_shows_a_tap_between_readings_once_and_held_buttons_while_held() {
        let (hub, host) = fake();
        let set = |buttons| {
            host.lock().unwrap().pads[1] = Some(PadState {
                buttons,
                left_x: 0.1,
                ..Default::default()
            })
        };
        let read = || {
            let r = current(hub, GAMEPAD_KIND, 1).unwrap();
            let buttons = pad(r).buttons;
            release(r);
            buttons
        };
        let tap = || {
            set(A);
            hub.poll();
            set(0);
            hub.poll();
        };
        set(0);
        hub.poll();
        // Off (the default): the title never sees a tap between two readings.
        tap();
        assert_eq!(read(), 0);

        hub.state().mac = mac::latch_for_tests(0);
        hub.poll();
        assert_eq!(read(), 0);
        tap();
        assert_eq!(read(), A, "the tap");
        hub.poll();
        assert_eq!(read(), 0, "once");
        hub.poll();
        assert_eq!(read(), 0);

        // Held across readings: down in each, up in the first after release.
        set(B);
        for _ in 0..3 {
            hub.poll();
            assert_eq!(read(), B);
        }
        set(0);
        hub.poll();
        assert_eq!(read(), 0);
    }

    #[test]
    fn historical_temporal_reading_keeps_an_unread_tap_latched() {
        let (hub, _) = fake();
        hub.state().mac = mac::latch_for_tests(0);
        let index = 1;
        let sample = |timestamp, buttons| {
            let mut state = hub.state();
            let host = PadState {
                buttons,
                ..Default::default()
            };
            let latched = state.mac.latch(index, Some(host), timestamp);
            state.update(
                &hub.devices,
                index,
                latched.map(Value::Pad),
                timestamp,
                &mut Vec::new(),
            );
        };
        let read_at = |timestamp| {
            type Temporal = extern "system" fn(This, u64, *const Device, Out) -> HRESULT;
            let mut out = std::ptr::null();
            let hr = slot::<Temporal, _>(&hub.object, 0x38)(
                &hub.object,
                timestamp,
                &hub.devices[index],
                &mut out,
            );
            let reading = result(hr, out).unwrap();
            let buttons = pad(reading).buttons;
            release(reading);
            buttons
        };

        sample(10, 0);
        sample(20, A);
        sample(30, 0);
        assert_eq!(read_at(10), 0);

        sample(40, 0);
        assert_eq!(
            read_at(40),
            A,
            "the historical read did not observe the tap"
        );

        sample(50, 0);
        assert_eq!(read_at(50), 0, "reading the latest state consumed the tap");
    }

    #[test]
    fn switched_off_receiver_does_not_hide_the_keyboard_stand_in() {
        let (hub, host) = fake();
        let log = Log::default();
        register(hub, GAMEPAD_KIND, 2, &log);
        assert_eq!(*log.lock().unwrap(), [(FALLBACK, STATUS_CONNECTED, 0)]);

        // A receiver answering with an all-zero state while its pad is off
        // stays disconnected and leaves the keyboard stand-in active.
        host.lock().unwrap().pads[0] = Some(PadState::default());
        hub.poll();
        assert_eq!(log.lock().unwrap().len(), 1);
        assert_eq!(current(hub, GAMEPAD_KIND, 0), Err(DEVICE_DISCONNECTED));

        host.lock().unwrap().keys = vec![key(0x0D), key(b'W')];
        hub.poll();
        let stand_in = current(hub, GAMEPAD_KIND, FALLBACK).unwrap();
        assert_eq!(
            pad(stand_in),
            PadState {
                buttons: A,
                left_y: 1.0,
                ..Default::default()
            }
        );
        release(stand_in);

        // Scripted diagnostic keys drive the stand-in without latching the
        // idle receiver slot as an active physical controller.
        {
            let mut h = host.lock().unwrap();
            h.keys.clear();
            h.scripted = vec![key(b'X')];
        }
        hub.poll();
        assert_eq!(current(hub, GAMEPAD_KIND, 0), Err(DEVICE_DISCONNECTED));
        let scripted_r = current(hub, GAMEPAD_KIND, FALLBACK).unwrap();
        assert_eq!(pad(scripted_r).buttons, X);
        release(scripted_r);

        host.lock().unwrap().scripted.clear();
        hub.poll();
        let rest = current(hub, GAMEPAD_KIND, FALLBACK).unwrap();
        assert_eq!(pad(rest), PadState::default());
        release(rest);

        // Turning the pad on and pressing a button connects slot 0, drops the
        // stand-in, and preserves that first press as the current reading.
        host.lock().unwrap().pads[0] = Some(PadState {
            buttons: B,
            ..Default::default()
        });
        hub.poll();
        assert_eq!(
            log.lock().unwrap()[1..],
            [(0, STATUS_CONNECTED, 0), (FALLBACK, 0, STATUS_CONNECTED)]
        );
        assert_eq!(
            current(hub, GAMEPAD_KIND, FALLBACK),
            Err(DEVICE_DISCONNECTED)
        );
        let first = current(hub, GAMEPAD_KIND, 0).unwrap();
        assert_eq!(pad(first).buttons, B);
        release(first);

        // Releasing the button back to rest keeps slot 0 connected.
        host.lock().unwrap().pads[0] = Some(PadState::default());
        hub.poll();
        let idle = current(hub, GAMEPAD_KIND, 0).unwrap();
        assert_eq!(pad(idle), PadState::default());
        release(idle);

        // Unplugging clears `seen_input` so a later neutral receiver on the
        // same slot does not take the stand-in away again.
        host.lock().unwrap().pads[0] = None;
        hub.poll();
        assert_eq!(current(hub, GAMEPAD_KIND, 0), Err(DEVICE_DISCONNECTED));

        {
            let mut h = host.lock().unwrap();
            h.pads[0] = Some(PadState::default());
            h.keys = vec![key(0x0D)];
        }
        hub.poll();
        assert_eq!(current(hub, GAMEPAD_KIND, 0), Err(DEVICE_DISCONNECTED));
        let back = current(hub, GAMEPAD_KIND, FALLBACK).unwrap();
        assert_eq!(pad(back).buttons, A);
        release(back);
    }

    #[test]
    fn pc_keymap_mouse_deadzone_and_steer_ramp() {
        // PC keymap: LShift=L3 (sprint), Space=A (jump/handbrake), F=Y (vehicle),
        // R=X (hit), Tab=LB (wheel), Q=RB (cover), LCtrl=B (crouch), Esc=Menu, LAlt=walk.
        const PC: Keymap = Keymap::Pc { classic: false, driving: false };
        let pc = fallback_with(
            &[key(b'W'), key(0xA4), key(0xA0), key(0x20), key(b'F'), key(b'R'), key(0x09), key(b'Q'), key(0xA2), key(0x1B)],
            PC,
        );
        assert_eq!(pc.buttons, A | X | Y | B | LEFT_SHOULDER | RIGHT_SHOULDER | LEFT_STICK | MENU);
        assert!((pc.left_y - 0.42).abs() < 1e-5, "LAlt scales movement to walk speed");

        // Gas, brake, shooting and aiming without a mouse: O and U. Nothing else pulls a trigger.
        assert_eq!((pc.left_trigger, pc.right_trigger), (0.0, 0.0));
        let without_mouse = fallback_with(&[key(b'O'), key(b'A')], PC);
        assert_eq!((without_mouse.right_trigger, without_mouse.left_trigger, without_mouse.left_x), (1.0, 0.0, -1.0));
        assert_eq!(fallback_with(&[key(b'U')], PC), PadState { left_trigger: 1.0, ..Default::default() });
        for (vk, _) in PC_BUTTONS {
            let one = fallback_with(&[key(vk)], PC);
            assert_eq!((one.left_trigger, one.right_trigger), (0.0, 0.0), "key {vk:#x}");
        }

        // Mouse velocity deadzone compensation: tiny movement immediately clears default deadzone.
        let (rx, ry) = mouse_velocity_stick(50.0, 0.0, 1.0, DEFAULT_MOUSE_DEADZONE);
        assert!(rx > DEFAULT_MOUSE_DEADZONE as f32 && rx < 0.5, "small velocity clears deadzone smoothly: {rx}");
        assert_eq!(ry, 0.0);
        assert_eq!(mouse_velocity_stick(0.5, 0.5, 1.0, DEFAULT_MOUSE_DEADZONE), (0.0, 0.0));

        // Steering ramp: 16 ms step ramps smoothly instead of jumping straight to 1.0.
        let s1 = ramp_steer(0.0, 1.0, 0.016);
        assert!(s1 > 0.1 && s1 < 0.3, "gradual ramp: {s1}");
        let s2 = ramp_steer(s1, 1.0, 0.20);
        assert_eq!(s2, 1.0, "reaches full lock");
        let s3 = ramp_steer(1.0, 0.0, 0.03);
        assert!(s3 < 0.6 && s3 > 0.3, "fast recenter: {s3}");

        // Scroll wheel pulses LB/RB with a release poll between repeats (63ec651).
        let (mut pending, mut last) = (0, 0);
        assert_eq!(scroll_pulse(1.0, &mut pending, &mut last), LEFT_SHOULDER);
        assert_eq!(scroll_pulse(1.0, &mut pending, &mut last), 0);
        assert_eq!(scroll_pulse(0.0, &mut pending, &mut last), LEFT_SHOULDER);
        assert_eq!(scroll_pulse(-1.0, &mut pending, &mut last), RIGHT_SHOULDER);

        // Mouse look and buttons merge onto the keyboard's pad (4025563).
        let merged = merge_pad(pc, PadState { right_trigger: 1.0, right_x: 0.4, ..Default::default() });
        assert_eq!(merged.right_trigger, 1.0);
        assert!((merged.right_x - 0.4).abs() < 1e-6);
    }

    /// The mouse's speed through 8 ms polls: `steps` gives the motion in each, `frame` how often the title reads.
    fn speeds(steps: impl Iterator<Item = f64>, frame: u64) -> Vec<f64> {
        let mut speed = MouseSpeed::default();
        (1..).zip(steps).map(|(n, dx)| speed.step(n * 8_000, dx, 0.0, frame).0).collect()
    }

    #[test]
    fn mouse_look_stops_with_the_hand_and_loses_no_step() {
        // 5 and 2 px a poll for 200 ms, then nothing: 40 ms later the camera rests, and does not start again.
        for px in [5.0, 2.0] {
            let v = speeds((0..50).map(|n| if n < 25 { px } else { 0.0 }), 33_333);
            assert!(v[4..25].iter().all(|&v| (v - px / 0.008).abs() < 1e-6), "{v:?}");
            assert!(v[29..].iter().all(|&v| v == 0.0), "{v:?}");
        }

        // A flick of 12 px in 24 ms, seen by a title at 15 to 60 frames a second: whenever it falls into a frame, the
        // speeds read times the frames' length are the 12 px, but for the polls' raster.
        for frame in [66_667u64, 50_000, 40_000] {
            for start in 0..12 {
                let v = speeds((0..80).map(|n| if (start..start + 3).contains(&n) { 4.0 } else { 0.0 }), frame);
                let turned: f64 = (1..9).map(|f| v[(f * frame / 8_000) as usize - 1] * frame as f64 * 1e-6).sum();
                assert!((8.0..=16.0).contains(&turned), "{turned} px at {frame} us, from poll {start}");
            }
        }

        // One step every 64 ms, which is slow, fine aiming: it goes on all the time and is about right.
        let v = speeds((0..80).map(|n| if n % 8 == 0 { 1.0 } else { 0.0 }), 33_333);
        assert!(v[10..].iter().all(|v| (10.0..=26.0).contains(v)), "{v:?}");
    }

    /// A key does the same under both of the title's control schemes, which have the actions on different buttons.
    #[test]
    fn pc_keymap_follows_the_titles_control_scheme() {
        let of = |vk: u8, classic| fallback_with(&[key(vk)], Keymap::Pc { classic, driving: false }).buttons;
        // (key, button under "Default", under "Classic"): sprint, jump, crouch, hit.
        for (vk, default, classic) in [(0xA0, LEFT_STICK, A), (0x20, A, X), (0xA2, B, LEFT_STICK), (b'R', X, B)] {
            assert_eq!((of(vk, false), of(vk, true)), (default, classic), "key {vk:#x}");
        }
        // Only what `PC_CLASSIC` names moves; confirm, back and pause stay, so menus work under either.
        for (vk, bit) in PC_BUTTONS {
            assert_eq!(of(vk, false), bit, "key {vk:#x}");
            assert_eq!(of(vk, true) != bit, PC_CLASSIC.iter().any(|k| k.0 == vk), "key {vk:#x}");
        }
    }

    #[test]
    fn driving_keys_go_on_with_g_and_off_with_getting_out() {
        let (hub, _host) = fake();
        let shoot = PadState { right_trigger: 1.0, right_x: 0.5, ..Default::default() };
        let mut now = 0;
        let mut pad = |held: &[u8], mouse: PadState, classic: bool| {
            now += 8_000;
            let keys: Vec<KeyState> = held.iter().map(|&vk| key(vk)).collect();
            let mut state = hub.state();
            let mouse = state.mouse_on_pad(mouse, now, true);
            let p = merge_pad(state.keyboard_pad_as(&keys, &[], now, Some(classic)), mouse);
            (p.buttons, p.left_trigger, p.right_trigger, p.left_y)
        };
        let none = PadState::default();
        // On foot W walks and the left mouse button is RT.
        assert_eq!(pad(b"W", shoot, false), (0, 0.0, 1.0, 1.0));
        // G, held for longer than a poll, switches once: W is gas, S brake, the left mouse button RB, the right one nothing.
        for _ in 0..3 {
            assert_eq!(pad(b"GW", none, false), (0, 0.0, 1.0, 0.0));
        }
        assert_eq!(pad(b"S", shoot, false), (RIGHT_SHOULDER, 1.0, 0.0, 0.0));
        assert_eq!(pad(&[], PadState { left_trigger: 1.0, ..none }, false), (0, 0.0, 0.0, 0.0));
        // Handbrake, horn and headlights, under "Default" and "Classic".
        for (vk, default, classic) in [(0x20, A, A), (b'E', LEFT_STICK, LEFT_STICK), (0xA2, B, X)] {
            assert_eq!((pad(&[vk], none, false).0, pad(&[vk], none, true).0), (default, classic), "key {vk:#x}");
        }
        // Getting out while W is held: from that poll on W walks and shoots nobody.
        assert_eq!(pad(b"FW", none, false), (Y, 0.0, 0.0, 1.0));
        assert_eq!(pad(b"W", shoot, false), (0, 0.0, 1.0, 1.0));
        // The line at the top says so, and goes by itself.
        assert!(hub.state().notice.until > 0);
        hub.state().notice.step(u64::MAX);
        assert_eq!(hub.state().notice.until, 0);
        // G again ends it too.
        for held in [b"G".as_slice(), b"", b"G"] {
            pad(held, none, false);
        }
        assert_eq!(pad(b"W", none, false), (0, 0.0, 0.0, 1.0));
    }

    #[test]
    fn on_the_map_w_moves_the_crosshair_also_with_the_driving_keys() {
        let (hub, _host) = fake();
        let mut state = hub.state();
        let mut frame = 0;
        // The last of `n` frames of `draws` with these keys, a poll each.
        let mut polls = |n: usize, held: &[u8], script: &[u8], draws: u64| {
            let keys: Vec<KeyState> = held.iter().map(|&vk| key(vk)).collect();
            let mut last = (false, 0.0, 0.0);
            for _ in 0..n {
                frame += 1;
                state.on_map = state.map.step(None, (frame, draws));
                let pad = state.keyboard_pad_as(&keys, script, frame * 33_000, Some(false));
                last = (state.on_map, pad.left_y, pad.right_trigger);
            }
            last
        };
        let (gas, crosshair) = ((false, 0.0, 1.0), (true, 1.0, 0.0));
        polls(1, b"G", &[], 6000);
        assert_eq!(polls(1, b"W", &[], 6000), gas);
        // V, M, Esc and P lead to the map, and the scripted Tab, which is the same button.
        for (by, script, there) in [(b'V', false, true), (b'M', false, true), (0x1B, false, true), (b'P', false, true), (0x09, false, false), (0x09, true, true)] {
            polls(2, &[by], if script { std::slice::from_ref(&by) } else { &[] }, 6000);
            assert_eq!(polls(6, b"W", &[], 870), if there { crosshair } else { gas }, "key {by:#x}, scripted: {script}");
            // With the world W is the gas again.
            assert_eq!(polls(12, b"W", &[], 6000), gas);
        }
    }

    /// The driving keys in a poll, also where the title sees one pad for keyboard and controllers: a controller that is
    /// played with ends them, one on the table does not, and one that hangs with something pressed does so once.
    #[test]
    fn a_controller_ends_the_driving_keys() {
        let gas = PadState { right_trigger: 1.0, ..Default::default() };
        for one_pad in [false, true] {
            let (hub, host) = fake_with(one_pad);
            let poll = |pad: Option<PadState>| {
                host.lock().unwrap().pads[1] = pad;
                hub.poll();
                hub.state().driving.on()
            };
            hub.state().driving.own = Some(true);
            host.lock().unwrap().mouse = gas;
            assert!(poll(None));
            // In a car the left mouse button is the one to shoot with.
            let shoots = PadState { buttons: RIGHT_SHOULDER, ..Default::default() };
            assert!(matches!(&hub.state().slots[FALLBACK].history.back().unwrap().value, Value::Pad(p) if *p == shoots));
            assert!(poll(Some(PadState::default())));
            assert!(!poll(Some(gas)), "one pad: {one_pad}");
            hub.state().driving.own = Some(true);
            assert!(poll(Some(gas)), "one pad: {one_pad}");
        }
    }

    /// A player at the keyboard in a title that shows the seat, polled every 8 ms.
    struct Player {
        hub: &'static Hub,
        now: u64,
        classic: bool,
    }

    /// Buttons, LT, RT and the left stick's up and down.
    type Pad = (u32, f32, f32, f32);
    const WALKS: Pad = (0, 0.0, 0.0, 1.0);
    const GAS: Pad = (0, 0.0, 1.0, 0.0);
    const NOTHING: Pad = (0, 0.0, 0.0, 0.0);
    const WHEEL: Look = Look::Wheel(Some(3));
    const CLICK: PadState = PadState { right_trigger: 1.0, buttons: 0, left_trigger: 0.0, left_x: 0.0, left_y: 0.0, right_x: 0.0, right_y: 0.0 };

    impl Player {
        fn new() -> Self {
            Player { hub: fake().0, now: 0, classic: false }
        }

        /// The pads of so many milliseconds in which the title shows `look`: each other one than the one before it.
        fn plays(&mut self, look: Look, ms: u64, held: &[u8], mouse: PadState) -> Vec<Pad> {
            let keys: Vec<KeyState> = held.iter().map(|&vk| key(vk)).collect();
            let mut state = self.hub.state();
            let mut pads: Vec<Pad> = (0..ms / 8)
                .map(|_| {
                    self.now += 8_000;
                    state.notice.step(self.now);
                    state.driving.sit(look, self.now);
                    let mouse = state.mouse_on_pad(mouse, self.now, true);
                    let p = merge_pad(state.keyboard_pad_as(&keys, &[], self.now, Some(self.classic)), mouse);
                    (p.buttons, p.left_trigger, p.right_trigger, p.left_y)
                })
                .collect();
            pads.dedup();
            pads
        }

        fn holds(&mut self, look: Look, ms: u64, held: &[u8]) -> Vec<Pad> {
            self.plays(look, ms, held, PadState::default())
        }

        /// Whether lines are at the top of the picture, whether how to drive was said, and the second line that would be.
        fn told(&self) -> (bool, bool, &'static str) {
            let state = self.hub.state();
            (state.notice.until > 0, state.told[2], state.driving.lines(true)[1])
        }
    }

    /// Getting in makes W the gas and getting out makes it a step again, without any other key. No gap of the looks changes
    /// that: while they say that the player is on foot W does nothing, and after it the gas is there at once.
    #[test]
    fn the_driving_keys_follow_the_seat() {
        for classic in [false, true] {
            let mut p = Player { classic, ..Player::new() };
            assert_eq!(p.holds(Look::Foot, 1000, b"W"), [WALKS]);
            assert_eq!(p.holds(Look::Passenger, 1000, b"W"), [WALKS]);
            assert_eq!(p.holds(WHEEL, 200, b"W"), [WALKS, GAS]);
            assert_eq!(p.holds(WHEEL, 200, b"S"), [(0, 1.0, 0.0, 0.0)]);
            assert_eq!(p.plays(WHEEL, 200, b"W", CLICK), [(RIGHT_SHOULDER, 0.0, 1.0, 0.0)]);
            for ms in [8, 136, 192] {
                for look in [Look::Passenger, Look::Cockpit(1), Look::Unclear, Look::Away] {
                    assert_eq!((p.holds(look, ms, b"W"), p.holds(WHEEL, 8, b"W")), (vec![GAS], vec![GAS]), "{look:?} {ms}");
                }
                assert_eq!((p.plays(Look::Foot, ms, b"WS", CLICK), p.holds(WHEEL, 8, b"W")), (vec![NOTHING], vec![GAS]), "{ms}");
            }
            // Thrown out with W down: never a trigger, and then a step.
            assert_eq!(p.holds(Look::Foot, 1000, b"W"), [NOTHING, WALKS]);
        }
    }

    /// In a menu and on the map W is up. The first look after it finds the gas where it was, and so does one more than a
    /// second later. Whoever was put somewhere else meanwhile shoots nobody.
    #[test]
    fn a_pause_keeps_the_driving_keys() {
        let mut p = Player::new();
        p.holds(WHEEL, 200, b"");
        assert_eq!(p.holds(Look::Away, 5000, b"W"), [GAS, WALKS]);
        assert_eq!(p.holds(WHEEL, 200, b"W"), [GAS]);
        p.holds(Look::Away, 5000, b"");
        assert_eq!((p.holds(Look::Unclear, 1500, b"W"), p.holds(WHEEL, 8, b"W")), (vec![GAS], vec![GAS]));
        // F is a button of the menu's, and nobody has got out by it.
        p.holds(Look::Away, 1000, b"");
        p.holds(Look::Away, 1000, b"F");
        assert_eq!(p.holds(WHEEL, 200, b"FW"), [(Y, 0.0, 1.0, 0.0)]);
        p.holds(Look::Away, 5000, b"");
        assert_eq!(p.holds(Look::Foot, 1000, b"W"), [NOTHING, WALKS]);
    }

    /// The key for getting out ends the gas at once, also while the title still shows the player at the wheel. Who stays
    /// there has the gas again after three seconds.
    #[test]
    fn getting_out_ends_the_gas_at_once() {
        let mut p = Player::new();
        p.holds(WHEEL, 200, b"W");
        assert_eq!(p.holds(WHEEL, 96, b"FW"), [(Y, 0.0, 0.0, 1.0)]);
        assert_eq!(p.holds(WHEEL, 2000, b"W"), [WALKS]);
        assert_eq!(p.holds(Look::Foot, 1000, b"W"), [WALKS]);
        p.holds(WHEEL, 200, b"W");
        p.holds(WHEEL, 8, b"FW");
        assert_eq!(p.holds(WHEEL, 2984, b"W"), [WALKS]);
        assert_eq!(p.holds(WHEEL, 200, b"W"), [WALKS, GAS]);
        // Holding it on is one wish and not many.
        p.holds(WHEEL, 2000, b"F");
        assert_eq!(p.holds(WHEEL, 2000, b"FW"), [(Y, 0.0, 0.0, 1.0), (Y, 0.0, 1.0, 0.0)]);
        assert_eq!(p.hub.state().driving.own, None);
    }

    /// Out of one vehicle with F and straight into the next: the three seconds of the last one do not count there. And
    /// getting in and out says nothing at the top of the picture, once the player knows.
    #[test]
    fn the_next_vehicle_does_not_wait_for_the_last_one() {
        let mut p = Player::new();
        p.hub.state().told = [true; 3];
        p.holds(WHEEL, 200, b"W");
        p.holds(WHEEL, 96, b"F");
        assert_eq!(p.holds(Look::Foot, 400, b"W"), [WALKS]);
        assert_eq!(p.holds(WHEEL, 200, b"W"), [WALKS, GAS]);
        assert!(!p.told().0);
    }

    /// Only at the wheel of what drives: beside the driver and in the air W does what it did, and G is there for the rest.
    #[test]
    fn g_and_f5_go_before_the_seat() {
        for switch in [b"G", &[0x74u8]] {
            for look in [Look::Passenger, Look::Cockpit(1)] {
                let mut p = Player::new();
                assert_eq!(p.holds(look, 1000, b"W"), [WALKS]);
                p.holds(look, 8, switch);
                assert_eq!(p.holds(look, 1000, b"W"), [GAS]);
                assert_eq!(p.holds(Look::Unclear, 5000, b"W"), [GAS]);
                assert_eq!(p.holds(Look::Foot, 1000, b"W"), [NOTHING, WALKS]);
            }
            let mut p = Player::new();
            p.holds(WHEEL, 200, b"W");
            // From habit, right after getting in: that is not to take the gas away. The second time it is meant.
            p.holds(WHEEL, 96, switch);
            assert_eq!(p.holds(WHEEL, 200, b"W"), [GAS]);
            p.holds(WHEEL, 8, switch);
            assert_eq!(p.holds(WHEEL, 200, b"W"), [WALKS]);
            // Neither a gap nor a pause goes over that, and in the next vehicle it is forgotten.
            assert_eq!(p.holds(Look::Unclear, 5000, b"W"), [WALKS]);
            p.holds(Look::Away, 5000, b"");
            assert_eq!(p.holds(WHEEL, 5000, b"W"), [WALKS]);
            p.holds(Look::Foot, 1000, b"");
            p.holds(WHEEL, 5200, b"");
            assert_eq!(p.holds(WHEEL, 200, b"W"), [GAS]);
            // Later on the first time counts, and G is the way back too.
            p.holds(WHEEL, 8, switch);
            assert_eq!(p.holds(WHEEL, 200, b"W"), [WALKS]);
            p.holds(WHEEL, 8, switch);
            assert_eq!(p.holds(WHEEL, 200, b"W"), [GAS]);
            // Not getting out after all: G does not wait.
            p.holds(WHEEL, 8, b"F");
            p.holds(WHEEL, 8, switch);
            assert_eq!(p.holds(WHEEL, 200, b"W"), [GAS]);
        }
    }

    /// Where the seat says nothing, G does what it did before, and getting in speaks of it. So it is in a title that seems to
    /// be in a menu all the time while it is played, also after the seat was seen: getting out ends what G switched on.
    #[test]
    fn a_seat_without_an_answer_leaves_the_keys_to_g() {
        for (look, seen) in [(Look::Unclear, false), (Look::Away, false), (Look::Away, true)] {
            let mut p = Player::new();
            p.hub.state().told = [true, true, false];
            if seen {
                p.holds(WHEEL, 1000, b"");
                p.holds(look, 1000, b"");
            }
            assert_eq!(p.holds(look, 20_000, b"W"), [WALKS]);
            p.holds(look, 8, b"F");
            assert_eq!(p.told().0, !seen);
            p.holds(look, 8, b"G");
            assert_eq!(p.told(), (true, true, "G or getting out (F) brings the walking keys back"));
            assert_eq!(p.holds(look, 20_000, b"W"), [GAS]);
            assert_eq!(p.holds(look, 1000, b"FW"), [(Y, 0.0, 0.0, 1.0)], "{look:?} {seen}");
            assert_eq!(p.holds(look, 1000, b"W"), [WALKS]);
        }
    }

    /// At the wheel for the first time, the one with a key down is told what the keys do: once, and not of G when getting in.
    #[test]
    fn the_wheel_says_once_what_the_keys_do() {
        let mut p = Player::new();
        p.hub.state().told = [true, true, false];
        p.holds(Look::Foot, 1000, b"");
        p.holds(Look::Foot, 96, b"F");
        assert_eq!(p.told(), (false, false, ""));
        // Whoever only plays with a controller is told nothing.
        const BY_THEMSELVES: &str = "They go on and off by themselves, and G switches them by hand";
        p.holds(WHEEL, 1000, b"");
        assert_eq!(p.told(), (false, false, BY_THEMSELVES));
        p.holds(WHEEL, 8, b"W");
        assert_eq!(p.told(), (true, true, BY_THEMSELVES));
        p.holds(WHEEL, 6000, b"W");
        p.holds(Look::Foot, 1000, b"W");
        p.holds(WHEEL, 1000, b"W");
        assert_eq!(p.told(), (false, true, BY_THEMSELVES));
        // Every G says which keys are on, and at the wheel how the others come back.
        p.holds(WHEEL, 6000, b"");
        p.holds(WHEEL, 8, b"G");
        assert_eq!(p.told(), (true, true, "G brings the driving keys back"));
    }

    /// The seat reaches the keys through a poll. A controller that is played with leaves them on then: they are not in its way.
    #[test]
    fn a_poll_asks_for_the_seat() {
        for one_pad in [false, true] {
            let (hub, host) = fake_with(one_pad);
            let poll = |look, pad| {
                {
                    let mut host = host.lock().unwrap();
                    (host.seat, host.pads[1]) = (look, pad);
                }
                pass(200_000);
                hub.poll();
                hub.state().driving.on()
            };
            assert!(!poll(None, None));
            assert!(!poll(Some(WHEEL), None) && poll(Some(WHEEL), None));
            assert!(poll(Some(WHEEL), Some(PadState { buttons: A, ..Default::default() })), "one pad: {one_pad}");
            // And whoever has switched them off there with G does not get them back by it.
            poll(Some(WHEEL), None);
            hub.state().driving.own = Some(false);
            assert!(!poll(Some(WHEEL), Some(PadState { buttons: A, ..Default::default() })), "one pad: {one_pad}");
            poll(Some(Look::Foot), None);
            assert!(!poll(Some(Look::Foot), None) || !poll(Some(Look::Foot), None));
        }
    }

    #[test]
    fn the_first_key_says_where_the_keys_are_once() {
        let (hub, _host) = fake();
        let mut state = hub.state();
        // Scripted keys press through the first screens with nobody at the Mac.
        state.keyboard_pad_as(&[key(0x0D)], &[0x0D], 1, Some(false));
        // Nor does Command, on the way to another app.
        state.keyboard_pad_as(&[key(0xA4)], &[], 1, Some(false));
        assert_eq!(state.notice.until, 0);
        state.keyboard_pad_as(&[key(0x0D)], &[], 2, Some(false));
        assert!(state.notice.until > 0);
        state.notice.step(u64::MAX);
        state.keyboard_pad_as(&[key(b'W')], &[], 3, Some(false));
        assert_eq!(state.notice.until, 0);
    }

    /// The click that takes the pointer says how it comes back; who has clicked is not told to click.
    #[test]
    fn the_mouse_says_how_the_pointer_comes_back_once() {
        let (hub, _host) = fake();
        let mut state = hub.state();
        let moved = PadState { right_x: 0.5, ..Default::default() };
        state.keyboard_pad_as(&[key(b'W')], &[], 1, Some(false));
        assert_eq!(state.told, [true, false, false]);
        state.notice.step(u64::MAX);
        state.mouse_on_pad(moved, 2, true);
        assert!(state.notice.until > 0 && state.told == [true, true, false]);
        state.notice.step(u64::MAX);
        state.mouse_on_pad(moved, 3, true);
        assert_eq!(state.notice.until, 0);
        // The old layout has no such lines.
        state.told = [false; 3];
        state.mouse_on_pad(moved, 4, false);
        assert_eq!(state.told, [false; 3]);
        state.mouse_on_pad(moved, 5, true);
        assert_eq!(state.told, [true, true, false]);
    }

    /// With the mouse off no line speaks of it, and the click that hides the pointer says once how it comes back.
    #[test]
    fn without_the_mouse_nothing_is_said_of_it_but_how_the_pointer_comes_back() {
        for (value, plays) in [(None, true), (Some("1"), true), (Some(""), true), (Some("0"), false), (Some(" off"), false), (Some("pointer"), false)] {
            assert_eq!(mouse_plays_says(value), plays, "{value:?}");
        }
        let (hub, host) = fake();
        // Where the mouse plays, its first move has a line of its own.
        host.lock().unwrap().hidden = true;
        for (mouse, said) in [(true, false), (false, true), (false, false)] {
            hub.state().mouse = mouse;
            hub.poll();
            let mut state = hub.state();
            assert_eq!(state.notice.until > 0, said, "{mouse}");
            state.notice.step(u64::MAX);
        }
        let on = Driving { own: Some(true), ..Default::default() };
        assert!(on.lines(true)[0].contains("mouse") && !on.lines(false)[0].contains("mouse"));
        // The list on the Controls page has the same buttons, and only keys for them.
        let (with, without) = (keys_of_buttons(false, true, false, |_| 0), keys_of_buttons(false, false, false, |_| 0));
        assert!(!without.iter().any(|k| k.1.contains("mouse") || k.1.is_empty()), "{without:?}");
        for (a, b) in with.iter().zip(&without) {
            assert!(a.0 == b.0 && (a.1 == b.1) != a.1.contains("mouse") && b.1.split(", ").all(|key| a.1.contains(key)), "{a:?} {b:?}");
        }
        assert_eq!(with.iter().filter(|k| k.1.contains("mouse")).count(), 5);
    }

    /// What is typed into a text entry is its text, as long as it is open.
    #[test]
    fn a_text_entry_has_its_keys_to_itself() {
        let entry = &crate::modules::xgameui::ENTRY;
        assert!(keys_for_title(0x51));
        entry.store(0x51, Ordering::Relaxed);
        assert!(!keys_for_title(0x51) && keys_for_title(0x52));
        entry.store(0, Ordering::Relaxed);
        assert!(keys_for_title(0x51));
    }

    /// Whoever gets into a car for the first time is told of G, unless G was found before.
    #[test]
    fn getting_in_says_how_to_drive_once() {
        let (hub, _host) = fake();
        let mut state = hub.state();
        let mut shown = |keys: &[KeyState], told: [bool; 3]| {
            (state.told, state.driving) = (told, Driving::default());
            state.notice.step(u64::MAX);
            state.keyboard_pad_as(keys, &[], 1, Some(false));
            let shown = state.notice.until > 0;
            // Held on, the key takes no lines away.
            state.keyboard_pad_as(keys, &[], 2, Some(false));
            (shown, state.told[2])
        };
        assert_eq!(shown(&[key(b'W')], [true, true, false]), (false, false));
        assert_eq!(shown(&[key(b'F')], [true, true, false]), (true, true));
        assert_eq!(shown(&[key(b'F')], [true; 3]), (false, true));
        assert_eq!(shown(&[key(b'G')], [true, true, false]), (true, true));
        // The very first key of all: how to begin comes first.
        assert_eq!(shown(&[key(b'F')], [false; 3]), (true, false));
    }

    /// The key drawn in the place of a button presses that button, with either scheme of the title's, on foot and with the
    /// driving keys. What no key does in both keeps the title's picture.
    #[test]
    fn keys_for_prompts_press_their_button_on_foot_and_in_a_car() {
        const PAD: [(&str, u32); 12] = [
            ("a", A), ("b", B), ("x", X), ("y", Y), ("lb", LEFT_SHOULDER), ("rb", RIGHT_SHOULDER), ("view", VIEW), ("menu", MENU),
            ("ls", LEFT_STICK), ("rs", RIGHT_STICK), ("lt", 0), ("rt", 0),
        ];
        let names = |classic| keys_for_prompts(classic, |_| 0).into_iter().map(|(word, key)| format!("{word} {key}")).collect::<Vec<_>>().join(", ");
        assert_eq!(names(false), "a Space, b C, x R, y F, lb Tab, rb Q, view V, menu Esc, ls Shift, rs Z, lt U, rt O");
        assert_eq!(names(true), "a Return, b R, y F, lb Tab, rb Q, view V, menu Esc, rs Z, lt U, rt O");
        for (classic, driving) in [(false, false), (false, true), (true, false), (true, true)] {
            for (word, key) in keys_for_prompts(classic, |_| 0) {
                let vk = match key.as_str() { "Space" => 0x20, "Return" => 0x0D, "Tab" => 9, "Esc" => 0x1B, "Shift" => 0xA0, one => one.as_bytes()[0] };
                let pad = fallback_with(&[KeyState { virtual_key: vk, ..Default::default() }], Keymap::Pc { classic, driving });
                let button = PAD.iter().find(|p| p.0 == word).unwrap().1;
                assert_eq!((pad.buttons, pad.left_trigger > 0.0, pad.right_trigger > 0.0), (button, word == "lt", word == "rt"), "{word} {key} {classic} {driving}");
            }
        }
    }

    /// The letter drawn is the one on the player's own key, not the one a US keyboard has there.
    #[test]
    fn keys_for_prompts_have_the_letters_of_this_keyboard() {
        const US: [(u32, &str); 3] = [(0x10, "QWERTYUIOP"), (0x1E, "ASDFGHJKL"), (0x2C, "ZXCVBNM")];
        const GERMAN: [(u32, &str); 3] = [(0x10, "QWERTZUIOP"), (0x1E, "ASDFGHJKL"), (0x2C, "YXCVBNM")];
        const FRENCH: [(u32, &str); 3] = [(0x10, "AZERTYUIOP"), (0x1E, "QSDFGHJKLM"), (0x2C, "WXCVBN")];
        // The keys of the first row carry signs: where the US has Q stands none of the letters.
        const DVORAK: [(u32, &str); 3] = [(0x13, "PYFGCRL"), (0x1E, "AOEUIDHTNS"), (0x2D, "QJKXBMWVZ")];
        let at = |rows: &'static [(u32, &'static str); 3]| {
            move |vk: u8| rows.iter().find_map(|(first, row)| Some(first + row.bytes().position(|b| b == vk)? as u32)).unwrap_or(0)
        };
        let key = |rows, word: &str| keys_for_prompts(false, at(rows)).into_iter().find(|k| k.0 == word).map(|k| k.1);
        for (rows, rb, rs, x) in [(&US, "Q", "Z", "R"), (&GERMAN, "Q", "Y", "R"), (&FRENCH, "A", "W", "R")] {
            assert_eq!([key(rows, "rb"), key(rows, "rs"), key(rows, "x"), key(rows, "a")].map(Option::unwrap), [rb, rs, x, "Space"]);
        }
        assert_eq!((key(&DVORAK, "rb"), key(&DVORAK, "x").as_deref(), key(&DVORAK, "b").as_deref()), (None, Some("P"), Some("J")));
        // And so does the list on the Controls page.
        let list = |rows| {
            let all = keys_of_buttons(false, true, false, at(rows));
            ["RS", "RB", "View", "In a car"].map(|button| all.iter().find(|k| k.0 == button).unwrap().1.clone())
        };
        assert_eq!(list(&US), ["Z, middle mouse button", "Q, mouse wheel up", "V, M", "G: W gas, S brake"]);
        assert_eq!(list(&GERMAN), ["Y, middle mouse button", "Q, mouse wheel up", "V, M", "G: W gas, S brake"]);
        assert_eq!(list(&FRENCH), ["W, middle mouse button", "A, mouse wheel up", "V, US M", "G: Z gas, S brake"]);
        assert_eq!(list(&DVORAK), ["US Z, middle mouse button", "US Q, mouse wheel up", "K, M", "US G: W gas, S brake"]);
        // Where the driving keys go on by themselves nobody has to know of G.
        let by_themselves = |rows| keys_of_buttons(false, true, true, at(rows)).pop().unwrap().1;
        assert_eq!([&US, &FRENCH, &DVORAK].map(by_themselves), ["W gas, S brake", "Z gas, S brake", "US W gas, US S brake"]);
        for rows in [&US, &GERMAN, &FRENCH, &DVORAK] {
            for (word, name) in keys_for_prompts(false, at(rows)).into_iter().filter(|k| k.1.len() == 1) {
                let vk = name.as_bytes()[0];
                let pad = fallback_with(&[KeyState { virtual_key: vk, scan_code: at(rows)(vk), ..Default::default() }], Keymap::Pc { classic: false, driving: false });
                assert!(pad != PadState::default(), "{word} {name} does nothing");
            }
        }
    }

    /// The Controls page's list is the tables': the keys of a button, under either scheme, and every key once.
    #[test]
    fn the_list_of_keys_is_the_tables() {
        let of = |classic, button| keys_of_buttons(classic, true, false, |_| 0).into_iter().find(|k| k.0 == button).unwrap().1;
        assert_eq!([of(false, "A"), of(true, "A")], ["Space, Return", "Shift, Return"]);
        assert_eq!([of(false, "LS"), of(true, "LS")], ["Shift", "Control, C"]);
        assert_eq!([of(false, "B"), of(false, "Y"), of(false, "View")], ["Control, C, Delete", "F, E", "V, M"]);
        for classic in [false, true] {
            let all = keys_of_buttons(classic, true, false, |_| 0).into_iter().map(|k| k.1).collect::<Vec<_>>().join(", ");
            for (vk, _) in PC_BUTTONS.iter().filter(|k| k.0.is_ascii_uppercase()) {
                assert_eq!(all.split(", ").filter(|n| *n == char::from(*vk).to_string()).count(), 1, "{vk:#x} in {all}");
            }
        }
    }

    /// The PC layout's keys are where a US keyboard has them, whatever is printed on them.
    #[test]
    fn pc_keymap_goes_by_where_a_key_is() {
        let at = |scan_code: u32, virtual_key: u8| {
            let key = KeyState { scan_code, virtual_key, ..Default::default() };
            fallback_with(&[key], Keymap::Pc { classic: false, driving: false })
        };
        // French: Z Q S D are at the US W A S D, A and W at Q and Z, a comma at M, and M where the US has a sign.
        let walk = [at(0x11, b'Z'), at(0x1E, b'Q'), at(0x1F, b'S'), at(0x20, b'D')];
        assert_eq!(walk.map(|p| (p.left_x, p.left_y)), [(0.0, 1.0), (-1.0, 0.0), (0.0, -1.0), (1.0, 0.0)]);
        assert_eq!((at(0x10, b'A').buttons, at(0x2C, b'W').buttons), (RIGHT_SHOULDER, RIGHT_STICK));
        assert_eq!((at(0x32, 0xBC).buttons, at(0x27, b'M').buttons), (VIEW, 0));
        // German: Y at the US Z, Z at the US Y (which is nothing).
        assert_eq!((at(0x2C, b'Y').buttons, at(0x15, b'Z')), (RIGHT_STICK, PadState::default()));
        // Keys with a name go by it, whatever their scan code: an arrow is not the numeric pad's 8, and volume down,
        // which has C's code in Wine, is no key of ours.
        assert_eq!((at(0x48, 0x26).buttons, at(0x2E, 0xAE)), (UP, PadState::default()));
        // The old table goes by the letter, as before.
        let z = KeyState { scan_code: 0x11, virtual_key: b'Z', ..Default::default() };
        assert_eq!(fallback(&[z]).left_trigger, 1.0);
    }

    #[test]
    fn pc_keymap_leaves_scripted_keys_on_the_old_table() {
        let (hub, _host) = fake();
        let mut state = hub.state();
        // Tab and C held by the host: LB and crouch (B) in the PC layout; scripted Tab is View, scripted C the
        // right trigger, as run scripts have them.
        let host_only = state.keyboard_pad_as(&[key(0x09), key(b'C')], &[], 1, Some(false));
        assert_eq!(host_only.buttons, LEFT_SHOULDER | B);
        assert_eq!(host_only.right_trigger, 0.0);
        let scripted = state.keyboard_pad_as(&[key(0x09), key(b'C')], &[0x09, b'C'], 2, Some(false));
        assert_eq!(scripted.buttons, VIEW);
        assert_eq!(scripted.right_trigger, 1.0);
        // Without the PC layout every key is on the old table.
        assert_eq!(state.keyboard_pad_as(&[key(0x09)], &[], 3, None).buttons, VIEW);
    }

    #[test]
    fn trigger_rumble_advertises_four_motors_and_forwards_all_channels() {
        struct FourMotorSource(Arc<Mutex<Vec<(usize, [f32; 4])>>>);
        impl Source for FourMotorSource {
            fn pad(&mut self, _: usize) -> Option<PadState> { None }
            fn keys(&mut self) -> Vec<KeyState> { Vec::new() }
            fn rumble(&mut self, _: usize, _: u16, _: u16) {}
            fn rumble4(&mut self, slot: usize, low: f32, high: f32, lt: f32, rt: f32) {
                self.0.lock().unwrap().push((slot, [low, high, lt, rt]));
            }
        }
        let log = Arc::new(Mutex::new(Vec::new()));
        let hub = Hub::new_with_triggers(Box::new(FourMotorSource(Arc::clone(&log))), false, true);
        assert_eq!(hub.devices[0].info.rumble_motors, 0xF);
        assert_eq!(hub.devices[FALLBACK].info.rumble_motors, 0);
        set_rumble(&hub.devices[0], &[0.25, 0.5, 0.75, 1.0]);
        assert_eq!(*log.lock().unwrap(), vec![(0, [0.25, 0.5, 0.75, 1.0])]);
    }
}
