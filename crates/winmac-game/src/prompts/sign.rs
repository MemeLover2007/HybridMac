//! What a button's picture can say: which key, or which button of which controller. All of them are in one list, because a
//! movie that shows what counts now ([`super::live`]) carries every one.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::Control;
use super::draw::{self, Picture, Trace};

/// Whose signs a controller's buttons have.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Family {
    /// The title's own pictures.
    Xbox,
    PlayStation,
    Nintendo,
}

/// A button of the player's controller, by where it lies: `Create` is left of the middle (Create, Share, View, minus) and
/// `Options` right of it (Options, Menu, plus).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Button {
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

/// Which button of the title's each place is, as it comes. The touchpad is a PlayStation controller's own way to `View`,
/// and its picture is the one that players of the title know.
const HOME: [(Button, Control); 17] = [
    (Button::South, Control::A),
    (Button::East, Control::B),
    (Button::West, Control::X),
    (Button::North, Control::Y),
    (Button::L1, Control::Lb),
    (Button::R1, Control::Rb),
    (Button::L2, Control::Lt),
    (Button::R2, Control::Rt),
    (Button::L3, Control::Ls),
    (Button::R3, Control::Rs),
    (Button::Up, Control::Up),
    (Button::Down, Control::Down),
    (Button::Left, Control::Left),
    (Button::Right, Control::Right),
    (Button::Create, Control::View),
    (Button::Options, Control::Menu),
    (Button::Touchpad, Control::View),
];

impl Button {
    pub const ALL: [Self; 22] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::L1,
        Self::R1,
        Self::L2,
        Self::R2,
        Self::L3,
        Self::R3,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::Create,
        Self::Options,
        Self::Touchpad,
        Self::Share,
        Self::Paddle1,
        Self::Paddle2,
        Self::Paddle3,
        Self::Paddle4,
    ];

    /// By the name that it has in the settings (`WINMAC_PAD_SETTINGS`): the same words as here.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|spot| format!("{spot:?}") == word)
    }

    /// The title's button that lies here as it comes.
    #[must_use]
    pub fn home(self) -> Option<Control> {
        HOME.iter().find(|(spot, _)| *spot == self).map(|(_, control)| *control)
    }

    fn is_cross(self) -> bool {
        matches!(self, Self::Up | Self::Down | Self::Left | Self::Right)
    }
}

/// What a picture says.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Sign {
    /// The title's own picture of a button.
    Title(Control),
    /// A key with its name on it ([`super::Look::Keyboard`]).
    Key(String),
    Pad(Family, Button),
    /// No button at all.
    Nothing,
}

/// With what somebody plays now, and which button of it is which of the title's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hands {
    /// For each button the name of its key. One that is not here keeps the title's picture.
    Keys(BTreeMap<Control, String>),
    /// For each button which one of the controller presses it, `None` for one that is on nothing. One that is not here is
    /// where it lies as it comes.
    Pad(Family, BTreeMap<Control, Option<Button>>),
}

impl Hands {
    /// What the picture of `control` says now.
    #[must_use]
    pub fn sign(&self, control: Control) -> Sign {
        match self {
            Self::Keys(keys) => match keys.get(&control).and_then(|name| number_of_key(name)) {
                Some(key) => all()[key].0.clone(),
                None => Sign::Title(control),
            },
            Self::Pad(family, places) => match places.get(&control) {
                Some(Some(spot)) => pad_sign(*family, *spot),
                Some(None) => Sign::Nothing,
                // The last one: the touchpad, not Create, is what the picture of `View` has always been.
                None => HOME.iter().rev().find(|(_, home)| *home == control).map_or(Sign::Title(control), |(spot, _)| pad_sign(*family, *spot)),
            },
        }
    }

    /// Whether every picture says what it says for this controller as it comes, or for no keys at all.
    #[must_use]
    pub fn as_it_comes(&self) -> bool {
        match self {
            Self::Keys(keys) => keys.is_empty(),
            Self::Pad(family, places) => {
                let home = Self::Pad(*family, BTreeMap::new());
                places.keys().all(|&control| self.sign(control) == home.sign(control))
            }
        }
    }

    /// Whether every picture is the title's own.
    #[must_use]
    pub fn is_the_title_s(&self) -> bool {
        match self {
            Self::Keys(keys) => keys.is_empty(),
            Self::Pad(family, _) => *family == Family::Xbox && self.as_it_comes(),
        }
    }
}

/// How `family` shows the button at `spot`: in the title's own picture where that is right.
fn pad_sign(family: Family, spot: Button) -> Sign {
    match (family, spot.home()) {
        // The title's pictures of the direction pad and of the sticks pressed down do not say whose they are.
        (_, Some(home)) if spot.is_cross() => Sign::Title(home),
        (Family::Nintendo, Some(home)) if matches!(spot, Button::L3 | Button::R3) => Sign::Title(home),
        (Family::Xbox, Some(home)) if spot != Button::Touchpad => Sign::Title(home),
        // These have no touchpad: the button for the same.
        (Family::Xbox, _) if spot == Button::Touchpad => Sign::Title(Control::View),
        (Family::Nintendo, _) if spot == Button::Touchpad => Sign::Pad(family, Button::Create),
        // What has the same sign on all of them.
        _ if matches!(spot, Button::Paddle1 | Button::Paddle2 | Button::Paddle3 | Button::Paddle4) => Sign::Pad(Family::Xbox, spot),
        (Family::PlayStation, _) if spot == Button::Share => Sign::Pad(Family::Xbox, spot),
        _ => Sign::Pad(family, spot),
    }
}

/// The name of a key as [`draw::key`] goes by it: what is drawn the same is the same.
#[must_use]
pub fn plain(name: &str) -> String {
    let word = name.trim();
    let mut signs = word.chars();
    if let (Some(sign), None) = (signs.next(), signs.next()) {
        return draw::upper(sign).to_string();
    }
    let word = word.to_lowercase();
    match word.as_str() {
        "spacebar" => "space",
        "left shift" | "right shift" | "lshift" | "rshift" => "shift",
        "return" => "enter",
        "escape" => "esc",
        "control" | "left ctrl" | "right ctrl" => "ctrl",
        "caps lock" => "caps",
        "left alt" | "right alt" | "option" => "alt",
        other => return other.to_owned(),
    }
    .to_owned()
}

/// The keys that have no single sign on them.
const WORDS: [&str; 47] = [
    "Space", "Shift", "Enter", "Backspace", "Tab", "Esc", "Ctrl", "Cmd", "Alt", "Caps", "Up", "Down", "Left", "Right", "Ins", "Del", "Home", "End",
    "PgUp", "PgDn", "Left mouse", "Right mouse", "Middle mouse", "M4", "M5", "Wheel up", "Wheel down", "F1", "F2", "F3", "F4", "F5", "F6", "F11",
    "F12", "F13", "F14", "F15", "F16", "F17", "F18", "F19", "Num+", "Num-", "Num*", "Num/", "Num.",
];

/// A drawing with its outlines traced, once for the run.
#[derive(Debug, Default)]
pub(super) struct Drawing {
    pub(super) base: Option<Trace>,
    pub(super) sign: Trace,
    pub(super) edge: Trace,
}

impl From<&Picture> for Drawing {
    fn from(picture: &Picture) -> Self {
        Self { base: picture.base.as_ref().map(draw::Ink::traced), sign: picture.sign.traced(), edge: picture.edge.traced() }
    }
}

/// Every sign that is drawn here and is not a title's button on a PlayStation controller, in an order that stays.
pub(super) fn all() -> &'static [(Sign, Picture)] {
    static ALL: OnceLock<Vec<(Sign, Picture)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let keys = draw::written().map(String::from).chain(WORDS.map(String::from)).chain((0..10).map(|n| format!("Num{n}")));
        let keys = keys.filter_map(|name| Some((Sign::Key(name.clone()), draw::key(&name, 1.0)?)));
        let pads = [Family::Xbox, Family::PlayStation, Family::Nintendo]
            .into_iter()
            .flat_map(|family| Button::ALL.map(|spot| (family, spot)))
            .filter(|&(family, spot)| pad_sign(family, spot) == Sign::Pad(family, spot))
            .filter_map(|(family, spot)| Some((Sign::Pad(family, spot), draw::other(family, spot)?)));
        // For a movie or notes that do not say which picture a direction of the pad is.
        let ways = [(Control::Up, Button::Up), (Control::Down, Button::Down), (Control::Left, Button::Left), (Control::Right, Button::Right)];
        let ways = ways.into_iter().filter_map(|(control, spot)| Some((Sign::Title(control), draw::other(Family::Xbox, spot)?)));
        keys.chain(pads).chain(ways).chain(draw::nothing().map(|picture| (Sign::Nothing, picture))).collect()
    })
}

/// The sign on a key that a US keyboard does not have.
pub(super) fn rare(sign: &Sign) -> Option<char> {
    let Sign::Key(name) = sign else { return None };
    let mut signs = name.chars();
    let one = signs.next().filter(|_| signs.next().is_none())?;
    (!one.is_ascii_alphanumeric() && !"-=[]\\;'`,./".contains(one)).then_some(one)
}

/// The place in [`all`] of a key with this name.
fn number_of_key(name: &str) -> Option<usize> {
    let name = plain(name);
    all().iter().position(|(sign, _)| matches!(sign, Sign::Key(key) if plain(key) == name))
}

/// The place of a sign in [`all`].
pub(super) fn number_of(sign: &Sign) -> Option<usize> {
    match sign {
        Sign::Key(name) => number_of_key(name),
        _ => all().iter().position(|(known, _)| known == sign),
    }
}

/// The outlines of all of them. Some tenths of a second of work: whoever needs them soon asks early, on a thread of its own.
pub(super) fn drawings() -> &'static [Drawing] {
    static DRAWINGS: OnceLock<Vec<Drawing>> = OnceLock::new();
    DRAWINGS.get_or_init(|| all().iter().map(|(_, picture)| picture.into()).collect())
}
