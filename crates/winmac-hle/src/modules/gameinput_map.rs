//! mac: the mouse on the title's map (`WINMAC_MAP_MOUSE`, on unless it is 0): it moves the crosshair as the left stick does, its
//! left button is A, which sets a destination, and the wheel zooms, with the triggers (`1`) or with the right stick (`stick`).
//!
//! Whether the map is open says the same table of the title profile that says who sits at the wheel (`crate::seat::map_open`).
//! Without it nothing the title gives away does, but the draws of its frames do, and only somebody who has set the switch goes
//! by them. In two runs the world had about 6000, the map
//! 870, the pause menu 80 and loading 10, and the settings as many as the world, which goes on behind them. In play the world
//! went down to 1200. So the map is what comes, after a button that leads to it, with more draws than a menu and clearly fewer
//! than the world. Where that does not hold the mouse stays what it was.

use super::{A, LEFT_SHOULDER, PadState, RIGHT_SHOULDER};
use std::sync::OnceLock;

/// What the wheel moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Zoom {
    Triggers,
    Stick,
}

/// How the mouse plays on the map: what its wheel moves, and whether the draws of the frames may say that the map is there.
type Mode = (Zoom, bool);

fn mode_of(value: Option<&str>) -> Option<Mode> {
    match value.map_or("", str::trim) {
        "" => Some((Zoom::Triggers, false)),
        "0" => None,
        "stick" => Some((Zoom::Stick, true)),
        _ => Some((Zoom::Triggers, true)),
    }
}

/// `WINMAC_MAP_MOUSE`, where `open` is what this run can see of the map.
pub(super) fn mode(open: Option<bool>) -> Option<Zoom> {
    static MODE: OnceLock<Option<Mode>> = OnceLock::new();
    let mode = *MODE.get_or_init(|| mode_of(std::env::var("WINMAC_MAP_MOUSE").ok().as_deref()));
    mode.filter(|&(_, guesses)| guesses || open.is_some()).map(|(zoom, _)| zoom)
}

/// A frame of the pause menu or of loading has fewer draws than the first, one of the world no fewer than the second.
const MENU_DRAWS: u64 = 200;
const WORLD_DRAWS: u64 = 1000;
/// Frames in a row until the map counts as there and as gone, until what comes may be another part of the world with fewer
/// draws, and until the world counts as never left.
const OPEN: u32 = 5;
const GONE: u32 = 10;
const ELSEWHERE: u32 = 30;
const STAYED: u32 = 90;
/// Microseconds a notch of the wheel zooms.
const NOTCH: u64 = 120_000;

#[derive(Default)]
pub(super) struct MapMouse {
    /// A button that leads to the map is down on the pad, and was at the last look.
    pub(super) asks: bool,
    held: bool,
    /// From so many draws on a frame is the world's. 0: nobody has asked for the map.
    world: u64,
    /// The last frame looked at, and frames in a row that were a menu's, the map's, the world's.
    frame: u64,
    row: [u32; 3],
    there: bool,
    /// The left button is down since before the map was there: that was a shot and is no destination.
    shot: bool,
    /// Until when the wheel zooms, and whether in.
    zoom: (u64, bool),
}

impl MapMouse {
    /// Whether the title shows its map: `open`, where this run can see it, else by the frames so far and the draws of the
    /// last one (`winmac_gpu::queue::last_presented`).
    pub(super) fn step(&mut self, open: Option<bool>, last: (u64, u64)) -> bool {
        let was = self.there;
        let there = self.look(open, last);
        self.shot |= there && !was;
        there
    }

    fn look(&mut self, open: Option<bool>, (frame, draws): (u64, u64)) -> bool {
        if let Some(open) = open {
            if std::mem::replace(&mut self.there, open) != open {
                tracing::info!(there = open, draws, "WINMAC_MAP_MOUSE: the title's map");
            }
            return open;
        }
        let pressed = !std::mem::replace(&mut self.held, self.asks) && self.asks;
        if pressed && self.world == 0 && draws >= WORLD_DRAWS {
            (self.world, self.row) = ((draws * 2 / 3).max(WORLD_DRAWS), [0; 3]);
        }
        if std::mem::replace(&mut self.frame, frame) == frame || self.world == 0 {
            return self.there;
        }
        let is = if draws < MENU_DRAWS { 0 } else if draws < self.world { 1 } else { 2 };
        self.row = std::array::from_fn(|n| if n == is { self.row[n] + 1 } else { 0 });
        let [menu, map, world] = self.row;
        let was = self.there;
        self.there = map >= OPEN || was && menu.max(world) < GONE;
        if menu >= ELSEWHERE {
            self.world = WORLD_DRAWS;
        }
        if world >= if was { GONE } else { STAYED } {
            self.world = 0;
        }
        if self.there != was {
            tracing::info!(there = self.there, draws, "WINMAC_MAP_MOUSE: the title's map, by the draws of its frames");
        }
        self.there
    }

    /// What the mouse is on the map.
    pub(super) fn pad(&mut self, mouse: PadState, zoom: Zoom, now: u64) -> PadState {
        let wheel = mouse.buttons & (LEFT_SHOULDER | RIGHT_SHOULDER);
        if wheel != 0 {
            self.zoom = (now + NOTCH, wheel & RIGHT_SHOULDER != 0);
        }
        self.shot &= mouse.right_trigger > 0.0;
        let mut pad = PadState {
            buttons: mouse.buttons & !wheel | if mouse.right_trigger > 0.0 && !self.shot { A } else { 0 },
            left_trigger: mouse.left_trigger,
            left_x: mouse.right_x,
            left_y: mouse.right_y,
            ..PadState::default()
        };
        if now < self.zoom.0 {
            match (zoom, self.zoom.1) {
                (Zoom::Triggers, true) => pad.right_trigger = 1.0,
                (Zoom::Triggers, false) => pad.left_trigger = 1.0,
                (Zoom::Stick, closer) => pad.right_y = if closer { 1.0 } else { -1.0 },
            }
        }
        pad
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Title {
        map: MapMouse,
        frame: u64,
    }

    impl Title {
        /// `n` frames of `draws` each, polled four times a frame: whether the map was there at the end of each.
        fn shows(&mut self, n: usize, draws: u64) -> Vec<bool> {
            let mut frame = |_| {
                self.frame += 1;
                (0..4).map(|_| self.map.step(None, (self.frame, draws))).last().unwrap()
            };
            (0..n).map(&mut frame).collect()
        }

        /// V, held for two polls.
        fn key(&mut self, draws: u64) {
            for asks in [true, true, false] {
                self.map.asks = asks;
                self.map.step(None, (self.frame, draws));
            }
        }
    }

    fn title() -> Title {
        let mut title = Title { map: MapMouse::default(), frame: 0 };
        assert!(!title.shows(100, 6000).contains(&true));
        title
    }

    #[test]
    fn the_map_is_there_from_its_key_until_the_world_is_back() {
        let mut t = title();
        // Few draws that nobody asked the map for.
        assert!(!t.shows(100, 870).contains(&true));
        t.key(870);
        assert!(!t.shows(100, 870).contains(&true));
        t.shows(1, 6000);
        t.key(6000);
        assert!(!t.shows(30, 6000).contains(&true));
        assert_eq!(t.shows(6, 1900), [false, false, false, false, true, true]);
        // Any number of draws below the world's, and a slow or an empty frame between them.
        for draws in [870, 2900, 5, 700, 6100, 870] {
            assert!(!t.shows(if draws < 200 || draws > 3000 { 9 } else { 200 }, draws).contains(&false), "{draws}");
        }
        assert_eq!(t.shows(12, 6000), [[true; 9].as_slice(), &[false; 3]].concat());
        assert!(!t.shows(100, 870).contains(&true));
    }

    /// Where the title shows it, no number of draws and no key counts.
    #[test]
    fn the_title_itself_knows_best() {
        let mut map = MapMouse::default();
        for (frame, open) in [false, true, true, false].into_iter().enumerate() {
            assert_eq!(map.step(Some(open), (frame as u64, 6000)), open);
        }
    }

    #[test]
    fn a_room_has_few_draws_too() {
        let mut t = title();
        t.shows(100, 1400);
        t.key(1400);
        assert!(!t.shows(30, 1400).contains(&true));
        assert!(t.shows(10, 870)[9]);
        assert!(!t.shows(10, 1400)[9]);
    }

    #[test]
    fn the_map_out_of_the_pause_menu_and_the_settings() {
        let mut t = title();
        t.key(6000);
        assert!(!t.shows(100, 80).contains(&true));
        // After the menu the world may be one with fewer draws, so the map has to show fewer than any.
        assert!(!t.shows(20, 1300).contains(&true));
        let mut t = title();
        t.key(6000);
        t.shows(100, 80);
        assert!(t.shows(10, 870)[9]);
        assert!(!t.shows(100, 80)[99]);
        assert!(t.shows(10, 870)[9]);
        t.shows(100, 80);
        // The settings have the world behind them: after a while nothing is the map any more.
        t.shows(100, 6000);
        assert!(!t.shows(100, 870).contains(&true));
    }

    #[test]
    fn a_place_with_fewer_draws_after_loading_is_no_map() {
        let mut t = title();
        t.key(6000);
        assert!(t.shows(50, 870)[49]);
        assert!(!t.shows(60, 10)[59]);
        assert!(!t.shows(100, 1500).contains(&true));
    }

    #[test]
    fn the_mouse_moves_the_crosshair_clicks_and_zooms() {
        let mut map = MapMouse::default();
        let mouse = PadState { buttons: RIGHT_SHOULDER, right_trigger: 1.0, right_x: 0.5, right_y: -0.25, ..PadState::default() };
        for (zoom, right_trigger, right_y) in [(Zoom::Triggers, 1.0, 0.0), (Zoom::Stick, 0.0, 1.0)] {
            let pad = PadState { buttons: A, left_x: 0.5, left_y: -0.25, right_trigger, right_y, ..PadState::default() };
            assert_eq!(map.pad(mouse, zoom, 1_000_000), pad);
            // A notch ends, and the right button stays what it is.
            let right = PadState { left_trigger: 1.0, ..PadState::default() };
            assert_eq!(map.pad(right, zoom, 1_000_000 + NOTCH), right);
        }
        let out = PadState { buttons: LEFT_SHOULDER, ..PadState::default() };
        assert_eq!(map.pad(out, Zoom::Triggers, 5_000_000), PadState { left_trigger: 1.0, ..PadState::default() });
    }

    /// Whoever opens the map with the left button down has shot, and sets no destination with it.
    #[test]
    fn a_button_from_before_the_map_is_no_click_on_it() {
        let mut map = MapMouse::default();
        let (up, down) = (PadState::default(), PadState { right_trigger: 1.0, ..PadState::default() });
        for (n, (mouse, clicks)) in [(down, false), (down, false), (up, false), (down, true), (down, true)].into_iter().enumerate() {
            assert!(map.step(Some(true), (n as u64, 6000)));
            assert_eq!(map.pad(mouse, Zoom::Triggers, 1_000_000).buttons == A, clicks, "{n}");
        }
        assert!(!map.step(Some(false), (9, 6000)));
        assert!(map.step(Some(true), (10, 6000)));
        assert_eq!(map.pad(up, Zoom::Triggers, 1_000_000).buttons, 0);
        assert_eq!(map.pad(down, Zoom::Triggers, 1_000_000).buttons, A);
    }

    #[test]
    fn it_is_on_and_guesses_only_when_asked_for() {
        let is = [Some((Zoom::Triggers, false)), Some((Zoom::Triggers, false)), None, Some((Zoom::Triggers, true)), Some((Zoom::Stick, true))];
        assert_eq!([None, Some(""), Some("0"), Some("1"), Some(" stick ")].map(mode_of), is);
        // Not set, as in the tests: where this run cannot see the map, the mouse stays the camera.
        assert_eq!([mode(None), mode(Some(false)), mode(Some(true))], [None, Some(Zoom::Triggers), Some(Zoom::Triggers)]);
    }
}
