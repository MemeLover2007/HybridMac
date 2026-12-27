//! F7, and on a pad both shoulders with the d-pad down, switch first person
//! (`crate::first_person`) on and off.

use super::{DOWN, KeyState, LEFT_SHOULDER, PADS, PadState, RIGHT_SHOULDER};

const F7: u8 = 0x76;
const CHORD: u32 = LEFT_SHOULDER | RIGHT_SHOULDER | DOWN;

#[derive(Default)]
pub(super) struct ViewKeys {
    key: bool,
    /// Per pad: the d-pad's down belongs to the chord until it is let go, so the title does not see it.
    down: [bool; PADS],
}

impl ViewKeys {
    /// How often it is switched by this poll. `menu`: the settings menu has the input, and what is held on from it
    /// switches nothing afterwards.
    pub(super) fn filter(&mut self, menu: bool, pads: &mut [Option<PadState>; PADS], keys: &[KeyState]) -> usize {
        let key = keys.iter().any(|k| k.virtual_key == F7);
        let mut switched = usize::from(key && !self.key && !menu);
        self.key = key;
        for (pad, down) in pads.iter_mut().zip(&mut self.down) {
            let Some(pad) = pad.as_mut().filter(|p| p.buttons & DOWN != 0) else {
                *down = false;
                continue;
            };
            if pad.buttons & CHORD == CHORD && !*down {
                *down = true;
                switched += usize::from(!menu);
            }
            if *down {
                pad.buttons &= !DOWN;
            }
        }
        switched
    }
}

#[cfg(test)]
mod tests {
    use super::super::A;
    use super::*;

    fn pad(buttons: u32) -> Option<PadState> {
        Some(PadState { buttons, ..PadState::default() })
    }

    #[test]
    fn a_key_held_switches_once() {
        let (mut view, mut pads) = (ViewKeys::default(), [None; PADS]);
        let f7 = [KeyState { virtual_key: F7, ..Default::default() }];
        let polls: [(bool, &[KeyState]); 7] = [(false, &f7), (false, &f7), (false, &[]), (false, &f7), (false, &[]), (true, &f7), (false, &f7)];
        assert_eq!(polls.map(|(menu, keys)| view.filter(menu, &mut pads, keys)), [1, 0, 0, 1, 0, 0, 0]);
    }

    #[test]
    fn the_chord_switches_once_and_keeps_its_down_from_the_title() {
        let mut view = ViewKeys::default();
        let both = LEFT_SHOULDER | RIGHT_SHOULDER;
        // Down first or shoulders first, whatever else is held; down alone stays the title's.
        for (held, switched, seen) in [
            (DOWN, 0, DOWN),
            (0, 0, 0),
            (both, 0, both),
            (CHORD | A, 1, both | A),
            (CHORD, 0, both),
            // The shoulders go first: the rest of the press is not the title's.
            (DOWN, 0, 0),
            (CHORD, 0, both),
            (both, 0, both),
            (CHORD, 1, both),
            (0, 0, 0),
            (DOWN | LEFT_SHOULDER, 0, DOWN | LEFT_SHOULDER),
        ] {
            let mut pads = [None; PADS];
            pads[1] = pad(held);
            assert_eq!(view.filter(false, &mut pads, &[]), switched, "{held:#x}");
            assert_eq!(pads[1].unwrap().buttons, seen, "{held:#x}");
            assert!(pads[0].is_none());
        }
    }
}
