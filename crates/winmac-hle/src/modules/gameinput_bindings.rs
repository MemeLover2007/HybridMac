// SPDX-License-Identifier: GPL-3.0-or-later
//! mac: keys of one's own for the PC layout (`WINMAC_KEY_BINDINGS`, a text file that HybridMac's window writes).
//!
//! The layout's tables stay as they are ([`super::PC_BUTTONS`], [`super::fallback_with`]). In front of them comes one
//! translation: of what is held down it makes the keys and mouse buttons that these tables have for the same action.
//! Whoever has changed nothing never gets there.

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
