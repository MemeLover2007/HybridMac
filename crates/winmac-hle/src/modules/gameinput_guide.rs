// SPDX-License-Identifier: GPL-3.0-or-later
//! Optional button legend. Only observe the original host slots, what of them was used last, and the current layout.
//! The emulated single player does not identify a device; what a script presses is as good as pressed.

use super::bindings::Bindings;
use super::{KeyState, LastUsed, PadKind, pc_keymap_enabled};
use std::sync::Arc;
use winmac_gpu::live::{self, Live};

#[derive(Default)]
pub(super) struct Guide {
    keyboard_only: bool,
    pc: bool,
    hidden: bool,
    /// The controller has a button of the legend somewhere else (`super::padmap`): better none than a wrong one.
    pub(super) moved: bool,
    f9: bool,
    last: u32,
    /// The bindings and the layout that the bridge has the keys of; none: those that come with it.
    own: Option<(Arc<Bindings>, u32)>,
}

impl Guide {
    pub(super) fn from_env() -> Option<Self> {
        (std::env::var("WINMAC_INPUT_GUIDE").as_deref() == Ok("1")).then(|| Self {
            keyboard_only: std::env::var("WINMAC_HOST_PADS").as_deref() == Ok("0"),
            pc: pc_keymap_enabled(),
            ..Self::default()
        })
    }

    pub(super) fn shortcut(&mut self, keys: &[KeyState], scripted: &[u8], menu: bool) {
        const F9: u8 = 0x78;
        let down = keys.iter().any(|k| k.virtual_key == F9) && !scripted.contains(&F9);
        if down && !self.f9 && !menu {
            self.hidden = !self.hidden;
        }
        self.f9 = down;
    }

    // Option 5 of the Metal bridge. The bridge knows whether the actual pad is a DualSense.
    fn change(&mut self, pad: bool, menu: bool, classic: bool, driving: bool) -> Option<u32> {
        let next = if self.hidden || menu {
            0
        } else if pad && !self.keyboard_only {
            u32::from(!self.moved)
        } else if self.pc {
            2 + 2 * u32::from(classic) + u32::from(driving)
        } else {
            0
        };
        (next != self.last).then(|| {
            self.last = next;
            next
        })
    }

    /// What is to be written on the keys of layout `last` with `bindings`, when it is something else than before: `None` in
    /// it are the keys that the bridge has itself.
    fn keys(&mut self, bindings: &Arc<Bindings>, words: impl FnOnce(bool) -> String) -> Option<Option<String>> {
        if self.last < 2 {
            return None;
        }
        let next = bindings.own().then(|| (bindings.clone(), self.last));
        let same = match (&self.own, &next) {
            (Some(was), Some(next)) => Arc::ptr_eq(&was.0, &next.0) && was.1 == next.1,
            (None, None) => true,
            _ => false,
        };
        if same {
            return None;
        }
        self.own = next;
        Some(self.own.is_some().then(|| words(self.last & 1 != 0)))
    }

    /// `pad`: a controller is there. `used`: what was used last, and what kind of controller it is or would be, as the title's
    /// hints have it.
    pub(super) fn send(&mut self, pad: bool, used: (Option<LastUsed>, Option<PadKind>), menu: bool, driving: bool, bindings: &Arc<Bindings>) {
        let pad = pad && !self.keyboard_only && !(self.pc && used.0 == Some(LastUsed::Keys));
        // These have the title's own signs or none that the legend knows, also with a DualSense beside them.
        let other = pad && matches!(used.1, Some(PadKind::Xbox | PadKind::Nintendo));
        let change = self.change(pad, menu || other, super::controls::classic_scheme(), driving);
        if let Some(keys) = self.keys(bindings, |car| super::with_labels(bindings, |own| own.for_guide(car))) {
            live::guide_keys(keys);
        }
        if let Some(value) = change {
            live::ask(Live::InputGuide, Some(value));
        }
    }

    /// What the bridge was asked for last.
    #[cfg(test)]
    pub(super) fn asked(&self) -> u32 {
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{A, B, X, Y, LEFT_SHOULDER, RIGHT_SHOULDER, Keymap, fallback_with};

    #[test]
    fn presentation_changes_only_at_boundaries() {
        let mut g = Guide { pc: true, ..Guide::default() };
        assert_eq!(g.change(false, false, false, false), Some(2));
        for _ in 0..100_000 {
            assert_eq!(g.change(false, false, false, false), None);
        }
        assert_eq!(g.change(true, false, false, false), Some(1));
        assert_eq!(g.change(true, false, true, true), None);
        assert_eq!(g.change(true, true, true, true), Some(0));
        assert_eq!(g.change(true, false, true, true), Some(1));
        assert_eq!(g.change(false, false, true, true), Some(5));
        assert_eq!(g.change(false, false, true, false), Some(4));
        assert_eq!(g.change(false, false, false, true), Some(3));
        g.moved = true;
        assert_eq!(g.change(true, false, false, true), Some(0));
        assert_eq!(g.change(false, false, false, true), Some(3));
        g.keyboard_only = true;
        assert_eq!(g.change(true, false, false, true), None);
        assert_eq!(g.change(true, false, false, false), Some(2));
        g.pc = false;
        assert_eq!(g.change(true, false, false, false), Some(0));
    }

    /// The bridge gets words for the keys only for a player's own, once for each layout, and none again when they are gone.
    #[test]
    fn the_bridge_gets_a_players_own_keys_and_nobody_elses() {
        let mut g = Guide { pc: true, ..Guide::default() };
        let (none, own) = (Arc::default(), Arc::new(Bindings::parse("foot.jump=X").0));
        let mut keys = |driving, menu, bindings| {
            g.change(false, menu, false, driving);
            g.keys(bindings, |car| format!("{car}"))
        };
        assert_eq!([keys(false, false, &none), keys(true, false, &none), keys(false, false, &none)], [None, None, None]);
        assert_eq!([keys(false, false, &own), keys(false, false, &own)], [Some(Some("false".into())), None]);
        assert_eq!([keys(true, false, &own), keys(true, true, &own), keys(false, true, &own)], [Some(Some("true".into())), None, None]);
        assert_eq!([keys(false, false, &own), keys(false, false, &none), keys(true, false, &none)], [Some(Some("false".into())), Some(None), None]);
    }

    /// Like the title's hints: with a controller that lies there and keys in use it names the keys.
    #[test]
    fn it_goes_by_what_was_used_last() {
        use {LastUsed::{Keys, Pad}, PadKind::{DualSense, DualShock4, Nintendo, Other, Xbox}};
        let keys = Arc::default();
        for (pad, used, kind, pc, layout) in [
            // Nothing was used yet: the controller that is there, else the keyboard.
            (true, None, Some(DualSense), true, 1),
            (false, None, None, true, 2),
            (true, Some(Keys), Some(DualSense), true, 2),
            (true, Some(Pad), Some(DualSense), true, 1),
            (true, Some(Pad), Some(DualShock4), true, 1),
            // It has gone: nobody can use it.
            (false, Some(Pad), None, true, 2),
            // An Xbox controller in use and a DualSense beside it: nothing, and with keys in use they are named.
            (true, Some(Pad), Some(Xbox), true, 0),
            (true, Some(Pad), Some(Nintendo), true, 0),
            (true, Some(Keys), Some(Xbox), true, 2),
            // Nobody knows what it is: the bridge looks for a DualSense.
            (true, Some(Pad), Some(Other), true, 1),
            (true, Some(Pad), None, true, 1),
            // Without the PC layout there are no keys to name.
            (true, Some(Keys), Some(DualSense), false, 1),
        ] {
            let mut g = Guide { pc, ..Guide::default() };
            g.send(pad, (used, kind), false, false, &keys);
            assert_eq!(g.last, layout, "{pad} {used:?} {kind:?} {pc}");
            g.send(pad, (used, kind), true, false, &keys);
            assert_eq!(g.last, 0, "the menu is open");
            let mut g = Guide { pc: true, keyboard_only: true, ..Guide::default() };
            g.send(pad, (used, kind), false, true, &keys);
            assert_eq!(g.last, 3, "keyboard only: {pad} {used:?} {kind:?}");
        }
    }

    #[test]
    fn f9_is_edge_triggered_and_ignores_scripts_and_the_menu() {
        let mut g = Guide { pc: true, ..Guide::default() };
        let key = [KeyState { virtual_key: 0x78, ..Default::default() }];
        g.shortcut(&key, &[0x78], false);
        assert!(!g.hidden);
        g.shortcut(&key, &[], true);
        g.shortcut(&key, &[], false);
        assert!(!g.hidden);
        g.shortcut(&[], &[], false);
        g.shortcut(&key, &[], false);
        g.shortcut(&key, &[], false);
        assert!(g.hidden);
        assert_eq!(g.change(true, false, false, false), None);
        g.shortcut(&[], &[], false);
        g.shortcut(&key, &[], false);
        assert_eq!(g.change(true, false, false, false), Some(1));
    }

    #[test]
    fn legend_keys_really_send_the_displayed_buttons() {
        for (classic, driving, labels) in [
            (false, false, [0x20, b'C', b'R', b'F', 9, b'Q', b'U', b'O']),
            (false, true,  [0x20, b'C', b'R', b'F', 9, b'Q', b'S', b'W']),
            (true,  false, [0xa0, b'R', 0x20, b'F', 9, b'Q', b'U', b'O']),
            (true,  true,  [0x20, b'R', b'C', b'F', 9, b'Q', b'S', b'W']),
        ] {
            let press = |key| fallback_with(&[KeyState { virtual_key: key, ..Default::default() }],
                                             Keymap::Pc { classic, driving });
            for (index, expected) in [A, B, X, Y, LEFT_SHOULDER, RIGHT_SHOULDER].into_iter().enumerate() {
                assert_eq!(press(labels[index]).buttons, expected);
            }
            assert_eq!(press(labels[6]).left_trigger, 1.0);
            assert_eq!(press(labels[7]).right_trigger, 1.0);
        }
    }
}
