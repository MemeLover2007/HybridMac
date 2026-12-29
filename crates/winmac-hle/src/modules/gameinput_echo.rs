//! mac: arrow keys that are nothing but a controller's left stick (`WINMAC_PAD_ECHO`, on unless it is 0).
//!
//! Steam turns a controller into a mouse and keys for the desktop while it runs beside a game that is not its own, and other
//! apps do so too. A left stick may then come twice: as the stick that it is, and as arrow keys. Those are the pad's
//! D-pad here, so the stick seemed to be mapped to it.
//!
//! An arrow key that goes down while the left stick points the same way is such an echo, and it is nothing until it is let
//! go. The key may be there a moment before the stick. So with a controller there a new arrow key waits for [`WAIT`], and
//! only then it is one. Without a controller nothing waits and nothing is taken away. What was held before the stick was
//! moved stays, and so do scripted keys and the controller's own D-pad.

use super::{KeyState, PADS, PadState, State, now};

/// The arrow keys (virtual keys): left, up, right, down.
const ARROWS: [u8; 4] = [0x25, 0x26, 0x27, 0x28];
/// How long a new arrow key waits for the stick, while a controller is there, in microseconds.
const WAIT: u64 = 24_000;
/// The stick points somewhere from so far on, and from the second on if it was moved within the last [`FRESH`]: a stick
/// that has rested there for longer only does not come back to its middle.
const FAR: f32 = 0.35;
const NEAR: f32 = 0.12;
const FRESH: u64 = 1_000_000;
/// It was moved when it is so far from where it was.
const MOVED: f32 = 0.05;
/// It still counts as pointing there for so long after.
const AFTER: u64 = 100_000;
/// So many of them before the player is told: a single one may be somebody who uses both.
const SURE: u32 = 3;

const TOLD: [&str; 2] = ["Another app turns your left stick into arrow keys (often Steam)", "I ignore them"];

/// One of the arrow keys.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Arrow {
    #[default]
    Up,
    /// Down since then, and it may be the stick.
    Waits(u64, KeyState),
    /// Let go before it was clear: a short press that still counts until then.
    Late(u64, KeyState),
    Key,
    Echo,
}

pub(super) struct Echo {
    on: bool,
    /// Of each pad's left stick, where it was when it last counted as moved, and when that was.
    sticks: [Option<([f32; 2], Option<u64>)>; PADS],
    /// Until when a stick points the way of each arrow.
    points: [u64; 4],
    arrows: [Arrow; 4],
    found: u32,
}

fn on_says(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim(), "0" | "off" | "false"))
}

impl Echo {
    /// `WINMAC_PAD_ECHO`
    pub(super) fn from_env() -> Echo {
        Echo::new(on_says(std::env::var("WINMAC_PAD_ECHO").ok().as_deref()))
    }

    fn new(on: bool) -> Echo {
        Echo { on, sticks: [None; PADS], points: [0; 4], arrows: [Arrow::Up; 4], found: 0 }
    }

    /// Where the sticks point at `now`.
    fn look(&mut self, pads: &[Option<PadState>; PADS], now: u64) {
        for (pad, stick) in pads.iter().zip(&mut self.sticks) {
            let Some(pad) = pad else {
                *stick = None;
                continue;
            };
            let at = [pad.left_x, pad.left_y];
            let (from, moved) = stick.get_or_insert((at, None));
            if (at[0] - from[0]).hypot(at[1] - from[1]) > MOVED {
                (*from, *moved) = (at, Some(now));
            }
            let fresh = moved.is_some_and(|moved| now.saturating_sub(moved) < FRESH);
            for (way, until) in [-at[0], at[1], at[0], -at[1]].into_iter().zip(&mut self.points) {
                if way > FAR || fresh && way > NEAR {
                    *until = now + AFTER;
                }
            }
        }
    }

    /// Takes the echoes out of `keys`. True when the player is to be told of them.
    fn step(&mut self, pads: &[Option<PadState>; PADS], keys: &mut Vec<KeyState>, script_keys: &[u8], now: u64) -> bool {
        if !self.on {
            return false;
        }
        self.look(pads, now);
        let there = pads.iter().any(Option::is_some);
        let before = self.found;
        for ((vk, arrow), until) in ARROWS.into_iter().zip(&mut self.arrows).zip(self.points) {
            let scripted = script_keys.contains(&vk);
            let down = keys.iter().find(|k| k.virtual_key == vk && !scripted).copied();
            let stick = now < until;
            *arrow = match (*arrow, down) {
                // What it is it stays, also when the stick or the controller goes.
                (held @ (Arrow::Echo | Arrow::Key), Some(_)) => held,
                // Nobody has a stick: a key is a key.
                (_, Some(_)) if !there => Arrow::Key,
                (Arrow::Up | Arrow::Late(..) | Arrow::Waits(..), Some(_)) if stick => {
                    self.found += 1;
                    Arrow::Echo
                }
                (Arrow::Up | Arrow::Late(..), Some(key)) => Arrow::Waits(now, key),
                (Arrow::Waits(since, _), Some(_)) if now.saturating_sub(since) >= WAIT => Arrow::Key,
                (waits, Some(_)) => waits,
                (Arrow::Waits(_, key), None) if there && !stick => Arrow::Late(now + WAIT, key),
                (Arrow::Late(until, key), None) if there && !stick && now < until => Arrow::Late(until, key),
                (_, None) => Arrow::Up,
            };
            match *arrow {
                Arrow::Echo | Arrow::Waits(..) => keys.retain(|k| k.virtual_key != vk),
                Arrow::Late(_, key) if !scripted => keys.push(key),
                _ => {}
            }
        }
        if before == 0 && self.found > 0 {
            tracing::info!("arrow keys that are a controller's left stick are left out: another app sends them, often Steam (WINMAC_PAD_ECHO)");
        }
        before < SURE && self.found >= SURE
    }
}

impl State {
    /// The host's `keys` without those that only repeat a controller's left stick.
    pub(super) fn without_echo(&mut self, pads: &[Option<PadState>; PADS], mut keys: Vec<KeyState>, script_keys: &[u8]) -> Vec<KeyState> {
        let now = now();
        if self.echo.step(pads, &mut keys, script_keys, now) {
            self.notice.say(&TOLD, now);
        }
        keys
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::super::{A, DOWN, FALLBACK, Hub, KEYBOARD, LEFT, Look, Place, RIGHT, Source, UP, Value, look, tests::{NOW, SEES}};
    use super::*;

    const LEFT_KEY: u8 = 0x25;
    const UP_KEY: u8 = 0x26;
    const POLL: u64 = 8_000;

    fn key(virtual_key: u8) -> KeyState {
        KeyState { scan_code: u32::from(virtual_key) + 0x100, virtual_key, ..KeyState::default() }
    }

    fn at(left_x: f32, left_y: f32) -> Option<PadState> {
        Some(PadState { left_x, left_y, ..PadState::default() })
    }

    /// Polls every 8 ms.
    struct Desk {
        echo: Echo,
        now: u64,
        told: usize,
    }

    impl Desk {
        fn new() -> Desk {
            Desk { echo: Echo::new(true), now: 5_000_000, told: 0 }
        }

        /// The keys that are left of `keys` after a poll with one controller, or none.
        fn poll(&mut self, pad: Option<PadState>, keys: &[u8]) -> Vec<u8> {
            self.scripted(pad, keys, &[])
        }

        fn scripted(&mut self, pad: Option<PadState>, keys: &[u8], script: &[u8]) -> Vec<u8> {
            self.now += POLL;
            let mut keys = keys.iter().map(|&vk| key(vk)).collect();
            self.told += usize::from(self.echo.step(&[None, pad, None, None], &mut keys, script, self.now));
            keys.iter().map(|k| k.virtual_key).collect()
        }

        /// `n` polls of the same, and whether `vk` was there in each.
        fn holds(&mut self, n: usize, pad: Option<PadState>, keys: &[u8], vk: u8) -> Vec<bool> {
            (0..n).map(|_| self.poll(pad, keys).contains(&vk)).collect()
        }
    }

    #[test]
    fn an_arrow_key_with_the_stick_is_nothing_until_it_is_let_go() {
        for (vk, x, y) in [(0x25, -1.0, 0.0), (0x26, 0.0, 1.0), (0x27, 1.0, 0.0), (0x28, 0.0, -1.0)] {
            // The stick first, or both at once, or the key up to two polls before.
            for early in 0..3 {
                let mut desk = Desk::new();
                desk.holds(10, at(0.0, 0.0), &[], vk);
                let seen = [desk.holds(early, at(0.0, 0.0), &[vk], vk), desk.holds(60, at(x, y), &[vk], vk), desk.holds(30, at(0.0, 0.0), &[vk], vk)].concat();
                assert!(!seen.contains(&true), "{vk:#x}, {early} polls early");
                // Any other key stays, and so does this one for whoever presses it later.
                assert_eq!(desk.poll(at(x, y), &[vk, b'W']), [b'W']);
                desk.holds(20, at(0.0, 0.0), &[], vk);
                assert!(desk.holds(10, at(0.0, 0.0), &[vk], vk)[9], "{vk:#x}");
            }
            // The other way it is the player's own.
            let mut desk = Desk::new();
            desk.holds(10, at(-x, -y), &[], vk);
            assert!(desk.holds(10, at(-x, -y), &[vk], vk)[9], "{vk:#x}");
            assert_eq!(desk.echo.found, 0);
        }
    }

    #[test]
    fn a_key_waits_only_with_a_controller() {
        let mut desk = Desk::new();
        assert_eq!(desk.holds(3, None, &[UP_KEY], UP_KEY), [true; 3]);
        desk.poll(None, &[]);
        // 24 ms with a controller, however long it is held then.
        assert_eq!(desk.holds(2, at(0.0, 0.0), &[], UP_KEY), [false; 2]);
        assert_eq!(desk.holds(6, at(0.0, 0.0), &[UP_KEY], UP_KEY), [false, false, false, true, true, true]);
        assert_eq!(desk.holds(2, at(0.0, 0.0), &[], UP_KEY), [false; 2]);
        // A press that is over before that is not lost.
        assert_eq!(desk.holds(1, at(0.0, 0.0), &[UP_KEY], UP_KEY), [false]);
        assert_eq!(desk.poll(at(0.0, 0.0), &[b'W']), [b'W', UP_KEY]);
        assert_eq!(desk.holds(5, at(0.0, 0.0), &[], UP_KEY), [true, true, false, false, false]);
        // Unless the stick says whose it was.
        assert_eq!(desk.holds(1, at(0.0, 0.0), &[UP_KEY], UP_KEY), [false]);
        assert_eq!(desk.holds(3, at(0.0, 0.8), &[], UP_KEY), [false; 3]);
        // The controller goes while the key waits.
        desk.holds(30, at(0.0, 0.0), &[], UP_KEY);
        assert_eq!(desk.holds(1, at(0.0, 0.0), &[UP_KEY], UP_KEY), [false]);
        assert_eq!(desk.holds(2, None, &[UP_KEY], UP_KEY), [true; 2]);
        // What was an echo by then is none of the player's keys either.
        let mut desk = Desk::new();
        assert_eq!(desk.holds(3, at(0.0, 1.0), &[UP_KEY], UP_KEY), [false; 3]);
        assert_eq!(desk.holds(40, None, &[UP_KEY], UP_KEY), [false; 40]);
        desk.poll(None, &[]);
        assert_eq!(desk.holds(2, None, &[UP_KEY], UP_KEY), [true; 2]);
        // A stick that was pushed when its controller went is nobody's.
        let mut desk = Desk::new();
        desk.holds(10, at(0.0, 1.0), &[], UP_KEY);
        assert_eq!(desk.holds(2, None, &[UP_KEY], UP_KEY), [true; 2]);
    }

    #[test]
    fn what_was_held_before_the_stick_moved_stays() {
        let mut desk = Desk::new();
        desk.holds(10, at(0.0, 0.0), &[UP_KEY], UP_KEY);
        assert_eq!(desk.holds(50, at(0.0, 1.0), &[UP_KEY], UP_KEY), [true; 50]);
        // Pressed anew it is not.
        desk.poll(at(0.0, 1.0), &[]);
        assert_eq!(desk.holds(50, at(0.0, 1.0), &[UP_KEY], UP_KEY), [false; 50]);
    }

    #[test]
    fn a_stick_that_only_does_not_come_back_points_nowhere() {
        // It rests a little off its middle, and trembles there.
        let rest = |n: usize| at(0.0, if n % 2 == 0 { 0.20 } else { 0.22 });
        let mut desk = Desk::new();
        (0..200).for_each(|n| drop(desk.poll(rest(n), &[])));
        assert!((0..6).map(|n| desk.poll(rest(n), &[UP_KEY])).last().unwrap().contains(&UP_KEY));
        // The same place on the way of a stick that moves is the beginning of a push.
        let mut desk = Desk::new();
        desk.holds(10, at(0.0, 0.0), &[], UP_KEY);
        assert_eq!(desk.holds(10, at(0.0, 0.20), &[UP_KEY], UP_KEY), [false; 10]);
        // For a second. After that it is a stick that does not come back.
        for (polls, there) in [(110, false), (150, true)] {
            let mut desk = Desk::new();
            desk.holds(10, at(0.0, 0.0), &[], UP_KEY);
            desk.holds(polls, at(0.0, 0.20), &[], UP_KEY);
            assert_eq!(desk.holds(10, at(0.0, 0.20), &[UP_KEY], UP_KEY)[9], there, "{polls}");
        }
        // Nor was a stick moved that is there only now, or again, with its controller.
        let mut desk = Desk::new();
        for _ in 0..2 {
            desk.holds(5, at(0.0, 0.20), &[], UP_KEY);
            assert!(desk.holds(10, at(0.0, 0.20), &[UP_KEY], UP_KEY)[9]);
            desk.holds(20, at(0.0, -1.0), &[], UP_KEY);
            desk.holds(1, None, &[], UP_KEY);
        }
        // Less than that is none.
        let mut desk = Desk::new();
        desk.holds(10, at(0.0, 0.0), &[], UP_KEY);
        assert!(desk.holds(10, at(0.0, 0.10), &[UP_KEY], UP_KEY)[9]);
        // Pushed further it points there however long it is held.
        let mut desk = Desk::new();
        desk.holds(300, at(0.0, 0.40), &[], UP_KEY);
        assert_eq!(desk.holds(10, at(0.0, 0.40), &[UP_KEY], UP_KEY), [false; 10]);
        // And for a moment after it came back: 100 ms, not 200.
        for (polls, there) in [(9, false), (25, true)] {
            let mut desk = Desk::new();
            desk.holds(10, at(0.0, 1.0), &[], UP_KEY);
            desk.holds(polls, at(0.0, 0.0), &[], UP_KEY);
            assert_eq!(desk.holds(10, at(0.0, 0.0), &[UP_KEY], UP_KEY)[9], there, "{polls}");
        }
    }

    #[test]
    fn the_player_hears_of_it_once() {
        let mut desk = Desk::new();
        for n in 0..10 {
            desk.holds(5, at(-1.0, 0.0), &[LEFT_KEY], LEFT_KEY);
            desk.holds(5, at(0.0, 0.0), &[], LEFT_KEY);
            assert_eq!(desk.told, usize::from(n >= 2), "{n}");
        }
        assert_eq!(desk.echo.found, 10);
        assert!(TOLD.iter().all(|line| line.len() <= 76));
    }

    #[test]
    fn scripted_keys_and_the_switch() {
        let mut desk = Desk::new();
        assert_eq!(desk.scripted(at(0.0, 1.0), &[UP_KEY], &[UP_KEY]), [UP_KEY]);
        assert_eq!(desk.scripted(at(0.0, 1.0), &[UP_KEY, LEFT_KEY], &[LEFT_KEY]), [LEFT_KEY]);
        let mut desk = Desk::new();
        desk.echo = Echo::new(false);
        assert_eq!(desk.poll(at(0.0, 1.0), &[UP_KEY]), [UP_KEY]);
        assert_eq!([None, Some(""), Some("1"), Some("0"), Some(" off ")].map(on_says), [true, true, true, false, false]);
        // By its name, in a process of its own.
        use crate::modules::clock_start::tests::{again, in_child};
        assert_eq!(Echo::from_env().on, !in_child());
        if !in_child() {
            again("gameinput::echo::tests::scripted_keys_and_the_switch", &[("WINMAC_PAD_ECHO", "0")]);
        }
    }

    // The whole way, as the title sees it.

    #[derive(Default)]
    struct Hands {
        pads: [Option<PadState>; PADS],
        keys: Vec<KeyState>,
        mouse: PadState,
        seat: Option<Look>,
        /// What was said of the mouse at the last poll.
        at: look::At,
    }

    struct Table(Arc<Mutex<Hands>>);

    impl Source for Table {
        fn pad(&mut self, slot: usize) -> Option<PadState> {
            self.0.lock().unwrap().pads[slot]
        }
        fn keys(&mut self) -> Vec<KeyState> {
            self.0.lock().unwrap().keys.clone()
        }
        fn mouse_pad(&mut self) -> PadState {
            self.0.lock().unwrap().mouse
        }
        fn look_at(&mut self, at: look::At) {
            self.0.lock().unwrap().at = at;
        }
        fn seat(&mut self) -> Option<Look> {
            self.0.lock().unwrap().seat
        }
        fn rumble(&mut self, _: usize, _: u16, _: u16) {}
    }

    struct Player {
        hub: &'static Hub,
        hands: Arc<Mutex<Hands>>,
    }

    impl Player {
        /// `leaves`: with one pad as the launchers have it.
        fn new(leaves: bool, echo: bool) -> Player {
            let hands = Arc::new(Mutex::new(Hands::default()));
            let hub = Hub::new(Box::new(Table(Arc::clone(&hands))), leaves);
            {
                let mut state = hub.state();
                state.echo = Echo::new(echo);
                if leaves {
                    state.mac = super::super::mac::for_tests(true);
                }
            }
            Player { hub, hands }
        }

        fn poll(&self, change: impl FnOnce(&mut Hands)) {
            change(&mut self.hands.lock().unwrap());
            NOW.set(Some(now() + POLL));
            self.hub.poll();
        }

        /// What every device shows now: whether it is there, the number of its last reading, and that reading.
        fn sees(&self) -> Vec<String> {
            let state = self.hub.state();
            let shown = |slot: &super::super::Slot| {
                let last = slot.history.back().map(|r| match &r.value {
                    Value::Pad(pad) => format!("{:08x} {:x?}", pad.buttons, [pad.left_trigger, pad.right_trigger, pad.left_x, pad.left_y, pad.right_x, pad.right_y].map(f32::to_bits)),
                    Value::Keys(keys) => format!("{keys:?}"),
                });
                format!("{} {} {last:?}", slot.connected, slot.sequence)
            };
            state.slots.iter().map(shown).collect()
        }

        fn pad(&self) -> PadState {
            match self.hub.state().slots[FALLBACK].history.back().map(|r| &r.value) {
                Some(Value::Pad(pad)) => *pad,
                _ => PadState::default(),
            }
        }
    }

    /// The stick stays the stick, value for value, and is no D-pad beside it, neither for the title nor as keys. The
    /// controller's own D-pad is what it was.
    #[test]
    fn the_stick_is_no_d_pad() {
        for (echo, buttons) in [(true, 0), (false, UP)] {
            let player = Player::new(true, echo);
            player.poll(|h| h.pads[0] = at(0.0, 0.0));
            for _ in 0..20 {
                player.poll(|h| (h.pads[0], h.keys) = (at(0.1, 0.9), vec![key(UP_KEY)]));
            }
            let pad = player.pad();
            assert_eq!((pad.buttons, pad.left_y > 0.8), (buttons, true));
            let keys = matches!(player.hub.state().slots[KEYBOARD].history.back().map(|r| &r.value), Some(Value::Keys(keys)) if keys.is_empty());
            assert_eq!(keys, echo);
        }
        // The third of them is said in the picture.
        let player = Player::new(true, true);
        for n in 1..=5 {
            for (left_y, down) in [(0.9, true), (0.0, false)] {
                for _ in 0..5 {
                    player.poll(|h| (h.pads[0], h.keys) = (at(0.1, left_y), if down { vec![key(UP_KEY)] } else { Vec::new() }));
                }
            }
            assert_eq!(player.hub.state().notice.until != 0, n >= 3, "{n}");
        }
        for bit in [UP, DOWN, LEFT, RIGHT, A] {
            let player = Player::new(true, true);
            player.poll(|h| h.pads[0] = Some(PadState { buttons: bit, left_y: 0.9, ..PadState::default() }));
            assert_eq!(player.pad().buttons, bit);
        }
    }

    /// Numbers that look like chance and are the same in every run.
    struct Chance(u64);
    impl Chance {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % n
        }
        fn axis(&mut self) -> f32 {
            if self.below(4) == 0 { 0.0 } else { self.below(65_536) as f32 / 32_767.5 - 1.0 }
        }
    }

    /// Whoever has only a controller, or only a keyboard and a mouse, gets with it exactly what there is without it.
    #[test]
    fn only_a_controller_or_only_keys_are_what_they_were() {
        for (leaves, keyboard, seed) in (0..24).map(|n| (n % 2 == 0, n % 4 < 2, n)) {
            let start = now();
            let [with, without] = [true, false].map(|echo| {
                NOW.set(Some(start));
                let player = Player::new(leaves, echo);
                let mut chance = Chance(seed);
                let mut seen = Vec::new();
                for _ in 0..1_500 {
                    player.poll(|h| {
                        if chance.below(3) > 0 {
                            return;
                        }
                        if keyboard {
                            let vk = [0x25, 0x26, 0x27, 0x28, b'W', b'A', 0x20, 0x0D][chance.below(8) as usize];
                            match h.keys.iter().position(|k| k.virtual_key == vk) {
                                Some(at) => drop(h.keys.remove(at)),
                                None => h.keys.push(key(vk)),
                            }
                            h.mouse = PadState { left_trigger: chance.below(2) as f32, right_x: chance.axis(), right_y: chance.axis(), ..PadState::default() };
                        } else {
                            let buttons = 1 << chance.below(14);
                            let slot = if chance.below(20) == 0 { 1 } else { 0 };
                            h.pads[slot] = (chance.below(50) > 0).then(|| PadState {
                                buttons: if chance.below(2) == 0 { buttons & !3 } else { 0 },
                                left_trigger: chance.below(256) as f32 / 255.0,
                                right_trigger: chance.below(256) as f32 / 255.0,
                                left_x: chance.axis(),
                                left_y: chance.axis(),
                                right_x: chance.axis(),
                                right_y: chance.axis(),
                            });
                        }
                    });
                    seen.push(player.sees());
                }
                seen
            });
            assert!(with.last().unwrap().iter().any(|s| !s.ends_with("None")));
            for (n, (with, without)) in with.iter().zip(&without).enumerate() {
                assert_eq!(with, without, "poll {n} of {seed}, keyboard {keyboard}");
            }
        }
    }

    /// What the mouse look goes by (`look::At`): the left trigger, whoever holds it. At the wheel that is the brake, and who flies
    /// does not aim with it either.
    #[test]
    fn who_aims_and_who_drives() {
        for (seat, aims) in [
            (None, true),
            (Some(Look::Foot), true),
            (Some(Look::Passenger), true),
            (Some(Look::Wheel(None)), false),
            (Some(Look::Cockpit(1)), false),
        ] {
            let player = Player::new(true, true);
            for (mouse, pad, held) in [(0.0, 0.0, false), (1.0, 0.0, true), (0.0, 1.0, true), (0.0, 0.1, false), (0.0, 0.0, false)] {
                for _ in 0..80 {
                    player.poll(|h| {
                        h.seat = seat;
                        h.mouse.left_trigger = mouse;
                        h.pads[0] = Some(PadState { left_trigger: pad, right_trigger: 0.5, ..PadState::default() });
                    });
                }
                assert_eq!(player.hands.lock().unwrap().at, look::At { aims: aims && held, ..look::At::default() }, "{seat:?}, {mouse}, {pad}");
            }
        }
        // G has switched the driving keys on where nobody knows the seat: S is the brake.
        let player = Player::new(true, true);
        player.hub.state().driving.own = Some(true);
        assert!(player.hub.state().driving.seat.place() == Place::Unknown && player.hub.state().driving.on());
        for _ in 0..5 {
            player.poll(|h| {
                let own = Some(PadState { left_trigger: 0.9, ..PadState::default() });
                h.pads[0] = own;
            });
            player.hub.state().driving.own = Some(true);
        }
        assert!(player.pad().left_trigger > 0.8 && !player.hands.lock().unwrap().at.aims);
        // One after the other: without an answer it goes on as it was, and who has flown aims again.
        let player = Player::new(true, true);
        let looks = [(Look::Cockpit(1), false), (Look::Unclear, false), (Look::Away, false), (Look::Passenger, true), (Look::Cockpit(1), false), (Look::Foot, true)];
        for (seat, aims) in looks {
            for _ in 0..100 {
                player.poll(|h| {
                    h.seat = Some(seat);
                    h.mouse.left_trigger = 1.0;
                });
            }
            assert_eq!(player.hands.lock().unwrap().at.aims, aims, "{seat:?}");
        }
        // On the title's map the mouse is told so.
        player.hub.state().on_map = true;
        assert!(player.hub.state().mouse_at(1).map);
    }

    /// The whole way of what the title shows. The mouse look is told how near the camera has come with a weapon. On the map
    /// the mouse is the left stick and a click is A, but neither without the PC layout nor with `WINMAC_MAP_MOUSE=0`, and not
    /// where nobody can see the map.
    #[test]
    fn the_weapon_and_the_map_reach_the_mouse() {
        use crate::modules::clock_start::tests::{again, in_child};
        use crate::seat::tests::OPEN;
        if !in_child() {
            let name = "gameinput::echo::tests::the_weapon_and_the_map_reach_the_mouse";
            again(name, &[("WINMAC_KEYMAP", "pc")]);
            again(name, &[("WINMAC_KEYMAP", "legacy")]);
            return again(name, &[("WINMAC_KEYMAP", "pc"), ("WINMAC_MAP_MOUSE", "0")]);
        }
        let on = super::super::pc_keymap_enabled() && std::env::var_os("WINMAC_MAP_MOUSE").is_none();
        let player = Player::new(false, true);
        let polls = |n: usize, left_trigger: f32, right_trigger: f32| {
            (0..n).for_each(|_| player.poll(|h| h.mouse = PadState { left_trigger, right_trigger, right_x: 0.5, ..PadState::default() }));
            player.hands.lock().unwrap().at
        };
        SEES.set(Some(50.8));
        polls(20, 0.0, 0.0);
        SEES.set(Some(39.3));
        assert_eq!(polls(20, 0.0, 0.0), look::At::default());
        let aims = polls(200, 1.0, 0.0);
        assert!(aims.aims && (aims.near - 0.752).abs() < 0.002 && !aims.map, "{aims:?}");
        assert_eq!(polls(20, 0.0, 0.0), look::At::default());
        // Nothing sees the map, it is shut, it opens as the left button is held, and that is let go and pressed again.
        let is = || (player.pad().left_x, player.pad().right_x, player.pad().right_trigger, player.pad().buttons);
        for (open, shoots, map) in [
            (None, 0.0, (0.0, 0.5, 0.0, 0)),
            (Some(false), 1.0, (0.0, 0.5, 1.0, 0)),
            (Some(true), 1.0, (0.5, 0.0, 0.0, 0)),
            (Some(true), 0.0, (0.5, 0.0, 0.0, 0)),
            (Some(true), 1.0, (0.5, 0.0, 0.0, A)),
            (Some(false), 0.0, (0.0, 0.5, 0.0, 0)),
        ] {
            OPEN.set(open);
            let at = polls(5, 0.0, shoots);
            let camera = (0.0, 0.5, shoots, 0);
            assert_eq!((is(), at.map), if on { (map, open == Some(true)) } else { (camera, false) }, "{open:?}, {shoots}");
        }
    }
}
