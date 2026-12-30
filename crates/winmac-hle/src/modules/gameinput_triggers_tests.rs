// SPDX-License-Identifier: GPL-3.0-or-later
use super::super::padmap::{BUZZ, RESIST, share_in};
use super::*;

const MS: u64 = 1000;
const NOTHING: [Option<Effect>; 2] = [None; 2];

/// A DualSense as it comes, somewhere in the game with both triggers half pulled.
fn at(place: Place) -> Seen {
    Seen { there: true, place, pulled: [0.5; 2], is: [Some(0), Some(1)], resist: [RESIST; 2], buzz: BUZZ, ..Seen::default() }
}

fn effect(sort: Sort, bytes: &[u8]) -> Effect {
    Effect::of(sort, bytes).unwrap()
}

fn said(side: usize, sort: Sort, bytes: &[u8]) -> [Option<Effect>; 2] {
    let mut both = NOTHING;
    both[side] = Some(effect(sort, bytes));
    both
}

/// What the title said last is there once for all: only one test at a time says something or looks at it.
static TITLE: Mutex<()> = Mutex::new(());

/// The words after a while in which nothing changes.
fn settled(seen: &Seen, effects: [Option<Effect>; 2]) -> [u64; 2] {
    Triggers::default().step(seen, effects, 100 * MS).unwrap_or_default()
}

/// How strong it is where it is strongest, 0 for nothing.
fn hardest(word: u64) -> u8 {
    Effect::from_word(word).map_or(0, Effect::hardest)
}

#[test]
fn both_triggers_are_free_until_the_title_says_something() {
    for place in [Place::Foot, Place::Aboard, Place::Unknown, Place::Wheel] {
        let mut triggers = Triggers::default();
        for poll in 0..500 {
            let seen = Seen { pulled: if place == Place::Wheel { [1.0, 0.0] } else { [1.0; 2] }, ..at(place) };
            assert_eq!(triggers.step(&seen, NOTHING, poll * 8 * MS), None, "{place:?}");
        }
    }
}

/// The title says an effect once, and that it is over once: in between it counts, however long that is.
#[test]
fn what_the_title_said_once_lasts_until_it_says_something_else() {
    let (mut triggers, seen) = (Triggers::default(), Seen { resist: [1.0; 2], ..at(Place::Foot) });
    let gun = said(1, Sort::Point, &[2, 4, 3]);
    let mut heard = Vec::new();
    for now in (8..60_000).step_by(8) {
        let effects = if (1000..50_000).contains(&now) { gun } else { NOTHING };
        if let Some(words) = triggers.step(&seen, effects, now * MS) {
            heard.push((now, words));
        }
    }
    let (first, last) = (heard[0], *heard.last().unwrap());
    assert_eq!((first, last), ((1000, [0, effect(Sort::Point, &[2, 4, 3]).word()]), (50_000, [0, 0])));
    // The bridge is told again and again, in good time: it ends after 250 ms what it does not hear of.
    assert!(heard.windows(2).all(|w| w[1].0 - w[0].0 <= 100), "{heard:?}");
    assert_eq!(heard.iter().filter(|h| h.1 == [0, 0]).count(), 1);
}

/// As the title's triggers are on a PlayStation: strength for strength.
#[test]
fn at_100_percent_the_controller_gets_what_the_title_says() {
    let foot = Seen { resist: [1.0; 2], buzz: 1.0, ..at(Place::Foot) };
    for (sort, bytes) in [
        (Sort::Point, &[2, 5, 1][..]),
        (Sort::Push, &[4, 8]),
        (Sort::PushZones, &[1, 2, 3, 4, 5, 6, 7, 8, 0, 1]),
        (Sort::Slope, &[1, 5, 2, 6]),
        (Sort::Buzz, &[3, 5, 40]),
        (Sort::BuzzZones, &[30, 8, 7, 6, 5, 4, 3, 2, 1, 0, 1]),
    ] {
        assert_eq!(settled(&foot, said(1, sort, bytes)), [0, effect(sort, bytes).word()], "{sort:?}");
    }
}

#[test]
fn at_the_wheel_the_gas_has_a_stop_while_it_is_pulled() {
    let stop = Effect::Push([0, 0, 0, 0, 0, 0, 0, 2, 0, 0]).word();
    let (mut triggers, car) = (Triggers::default(), at(Place::Wheel));
    assert_eq!(triggers.step(&car, NOTHING, MS), Some([0, stop]));
    // Let go of, it is free at once, and it stays free.
    let free = Seen { pulled: [0.5, 0.0], ..car };
    assert_eq!(triggers.step(&free, NOTHING, 9 * MS), Some([0, 0]));
    assert_eq!(triggers.step(&free, NOTHING, 999 * MS), None);
    // What the title says goes first, and the stop is there again after it.
    let full = Seen { resist: [1.0; 2], buzz: 1.0, ..car };
    for (at, sort, bytes) in [(1000, Sort::Buzz, &[0, 8, 40][..]), (2000, Sort::Push, &[5, 4])] {
        assert_eq!(triggers.step(&full, said(1, sort, bytes), at * MS), Some([0, effect(sort, bytes).word()]));
        assert_eq!(triggers.step(&full, NOTHING, (at + 8) * MS), Some([0, stop]));
    }
    for elsewhere in [Place::Foot, Place::Aboard, Place::Unknown] {
        assert_eq!(settled(&at(elsewhere), NOTHING), [0, 0], "{elsewhere:?}");
    }
    // Perhaps on foot by now: then R2 is a weapon's.
    assert_eq!(settled(&Seen { leaves: true, ..car }, NOTHING), [0, 0]);
}

/// The title has the lightest pressure on all of the way of both triggers in a car that stands. That would be there all the
/// time, so it is left out, however the title says it. Anything more than that is what happens.
#[test]
fn a_car_that_stands_leaves_both_triggers_free() {
    let car = Seen { pulled: [0.5, 0.0], resist: [1.0; 2], ..at(Place::Wheel) };
    for idle in [effect(Sort::PushZones, &[1; 10]), effect(Sort::Push, &[0, 1])] {
        assert_eq!(settled(&car, [Some(idle); 2]), [0, 0]);
        // With the gas pulled it is as if the title said nothing.
        assert_eq!(settled(&at(Place::Wheel), [Some(idle); 2]), settled(&at(Place::Wheel), NOTHING));
    }
    for bytes in [[1, 1, 1, 1, 3, 1, 1, 1, 1, 1], [0, 1, 1, 1, 1, 1, 1, 1, 1, 1], [2; 10], [0, 0, 0, 0, 1, 1, 4, 0, 0, 0]] {
        let [left, right] = settled(&car, said(0, Sort::PushZones, &bytes));
        assert_eq!((hardest(left), right), (*bytes.iter().max().unwrap(), 0), "{bytes:?}");
    }
}

/// Everything that ends an effect does so in the poll that finds it, and after a pause it is there again.
#[test]
fn no_trigger_stays_hard() {
    let car = at(Place::Wheel);
    let brake = said(0, Sort::PushZones, &[8; 10]);
    let begun = || {
        let mut triggers = Triggers::default();
        assert!(triggers.step(&car, brake, 100 * MS).unwrap().iter().all(|&w| w != 0));
        triggers
    };
    for (what, seen) in [
        ("the menu, or the controller is gone", Seen { there: false, ..car }),
        ("a pause or the map", Seen { menu: true, ..car }),
        ("no trigger is one of the title's any more", Seen { is: [None; 2], ..car }),
        ("switched off", Seen { resist: [0.0; 2], buzz: 0.0, ..car }),
    ] {
        let mut triggers = begun();
        assert_eq!(triggers.step(&seen, brake, 101 * MS), Some([0, 0]), "{what}");
        assert_eq!(triggers.step(&seen, brake, 9000 * MS), None, "{what}");
        assert!(triggers.step(&car, brake, 9001 * MS).unwrap()[0] != 0, "{what}");
        // What was over in the meantime does not come back.
        assert_eq!(triggers.step(&Seen { pulled: [1.0, 0.0], ..car }, NOTHING, 9002 * MS), Some([0, 0]), "{what}");
    }
    assert_eq!(begun().step(&Seen { leaves: true, ..car }, NOTHING, 101 * MS), Some([0, 0]));
}

/// The title says a thing once, so whoever listens has to do so all the time, whether anybody wants it now or not.
#[test]
fn the_end_of_an_effect_is_heard_with_a_menu_open() {
    let _alone = lock(&TITLE);
    let foot = at(Place::Foot);
    let word = |seen: &Seen, triggers: &mut Triggers, now: u64| {
        triggers.poll(seen, now * MS);
        triggers.told
    };
    let mut triggers = Triggers::default();
    title_says(true, Ok(Sort::Point), &[4, 6, 5]);
    title_says(false, Ok(Sort::Push), &[4, 2]);
    assert!(word(&foot, &mut triggers, 100).iter().all(|&w| w != 0));
    let menu = Seen { there: false, ..foot };
    assert_eq!(word(&menu, &mut triggers, 200), [0, 0]);
    title_says(true, Ok(Sort::Off), &[]);
    // A kind that nobody knows is in place of the one before it as well.
    title_says(false, Err(99), &[]);
    assert_eq!(word(&menu, &mut triggers, 300), [0, 0]);
    assert_eq!(word(&foot, &mut triggers, 400), [0, 0]);
}

#[test]
fn the_sliders_are_the_strength_and_zero_is_off() {
    let right = |resist: f32, title: u8| hardest(settled(&Seen { resist: [0.0, resist], ..at(Place::Foot) }, said(1, Sort::Push, &[1, title]))[1]);
    let table = [0.0, 0.2, 0.5, 1.0].map(|share| std::array::from_fn(|i| right(share, i as u8 + 1)));
    assert_eq!(table, [[0; 8], [1, 1, 1, 1, 1, 1, 1, 2], [1, 1, 2, 2, 3, 3, 4, 4], [1, 2, 3, 4, 5, 6, 7, 8]]);
    // Vibration has a slider of its own, and each trigger one for its resistance.
    let shot = said(1, Sort::Buzz, &[0, 8, 40]);
    assert_ne!(settled(&Seen { resist: [0.0; 2], ..at(Place::Foot) }, shot)[1], 0);
    assert_eq!(settled(&Seen { buzz: 0.0, ..at(Place::Foot) }, shot), [0, 0]);
    assert_eq!(settled(&Seen { resist: [1.0, 0.0], ..at(Place::Wheel) }, NOTHING), [0, 0]);
}

#[test]
fn each_strength_as_it_comes_has_a_number_of_its_own() {
    let text = "{\n \"resist\": 7,\n \"buzz\": 100\n}\n";
    assert_eq!((share_in(text, "\"resist\":"), share_in(text, "\"buzz\":")), (0.07, 1.0));
    assert!(std::panic::catch_unwind(|| share_in("{\"resist\": 101}", "\"resist\":")).is_err());
}

/// How strong the triggers are as they come is one number in a file, and with it what the title says weakly, more strongly
/// and as strongly as it can must stay apart. The stop on the way of the gas is not the title's: it is gentle whatever
/// that number and the slider are.
#[test]
fn the_strength_as_it_comes_keeps_the_titles_apart_and_the_stop_gentle() {
    let felt = [2, 5, 8].map(|title| hardest(settled(&at(Place::Foot), said(1, Sort::Push, &[1, title]))[1]));
    assert!(felt.windows(2).all(|w| w[0] < w[1]), "with {RESIST} the title's 2, 5 and 8 feel like {felt:?}");
    let stop = |share: f32| Effect::stop(share).map_or(0, Effect::hardest);
    assert_eq!((stop(0.0), stop(RESIST), stop(1.0)), (0, 2, 2));
    assert_eq!((stop(RESIST / 10.0), stop(RESIST / 2.0)), (1, 1));
}

/// With the triggers changed over the stop is where the gas is, and with the gas on a button there is none.
#[test]
fn an_effect_goes_where_its_button_is() {
    let changed = Seen { is: [Some(1), Some(0)], ..at(Place::Wheel) };
    let [left, right] = settled(&changed, said(0, Sort::PushZones, &[8; 10]));
    assert_eq!(Some(left), Effect::stop(RESIST).map(Effect::word));
    assert_eq!(Effect::from_word(right), effect(Sort::PushZones, &[8; 10]).at(RESIST));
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
    assert_eq!(effect(Sort::Point, &[3, 6, 8]).word(), 0x8631);
    assert_eq!(effect(Sort::Push, &[8, 5]).word(), 0x55_0000_0000 << 24 | 4);
    assert_eq!(effect(Sort::BuzzZones, &[0x21, 1, 2, 3, 4, 5, 6, 7, 8, 0, 1]).word(), 0x10_8765_4321 << 24 | 0x21_0005);
    // Behind the end of a slope it stays as it is there.
    assert_eq!(effect(Sort::Slope, &[2, 6, 0, 8]), Effect::Push([0, 0, 0, 2, 4, 6, 8, 8, 8, 8]));
    assert_eq!(effect(Sort::Slope, &[0, 4, 8, 4]), Effect::Push([8, 7, 6, 5, 4, 4, 4, 4, 4, 4]));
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
    assert_eq!(trace.title(1, Ok(Sort::Push), &[2, 4], 10 * MS).unwrap(), "the title says R2 Push [2, 4]; Foot, pulled 0.50 0.50");
    for update in 1..=10 {
        assert_eq!(trace.title(1, Ok(Sort::Push), &[2, 4], (10 + 33 * update) * MS), None);
    }
    let line = trace.title(1, Ok(Sort::Off), &[], 373 * MS).unwrap();
    assert_eq!(line, "the title says R2 Off [], after Push 11 times in 330 ms and 33 ms of nothing; Foot, pulled 0.50 0.50");
    // One that nobody knows is said by its number, and only once, too.
    let line = trace.title(0, Err(6), &[], 400 * MS).unwrap();
    assert_eq!((line.as_str(), trace.title(0, Err(6), &[], 433 * MS)), ("the title says L2 a kind 6 []; Foot, pulled 0.50 0.50", None));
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
    let _alone = lock(&TITLE);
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
    assert_eq!(told(true), ([0, Effect::stop(RESIST).unwrap().word()], true));
}
