//! mac: the way of the mouse is the angle of the camera (`WINMAC_MOUSE_CURVE`, on unless it is 0).
//!
//! The title knows a stick and no mouse: how far the stick is pushed says how fast its camera turns, and not evenly. Near
//! the middle it hardly turns at all, and all the way out it is quick. So a hand that moved slowly moved nothing, and one
//! a little faster sent the camera away. I measured how fast it turns at ten places of the stick (on foot, with the title's
//! own settings as they come), and here is the way back: from the speed that the hand asks for to the place of the stick
//! that gives it. What a point of the mouse turns is then the same however fast the hand goes.
//!
//! The title turns no faster than that. A hand that is quicker has the rest coming for a moment ([`Turn`]).
//!
//! On the title's map the mouse moves the crosshair (`gameinput_map.rs`). How fast the map goes by under it I measured too,
//! and there the way of the mouse is the way over the picture ([`MAP`]).
//!
//! `WINMAC_MOUSE_CURVE=0` is the stick as it was before, and so is a `WINMAC_MOUSE_DEADZONE` of one's own, which has no
//! meaning here.

#[cfg(any(windows, test))]
use super::{MouseSpeed, controls};
use super::{FALLBACK, Place, State, Value};
use std::sync::OnceLock;

/// What the camera turns for each point that the mouse moves, in degrees, at a speed of 1x. At 500 points a second that is
/// as fast as before.
#[cfg(any(windows, test))]
const DEGREES_A_POINT: f64 = 0.10;
/// Up and down the camera is slower than to the side, by this share.
#[cfg(any(windows, test))]
const UPRIGHT: f64 = 0.6;

/// What the stick moves, as measured.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moves {
    /// Up to so far from the middle the stick does nothing,
    rest: f64,
    /// all the way out it moves so much in a second,
    fastest: f64,
    /// and in between it goes with this power of the way.
    bend: i32,
    /// So many seconds after the hand it stands still, however quick that was: this, and a poll.
    latest: f64,
}

/// The title's camera, in degrees to the side.
#[cfg(any(windows, test))]
const CAMERA: Moves = Moves { rest: 0.22, fastest: 140.0, bend: 3, latest: 0.24 };
/// The title's map under its crosshair, in widths of the picture. It is slow, so the rest of a quick hand has longer.
#[cfg(any(windows, test))]
const MAP: Moves = Moves { rest: 0.206, fastest: 0.465, bend: 1, latest: 0.5 };
/// On the map a point of the mouse is about a point of a Mac's screen, as for the pointer. Up and down the map lies back
/// and goes by slower, by this share.
#[cfg(any(windows, test))]
const MAP_GAIN: Gain = [1.0 / 1800.0, 1.0 / 1800.0 / MAP_UPRIGHT];
#[cfg(any(windows, test))]
const MAP_UPRIGHT: f64 = 0.7;
/// Up to so many points back are a hand that trembles as it stops, and not one that turns round.
#[cfg(any(windows, test))]
const TREMBLE: f64 = 3.0;

fn on_says(curve: Option<&str>, deadzone: Option<&str>) -> bool {
    !curve.is_some_and(|v| matches!(v.trim(), "0" | "off" | "false")) && deadzone.is_none_or(|v| v.trim().is_empty())
}

/// `WINMAC_MOUSE_CURVE`
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let [curve, deadzone] = ["WINMAC_MOUSE_CURVE", "WINMAC_MOUSE_DEADZONE"].map(|name| std::env::var(name).ok());
        let on = on_says(curve.as_deref(), deadzone.as_deref());
        tracing::info!(on, "mouse look: the way of the mouse is the angle of the camera (WINMAC_MOUSE_CURVE; off with a WINMAC_MOUSE_DEADZONE)");
        on
    })
}

/// What the player does as the mouse is read, by the poll before.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct At {
    /// Aims: the left trigger is held, by whatever, and the player neither sits at the wheel, where it is the brake, nor flies.
    pub(super) aims: bool,
    /// Has the title's map open, where the mouse is not the camera (`WINMAC_MAP_MOUSE`).
    pub(super) map: bool,
}

impl State {
    pub(super) fn mouse_at(&self) -> At {
        let held = matches!(self.slots[FALLBACK].history.back(), Some(r) if matches!(r.value, Value::Pad(pad) if pad.left_trigger > 0.25));
        let controls = match self.driving.seat.place() {
            Place::Wheel => true,
            Place::Aboard => self.driving.flies,
            Place::Foot | Place::Unknown => false,
        };
        let drives = self.driving.on() || controls;
        At { aims: held && !drives, map: self.on_map }
    }
}

/// How far the camera turns, or the map goes, for a point of the mouse, to the side and up and down, in the measure of
/// the way to the side: up and down the title is slower, which is made up for here.
#[cfg(any(windows, test))]
type Gain = [f64; 2];

/// A number of the player's, 1 without one.
#[cfg(any(windows, test))]
fn share(value: Option<&str>, least: f64, most: f64) -> f64 {
    value.and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite() && *v > 0.0).map_or(1.0, |v| v.clamp(least, most))
}

/// `speed`: the mouse look's, `updown` and `aim`: the shares of it up and down and while the player aims.
#[cfg(any(windows, test))]
fn gain(speed: f64, updown: f64, aim: f64, aims: bool) -> Gain {
    let side = DEGREES_A_POINT * speed * if aims { aim } else { 1.0 };
    [side, side * updown / UPRIGHT]
}

/// `WINMAC_MOUSE_UPDOWN` and `WINMAC_MOUSE_AIM`, and the settings menu's word over them.
#[cfg(any(windows, test))]
fn gain_now(speed: f64, aims: bool) -> Gain {
    static ENV: OnceLock<[f64; 2]> = OnceLock::new();
    let [updown, aim] = *ENV.get_or_init(|| {
        let share = |name, least, most| share(std::env::var(name).ok().as_deref(), least, most);
        [share("WINMAC_MOUSE_UPDOWN", 0.5, 2.0), share("WINMAC_MOUSE_AIM", 0.25, 1.5)]
    });
    gain(speed, controls::mouse_updown(updown), controls::mouse_aim(aim), aims)
}

/// The place of the stick at which that moves so much in a second (down positive, as the mouse has it).
#[cfg(any(windows, test))]
fn stick([x, y]: [f64; 2], moves: &Moves) -> (f32, f32) {
    let speed = x.hypot(y);
    if !speed.is_finite() || speed <= 0.0 {
        return (0.0, 0.0);
    }
    let far = (moves.rest + (1.0 - moves.rest) * (speed / moves.fastest).powf(1.0 / f64::from(moves.bend))).min(1.0);
    ((x / speed * far) as f32, (-y / speed * far) as f32)
}

/// The mouse on the way to the stick.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(super) struct Turn {
    pub(super) at: At,
    /// It was the map that the mouse moved at the poll before.
    map: bool,
    /// What the hand has moved and the camera could not follow yet, in points to the side and down.
    open: [f64; 2],
    /// How far the hand has gone back against it since.
    back: [f64; 2],
    /// The poll before.
    last: Option<u64>,
}

#[cfg(any(windows, test))]
impl Turn {
    /// The stick at `now`, after the mouse has moved by `motion` since the last call, for a title that reads every `frame`.
    /// `None` where the mouse goes as it did before.
    pub(super) fn step(&mut self, speed: &mut MouseSpeed, now: u64, motion: [f64; 2], frame: u64, sens: f64) -> Option<(f32, f32)> {
        if !on() {
            return None;
        }
        // What was on the way to the camera is nothing to the map, and the other way round.
        if self.map != self.at.map {
            *speed = MouseSpeed::default();
        }
        // A mouse that was away until now begins with a new speed, and with nothing open.
        if speed.polls.is_empty() {
            *self = Turn { at: self.at, map: self.at.map, ..Turn::default() };
        }
        let (gain, moves) = if self.map { (MAP_GAIN, MAP) } else { (gain_now(sens, self.at.aims), CAMERA) };
        Some(self.turn(speed, now, motion, frame, gain, &moves))
    }

    fn turn(&mut self, speed: &mut MouseSpeed, now: u64, motion: [f64; 2], frame: u64, gain: Gain, moves: &Moves) -> (f32, f32) {
        let took = self.last.map_or(8_000, |last| now.saturating_sub(last)).clamp(1_000, MouseSpeed::LONGEST);
        self.last = Some(now);
        let motion = motion.map(|d| if d.is_finite() { d } else { 0.0 });
        // A hand that turns round does not want what is still to come of the way there.
        for ((open, back), moved) in self.open.iter_mut().zip(&mut self.back).zip(motion) {
            if *open * moved < 0.0 {
                *back += moved.abs();
                if *back > TREMBLE {
                    (*open, *back) = (0.0, 0.0);
                }
            } else if moved != 0.0 {
                *back = 0.0;
            }
        }
        let due = [self.open[0] + motion[0], self.open[1] + motion[1]];
        let angle = (due[0] * gain[0]).hypot(due[1] * gain[1]);
        // What the title can do meanwhile goes on to it, and the rest waits, but not for longer than is told.
        let most = moves.fastest * took as f64 * 1e-6;
        let goes = if angle > most { most / angle } else { 1.0 };
        // `speed` takes its span out of that.
        let span = frame.clamp(MouseSpeed::SPAN, MouseSpeed::LONGEST) as f64 * 1e-6;
        let (rest, room) = (angle * (1.0 - goes), moves.fastest * (moves.latest - span));
        let stays = (1.0 - goes) * if rest > room { room / rest } else { 1.0 };
        self.open = due.map(|d| d * stays);
        let (x, y) = speed.step(now, due[0] * goes, due[1] * goes, frame);
        stick([x * gain[0], y * gain[1]], moves)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How fast the title's camera turns with the stick there, in degrees a second to the side and down. The numbers stand
    /// here once more and not by their names, for they are what was measured.
    fn camera((x, y): (f32, f32)) -> [f64; 2] {
        let (x, y) = (f64::from(x), f64::from(y));
        let far = x.hypot(y);
        if far <= 0.22 {
            return [0.0; 2];
        }
        let speed = 140.0 * ((far.min(1.0) - 0.22) / 0.78).powi(3);
        [speed * x / far, speed * -y / far * 0.6]
    }

    /// The same for the title's map, in widths of the picture. Measured to the side: 0.055, 0.115, 0.173, 0.233, 0.291 and
    /// 0.379 of them with the stick at 0.3, 0.4, 0.5, 0.6, 0.7 and 0.85, and 0.461 all the way out.
    fn map((x, y): (f32, f32)) -> [f64; 2] {
        let (x, y) = (f64::from(x), f64::from(y));
        let far = x.hypot(y);
        if far <= 0.206 {
            return [0.0; 2];
        }
        let speed = 0.465 * (far.min(1.0) - 0.206) / 0.794;
        [speed * x / far, speed * -y / far * 0.7]
    }

    #[test]
    fn the_map_goes_as_it_was_measured() {
        for (at, is) in [(0.3, 0.055), (0.4, 0.115), (0.5, 0.173), (0.6, 0.233), (0.7, 0.291), (0.85, 0.379), (1.0, 0.461)] {
            assert!((map((at, 0.0))[0] - is).abs() < 0.005, "{at}: {}", map((at, 0.0))[0]);
        }
    }

    /// Numbers that look like chance and are the same in every run: 0 to 1.
    struct Chance(u64);
    impl Chance {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as f64 / (1u64 << 31) as f64
        }
    }

    /// A title at `fps` that reads the stick once a frame and turns its camera for the length of it. The mouse is asked
    /// about every 8 ms and right before the title looks, and gives whole points. `uneven`: by what share its frames and the
    /// polls are longer or shorter than they should be.
    struct Title {
        now: u64,
        poll: u64,
        chance: Chance,
        uneven: f64,
        frame: f64,
        read: u64,
        next: u64,
        told: u64,
        speed: MouseSpeed,
        turn: Turn,
        gain: Gain,
        moves: Moves,
        does: fn((f32, f32)) -> [f64; 2],
        given: [f64; 2],
        moved: [f64; 2],
        /// What the camera has turned, and when the stick was last out of its rest.
        turned: [f64; 2],
        out: u64,
    }

    impl Title {
        fn new(fps: f64, uneven: f64, seed: u64) -> Title {
            let mut chance = Chance(seed);
            chance.next();
            let (frame, now) = (1e6 / fps, 1_000_000);
            let next = now + (chance.next() * frame) as u64;
            Title {
                now, poll: now + (seed * 8_000) / 24, chance, uneven, frame, read: now, next, told: frame as u64, speed: MouseSpeed::default(), turn: Turn::default(),
                gain: gain(1.0, 1.0, 1.0, false), moves: CAMERA, does: camera, given: [0.0; 2], moved: [0.0; 2], turned: [0.0; 2], out: 0,
            }
        }

        fn with_the_map(self) -> Title {
            Title { gain: MAP_GAIN, moves: MAP, does: map, ..self }
        }

        fn ask(&mut self) -> (f32, f32) {
            let whole = self.moved.map(f64::trunc);
            let motion = [whole[0] - self.given[0], whole[1] - self.given[1]];
            self.given = whole;
            let stick = self.turn.turn(&mut self.speed, self.now, motion, self.told, self.gain, &self.moves);
            if stick != (0.0, 0.0) {
                self.out = self.now;
            }
            stick
        }

        fn about(&mut self, long: f64) -> u64 {
            (long * (1.0 + self.uneven * (2.0 * self.chance.next() - 1.0))) as u64
        }

        /// The hand goes at `speed` points a second for `seconds`.
        fn goes(&mut self, speed: [f64; 2], seconds: f64) -> &mut Title {
            let end = self.now + (seconds * 1e6) as u64;
            while self.now < end {
                if self.poll <= self.now {
                    self.poll = self.now + self.about(8_000.0);
                }
                let to = self.poll.min(self.next).min(end);
                let took = (to - self.now) as f64 * 1e-6;
                self.now = to;
                (0..2).for_each(|i| self.moved[i] += speed[i] * took);
                let stick = self.ask();
                if to == self.next {
                    let long = (to - self.read) as f64 * 1e-6;
                    let rate = (self.does)(stick);
                    (0..2).for_each(|i| self.turned[i] += rate[i] * long);
                    (self.told, self.read) = (to - self.read, to);
                    self.next = self.read + self.about(self.frame);
                }
            }
            self
        }
    }

    const EVEN: [f64; 2] = [0.0, 0.15];
    const FPS: [f64; 5] = [10.0, 15.0, 20.0, 30.0, 60.0];

    /// What the camera turned over what the hand moved, the middle of 24 beginnings within a frame, and the furthest off.
    fn shares(fps: f64, uneven: f64, speed: [f64; 2], seconds: f64) -> [[f64; 2]; 2] {
        let all: Vec<[f64; 2]> = (0..24)
            .map(|seed| {
                let mut title = Title::new(fps, uneven, seed);
                title.goes([0.0; 2], 0.2).goes(speed, seconds).goes([0.0; 2], 0.5);
                [0, 1].map(|i| if speed[i] == 0.0 { 1.0 + title.turned[i] } else { title.turned[i] / (title.given[i] * 0.10) })
            })
            .collect();
        [0, 1].map(|i| {
            let middle = all.iter().map(|a| a[i]).sum::<f64>() / all.len() as f64;
            [middle, all.iter().map(|a| a[i]).fold(1.0, |far: f64, a| if (a - 1.0).abs() > (far - 1.0).abs() { a } else { far })]
        })
    }

    #[test]
    fn the_way_of_the_mouse_is_the_angle_of_the_camera() {
        for fps in FPS {
            for uneven in EVEN {
                for speed in [20.0f64, 50.0, 100.0, 200.0, 350.0, 500.0, 700.0, 1_300.0, 3_000.0] {
                    for (x, y) in [(1.0, 0.0), (0.0, 1.0), (0.8, 0.6), (-0.6, 0.8), (-1.0, 0.0), (0.0, -1.0)] {
                        // No faster than the camera can: up and down it is slower.
                        let there = 0.10 * speed * f64::hypot(x, y / 0.6);
                        let seconds = if speed < 100.0 { 3.0 } else if there < 130.0 { 1.0 } else { 26.0 / there };
                        for [middle, far] in shares(fps, uneven, [x * speed, y * speed], seconds) {
                            let what = format!("{speed} ({x}, {y}) at {fps} fps, uneven {uneven}: {middle}, {far}");
                            // A title may go along with the single steps of a slow hand for a while, and see more or fewer of them.
                            assert!((middle - 1.0).abs() < 0.03 && (speed < 200.0 || (far - 1.0).abs() < 0.15), "{what}");
                        }
                    }
                }
            }
        }
    }

    /// The crosshair goes over the picture as far as the pointer would over the screen, for every hand the map can follow.
    #[test]
    fn on_the_map_the_way_of_the_mouse_is_the_way_of_the_crosshair() {
        for fps in [15.0, 30.0, 60.0] {
            for uneven in EVEN {
                for speed in [20.0f64, 60.0, 200.0, 500.0] {
                    for (x, y) in [(1.0, 0.0), (0.0, 1.0), (0.8, -0.6), (-0.6, 0.8)] {
                        let seconds = if speed < 100.0 { 3.0 } else { 1.0 };
                        let all: Vec<[f64; 2]> = (0..24)
                            .map(|seed| {
                                let mut title = Title::new(fps, uneven, seed).with_the_map();
                                title.goes([0.0; 2], 0.2).goes([x * speed, y * speed], seconds).goes([0.0; 2], 0.6);
                                [0, 1].map(|i| title.turned[i] * 1800.0 - title.given[i])
                            })
                            .collect();
                        for i in [0, 1] {
                            let off = all.iter().map(|a| a[i]).sum::<f64>() / 24.0;
                            assert!(off.abs() < 0.04 * speed * seconds, "{speed} ({x}, {y}) at {fps} fps, uneven {uneven}: {off} points off");
                        }
                    }
                }
            }
        }
        // A flick: what it is too quick for comes for half a second, and then it stands.
        let mut title = Title::new(30.0, 0.0, 7).with_the_map();
        title.goes([0.0; 2], 0.2).goes([3_000.0, 0.0], 0.1);
        let stops = title.now;
        title.goes([0.0; 2], 2.0);
        assert!((title.turned[0] * 1800.0 - 300.0).abs() < 15.0, "{}", title.turned[0] * 1800.0);
        assert!(title.out - stops <= 510_000, "{}", title.out - stops);
    }

    /// Quicker than the camera: it goes as fast as it can, the rest comes after, and soon after the hand it stands still.
    #[test]
    fn the_rest_of_a_quick_hand_comes_and_ends_soon() {
        for fps in FPS {
            for speed in [[3_000.0, 0.0], [0.0, 1_800.0], [-2_400.0, 1_080.0], [20_000.0, 0.0]] {
                for seconds in [0.05, 0.1, 0.5, 2.0] {
                    let mut title = Title::new(fps, 0.0, 7);
                    title.goes([0.0; 2], 0.2).goes(speed, seconds);
                    let stops = title.now;
                    title.goes([0.0; 2], 2.0);
                    assert!(title.out > stops && title.out - stops <= 250_000, "{speed:?} for {seconds} s at {fps} fps: {} us", title.out - stops);
                    // In the measure of the way to the side: what the hand asks for, and the most that the camera can do.
                    let asks = 0.10 * speed[0].hypot(speed[1] / 0.6) * seconds;
                    let turned = title.turned[0].hypot(title.turned[1] / 0.6);
                    assert!(turned <= asks.min(140.0 * (seconds + 0.25)) * 1.01, "{speed:?} for {seconds} s at {fps} fps: {turned} of {asks}");
                    // A flick arrives, and it goes where the hand went.
                    if asks < 140.0 * (seconds + 0.14) {
                        assert!(turned > asks * 0.9, "{speed:?} for {seconds} s at {fps} fps: {turned} of {asks}");
                    }
                    assert!((title.turned[0] * speed[1] - title.turned[1] * speed[0]).abs() < 0.02 * turned * speed[0].hypot(speed[1]), "{:?}", title.turned);
                }
            }
        }
    }

    /// A stick through polls of 8 ms, after each of `steps`.
    fn sticks(steps: impl IntoIterator<Item = [f64; 2]>) -> Vec<(f32, f32)> {
        let (mut speed, mut turn) = (MouseSpeed::default(), Turn::default());
        (1..).zip(steps).map(|(n, step)| turn.turn(&mut speed, n * 8_000, step, 33_333, gain(1.0, 1.0, 1.0, false), &CAMERA)).collect()
    }

    #[test]
    fn a_hand_that_turns_round_leaves_the_rest_behind() {
        // Forty polls of 30 points: a third of a second at more than twice what the camera can. Then back.
        let quick = || std::iter::repeat_n([30.0, 0.0], 40);
        let back = |step: f64| sticks(quick().chain(std::iter::repeat_n([step, 0.0], 40)))[40..].to_vec();
        for step in [-5.0, -2.0, -1.0] {
            let turns = back(step).iter().position(|s| s.0 < 0.0).unwrap();
            assert!(turns <= 9, "{step}: only after {turns} polls");
        }
        // It trembles as it stops: two points back take nothing but themselves.
        let after = |steps: &[f64]| {
            let all = quick().chain(steps.iter().map(|&x| [x, 0.0])).chain(std::iter::repeat_n([0.0; 2], 60));
            sticks(all)[40..].iter().map(|&s| camera(s)[0] * 0.008).sum::<f64>()
        };
        let still = after(&[0.0; 6]);
        assert!(still > 20.0, "{still}");
        assert!((still - after(&[-1.0, 0.0, -1.0, 0.0, 0.0, 0.0]) - 0.2).abs() < 0.1);
        // Little steps back, one now and one later, with the way ahead between them, are no way back either.
        assert!((still - after(&[-2.0, 1.0, -2.0, 1.0, -2.0, 0.0]) - 0.4).abs() < 0.1);
        // Up and down is another matter than to the side.
        let aside = sticks(quick().chain(std::iter::repeat_n([0.0, 5.0], 10)))[45];
        assert!(aside.0 > 0.3 && aside.1 < 0.0, "{aside:?}");
    }

    #[test]
    fn a_hand_at_rest_is_a_stick_at_rest() {
        assert!(sticks(std::iter::repeat_n([0.0; 2], 200)).iter().all(|&s| s == (0.0, 0.0)));
        // After any motion there is an end, and nothing comes back.
        for step in [[1.0, 0.0], [0.0, -1.0], [7.0, 3.0], [60.0, 0.0]] {
            let all = sticks(std::iter::repeat_n(step, 25).chain(std::iter::repeat_n([0.0; 2], 100)));
            let last = all.iter().rposition(|&s| s != (0.0, 0.0)).unwrap();
            assert!((25..=25 + 31).contains(&last), "{step:?}: {last}");
            assert!(all[1..=last].iter().all(|&s| s != (0.0, 0.0)), "{step:?}: it stood still on the way");
        }
        // Nonsense moves nothing, and what comes after it does.
        for bad in [f64::NAN, f64::INFINITY] {
            let all = sticks([[bad, 0.0], [0.0, bad], [5.0, 0.0]]);
            assert!(all[..2].iter().all(|&s| s == (0.0, 0.0)) && all[2].0 > 0.2, "{all:?}");
        }
    }

    #[test]
    fn the_stick_gives_the_speed_that_is_asked_for() {
        let stick = |speed| super::stick(speed, &CAMERA);
        assert_eq!(stick([0.0, 0.0]), (0.0, 0.0));
        for speed in [0.5, 2.0, 5.0, 16.0, 50.0, 139.0] {
            for (x, y) in [(1.0, 0.0), (0.0, 1.0), (-0.6, 0.8), (0.8, -0.6)] {
                let [side, down] = camera(stick([x * speed, y * speed]));
                assert!((side - x * speed).abs() < 0.001 * speed && (down / 0.6 - y * speed).abs() < 0.001 * speed, "{speed} ({x}, {y}): {side}, {down}");
            }
        }
        // Never further out than the edge, and down on the table is down for the camera.
        let far = stick([900.0, 1_200.0]);
        assert!((far.0 - 0.6).abs() < 1e-6 && (far.1 + 0.8).abs() < 1e-6, "{far:?}");
        // As fast as before at 500 points a second, and the slow hand is heard.
        let before = |v: f64| camera(super::super::mouse_velocity_stick(v, 0.0, 1.0, super::super::DEFAULT_MOUSE_DEADZONE))[0];
        assert!((before(500.0) - 50.0).abs() < 10.0, "{}", before(500.0));
        assert!(before(100.0) < 2.0 && before(700.0) > 130.0);
    }

    #[test]
    fn what_the_player_sets_counts() {
        assert_eq!(gain(1.0, 1.0, 0.5, false), [0.10, 0.10 / 0.6]);
        assert_eq!(gain(2.0, 1.5, 0.5, false), [0.20, 0.20 * 1.5 / 0.6]);
        assert_eq!(gain(2.0, 1.0, 0.5, true), [0.10, 0.10 / 0.6]);
        for (value, is) in [(None, 1.0), (Some(""), 1.0), (Some("x"), 1.0), (Some("nan"), 1.0), (Some("0"), 1.0), (Some("-2"), 1.0), (Some(" 0.75 "), 0.75), (Some("0.1"), 0.5), (Some("9"), 2.0)] {
            assert_eq!(share(value, 0.5, 2.0), is, "{value:?}");
        }
        let on = |curve, deadzone| on_says(curve, deadzone);
        assert!(on(None, None) && on(Some("1"), None) && on(Some(""), Some(" ")));
        assert!(!on(Some("0"), None) && !on(Some(" off "), None) && !on(None, Some("0.16")) && !on(Some("1"), Some("0")));
        // The page Controls, over the environment.
        use crate::settings::options::Control;
        assert_eq!((controls::mouse_updown(0.75), controls::mouse_aim(0.5)), (0.75, 0.5));
        controls::set(Control::MouseUpDown, Some(1.25));
        controls::set(Control::MouseAim, Some(0.25));
        assert_eq!((controls::mouse_updown(0.75), controls::mouse_aim(0.5)), (1.25, 0.25));
        assert_eq!(gain_now(1.0, true), [0.10 * 0.25, 0.10 * 0.25 * 1.25 / 0.6]);
        // Its rows: each sets its own share, and every choice counts as it says.
        use crate::settings::options::{Page, SETTINGS, Target};
        for (key, least, most) in [("mouse_updown", 0.5, 2.0), ("mouse_aim", 0.25, 1.5)] {
            let row = SETTINGS.iter().find(|s| s.key == key).unwrap();
            let Target::Control(control) = row.target else { panic!("{key}") };
            assert_eq!((row.page, row.choices[0].value, row.choices.last().unwrap().value), (Page::Controls, least, most), "{key}");
            for choice in row.choices {
                controls::set(Control::MouseUpDown, None);
                controls::set(Control::MouseAim, None);
                controls::set(control, Some(choice.value));
                let is = if key == "mouse_updown" { [choice.value, 9.0] } else { [9.0, choice.value] };
                assert_eq!([controls::mouse_updown(9.0), controls::mouse_aim(9.0)], is, "{key} {}", choice.text);
            }
        }
        controls::set(Control::MouseUpDown, None);
        controls::set(Control::MouseAim, None);
        assert_eq!(gain_now(1.0, true), gain(1.0, 1.0, 1.0, true));
    }

    /// On the title's map the mouse is no camera: its speed and the shares of it do not count there. Nothing of the way
    /// before is left on the map, and nothing of the way on it when the mouse is the camera again.
    #[test]
    fn the_map_and_the_camera_leave_each_other_nothing() {
        let (mut speed, mut turn) = (MouseSpeed::default(), Turn::default());
        let mut now = 0;
        let mut step = |turn: &mut Turn, speed: &mut MouseSpeed, x: f64, sens: f64| {
            now += 8_000;
            turn.step(speed, now, [x, 0.0], 33_333, sens).unwrap().0
        };
        // So quick that the rest waits whatever another test sets on the page meanwhile.
        for _ in 0..40 {
            assert!(step(&mut turn, &mut speed, 40.0, 1.0) > 0.2);
        }
        assert!(turn.open[0] > 100.0);
        turn.at.map = true;
        assert_eq!(step(&mut turn, &mut speed, 0.0, 1.0), 0.0);
        assert_eq!((turn.open, turn.map), ([0.0; 2], true));
        // 250 points a second are 0.14 widths of the picture, whatever the camera's speed is.
        for sens in [0.5, 1.0, 3.0] {
            for _ in 0..20 {
                step(&mut turn, &mut speed, 2.0, sens);
            }
            let at = step(&mut turn, &mut speed, 2.0, sens);
            assert!((map((at, 0.0))[0] - 250.0 / 1800.0).abs() < 0.002, "{sens}: {at}");
        }
        for _ in 0..40 {
            step(&mut turn, &mut speed, 40.0, 1.0);
        }
        assert!(turn.open[0] > 100.0);
        turn.at = At { aims: true, map: false };
        assert_eq!(step(&mut turn, &mut speed, 0.0, 1.0), 0.0);
        assert_eq!((turn.open, turn.map, turn.at.aims), ([0.0; 2], false, true));
        // The mouse was given back and comes anew.
        for _ in 0..40 {
            step(&mut turn, &mut speed, 40.0, 1.0);
        }
        assert!(turn.open[0] > 100.0);
        speed = MouseSpeed::default();
        assert_eq!(step(&mut turn, &mut speed, 0.0, 1.0), 0.0);
        assert_eq!((turn.open, turn.at.aims), ([0.0; 2], true));
    }
}
