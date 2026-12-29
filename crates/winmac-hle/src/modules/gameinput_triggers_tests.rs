// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

const MS: u64 = 1000;
const NOTHING: [(u64, Option<Effect>); 2] = [(0, None); 2];

/// A DualSense as it comes, at a fifth of the strength, somewhere in the game with both triggers half pulled.
fn at(place: Place) -> Seen {
    Seen { there: true, place, pulled: [0.5; 2], is: [Some(0), Some(1)], resist: [0.2; 2], buzz: 1.0, ..Seen::default() }
}

fn said(side: usize, at: u64, sort: Sort, bytes: &[u8]) -> [(u64, Option<Effect>); 2] {
    let mut both = NOTHING;
    both[side] = (at, Some(Effect::of(sort, bytes).unwrap()));
    both
}

/// The words after a while in which nothing changes.
fn settled(seen: &Seen, effects: [(u64, Option<Effect>); 2]) -> [u64; 2] {
    let mut triggers = Triggers { place: seen.place, ..Triggers::default() };
    triggers.step(seen, effects, 100 * MS).unwrap_or_default()
}

#[test]
fn on_foot_both_triggers_are_free_until_the_title_says_something() {
    for place in [Place::Foot, Place::Aboard, Place::Unknown] {
        let mut triggers = Triggers::default();
        for poll in 0..500 {
            assert_eq!(triggers.step(&at(place), NOTHING, poll * 8 * MS), None, "{place:?}");
        }
    }
}

#[test]
fn a_shot_is_felt_for_as_long_as_the_title_says_so() {
    let (mut triggers, seen) = (Triggers::default(), at(Place::Foot));
    let mut heard = Vec::new();
    // Said with each of the title's updates until 1.0 s, and never again.
    for now in (8..2000).step_by(8).map(|ms| ms * MS) {
        let last = (now / (33 * MS) * 33 * MS).min(990 * MS);
        let effects = if last == 0 { NOTHING } else { said(1, last, Sort::Buzz, &[1, 8, 30]) };
        if let Some(words) = triggers.step(&seen, effects, now) {
            heard.push((now / MS, words));
        }
    }
    let on = Effect::Buzz { speed: 30, force: [0, 15, 15, 15, 15, 15, 15, 15, 15, 15] }.word();
    let (first, last) = (heard[0], *heard.last().unwrap());
    assert_eq!((first.1, last.1), ([0, on], [0, 0]));
    assert!(first.0 < 50 && (1240..=1250).contains(&last.0), "{first:?} {last:?}");
    // What is on is said again in good time: the bridge ends it after 250 ms.
    assert!(heard.windows(2).all(|w| w[1].0 - w[0].0 <= 100), "{heard:?}");
    assert_eq!(heard.iter().filter(|h| h.1 == [0, 0]).count(), 1);
}

#[test]
fn at_the_wheel_the_gas_has_a_stop_while_it_is_pulled() {
    let stop = Effect::Push([0, 0, 0, 0, 0, 0, 0, 3, 0, 0]).word();
    let (mut triggers, car) = (Triggers::default(), at(Place::Wheel));
    assert_eq!(triggers.step(&car, NOTHING, MS), Some([0, stop]));
    // Let go of, it is free at once, and it stays free.
    let free = Seen { pulled: [0.5, 0.0], ..car };
    assert_eq!(triggers.step(&free, NOTHING, 9 * MS), Some([0, 0]));
    assert_eq!(triggers.step(&free, NOTHING, 999 * MS), None);
    // A vibration comes in between, and the stop is there again after it.
    let shift = said(1, 1000 * MS, Sort::Buzz, &[0, 8, 40]);
    assert!(![0, stop].contains(&triggers.step(&car, shift, 1001 * MS).unwrap()[1]));
    assert_eq!(triggers.step(&car, shift, 1250 * MS), Some([0, stop]));
}

/// What the title says of the gas is better than that stop, and the two do not take turns.
#[test]
fn the_stop_is_only_for_where_the_title_says_nothing_of_the_gas() {
    let (mut triggers, car) = (Triggers::default(), at(Place::Wheel));
    let stop = triggers.step(&car, NOTHING, MS).unwrap();
    let own = Effect::Push([0, 0, 0, 0, 0, 2, 2, 2, 2, 2]).word();
    assert_eq!(triggers.step(&car, said(1, 9 * MS, Sort::Push, &[5, 4]), 9 * MS), Some([0, own]));
    assert_eq!(triggers.step(&car, NOTHING, 300 * MS), Some([0, 0]));
    assert_eq!(triggers.step(&car, NOTHING, 9000 * MS), None);
    // In the next car nobody knows yet.
    assert_eq!(triggers.step(&at(Place::Foot), NOTHING, 9100 * MS), None);
    assert_eq!(triggers.step(&car, NOTHING, 9200 * MS), Some(stop));
}

#[test]
fn the_brake_is_hard_only_when_the_title_says_so() {
    let (light, hard) = ([0, 0, 0, 0, 0, 0, 0, 3, 2, 2], [0, 0, 0, 0, 1, 6, 6, 1, 1, 1]);
    for (place, curve, felt) in [
        (Place::Wheel, light, false),
        (Place::Wheel, hard, true),
        // It could be a car.
        (Place::Unknown, light, false),
        (Place::Unknown, hard, true),
        // No car: what the title says of L2 is about a weapon.
        (Place::Foot, light, true),
        (Place::Aboard, light, true),
    ] {
        let seen = Seen { pulled: [0.5, 0.0], ..at(place) };
        let [left, right] = settled(&seen, said(0, 99 * MS, Sort::PushZones, &curve));
        assert_eq!((left != 0, right), (felt, 0), "{place:?} {curve:?}");
    }
}

/// Everything that ends an effect does so in the poll that finds it.
#[test]
fn no_trigger_stays_hard() {
    let car = at(Place::Wheel);
    let brake = said(0, 99 * MS, Sort::PushZones, &[8; 10]);
    let begun = || {
        let mut triggers = Triggers { place: Place::Wheel, ..Triggers::default() };
        assert!(triggers.step(&car, brake, 100 * MS).unwrap().iter().all(|&w| w != 0));
        triggers
    };
    for (what, seen, now) in [
        ("the menu, or the controller is gone", Seen { there: false, ..car }, 101),
        ("a pause or the map", Seen { menu: true, ..car }, 101),
        ("no trigger is one of the title's any more", Seen { is: [None; 2], ..car }, 101),
        ("switched off", Seen { resist: [0.0; 2], buzz: 0.0, ..car }, 101),
        ("got out, and what was said is of the car", Seen { place: Place::Foot, ..car }, 101),
        ("nothing new, and the gas let go of", Seen { pulled: [1.0, 0.0], ..car }, 350),
    ] {
        assert_eq!(begun().step(&seen, brake, now * MS), Some([0, 0]), "{what}");
    }
    // Perhaps on foot by now: gas would be a shot, and that has no stop.
    assert_eq!(begun().step(&Seen { leaves: true, ..car }, NOTHING, 101 * MS), Some([0, 0]));
}

#[test]
fn a_new_place_begins_with_what_is_said_there() {
    let mut triggers = Triggers::default();
    let foot = at(Place::Foot);
    assert_eq!(triggers.step(&foot, said(1, 99 * MS, Sort::Push, &[2, 4]), 100 * MS), None);
    assert!(triggers.step(&foot, said(1, 101 * MS, Sort::Push, &[2, 4]), 108 * MS).is_some());
}

#[test]
fn the_sliders_are_the_strength_and_zero_is_off() {
    let push = said(1, 99 * MS, Sort::Push, &[0, 8]);
    let right = |resist: f32, effects| settled(&Seen { resist: [0.0, resist], ..at(Place::Foot) }, effects)[1] >> 24 & 0xF;
    assert_eq!([0.0, 0.2, 0.5, 1.0].map(|r| right(r, push)), [0, 3, 8, 15]);
    // What is on can be felt, however little of it is left.
    assert_eq!(right(0.01, said(1, 99 * MS, Sort::Push, &[0, 1])), u64::from(LEAST));
    // Vibration has a slider of its own, and each trigger one for its resistance.
    let shot = said(1, 99 * MS, Sort::Buzz, &[0, 8, 40]);
    assert_ne!(settled(&Seen { resist: [0.0; 2], ..at(Place::Foot) }, shot)[1], 0);
    assert_eq!(settled(&Seen { buzz: 0.0, ..at(Place::Foot) }, shot), [0, 0]);
    assert_eq!(settled(&Seen { resist: [0.2, 0.0], ..at(Place::Wheel) }, NOTHING), [0, 0]);
}

/// With the triggers changed over the stop is where the gas is, and with the gas on a button there is none.
#[test]
fn an_effect_goes_where_its_button_is() {
    let changed = Seen { is: [Some(1), Some(0)], ..at(Place::Wheel) };
    let [left, right] = settled(&changed, said(0, 99 * MS, Sort::PushZones, &[8; 10]));
    assert_eq!(Some(left), Effect::stop(0.2).map(Effect::word));
    assert_eq!(Effect::from_word(right), Some(Effect::Push([3; 10])));
    assert_eq!(settled(&Seen { is: [Some(0), None], ..at(Place::Wheel) }, NOTHING), [0, 0]);
}

#[test]
fn what_makes_no_sense_is_nothing() {
    for (sort, said) in [
        (Sort::Off, &[][..]),
        (Sort::Push, &[0, 0]),
        (Sort::Push, &[0, 9]),
        (Sort::Push, &[10, 4]),
        (Sort::Push, &[0]),
        (Sort::Point, &[5, 5, 4]),
        (Sort::Point, &[5, 10, 4]),
        (Sort::Point, &[5, 6, 0]),
        (Sort::Buzz, &[0, 4, 0]),
        (Sort::PushZones, &[0; 10]),
        (Sort::PushZones, &[4; 9]),
        (Sort::PushZones, &[4, 4, 4, 4, 4, 4, 4, 4, 4, 200]),
        (Sort::Slope, &[6, 2, 1, 4]),
        (Sort::Slope, &[2, 6, 0, 255]),
        (Sort::BuzzZones, &[0, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4]),
    ] {
        assert_eq!(Effect::of(sort, said), None, "{sort:?} {said:?}");
    }
    // No bytes of any kind and length do harm.
    for sort in Sort::ALL {
        for byte in 0..=255 {
            for n in 0..=16 {
                let _ = Effect::of(sort, &[byte; 16][..n]).and_then(|e| e.at(1.0)).map(Effect::word);
            }
        }
        let said: Vec<u8> = (1..=sort.bytes() as u8).map(|n| n.min(8)).collect();
        assert_eq!(Effect::of(sort, &said).is_some(), sort != Sort::Off, "{sort:?}");
    }
}

/// The numbers are the bridge's: `DS_OP_TRIGGERS` in tools/macos/dualsense.m.
#[test]
fn a_word_is_what_the_bridge_reads() {
    let effect = |sort, said: &[u8]| Effect::of(sort, said).unwrap();
    assert_eq!(effect(Sort::Point, &[3, 6, 8]).word(), 0x8631);
    assert_eq!(effect(Sort::Push, &[8, 5]).word(), 0x55_0000_0000 << 24 | 4);
    assert_eq!(effect(Sort::BuzzZones, &[0x21, 1, 2, 3, 4, 5, 6, 7, 8, 0, 1]).word(), 0x10_8765_4321 << 24 | 0x21_0005);
    assert_eq!(effect(Sort::Slope, &[2, 6, 0, 8]), Effect::Push([0, 0, 0, 2, 4, 6, 8, 0, 0, 0]));
    for word in [0x8631, 0x55_0000_0000 << 24 | 4, 0x10_8765_4321 << 24 | 0x21_0005] {
        assert_eq!(Effect::from_word(word).map(Effect::word), Some(word));
    }
    assert_eq!(Effect::from_word(0), None);
}

#[test]
fn a_bridge_from_before_is_asked_once() {
    let mut triggers = Triggers::default();
    assert!(triggers.step(&at(Place::Wheel), NOTHING, MS).is_some());
    triggers.deaf();
    assert_eq!(triggers.step(&at(Place::Wheel), NOTHING, 999 * MS), None);
}

/// What the main chat reads after a drive: what is said, how often, and that the motors in the triggers never run.
#[test]
fn the_trace_says_what_changed_and_how_often_it_was_said() {
    let mut trace = Trace::new();
    assert!(trace.poll(&at(Place::Foot), None, 0).unwrap().contains("L2 off, R2 off; (Foot, false, true)"));
    assert_eq!(trace.poll(&at(Place::Foot), None, MS), None);
    assert_eq!(trace.title(1, Sort::Push, &[2, 4], 10 * MS).unwrap(), "the title says R2 Push [2, 4]; Foot, pulled 0.50 0.50");
    for update in 1..=10 {
        assert_eq!(trace.title(1, Sort::Push, &[2, 4], (10 + 33 * update) * MS), None);
    }
    let line = trace.title(1, Sort::Off, &[], 373 * MS).unwrap();
    assert_eq!(line, "the title says R2 Off [], after Push 11 times in 330 ms and 33 ms of nothing; Foot, pulled 0.50 0.50");
    assert_eq!(trace.motors([0.0; 4], 2000 * MS), None);
    assert_eq!(trace.motors([0.5, 0.25, 0.0, 0.0], 2100 * MS).unwrap(), "motors: the most in 2 calls: grips 0.50 0.25, L2 0.00, R2 0.00");
    assert_eq!(trace.motors([0.5, 0.25, 0.0, 0.0], 2200 * MS), None);
    for _ in 0..2 * Trace::LINES {
        trace.say("");
    }
    assert!(trace.lines > Trace::LINES);
}

/// Somebody at the wheel with R2 half pulled, on a DualSense (`adaptive`) or on another controller.
struct Driver {
    adaptive: bool,
}

impl super::super::Source for Driver {
    fn pad(&mut self, slot: usize) -> Option<super::super::PadState> {
        (slot == 0).then(|| super::super::PadState { right_trigger: 0.5, ..Default::default() })
    }
    fn adaptive(&self) -> bool {
        self.adaptive
    }
    fn keys(&mut self) -> Vec<super::super::KeyState> {
        Vec::new()
    }
    fn seat(&mut self) -> Option<crate::seat::Look> {
        Some(crate::seat::Look::Wheel(None))
    }
    fn rumble(&mut self, _: usize, _: u16, _: u16) {}
}

/// The whole way, up to what the bridge is told. Nobody hears the title (no `[pad_effects]`), or it is another controller:
/// everything is as it was before there was any of this.
#[test]
fn nothing_without_the_titles_word_and_nothing_without_a_dualsense() {
    let told = |adaptive| {
        let hub = super::super::Hub::new(Box::new(Driver { adaptive }), true);
        for _ in 0..20 {
            super::super::tests::NOW.set(Some(super::super::now() + 200 * MS));
            hub.poll();
        }
        let state = hub.state();
        assert_eq!(state.driving.seat.place(), Place::Wheel);
        (state.triggers.told, state.triggers.deaf)
    };
    assert_eq!(told(true), ([0; 2], false));
    heard();
    assert_eq!(told(false), ([0; 2], false));
    // Here there is no bridge, so it is asked once and never again.
    assert_eq!(told(true), ([0, Effect::stop(0.2).unwrap().word()], true));
}
