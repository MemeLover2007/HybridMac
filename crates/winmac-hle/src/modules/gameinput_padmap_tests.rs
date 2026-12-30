// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of `gameinput_padmap.rs`.

use super::super::mac::Mac;
use super::super::{Hub, Source, Value};
use super::*;
use crate::modules::clock_start::tests as process;
use crate::seat::Look;

const S: u64 = 1_000_000;

/// Numbers that look random, and are the same in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.roll() >> 20) % n
    }
    fn axis(&mut self) -> f32 {
        match self.below(6) {
            0 => 0.0,
            1 => 1.0,
            2 => -1.0,
            _ => (self.below(2001) as f32 - 1000.0) / 1000.0,
        }
    }
    fn trigger(&mut self) -> f32 {
        self.axis().abs()
    }
    fn pad(&mut self) -> PadState {
        PadState {
            // Bits that no button of the title has, too: they are not ours to drop.
            buttons: (self.roll() & self.roll()) as u32,
            left_trigger: self.trigger(),
            right_trigger: self.trigger(),
            left_x: self.axis(),
            left_y: self.axis(),
            right_x: self.axis(),
            right_y: self.axis(),
        }
    }
    fn extra(&mut self) -> Extra {
        let kind = [None, Some(Kind::DualSense), Some(Kind::DualShock4), Some(Kind::Xbox), Some(Kind::Nintendo), Some(Kind::Other)];
        Extra { kind: kind[self.below(6) as usize], more: self.below(128) as u32 }
    }
}

fn bits(pad: &PadState) -> [u32; 7] {
    let p = pad;
    let [a, b, c, d, e, f] = [p.left_trigger, p.right_trigger, p.left_x, p.left_y, p.right_x, p.right_y].map(f32::to_bits);
    [p.buttons, a, b, c, d, e, f]
}

/// One controller in the first slot.
struct One {
    map: PadMap,
    kind: Kind,
    more: u32,
    at: At,
}

impl One {
    fn new(kind: Kind, text: &str) -> One {
        One { map: PadMap::with(text), kind, more: 0, at: At::Foot }
    }

    fn change(&mut self, text: &str) {
        self.map.settings = Arc::new(Settings::parse(text).0);
    }

    fn turn(&mut self, pad: PadState) -> PadState {
        self.with_zone(pad, 0.0)
    }

    fn with_zone(&mut self, pad: PadState, zone: f32) -> PadState {
        self.map.look([Extra { kind: Some(self.kind), more: self.more }, Extra::default(), Extra::default(), Extra::default()], false);
        let raw = [Some(pad), None, None, None];
        let mut pads = raw;
        if zone > 0.0 {
            let p = pads[0].as_mut().unwrap();
            (p.left_x, p.left_y) = dead_zone(p.left_x, p.left_y, zone);
            (p.right_x, p.right_y) = dead_zone(p.right_x, p.right_y, zone);
        }
        self.map.apply(&raw, &mut pads, zone, self.at);
        pads[0].unwrap()
    }

    fn press(&mut self, buttons: u32) -> PadState {
        self.turn(PadState { buttons, ..PadState::default() })
    }

    fn pull(&mut self, left_trigger: f32, right_trigger: f32) -> PadState {
        self.turn(PadState { left_trigger, right_trigger, ..PadState::default() })
    }

    fn hints(&mut self) -> PadPrompts {
        self.map.told(&[Some(PadState::default()), None, None, None], [true, false, false, false], &[], &PadState::default(), 0);
        self.map.prompts.clone()
    }
}

fn only(buttons: u32) -> PadState {
    PadState { buttons, ..PadState::default() }
}

fn runs_through(text: &str, never: u32) {
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let mut map = PadMap::with(text);
    let mut raw = [None; PADS];
    let mut extra = [Extra::default(); PADS];
    for poll in 0..200_000 {
        for slot in 0..PADS {
            match dice.below(12) {
                0..=3 => raw[slot] = Some(dice.pad()),
                4 => raw[slot] = None,
                5 => extra[slot] = dice.extra(),
                _ => {}
            }
            extra[slot].more &= !never;
        }
        map.look(extra, dice.below(50) == 0);
        let zone = [0.0, 0.15][dice.below(2) as usize];
        let mut before = raw;
        if zone > 0.0 {
            for p in before.iter_mut().flatten() {
                (p.left_x, p.left_y) = dead_zone(p.left_x, p.left_y, zone);
                (p.right_x, p.right_y) = dead_zone(p.right_x, p.right_y, zone);
            }
        }
        let mut after = before;
        map.apply(&raw, &mut after, zone, [At::Foot, At::Car, At::Menu][dice.below(3) as usize]);
        assert_eq!(after.map(|p| p.map(|p| bits(&p))), before.map(|p| p.map(|p| bits(&p))), "poll {poll}");
    }
}

/// The most important one: who has set nothing gets every reading as it was before there were settings, to the last bit.
#[test]
fn without_settings_every_reading_is_what_it_was() {
    runs_through("", 0);
    runs_through("# nothing\n\n", 0);
}

/// The same where the buttons are put together anew, because one that is never pressed does something of its own.
#[test]
fn a_button_that_is_not_pressed_changes_nothing() {
    let text: String = Kind::WORDS.iter().map(|k| format!("{k}.both.Paddle4=A\n")).collect();
    runs_through(&text, 64);
}

#[test]
fn as_it_comes_every_button_is_the_one_in_its_place() {
    let settings = Settings::default();
    assert!(settings.plain() && !settings.extras());
    for kind in Kind::ALL {
        for (button, input) in presses(&settings.maps[kind as usize][0], kind) {
            let at = BUTTONS.iter().position(|b| b.1 == button).unwrap();
            let own = if button == "view" && kind.has(Input::Touchpad) { Input::Touchpad } else { Input::ALL[at] };
            assert_eq!(input, Some(own), "{kind:?} {button}");
        }
    }
    let words = Input::ALL.map(Input::word);
    assert_eq!(words, Input::WORDS);
    assert_eq!((words[Input::R2 as usize], words[Input::Options as usize], words[Input::Paddle4 as usize]), ("R2", "Options", "Paddle4"));
    // Lying to the title's bits: as `super::super` has them.
    assert_eq!(KNOWN, 0x3FFF);
}

#[test]
fn two_buttons_change_places() {
    let mut one = One::new(Kind::DualSense, "dualsense.both.South=B\ndualsense.both.East=A");
    assert_eq!(one.press(A), only(B));
    assert_eq!(one.press(B), only(A));
    assert_eq!(one.press(A | B | X), only(A | B | X));
    assert_eq!(one.press(0), only(0));
    // Another kind has nothing of it.
    one.kind = Kind::Xbox;
    assert_eq!(one.press(A), only(A));
}

#[test]
fn three_buttons_in_a_circle() {
    let mut one = One::new(Kind::Other, "other.both.South=X\nother.both.West=Y\nother.both.North=A");
    for (pressed, seen) in [(A, X), (X, Y), (Y, A), (A | Y, X | A), (A | X | Y, A | X | Y), (B, B)] {
        one.press(0);
        assert_eq!(one.press(pressed), only(seen), "{pressed:#x}");
    }
}

#[test]
fn a_button_can_do_nothing_and_two_can_do_the_same() {
    let mut one = One::new(Kind::Xbox, "xbox.both.L3=\nxbox.both.R1=A");
    assert_eq!(one.press(LEFT_STICK), only(0));
    assert_eq!(one.press(RIGHT_SHOULDER), only(A));
    assert_eq!(one.press(RIGHT_SHOULDER | A), only(A));
    // The one stays down while the other is let go.
    assert_eq!(one.press(A), only(A));
}

#[test]
fn a_trigger_on_a_button_and_a_button_on_a_trigger() {
    let mut one = One::new(Kind::DualSense, "dualsense.both.R2=RB\ndualsense.both.R1=RT");
    // Down from one half on, up below 0.4: a finger that trembles there presses once.
    for (pull, down) in [(0.0, false), (0.3, false), (0.49, false), (0.5, true), (0.45, true), (0.4, true), (0.39, false), (0.45, false), (1.0, true), (0.0, false)] {
        assert_eq!(one.pull(0.0, pull), only(if down { RIGHT_SHOULDER } else { 0 }), "{pull}");
    }
    assert_eq!(one.press(RIGHT_SHOULDER), PadState { right_trigger: 1.0, ..PadState::default() });
    assert_eq!(one.press(0), PadState::default());
    // The other trigger keeps its way.
    assert_eq!(one.pull(0.37, 0.0), PadState { left_trigger: 0.37, ..PadState::default() });
}

#[test]
fn a_trigger_on_the_other_one_keeps_its_way() {
    let mut one = One::new(Kind::DualSense, "dualsense.both.L2=RT\ndualsense.both.R2=LT");
    assert_eq!(one.pull(0.25, 0.75), PadState { left_trigger: 0.75, right_trigger: 0.25, ..PadState::default() });
    // Two on one: the one that is pulled further.
    let mut one = One::new(Kind::DualSense, "dualsense.both.L2=RT");
    assert_eq!(one.pull(0.25, 0.75), PadState { right_trigger: 0.75, ..PadState::default() });
    one.pull(0.0, 0.0);
    assert_eq!(one.pull(0.5, 0.125), PadState { right_trigger: 0.5, ..PadState::default() });
}

#[test]
fn on_foot_and_in_a_car() {
    let text = "dualsense.both.East=X\ndualsense.foot.East=Y\ndualsense.car.R1=LS\ndualsense.car.L3=RB";
    let mut one = One::new(Kind::DualSense, text);
    for (at, pressed, seen) in [
        (At::Foot, B, Y),
        (At::Car, B, X),
        (At::Menu, B, X),
        (At::Foot, RIGHT_SHOULDER, RIGHT_SHOULDER),
        (At::Car, RIGHT_SHOULDER, LEFT_STICK),
        (At::Car, LEFT_STICK, RIGHT_SHOULDER),
        (At::Menu, RIGHT_SHOULDER, RIGHT_SHOULDER),
    ] {
        one.press(0);
        one.at = at;
        assert_eq!(one.press(pressed), only(seen), "{at:?} {pressed:#x}");
    }
}

/// Who holds a button while getting into the car, or out of it, presses nothing new, and nothing stays down.
#[test]
fn a_held_button_stays_what_it_was_until_it_is_let_go() {
    let mut one = One::new(Kind::DualSense, "dualsense.car.R1=LS\ndualsense.car.R2=A");
    assert_eq!(one.press(RIGHT_SHOULDER), only(RIGHT_SHOULDER));
    one.at = At::Car;
    for _ in 0..3 {
        assert_eq!(one.press(RIGHT_SHOULDER), only(RIGHT_SHOULDER));
    }
    // Another one that is pressed now is the car's.
    assert_eq!(one.turn(PadState { buttons: RIGHT_SHOULDER, right_trigger: 1.0, ..PadState::default() }), only(RIGHT_SHOULDER | A));
    assert_eq!(one.press(0), only(0));
    assert_eq!(one.press(RIGHT_SHOULDER), only(LEFT_STICK));
    one.at = At::Foot;
    assert_eq!(one.press(RIGHT_SHOULDER), only(LEFT_STICK));
    assert_eq!(one.press(0), only(0));
    assert_eq!(one.press(RIGHT_SHOULDER), only(RIGHT_SHOULDER));
    // A trigger that is held goes on being the trigger, all of its way.
    one.press(0);
    assert_eq!(one.pull(0.0, 0.9).right_trigger, 0.9);
    one.at = At::Car;
    assert_eq!(one.pull(0.0, 0.6), PadState { right_trigger: 0.6, ..PadState::default() });
    assert_eq!(one.pull(0.0, 0.0), PadState::default());
    assert_eq!(one.pull(0.0, 0.9), only(A));
    // And one that only rests a little off zero does not hold on to anything.
    one.pull(0.0, 0.1);
    one.at = At::Foot;
    assert_eq!(one.pull(0.0, 0.1), PadState { right_trigger: 0.1, ..PadState::default() });
}

#[test]
fn a_change_while_a_button_is_held_leaves_nothing_hanging() {
    let mut one = One::new(Kind::DualSense, "");
    assert_eq!(one.press(RIGHT_SHOULDER), only(RIGHT_SHOULDER));
    one.change("dualsense.both.R1=RT");
    assert_eq!(one.press(RIGHT_SHOULDER), only(RIGHT_SHOULDER));
    assert_eq!(one.press(RIGHT_SHOULDER | A), only(RIGHT_SHOULDER | A));
    assert_eq!(one.press(A), only(A));
    assert_eq!(one.press(RIGHT_SHOULDER), PadState { right_trigger: 1.0, ..PadState::default() });
    // Back to how it comes, while it is held.
    one.change("");
    assert_eq!(one.press(RIGHT_SHOULDER), PadState { right_trigger: 1.0, ..PadState::default() });
    assert_eq!(one.press(0), PadState::default());
    assert_eq!(one.press(RIGHT_SHOULDER), only(RIGHT_SHOULDER));
}

#[test]
fn a_controller_that_was_away_has_let_go_of_everything() {
    let mut one = One::new(Kind::DualSense, "dualsense.both.R2=B");
    assert_eq!(one.turn(PadState { buttons: RIGHT_SHOULDER, right_trigger: 0.9, ..PadState::default() }), only(RIGHT_SHOULDER | B));
    let mut none = [None; PADS];
    one.map.apply(&[None; PADS], &mut none, 0.0, At::Foot);
    assert_eq!(none, [None; PADS]);
    // Back with the same held, after a change: these are presses of now. A trigger between its two limits is not down.
    one.change("dualsense.both.R1=A\ndualsense.both.R2=X");
    assert_eq!(one.turn(PadState { buttons: RIGHT_SHOULDER, right_trigger: 0.45, ..PadState::default() }), only(A));
    assert_eq!(one.pull(0.0, 0.5), only(X));
}

/// Whatever is changed, held and entered in whatever order: with everything let go nothing is pressed.
#[test]
fn nothing_is_ever_left_pressed() {
    let mut dice = Dice(0x2545_F491_4F6C_DD1D);
    let does = ["", "A", "B", "X", "Y", "LB", "RB", "LT", "RT", "LS", "RS", "Up", "Down", "Left", "Right", "View", "Menu"];
    let mut one = One::new(Kind::DualSense, "");
    for round in 0..3_000 {
        for _ in 0..dice.below(6) {
            if dice.below(3) == 0 {
                let text: String = (0..dice.below(12))
                    .map(|_| {
                        let place = ["both", "foot", "car"][dice.below(3) as usize];
                        format!("dualsense.{place}.{}={}\n", Input::WORDS[dice.below(22) as usize], does[dice.below(17) as usize])
                    })
                    .collect();
                one.change(&text);
            }
            one.at = [At::Foot, At::Car, At::Menu][dice.below(3) as usize];
            one.more = dice.below(128) as u32;
            let pad = dice.pad();
            one.turn(PadState { buttons: pad.buttons & KNOWN, ..pad });
        }
        one.more = 0;
        assert_eq!(one.press(0), PadState::default(), "round {round}");
    }
}

#[test]
fn the_touchpad_is_a_button_of_its_own() {
    // As they come both are View.
    let mut one = One::new(Kind::DualSense, "dualsense.both.Touchpad=RS");
    one.more = Extra::TOUCHPAD;
    assert_eq!(one.press(VIEW), only(RIGHT_STICK));
    one.more = 0;
    one.press(0);
    one.more = Extra::CREATE;
    assert_eq!(one.press(VIEW), only(VIEW));
    one.more = Extra::CREATE | Extra::TOUCHPAD;
    assert_eq!(one.press(VIEW), only(VIEW | RIGHT_STICK));
    // Where nobody says which it is, it is the button (XInput, an older bridge, a script).
    one.press(0);
    one.more = 0;
    assert_eq!(one.press(VIEW), only(VIEW));
    // Taken from the pad on its way here (the settings menu, the chord), it is not pressed.
    one.press(0);
    one.more = Extra::TOUCHPAD;
    assert_eq!(one.press(0), only(0));
}

#[test]
fn share_and_the_paddles() {
    let mut one = One::new(Kind::Xbox, "xbox.both.Share=Up\nxbox.both.Paddle1=RT\nxbox.car.Paddle4=B");
    for (more, at, seen) in [
        (4, At::Foot, only(UP)),
        (8, At::Foot, PadState { right_trigger: 1.0, ..PadState::default() }),
        (16, At::Foot, only(0)),
        (64, At::Foot, only(0)),
        (64, At::Car, only(B)),
    ] {
        one.more = 0;
        one.press(0);
        (one.more, one.at) = (more, at);
        assert_eq!(one.press(0), seen, "{more}");
        assert_eq!(one.map.pressed(0), more != 16, "{more}");
    }
    for place in ["both", "foot", "car"] {
        assert!(Settings::parse(&format!("nintendo.{place}.Share=LS")).0.extras(), "{place}");
    }
    assert!(!Settings::parse("xbox.both.South=B\nxbox.both.Touchpad=A").0.extras());
}

#[test]
fn what_is_held_on_from_the_settings_menu_waits_until_it_is_let_go() {
    let mut map = PadMap::with("xbox.both.Paddle1=A\nxbox.both.Paddle2=B");
    let mut poll = |more: u32, taken: bool| {
        map.look([Extra { kind: Some(Kind::Xbox), more }; PADS], taken);
        let raw = [Some(PadState::default()); PADS];
        let mut pads = raw;
        map.apply(&raw, &mut pads, 0.0, At::Foot);
        pads[2].unwrap().buttons
    };
    assert_eq!(poll(8, false), A);
    assert_eq!(poll(8, true), 0);
    assert_eq!(poll(8, false), 0);
    assert_eq!(poll(8 | 16, false), B);
    assert_eq!(poll(16, false), B);
    assert_eq!(poll(8 | 16, false), A | B);
}

#[test]
fn sticks_from_where_they_rest_to_where_they_go() {
    let mut one = One::new(Kind::DualSense, "dualsense.rest=0.1,-0.1,0,0\ndualsense.reach=0.9,1");
    let stick = |x, y| PadState { left_x: x, left_y: y, right_x: x, right_y: y, ..PadState::default() };
    let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
    let rest = one.turn(stick(0.1, -0.1));
    assert_eq!((rest.left_x, rest.left_y), (0.0, 0.0));
    // The right one is told nothing and says what it said.
    assert_eq!((rest.right_x, rest.right_y), (0.1, -0.1));
    // Each end is an end, whichever side the rest is on.
    let end = one.turn(stick(1.0, -1.0));
    assert_eq!((end.left_x, end.left_y), (1.0, -1.0));
    let end = one.turn(stick(-1.0, 1.0));
    assert_eq!((end.left_x, end.left_y), (-1.0, 1.0));
    // Half of the way from the rest, over a stick that goes to 0.9.
    let half = one.turn(stick(0.55, -0.1));
    assert!(near(half.left_x, 0.5 / 0.9) && half.left_y == 0.0, "{half:?}");
    let back = one.turn(stick(-0.45, -0.1));
    assert!(near(back.left_x, -0.5 / 0.9), "{back:?}");
}

#[test]
fn a_dead_zone_of_ones_own_goes_before_the_one_for_all() {
    let stick = |x: f32| PadState { left_x: x, right_x: x, ..PadState::default() };
    let mut one = One::new(Kind::DualSense, "dualsense.dead.left=0.3");
    let seen = one.with_zone(stick(0.25), 0.15);
    assert_eq!(seen.left_x, 0.0);
    assert_eq!(seen.right_x, dead_zone(0.25, 0.0, 0.15).0);
    // None at all is one of one's own, too.
    let mut one = One::new(Kind::DualSense, "dualsense.dead.left=0\ndualsense.dead.right=");
    let seen = one.with_zone(stick(0.05), 0.15);
    assert_eq!((seen.left_x, seen.right_x), (0.05, 0.0));
}

#[test]
fn sticks_change_places_and_the_camera_turns_over() {
    let pad = PadState { left_x: 0.1, left_y: 0.2, right_x: 0.3, right_y: 0.4, ..PadState::default() };
    let mut one = One::new(Kind::Other, "other.swap=1");
    let seen = one.turn(pad);
    assert_eq!((seen.left_x, seen.left_y, seen.right_x, seen.right_y), (0.3, 0.4, 0.1, 0.2));
    // The camera is the title's right stick, whichever stick of the controller that is.
    let mut one = One::new(Kind::Other, "other.swap=1\nother.invert=1");
    let seen = one.turn(pad);
    assert_eq!((seen.left_y, seen.right_y), (0.4, -0.2));
    let mut one = One::new(Kind::Other, "other.invert=1");
    let seen = one.turn(pad);
    assert_eq!((seen.left_y, seen.right_y), (0.2, -0.4));
}

#[test]
fn a_controller_goes_and_another_one_comes() {
    let mut map = PadMap::with("dualsense.both.South=B\nxbox.both.South=X");
    let mut poll = |kinds: [Option<Kind>; 2], pads: [Option<PadState>; 2]| {
        let extra = |k| Extra { kind: k, more: 0 };
        map.look([extra(kinds[0]), extra(kinds[1]), extra(None), extra(None)], false);
        let raw = [pads[0], pads[1], None, None];
        let mut seen = raw;
        map.apply(&raw, &mut seen, 0.0, At::Foot);
        [seen[0].map(|p| p.buttons), seen[1].map(|p| p.buttons)]
    };
    let (sony, microsoft) = (Some(Kind::DualSense), Some(Kind::Xbox));
    let a = Some(only(A));
    // Two at once, each by its own settings.
    assert_eq!(poll([sony, microsoft], [a, a]), [Some(B), Some(X)]);
    // One goes with the button down, and comes back with it down.
    assert_eq!(poll([None, microsoft], [None, a]), [None, Some(X)]);
    assert_eq!(poll([sony, microsoft], [a, a]), [Some(B), Some(X)]);
    // Another one in its place, with the button down: what it does is said by its own settings.
    assert_eq!(poll([microsoft, None], [a, None]), [Some(X), None]);
    // One that nobody knows is as it comes.
    assert_eq!(poll([None, None], [a, None]), [Some(A), None]);
}

#[test]
fn what_the_file_can_say() {
    let text = "\u{feff}# HybridMac\r\n dualsense.both.R1 = RT \r\ndualsense.foot.R1=\ndualsense.vibration=80\ndualsense.buzz=0\n\
                dualsense.resist.left=30\ndualsense.resist.right=250\ndualsense.light=#0040FF\nxbox.light=off\nxbox.reach=0.1,7\nxbox.dead.right=0.9\n";
    let (settings, strange) = Settings::parse(text);
    assert_eq!(strange, [""; 0]);
    let [sony, _, microsoft, ..] = &settings.kinds;
    assert_eq!(settings.maps[0].map(|m| m[Input::R1 as usize]), [NOTHING, RT, RT]);
    assert_eq!((sony.out.vibration, sony.out.buzz, sony.out.resist), (0.8, 0.0, [0.3, 1.0]));
    assert_eq!(sony.out.light, Light::Colour([0.0, 64.0 / 255.0, 1.0]));
    assert_eq!((microsoft.out.light, microsoft.reach, microsoft.dead), (Light::Off, [0.5, 1.0], [None, Some(0.4)]));
    assert!(settings.line().starts_with("dualsense: 1 buttons of your own, sticks as they come, rumble 80 %, triggers 30 % and 100 % hard"), "{}", settings.line());
    // The switches leave the strengths as they are, for the day they are on again.
    let out = |text: &str| Settings::parse(&format!("dualsense.vibration=80\ndualsense.resist.left=30\n{text}")).0.kinds[0].out;
    let (on, off) = (out(""), out("dualsense.trigger=0\ndualsense.rumble=0"));
    assert_eq!((on.switched(), off.vibration, off.resist), (on, 0.8, [0.3, RESIST]));
    assert_eq!((off.switched().vibration, off.switched().buzz, off.switched().resist), (0.0, 0.0, [0.0; 2]));
    assert_eq!(off.switched().rumble([1.0; 4]), [0.0; 4]);
    assert_eq!(out("dualsense.trigger=0").switched().rumble([1.0; 4]), [0.8, 0.8, 0.0, 0.0]);
    assert_eq!(out("dualsense.rumble=0").switched(), Out { vibration: 0.0, rumbles: false, ..on });
    assert_eq!(out("dualsense.trigger=0\ndualsense.trigger=1\ndualsense.rumble=1"), on);
    // Every button of a controller and of the title has a name there.
    for (i, input) in Input::WORDS.iter().enumerate() {
        for (does, button) in BUTTONS.iter().enumerate() {
            let settings = Settings::parse(&format!("nintendo.car.{input}={}", button.0)).0;
            assert_eq!(usize::from(settings.maps[3][At::Car as usize][i]), does);
            assert_eq!(settings.maps[3][At::Foot as usize], FACTORY);
        }
    }
}

#[test]
fn what_means_nothing_is_left_out_and_the_rest_counts() {
    let nonsense = [
        "dualsense.both.R1=RQ",
        "dualsense.both.R9=RT",
        "dualsense.all.R1=RT",
        "gamecube.both.R1=RT",
        "both.R1=RT",
        "dualsense.vibration=loud",
        "dualsense.vibration=NaN",
        "dualsense.vibration=",
        "dualsense.trigger=perhaps",
        "dualsense.rumble=",
        "dualsense.light=blue",
        "dualsense.light=#12345",
        "dualsense.light=#+12345",
        "dualsense.rest=1,2,3",
        "dualsense.reach=1,1,1",
        "dualsense.swap=yes",
        "dualsense.dead.middle=0.1",
        "dualsense",
        "=",
        "\u{1}\u{2}",
    ];
    for line in nonsense {
        let (settings, strange) = Settings::parse(&format!("{line}\ndualsense.both.L1=A\n"));
        assert_eq!(strange.len(), 1, "{line}");
        assert_eq!(settings, Settings::parse("dualsense.both.L1=A").0, "{line}");
    }
    let long = "x".repeat(5000);
    assert_eq!(Settings::parse(&long).1, ["x".repeat(40)]);
}

/// A file of this name in a folder of its own.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("winmac-padmap-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder.join("controller.txt"))
    }
    fn write(&self, bytes: &[u8]) {
        std::fs::write(&self.0, bytes).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_dir(self.0.parent().unwrap());
    }
}

#[test]
fn the_file_comes_changes_breaks_and_goes() {
    let folder = Folder::new("changes");
    let mut file = File::new(&folder.0);
    assert!(file.news().is_none(), "no file: as it comes, and nothing to say");
    folder.write(b"");
    assert!(file.news().is_none(), "an empty one says nothing either");
    folder.write(b"xbox.both.South=B\n");
    let new = file.news().expect("it is another one");
    assert_eq!(new.maps[2][0][0], 1);
    assert!(file.news().is_none(), "read once");
    folder.write(b"xbox.both.South=B \n\n");
    assert!(file.news().is_none(), "another file that says the same");
    // No text, and longer than 64 KB: as it comes. Up to there it counts.
    folder.write(b"xbox.both.South=X\n\xFF\xFE");
    assert!(file.news().unwrap().plain());
    let mut long = b"xbox.both.South=Y\n".to_vec();
    long.resize(64 << 10, b'\n');
    folder.write(&long);
    assert_eq!(file.news().unwrap().maps[2][0][0], 3);
    long.push(b'\n');
    folder.write(&long);
    assert!(file.news().unwrap().plain());
    folder.write(b"xbox.vibration=50\n");
    assert_eq!(file.news().unwrap().kinds[2].out.vibration, 0.5);
    // Written twice within one tick of a coarse clock.
    let time = std::fs::metadata(&folder.0).unwrap().modified().unwrap();
    folder.write(b"xbox.vibration=100\nxbox.buzz=50\n");
    std::fs::File::options().write(true).open(&folder.0).unwrap().set_modified(time).unwrap();
    assert_eq!(file.news().unwrap().kinds[2].out.buzz, 0.5);
    std::fs::remove_file(&folder.0).unwrap();
    assert!(file.news().unwrap().plain());
    // A folder is no file.
    std::fs::create_dir(&folder.0).unwrap();
    assert!(file.news().is_none());
    std::fs::remove_dir(&folder.0).unwrap();
}

#[test]
fn rumble_as_strong_as_it_is_wanted() {
    let title = [0.25, 1.0, 0.3, 0.7];
    assert_eq!(Out::default().rumble(title).map(f32::to_bits), title.map(f32::to_bits));
    let (settings, _) = Settings::parse("xbox.vibration=50\nxbox.buzz=0");
    assert_eq!(settings.kinds[2].out.rumble(title), [0.125, 0.5, 0.0, 0.0]);
    let (settings, _) = Settings::parse("xbox.vibration=0");
    assert_eq!(settings.kinds[2].out.rumble(title), [0.0, 0.0, 0.3, 0.7]);
}

#[test]
fn wines_list_says_what_a_controller_is() {
    let kind = |ids: &[&str]| {
        let list: Vec<u16> = ids.iter().flat_map(|id| format!(r"\\?\HID#{id}&XI_00#0&0#{{6C53D5FD}}").encode_utf16().chain([0]).collect::<Vec<_>>()).collect();
        Kind::from_paths(&list)
    };
    assert_eq!(kind(&[]), None);
    assert_eq!(kind(&["VID_054C&PID_0CE6"]), Some(Kind::DualSense));
    assert_eq!(kind(&["vid_054c&pid_0df2"]), Some(Kind::DualSense));
    assert_eq!(kind(&["VID_054C&PID_09CC"]), Some(Kind::DualShock4));
    assert_eq!(kind(&["VID_045E&PID_0B13"]), Some(Kind::Xbox));
    assert_eq!(kind(&["VID_057E&PID_2009"]), Some(Kind::Nintendo));
    assert_eq!(kind(&["VID_0F0D&PID_0092"]), Some(Kind::Other));
    // Two of one kind are that kind, two of two are none.
    assert_eq!(kind(&["VID_045E&PID_0B13", "VID_045E&PID_02EA"]), Some(Kind::Xbox));
    assert_eq!(kind(&["VID_045E&PID_0B13", "VID_054C&PID_0CE6"]), None);
}

#[test]
fn the_bridge_counts_the_kinds_from_one() {
    assert_eq!([0, 1, 2, 3, 4, 5, 6, 255].map(Kind::from_number), [
        None, Some(Kind::DualSense), Some(Kind::DualShock4), Some(Kind::Xbox), Some(Kind::Nintendo), Some(Kind::Other), None, None,
    ]);
}

/// The button that is to be pressed for one of the title's.
fn hint(prompts: &PadPrompts, button: &str) -> Option<&'static str> {
    prompts.buttons.iter().find(|b| b.0 == button).unwrap().1.map(Input::word)
}

#[test]
fn hints_name_the_button_that_presses_it_now() {
    let mut one = One::new(Kind::DualSense, "dualsense.both.R1=RT\ndualsense.both.R2=RB\ndualsense.car.South=\ndualsense.both.Create=X\ndualsense.both.L3=");
    one.press(0);
    let hints = one.hints();
    assert_eq!((hints.kind, hints.used), (Some(Kind::DualSense), None));
    assert_eq!(["rt", "rb", "a", "ls", "x"].map(|b| hint(&hints, b)), [Some("R1"), Some("R2"), Some("South"), None, Some("West")]);
    // The touchpad is View as well.
    assert_eq!(hint(&hints, "view"), Some("Touchpad"));
    let edition = pad_prompts_edition();
    one.at = At::Car;
    one.press(0);
    assert_eq!(hint(&one.hints(), "a"), None);
    assert_ne!(pad_prompts_edition(), edition);
    // An Xbox controller has no touchpad, so there is nothing to press for it.
    let mut one = One::new(Kind::Xbox, "xbox.both.Create=");
    one.press(0);
    assert_eq!(hint(&one.hints(), "view"), None);
}

/// For View a PlayStation's controller shows the touchpad, as long as that is View where the player is.
#[test]
fn view_is_the_touchpad_until_it_does_something_else() {
    for (kind, touchpad) in [(Kind::DualSense, true), (Kind::DualShock4, true), (Kind::Xbox, false), (Kind::Nintendo, false), (Kind::Other, false)] {
        let word = kind.word();
        let first = if touchpad { Some("Touchpad") } else { Some("Create") };
        let small = if touchpad { Some("Touchpad") } else { None };
        for (text, foot, car, menu) in [
            (String::new(), first, first, first),
            (format!("{word}.both.Touchpad=RS"), Some("Create"), Some("Create"), Some("Create")),
            (format!("{word}.both.Touchpad="), Some("Create"), Some("Create"), Some("Create")),
            (format!("{word}.car.Touchpad=X"), first, Some("Create"), first),
            (format!("{word}.both.Create=X"), small, small, small),
            (format!("{word}.both.Create=\n{word}.foot.Touchpad="), None, small, small),
            // Another button that does it comes after both.
            (format!("{word}.both.South=View"), first, first, first),
            (format!("{word}.both.South=View\n{word}.both.Create=\n{word}.both.Touchpad="), Some("South"), Some("South"), Some("South")),
        ] {
            let mut one = One::new(kind, &text);
            for (at, seen) in [(At::Foot, foot), (At::Car, car), (At::Menu, menu)] {
                one.at = at;
                one.press(0);
                let hints = one.hints();
                assert_eq!(hint(&hints, "view"), seen, "{kind:?} {at:?} {text}");
                // Nothing else is ever the touchpad's by itself.
                assert_ne!(hint(&hints, "menu"), Some("Touchpad"), "{kind:?} {at:?} {text}");
            }
        }
    }
}

/// Whoever goes from the controller to the keyboard and back; what is held, trembles or was bumped is nobody.
#[test]
fn what_was_used_last() {
    let mut last = Last::default();
    let mut now = 0;
    let mut poll = |pad: PadState, more: u32, keys: &[u8], mouse: PadState| {
        now += 8_000;
        let keys: Vec<_> = keys.iter().map(|&virtual_key| KeyState { virtual_key, ..KeyState::default() }).collect();
        last.step(&[None, Some(pad), None, None], [0, more, 0, 0], &keys, &mouse, now);
        last.used
    };
    let (rest, stick) = (PadState::default(), |x| PadState { left_x: x, ..PadState::default() });
    assert_eq!(poll(rest, 0, &[], rest), None);
    // Noise and a small way are nothing.
    for x in [0.05, -0.05, 0.3, 0.55] {
        assert_eq!(poll(stick(x), 0, &[], rest), None);
    }
    assert_eq!(poll(stick(0.7), 0, &[], rest), Some(Used::Pad));
    // The stick is held, and a key goes down: the key is what is new. Held, neither says anything.
    assert_eq!(poll(stick(0.9), 0, b"W", rest), Some(Used::Keys));
    for x in [0.7, 0.9, 0.55, 0.65] {
        assert_eq!(poll(stick(x), 0, b"W", rest), Some(Used::Keys));
    }
    assert_eq!(poll(only(A), 0, b"W", rest), Some(Used::Pad));
    assert_eq!(poll(only(A), 0, b"W", rest), Some(Used::Pad));
    assert_eq!(poll(only(A), 0, b"", rest), Some(Used::Pad));
    assert_eq!(poll(only(A), 0, b"D", rest), Some(Used::Keys));
    // Both in one poll: as it was.
    assert_eq!(poll(only(A | B), 0, b"DS", rest), Some(Used::Keys));
    assert_eq!(poll(PadState { right_trigger: 0.6, ..rest }, 0, b"DS", rest), Some(Used::Pad));
    // A bump of the mouse is nothing, a move of a tenth of a second is somebody. So is a click.
    let moves = PadState { right_x: 0.4, ..rest };
    for _ in 0..8 {
        assert_eq!(poll(rest, 0, b"", moves), Some(Used::Pad));
    }
    assert_eq!(poll(rest, 0, b"", rest), Some(Used::Pad));
    let used: Vec<_> = (0..20).map(|_| poll(rest, 0, b"", moves)).collect();
    assert_eq!((used[11], used[13]), (Some(Used::Pad), Some(Used::Keys)));
    // The other stick and the other trigger are the controller's as well.
    assert_eq!(poll(PadState { right_y: -0.7, ..rest }, 0, b"", rest), Some(Used::Pad));
    assert_eq!(poll(rest, 0, b"D", rest), Some(Used::Keys));
    assert_eq!(poll(PadState { left_trigger: 0.4, ..rest }, 0, b"D", rest), Some(Used::Keys));
    assert_eq!(poll(PadState { left_trigger: 0.6, ..rest }, 0, b"D", rest), Some(Used::Pad));
    assert_eq!(poll(rest, 0, b"", rest), Some(Used::Pad));
    assert_eq!(poll(rest, 0, b"S", rest), Some(Used::Keys));
    // A paddle is a button of the controller.
    assert_eq!(poll(rest, 8, b"", rest), Some(Used::Pad));
    assert_eq!(poll(rest, 0, b"", PadState { right_trigger: 1.0, ..rest }), Some(Used::Keys));
}

#[test]
fn hints_are_for_the_controller_that_was_used_last() {
    let mut map = PadMap::with("");
    let kinds = [Some(Kind::Xbox), Some(Kind::Nintendo), None, None];
    map.look(kinds.map(|kind| Extra { kind, more: 0 }), false);
    let mut poll = |pads: [Option<PadState>; 2], there: [bool; 2]| {
        map.told(&[pads[0], pads[1], None, None], [there[0], there[1], false, false], &[], &PadState::default(), S);
        map.prompts.kind
    };
    let rest = Some(PadState::default());
    assert_eq!(poll([None, None], [false, false]), None);
    // The only one, also before it has said anything.
    assert_eq!(poll([None, None], [false, true]), Some(Kind::Nintendo));
    assert_eq!(poll([rest, rest], [true, true]), Some(Kind::Xbox));
    assert_eq!(poll([rest, Some(only(X))], [true, true]), Some(Kind::Nintendo));
    assert_eq!(poll([rest, rest], [true, true]), Some(Kind::Nintendo));
    // It goes: the other one is there.
    assert_eq!(poll([rest, None], [true, false]), Some(Kind::Xbox));
}

/// A host with one controller.
struct Desk {
    pad: Arc<Mutex<(Option<PadState>, Extra)>>,
}

impl Source for Desk {
    fn pad(&mut self, slot: usize) -> Option<PadState> {
        lock(&self.pad).0.filter(|_| slot == 0)
    }
    fn extra(&self, slot: usize) -> Extra {
        if slot == 0 { lock(&self.pad).1 } else { Extra::default() }
    }
    fn keys(&mut self) -> Vec<KeyState> {
        Vec::new()
    }
    fn rumble(&mut self, _: usize, _: u16, _: u16) {}
}

fn title_sees(hub: &Hub) -> Option<PadState> {
    let state = hub.state();
    let slot = state.slots.iter().find(|s| s.connected)?;
    match slot.history.back()?.value {
        Value::Pad(pad) => Some(pad),
        _ => None,
    }
}

/// The button guide in the picture hears of the controller, all the way from the host.
#[test]
fn the_button_guide_knows_what_controller_it_is() {
    let pad = Arc::new(Mutex::new((Some(only(A)), Extra::default())));
    let hub = Hub::new(Box::new(Desk { pad: pad.clone() }), false);
    hub.state().guide = Some(super::super::guide::Guide::default());
    for (kind, layout) in [(Some(Kind::DualSense), 1), (Some(Kind::Xbox), 0), (Some(Kind::DualShock4), 1), (Some(Kind::Nintendo), 0), (None, 1)] {
        lock(&pad).1.kind = kind;
        hub.poll();
        assert_eq!(hub.state().guide.as_ref().unwrap().asked(), layout, "{kind:?}");
    }
    lock(&pad).0 = None;
    hub.poll();
    assert_eq!(hub.state().guide.as_ref().unwrap().asked(), 0, "nobody is there, and without the PC layout there are no keys to name");
}

/// The whole way, from the host to what the title reads, with one pad and without.
#[test]
fn the_title_gets_it_as_it_is_set() {
    for one_pad in [false, true] {
        let pad = Arc::new(Mutex::new((Some(PadState::default()), Extra { kind: Some(Kind::Xbox), more: 0 })));
        let hub = Hub::new(Box::new(Desk { pad: pad.clone() }), one_pad);
        hub.state().padmap = PadMap::with("xbox.both.Paddle1=A\nxbox.both.South=X\nxbox.both.R2=B\nxbox.dead.left=0.2");
        hub.poll();
        // A paddle alone is a sign of life of a pad that has said nothing yet.
        lock(&pad).1.more = 8;
        hub.poll();
        assert_eq!(title_sees(hub).unwrap().buttons, A, "one pad: {one_pad}");
        *lock(&pad) = (Some(PadState { buttons: A, right_trigger: 0.8, left_x: 0.19, ..PadState::default() }), Extra { kind: Some(Kind::Xbox), more: 0 });
        hub.poll();
        assert_eq!(title_sees(hub).unwrap(), only(X | B), "one pad: {one_pad}");
        // Without settings: every bit of it.
        hub.state().padmap = PadMap::default();
        let as_it_is = PadState { buttons: A | VIEW, right_trigger: 0.8, left_x: 0.19, ..PadState::default() };
        *lock(&pad) = (Some(as_it_is), Extra { kind: Some(Kind::Xbox), more: 127 });
        hub.poll();
        assert_eq!(title_sees(hub).unwrap(), as_it_is, "one pad: {one_pad}");
    }
}

/// A host with everything a poll asks for.
#[derive(Default)]
struct Room {
    pad: Option<PadState>,
    extra: Extra,
    /// A controller that only the rescue finds, and what it is: nobody knows that before.
    lost: Option<(PadState, Kind)>,
    keys: Vec<u8>,
    mouse: PadState,
    seat: Option<Look>,
}

struct Guest(Arc<Mutex<Room>>);

impl Source for Guest {
    fn pad(&mut self, slot: usize) -> Option<PadState> {
        lock(&self.0).pad.filter(|_| slot == 0)
    }
    fn rescue(&mut self, pads: &mut [Option<PadState>; PADS]) {
        let mut room = lock(&self.0);
        if let Some((pad, kind)) = room.lost {
            pads[0] = pads[0].or(Some(pad));
            room.extra.kind = Some(kind);
        }
    }
    fn extra(&self, slot: usize) -> Extra {
        if slot == 0 { lock(&self.0).extra } else { Extra::default() }
    }
    fn keys(&mut self) -> Vec<KeyState> {
        lock(&self.0).keys.iter().map(|&virtual_key| KeyState { virtual_key, ..KeyState::default() }).collect()
    }
    fn mouse_pad(&mut self) -> PadState {
        lock(&self.0).mouse
    }
    fn seat(&mut self) -> Option<Look> {
        lock(&self.0).seat
    }
    fn rumble(&mut self, _: usize, _: u16, _: u16) {}
}

/// The title with one pad and everything around it, polled every 8 ms of a clock that only goes on here.
struct Game {
    hub: &'static Hub,
    room: Arc<Mutex<Room>>,
}

impl Game {
    fn new(room: Room) -> Game {
        super::super::tests::NOW.set(Some(100 * S));
        let room = Arc::new(Mutex::new(room));
        Game { hub: Hub::new(Box::new(Guest(room.clone())), true), room }
    }

    fn go_on(&self, ms: u64) {
        for _ in 0..ms.div_ceil(8) {
            super::super::tests::NOW.set(Some(super::super::now() + 8_000));
            self.hub.poll();
        }
    }

    /// `change`, and what the title reads `ms` later.
    fn after(&self, ms: u64, change: impl FnOnce(&mut Room)) -> PadState {
        change(&mut lock(&self.room));
        self.go_on(ms);
        title_sees(self.hub).unwrap()
    }

    fn hints(&self) -> PadPrompts {
        self.hub.state().padmap.prompts.clone()
    }
}

/// On foot, at the wheel, beside the driver and in a menu, as the title itself says where the player is.
#[test]
fn where_the_player_sits_decides() {
    let game = Game::new(Room { pad: Some(only(A)), extra: Extra { kind: Some(Kind::Xbox), more: 0 }, seat: Some(Look::Foot), ..Room::default() });
    game.hub.state().padmap = PadMap::with("xbox.both.R1=X\nxbox.foot.R1=Y\nxbox.car.R1=B\nxbox.car.East=");
    let press = |look, seen| {
        game.after(1_000, |room| (room.pad, room.seat) = (Some(only(0)), Some(look)));
        assert_eq!(game.after(8, |room| room.pad = Some(only(RIGHT_SHOULDER))), only(seen), "{look:?}");
        assert_eq!(hint(&game.hints(), "b"), Some(if seen == B { "R1" } else { "East" }), "{look:?}");
    };
    press(Look::Foot, Y);
    press(Look::Wheel(Some(1)), B);
    press(Look::Away, X);
    press(Look::Wheel(None), B);
    press(Look::Passenger, Y);
    press(Look::Cockpit(15), Y);
    press(Look::Foot, Y);
}

/// The rescue finds a controller that nobody knew before: its settings count from its first reading on.
#[test]
fn a_rescued_controller_has_its_settings_at_once() {
    let game = Game::new(Room::default());
    game.hub.state().padmap = PadMap::with("xbox.both.South=B");
    game.go_on(8);
    assert_eq!(game.after(8, |room| room.lost = Some((only(A), Kind::Xbox))), only(B));
}

/// What the hints go by comes from the same poll: controller, keyboard and mouse.
#[test]
fn hints_follow_what_is_used_in_the_game() {
    let game = Game::new(Room { pad: Some(only(A)), extra: Extra { kind: Some(Kind::DualSense), more: 0 }, ..Room::default() });
    game.hub.state().padmap = PadMap::with("dualsense.both.R1=RT");
    game.go_on(8);
    assert_eq!((game.hints().used, game.hints().kind, hint(&game.hints(), "rt")), (Some(Used::Pad), Some(Kind::DualSense), Some("R2")));
    game.after(8, |room| room.keys = b"W".to_vec());
    assert_eq!(game.hints().used, Some(Used::Keys));
    game.after(8, |room| room.pad = Some(only(A | B)));
    assert_eq!(game.hints().used, Some(Used::Pad));
    game.after(300, |room| room.mouse = PadState { right_x: 0.5, ..PadState::default() });
    assert_eq!(game.hints().used, Some(Used::Keys));
}

/// The legend in the picture says where A, B, X, Y, the shoulders and the triggers are: not while that is not so.
#[test]
fn no_legend_for_a_button_that_is_somewhere_else() {
    let game = Game::new(Room { pad: Some(only(A)), extra: Extra { kind: Some(Kind::DualSense), more: 0 }, seat: Some(Look::Foot), ..Room::default() });
    game.hub.state().guide = Some(super::super::guide::Guide::default());
    let moved = |settings: &str, look| {
        game.hub.state().padmap = PadMap::with(settings);
        game.after(1_000, |room| room.seat = Some(look));
        game.hub.state().guide.as_ref().unwrap().moved
    };
    assert!(!moved("", Look::Foot));
    // A second button for the same, or another one that the legend does not have.
    assert!(!moved("dualsense.both.Paddle1=A\ndualsense.both.L3=Up\nxbox.both.R1=RT", Look::Foot));
    assert!(moved("dualsense.both.R2=RB", Look::Foot));
    assert!(moved("dualsense.both.South=", Look::Foot));
    assert!(!moved("dualsense.car.R1=X\ndualsense.car.West=RB", Look::Foot));
    assert!(moved("dualsense.car.R1=X\ndualsense.car.West=RB", Look::Wheel(Some(1))));
}

/// The whole way from the file, in a process of its own as the file is named once: it counts from the start, a change of it
/// a second later, and the settings menu (F10) keeps what is held in it from the title.
#[test]
fn the_file_counts_from_the_start_and_when_it_changes() {
    if !process::in_child() {
        let folder = Folder::new("process");
        folder.write(b"dualsense.vibration=50\ndualsense.dead.left=0.05\nother.buzz=0\n");
        let variables = [("WINMAC_PAD_SETTINGS", folder.0.to_str().unwrap()), ("WINMAC_STICK_DEADZONE", "0.15")];
        process::again("gameinput::padmap::tests::the_file_counts_from_the_start_and_when_it_changes", &variables);
        return;
    }
    let path = PathBuf::from(std::env::var_os("WINMAC_PAD_SETTINGS").unwrap());
    let change = |text: &str| {
        let (was, new) = (settings_edition(), path.with_extension("new"));
        std::fs::write(&new, text).unwrap();
        std::fs::rename(&new, &path).unwrap();
        for _ in 0..500 {
            std::thread::sleep(Duration::from_millis(10));
            if settings_edition() != was {
                return;
            }
        }
        panic!("nobody has seen that the file is another one");
    };
    assert_eq!((settings_edition(), in_use()), (0, [false; 2]), "nobody has asked yet");
    drop(settings());
    assert_eq!((settings_edition(), in_use()), (1, [true, false]));
    assert_eq!((out(Some(Kind::DualSense)).vibration, out(Some(Kind::Xbox)).vibration), (0.5, 1.0));
    assert_eq!((out(None).buzz, out(Some(Kind::Other)).buzz, out(Some(Kind::DualSense)).buzz), (0.0, 0.0, 1.0));

    // One stick with a dead zone of its own, the other with the one for all, and both from the same raw reading.
    let game = Game::new(Room { pad: Some(only(0)), extra: Extra { kind: Some(Kind::DualSense), more: 0 }, ..Room::default() });
    game.hub.state().mac = Mac::from_env();
    let seen = game.after(8, |room| room.pad = Some(PadState { left_x: 0.1, right_x: 0.1, right_y: -0.5, ..PadState::default() }));
    assert_eq!((seen.left_x, seen.left_y), dead_zone(0.1, 0.0, 0.05));
    assert_eq!((seen.right_x, seen.right_y), dead_zone(0.1, -0.5, 0.15));

    change("dualsense.both.Paddle1=B\ndualsense.both.South=X\n");
    assert_eq!(in_use(), [true, true]);
    let held = |room: &mut Room| (room.pad, room.extra.more) = (Some(only(A)), 8);
    let hints = pad_prompts_edition();
    assert_eq!(game.after(8, held), only(B | X));
    // Whoever draws the hints hears of it: nothing is A any more.
    assert_ne!(pad_prompts_edition(), hints);
    assert_eq!((pad_prompts().kind, hint(&pad_prompts(), "a"), hint(&pad_prompts(), "x")), (Some(Kind::DualSense), None, Some("West")));

    // The settings menu opens over what is held, and closes again: nothing of it arrives before it was let go.
    let menu = path.with_extension("toml");
    crate::settings::load(menu.clone(), true);
    assert_eq!(game.after(16, |room| room.keys = vec![0x79]), PadState::default());
    assert_eq!(game.after(16, |room| room.keys.clear()), PadState::default());
    game.after(16, |room| room.keys = vec![0x79]);
    assert_eq!(game.after(16, |room| room.keys.clear()), PadState::default());
    game.after(8, |room| (room.pad, room.extra.more) = (Some(only(0)), 0));
    assert_eq!(game.after(8, held), only(B | X));
    std::fs::remove_file(menu).unwrap();

    change("");
    assert_eq!(in_use(), [false; 2]);
    game.after(8, |room| (room.pad, room.extra.more) = (Some(only(0)), 0));
    assert_eq!(game.after(8, held), only(A));
}
