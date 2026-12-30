//! mac: the way of the mouse is the angle of the camera (`WINMAC_MOUSE_CURVE`, on unless it is 0).
//!
//! The title knows a stick and no mouse: how far the stick is pushed says how fast its camera turns, and not evenly. Near
//! the middle it hardly turns at all, and all the way out it is quick. So a hand that moved slowly moved nothing, and one
//! a little faster sent the camera away. I measured how fast it turns at ten places of the stick (on foot, with the title's
//! own settings as they come), and here is the way back: from the speed that the hand asks for to the place of the stick
//! that gives it. What a point of the mouse turns is then the same however fast the hand goes.
//!
//! The title turns no faster than that, and its camera gets to a speed only by and by. A hand that is quicker has the rest
//! coming for a moment ([`Turn`]).
//!
//! While the player aims with a weapon the title's camera comes nearer and has another curve, far slower ([`AIM`]): the
//! same place of the stick turns it a third as fast. How near it is the title says itself, to its upscaler ([`Eye`]).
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
#[cfg(any(windows, test))]
const AIM_UPRIGHT: f64 = 0.39;
/// With a weapon the picture is this much nearer at least. Without one the title comes a little nearer too (0.91) and
/// turns as ever; with a pistol it is 0.77.
const WITH_A_WEAPON: f64 = 0.85;
/// Through a scope it is far nearer, and I did not measure how fast the title turns there. If it goes slower by itself, a mouse
/// that did so as well would hardly move at all. So from here on it gets no slower, and is about as quick as it was before.
const NEAREST: f64 = 0.5;

/// What the stick moves, as measured.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moves {
    /// How far the stick is out, and so much moves there in a second. Up to the first place nothing does,
    at: &'static [(f64, f64)],
    /// and from one place to the next it goes with this power of the way.
    bend: i32,
    /// It does not jump to its speed: in a second it gets faster by so much. It stops at once.
    rises: f64,
    /// So many seconds after the hand it stands still, however quick that was: this, and a poll.
    latest: f64,
    /// A hand that turns round does not want what is still to come of the way there. That holds where only a hand quicker than
    /// the title leaves much of its way open. Where the title is slow to get going every hand does, and one that goes back a
    /// little, to correct itself, would lose what it had aimed at: there the way back only counts against the rest.
    forgets: bool,
}

/// The title's camera, in degrees to the side.
#[cfg(any(windows, test))]
const CAMERA: Moves = Moves { at: &[(0.22, 0.0), (1.0, 140.0)], bend: 3, rises: 900.0, latest: 0.24, forgets: true };
/// The same while the player aims with a weapon.
#[cfg(any(windows, test))]
const AIM: Moves = Moves {
    at: &[(0.25, 0.0), (0.35, 0.95), (0.45, 3.1), (0.55, 6.8), (0.65, 11.8), (0.75, 20.9), (0.85, 42.5), (1.0, 93.0)],
    bend: 2,
    rises: 200.0,
    latest: 0.3,
    forgets: false,
};
/// The title's map under its crosshair, in widths of the picture. It is slow, so the rest of a quick hand has longer.
#[cfg(any(windows, test))]
const MAP: Moves = Moves { at: &[(0.206, 0.0), (1.0, 0.465)], bend: 1, rises: 1.75, latest: 0.5, forgets: false };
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct At {
    /// Aims: the left trigger is held, by whatever, and the player neither sits at the wheel, where it is the brake, nor flies.
    pub(super) aims: bool,
    /// How much of the picture's width is left as the title's camera comes nearer for that: 1 is all of it, and half of it
    /// ([`NEAREST`]) is the least that counts.
    pub(super) near: f64,
    /// Has the title's map open, where the mouse is not the camera (`WINMAC_MAP_MOUSE`).
    pub(super) map: bool,
}

impl Default for At {
    fn default() -> At {
        At { aims: false, near: 1.0, map: false }
    }
}

impl State {
    pub(super) fn mouse_at(&mut self, now: u64) -> At {
        let held = matches!(self.slots[FALLBACK].history.back(), Some(r) if matches!(r.value, Value::Pad(pad) if pad.left_trigger > 0.25));
        let controls = match self.driving.seat.place() {
            Place::Wheel => true,
            Place::Aboard => self.driving.flies,
            Place::Foot | Place::Unknown => false,
        };
        let aims = held && !self.driving.on() && !controls;
        At { aims, near: self.eye.step(aims, sees(), now), map: self.on_map }
    }
}

/// What the title last told its upscaler: the field of view of its camera, up and down in degrees.
fn sees() -> Option<f32> {
    #[cfg(test)]
    return super::tests::SEES.get();
    #[cfg(all(windows, not(test)))]
    return winmac_gpu::external::field_of_view();
    #[cfg(not(any(windows, test)))]
    None
}

/// How near the title's camera has come as the player aims, from the field of view that the title tells its upscaler with
/// every picture.
#[derive(Default)]
pub(super) struct Eye {
    /// The field of view without aiming, up and down in degrees.
    rest: Option<f32>,
    /// When the title last showed so much, or the player last aimed.
    held: u64,
}

impl Eye {
    /// A nearer view is the camera's rest only once it has lasted so long without aiming: after aiming it takes a while to go
    /// back, and the title also shows something else for a moment.
    const LASTS: u64 = 1_000_000;

    /// See [`At::near`].
    fn step(&mut self, aims: bool, sees: Option<f32>, now: u64) -> f64 {
        let Some(sees) = sees.filter(|v| (1.0..179.0).contains(v)) else { return 1.0 };
        // Aiming brings the camera nearer and never takes it away, so what is wider is its rest also then. The camera that the
        // title shows to somebody who does nothing for a while is as near as the one of a pistol, and so is the one in a car.
        // Who comes from there with the trigger held would aim with the mouse of somebody who walks.
        let nearer = self.rest.is_some_and(|rest| sees < rest);
        if aims || !nearer {
            self.held = now;
        }
        let rest = self.rest.filter(|_| nearer && now.saturating_sub(self.held) <= Self::LASTS).unwrap_or(sees);
        self.rest = Some(rest);
        let half = |v: f32| f64::from(v / 2.0).to_radians().tan();
        if aims { (half(sees) / half(rest)).clamp(NEAREST, 1.0) } else { 1.0 }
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

/// `speed`: the mouse look's, `updown` and `aim`: the shares of it up and down and while the player aims. As the camera
/// comes nearer it turns less, so that a point of the mouse stays the same way over the picture.
#[cfg(any(windows, test))]
fn gain(speed: f64, updown: f64, aim: f64, at: At) -> Gain {
    let side = DEGREES_A_POINT * speed * if at.aims { aim * at.near } else { 1.0 };
    [side, side * updown / if at.armed() { AIM_UPRIGHT } else { UPRIGHT }]
}

/// `WINMAC_MOUSE_UPDOWN` and `WINMAC_MOUSE_AIM`, and the settings menu's word over them.
#[cfg(any(windows, test))]
fn gain_now(speed: f64, at: At) -> Gain {
    static ENV: OnceLock<[f64; 2]> = OnceLock::new();
    let [updown, aim] = *ENV.get_or_init(|| {
        let share = |name, least, most| share(std::env::var(name).ok().as_deref(), least, most);
        [share("WINMAC_MOUSE_UPDOWN", 0.5, 2.0), share("WINMAC_MOUSE_AIM", 0.25, 1.5)]
    });
    gain(speed, controls::mouse_updown(updown), controls::mouse_aim(aim), at)
}

/// How much of the speed `has` goes the way `to`: none where that is the other side.
#[cfg(any(windows, test))]
fn along(has: [f64; 2], to: [f64; 2]) -> f64 {
    let long = to[0].hypot(to[1]);
    if long > 0.0 { ((has[0] * to[0] + has[1] * to[1]) / long).max(0.0) } else { 0.0 }
}

/// The place of the stick at which that moves so much in a second (down positive, as the mouse has it).
#[cfg(any(windows, test))]
fn stick([x, y]: [f64; 2], moves: &Moves) -> (f32, f32) {
    let speed = x.hypot(y);
    if !speed.is_finite() || speed <= 0.0 {
        return (0.0, 0.0);
    }
    let far = moves.place(speed);
    ((x / speed * far) as f32, (-y / speed * far) as f32)
}

#[cfg(any(windows, test))]
impl Moves {
    /// All the way out.
    fn fastest(&self) -> f64 {
        self.at[self.at.len() - 1].1
    }

    /// How far out the stick gives `speed`.
    fn place(&self, speed: f64) -> f64 {
        let root = |v: f64| v.powf(1.0 / f64::from(self.bend));
        let next = self.at.iter().position(|at| at.1 >= speed).unwrap_or(self.at.len() - 1).max(1);
        let ((from, slow), (to, quick)) = (self.at[next - 1], self.at[next]);
        (from + (to - from) * (root(speed) - root(slow)) / (root(quick) - root(slow))).min(1.0)
    }

    /// How much it moves in `seconds` at most, if it has the speed `has` as they begin.
    fn most(&self, has: f64, seconds: f64) -> f64 {
        let up = ((self.fastest() - has) / self.rises).clamp(0.0, seconds);
        has.min(self.fastest()) * up + self.rises * up * up / 2.0 + self.fastest() * (seconds - up)
    }
}

impl At {
    /// With a weapon, and the camera has come near for it: the title has its other curve then.
    fn armed(&self) -> bool {
        self.aims && self.near < WITH_A_WEAPON
    }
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
    /// How fast the stick asked the camera to turn at the poll before, to the side and down in the measure of the way to the
    /// side.
    has: [f64; 2],
    /// When the title last looked, as far as that is known, and what the stick asked for then.
    seen: (u64, [f64; 2]),
    /// The poll before, and the last one at which the hand moved.
    last: Option<u64>,
    moved: u64,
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
        let (gain, moves) = if self.map { (MAP_GAIN, MAP) } else { (gain_now(sens, self.at), if self.at.armed() { AIM } else { CAMERA }) };
        Some(self.turn(speed, now, motion, frame, gain, &moves))
    }

    fn turn(&mut self, speed: &mut MouseSpeed, now: u64, motion: [f64; 2], frame: u64, gain: Gain, moves: &Moves) -> (f32, f32) {
        let took = self.last.map_or(8_000, |last| now.saturating_sub(last)).clamp(1_000, MouseSpeed::LONGEST);
        self.last = Some(now);
        let motion = motion.map(|d| if d.is_finite() { d } else { 0.0 });
        for ((open, back), moved) in self.open.iter_mut().zip(&mut self.back).zip(motion) {
            if *open * moved < 0.0 {
                *back += moved.abs();
                if *back > TREMBLE && moves.forgets {
                    (*open, *back) = (0.0, 0.0);
                }
            } else if moved != 0.0 {
                *back = 0.0;
            }
        }
        // `speed` takes its span out of the time that a rest has.
        let span = frame.clamp(MouseSpeed::SPAN, MouseSpeed::LONGEST) as f64 * 1e-6;
        if motion != [0.0; 2] {
            self.moved = now;
        } else if now.saturating_sub(self.moved) as f64 * 1e-6 > moves.latest - span {
            self.open = [0.0; 2];
        }
        let due = [self.open[0] + motion[0], self.open[1] + motion[1]];
        let way = [due[0] * gain[0], due[1] * gain[1]];
        let angle = way[0].hypot(way[1]);
        // What the title can do at its fastest goes on to it, and the rest waits, but not for longer than is told.
        let seconds = took as f64 * 1e-6;
        let most = moves.fastest() * seconds;
        let goes = if angle > most { most / angle } else { 1.0 };
        let (rest, room) = (angle * (1.0 - goes), moves.most(along(self.has, way), moves.latest - span));
        let stays = (1.0 - goes) * if rest > room { room / rest } else { 1.0 };
        self.open = due.map(|d| d * stays);
        let (x, y) = speed.step(now, due[0] * goes, due[1] * goes, frame);
        let mut asks = [x * gain[0], y * gain[1]];
        // The camera gets to a speed only by and by, so the stick asks for no more than that, and what this takes away waits too.
        // It goes by the speed and not by the single steps: between two polls a mouse now and then says nothing, and that is no
        // hand that stops.
        let (wants, can) = (asks[0].hypot(asks[1]), along(self.has, asks) + moves.rises * seconds);
        if wants > can {
            for i in [0, 1] {
                self.open[i] += asks[i] * (1.0 - can / wants) * seconds / gain[i];
                asks[i] *= can / wants;
            }
        }
        self.has = asks;
        // The title looks once a frame. Where it finds more speed than it did before, its camera takes until the next look or so
        // to get there, and half of it is missed meanwhile. That comes after.
        let long = frame.min(MouseSpeed::LONGEST);
        if now.saturating_sub(self.seen.0) >= long {
            for i in [0, 1] {
                let (was, to) = (self.seen.1[i], asks[i]);
                let more = to.abs() - if was * to > 0.0 { was.abs().min(to.abs()) } else { 0.0 };
                let misses = more * (more / moves.rises).min(long as f64 * 1e-6) / 2.0;
                self.open[i] += misses.copysign(to) / gain[i];
            }
            self.seen = (now, asks);
        }
        stick(asks, moves)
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

    /// The same while the player aims with a weapon, as it was measured with a pistol, and from one place to the next by the
    /// root of the speed.
    fn weapon((x, y): (f32, f32)) -> [f64; 2] {
        const IS: [(f64, f64); 8] = [(0.25, 0.0), (0.35, 0.95), (0.45, 3.1), (0.55, 6.8), (0.65, 11.8), (0.75, 20.9), (0.85, 42.5), (1.0, 93.0)];
        let (x, y) = (f64::from(x), f64::from(y));
        let far = x.hypot(y).min(1.0);
        let Some(next) = IS.iter().position(|at| at.0 >= far).filter(|&n| n > 0) else { return [0.0; 2] };
        let ((from, slow), (to, quick)) = (IS[next - 1], IS[next]);
        let speed = (slow.sqrt() + (quick.sqrt() - slow.sqrt()) * (far - from) / (to - from)).powi(2);
        [speed * x / far, speed * -y / far * 0.39]
    }

    /// How far the camera turns in `long` seconds with the speed `has` as they begin, to be `to`: it gets faster by `rises`
    /// in a second, and slower at once.
    fn ramp(has: &mut f64, to: f64, rises: f64, long: f64) -> f64 {
        let from = if *has * to > 0.0 { has.abs().min(to.abs()) } else { 0.0 };
        let up = ((to.abs() - from) / rises).min(long);
        let end = from + rises * up;
        *has = end * to.signum();
        ((from + end) / 2.0 * up + to.abs() * (long - up)) * to.signum()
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

    /// A title at `fps` that reads the stick once a frame and turns its camera for the length of it. The mouse says something
    /// every 8 ms, in whole points. It is asked about every 8 ms and right before the title looks, so now and then there is
    /// nothing new. `uneven`: by what share its frames and the polls are longer or shorter than they should be.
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
        rises: [f64; 2],
        has: [f64; 2],
        given: [f64; 2],
        moved: [f64; 2],
        says: u64,
        /// What the camera has turned, and when the stick was last out of its rest.
        turned: [f64; 2],
        out: u64,
        /// The stick as the title found it.
        stick: (f32, f32),
    }

    impl Title {
        fn new(fps: f64, uneven: f64, seed: u64) -> Title {
            let mut chance = Chance(seed);
            chance.next();
            let (frame, now) = (1e6 / fps, 1_000_000);
            // Spread over the frame, so that no hand keeps step with the title by chance.
            let next = now + (((seed as f64 + chance.next()) / 24.0).fract() * frame) as u64;
            Title {
                now, poll: now + (seed * 8_000) / 24, chance, uneven, frame, read: now, next, told: frame as u64, speed: MouseSpeed::default(), turn: Turn::default(),
                gain: gain(1.0, 1.0, 1.0, At::default()), moves: CAMERA, does: camera, rises: [900.0, 540.0], has: [0.0; 2], given: [0.0; 2], moved: [0.0; 2], says: now + (seed * 5_000) % 8_000, turned: [0.0; 2], out: 0, stick: (0.0, 0.0),
            }
        }

        fn with_the_map(self) -> Title {
            Title { gain: MAP_GAIN, moves: MAP, does: map, rises: [1.75, 1.75 * 0.7], ..self }
        }

        fn with_a_weapon(self) -> Title {
            Title { gain: gain(1.0, 1.0, 1.0, WEAPON), moves: AIM, does: weapon, rises: [200.0, 78.0], ..self }
        }

        fn ask(&mut self) -> (f32, f32) {
            let whole = if self.says <= self.now { self.moved.map(f64::trunc) } else { self.given };
            while self.says <= self.now {
                self.says += 8_000;
            }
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
                    self.stick = stick;
                    let rate = (self.does)(stick);
                    (0..2).for_each(|i| self.turned[i] += ramp(&mut self.has[i], rate[i], self.rises[i], long));
                    (self.told, self.read) = (to - self.read, to);
                    self.next = self.read + self.about(self.frame);
                }
            }
            self
        }
    }

    const WEAPON: At = At { aims: true, near: 0.75, map: false };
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
                        // Quicker than the camera, up and down it is slower: as short a way as its run-up can do in time.
                        let there = 0.10 * speed * f64::hypot(x, y / 0.6);
                        let seconds = if speed < 100.0 { 3.0 } else if there < 130.0 { 1.0 } else { 7.0 / there };
                        for [middle, far] in shares(fps, uneven, [x * speed, y * speed], seconds) {
                            let what = format!("{speed} ({x}, {y}) at {fps} fps, uneven {uneven}: {middle}, {far}");
                            // The single steps of a slow hand come unevenly, and each time this camera has a run-up.
                            if speed < 200.0 {
                                assert!((middle - 1.0).abs() < 0.06, "{what}");
                            } else if there < 130.0 {
                                assert!((middle - 1.0).abs() < 0.06 && (far - 1.0).abs() < 0.15, "{what}");
                            } else {
                                // At 10 fps such a jerk is over within a third of a frame.
                                assert!((middle - 1.0).abs() < if fps < 15.0 { 0.10 } else { 0.08 }, "{what}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// An even hand turns the camera evenly, frame for frame, though the mouse says something at one poll and nothing at the
    /// next.
    #[test]
    fn an_even_hand_turns_the_camera_evenly() {
        for fps in [30.0, 60.0] {
            for speed in [200.0, 400.0, 800.0] {
                for (what, point) in [("foot", 0.10), ("weapon", 0.075), ("map", 1.0 / 1800.0)] {
                    let title = Title::new(fps, 0.05, 3);
                    let mut title = match what {
                        "weapon" => title.with_a_weapon(),
                        "map" => title.with_the_map(),
                        _ => title,
                    };
                    title.goes([speed, 0.0], 1.0);
                    let asks = (speed * point).min(title.moves.fastest());
                    let off: Vec<f64> = (0..200)
                        .map(|_| {
                            let next = title.next;
                            title.goes([speed, 0.0], (next - title.now) as f64 * 1e-6);
                            (title.does)(title.stick)[0] / asks - 1.0
                        })
                        .collect();
                    let spread = (off.iter().map(|o| o * o).sum::<f64>() / off.len() as f64).sqrt();
                    assert!(spread < 0.12 && off.iter().all(|o| o.abs() < 0.35), "{what}, {speed} at {fps} fps: {spread}, {off:.2?}");
                }
            }
        }
    }

    /// With a weapon in the hand the camera is near and slow, and the way of the mouse is still the way over the picture.
    #[test]
    fn a_weapon_goes_where_the_hand_does() {
        for (stick, is) in [(0.35, 0.95), (0.45, 3.1), (0.65, 11.8), (0.85, 42.5), (1.0, 93.0)] {
            assert!((weapon((stick, 0.0))[0] - is).abs() < 0.01 * is + 0.01, "{stick}: {}", weapon((stick, 0.0))[0]);
        }
        for fps in [15.0, 30.0, 60.0] {
            for uneven in EVEN {
                for speed in [20.0f64, 50.0, 100.0, 200.0, 400.0, 700.0] {
                    for (x, y) in [(1.0, 0.0), (0.0, 1.0), (0.8, 0.6), (-0.6, 0.8)] {
                        // No faster than the camera can.
                        let there = 0.075 * speed * f64::hypot(x, y / 0.39);
                        if there > 85.0 {
                            continue;
                        }
                        let seconds = if speed < 100.0 { 3.0 } else { 1.2 };
                        let all: Vec<[f64; 2]> = (0..24)
                            .map(|seed| {
                                let mut title = Title::new(fps, uneven, seed).with_a_weapon();
                                title.goes([0.0; 2], 0.2).goes([x * speed, y * speed], seconds).goes([0.0; 2], 0.6);
                                [0, 1].map(|i| title.turned[i] - title.given[i] * 0.075)
                            })
                            .collect();
                        for i in [0, 1] {
                            let off = all.iter().map(|a| a[i]).sum::<f64>() / 24.0;
                            assert!(off.abs() < 0.10 * 0.075 * speed * seconds, "{speed} ({x}, {y}) at {fps} fps, uneven {uneven}: {off} degrees off");
                        }
                    }
                }
            }
        }
        // As on foot it stands soon after a flick.
        let mut title = Title::new(30.0, 0.0, 7).with_a_weapon();
        title.goes([0.0; 2], 0.2).goes([3_000.0, 0.0], 0.1);
        let stops = title.now;
        title.goes([0.0; 2], 2.0);
        assert!(title.out - stops <= 310_000 && title.turned[0] > 9.0, "{}, {}", title.out - stops, title.turned[0]);
    }

    /// How near the camera is, from what the title tells its upscaler.
    #[test]
    fn a_weapon_is_seen_by_the_camera() {
        let near = |eye: &mut Eye, aims, sees, at| eye.step(aims, sees, at);
        let mut eye = Eye::default();
        // Nothing told, or nothing to compare it with.
        assert_eq!(near(&mut eye, true, None, 0), 1.0);
        assert_eq!(near(&mut eye, true, Some(39.3), 0), 1.0);
        let mut eye = Eye::default();
        assert_eq!(near(&mut eye, false, Some(50.8), 0), 1.0);
        // It takes a while to come: until then the title still turns as on foot.
        assert_eq!(near(&mut eye, true, Some(50.8), 10_000), 1.0);
        let pistol = near(&mut eye, true, Some(39.3), 400_000);
        assert!((pistol - 0.752).abs() < 0.002, "{pistol}");
        assert!(At { aims: true, near: pistol, map: false }.armed());
        // On the way back the camera is no rest yet, and who aims again has the same as before.
        assert_eq!(near(&mut eye, false, Some(42.0), 500_000), 1.0);
        assert_eq!(near(&mut eye, true, Some(39.3), 900_000), pistol);
        // Fists: a little nearer, and the camera turns as ever.
        assert_eq!(near(&mut eye, false, Some(50.8), 2_000_000), 1.0);
        let fists = near(&mut eye, true, Some(45.7), 2_400_000);
        assert!((fists - 0.888).abs() < 0.002 && !At { aims: true, near: fists, map: false }.armed(), "{fists}");
        // Nonsense counts for nothing, nor does a camera that goes away.
        for bad in [f32::NAN, 0.0, -3.0, 180.0, f32::INFINITY] {
            assert_eq!(near(&mut eye, true, Some(bad), 2_500_000), 1.0);
            assert_eq!(near(&mut eye, false, Some(bad), 9_000_000), 1.0);
        }
        assert_eq!(near(&mut eye, true, Some(70.0), 9_100_000), 1.0);
        assert!(!At { aims: false, near: 0.5, map: false }.armed() && !At::default().armed());
    }

    /// What the weapon is compared with: the widest view of late.
    #[test]
    fn the_camera_at_rest_is_the_one_before_the_aiming() {
        let mut eye = Eye::default();
        let mut near = |aims, sees, at: f64| eye.step(aims, Some(sees), (at * 1e6) as u64);
        assert_eq!(near(false, 50.8, 1.0), 1.0);
        let pistol = near(true, 39.3, 1.1);
        // However long the aiming goes on.
        for n in 0..30 {
            assert_eq!(near(true, 39.3, 1.2 + f64::from(n) * 0.1), pistol, "{n}");
        }
        assert_eq!((near(false, 44.0, 5.0), near(true, 39.3, 5.05)), (1.0, pistol));
        // Another picture for a moment is no rest, and one that lasts is.
        assert_eq!((near(false, 50.8, 7.0), near(false, 37.9, 7.05), near(true, 39.3, 7.4)), (1.0, 1.0, pistol));
        assert_eq!((near(false, 50.8, 10.0), near(false, 39.7, 10.1), near(false, 39.7, 11.1)), (1.0, 1.0, 1.0));
        assert!(near(true, 39.3, 11.2) > 0.98);
        // It gets wider with the trigger held already: that was the rest, and the weapon is seen all the same.
        assert_eq!((near(true, 50.8, 11.3), near(true, 39.3, 11.6)), (1.0, pistol));
        // Through a scope the mouse gets slower only so far.
        assert!((near(true, 28.0, 11.7) - 0.525).abs() < 0.002);
        assert_eq!([20.0, 5.0, 1.0].map(|scope| near(true, scope, 11.8)), [0.5; 3]);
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
                            assert!(off.abs() < 0.06 * speed * seconds, "{speed} ({x}, {y}) at {fps} fps, uneven {uneven}: {off} points off");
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
        for (x, y) in [(20_000.0, 0.0), (0.0, 20_000.0)] {
            let mut title = Title::new(30.0, 0.0, 7).with_the_map();
            title.goes([0.0; 2], 0.2).goes([x, y], 0.3);
            let stops = title.now;
            title.goes([0.0; 2], 2.0);
            assert!((400_000..=510_000).contains(&(title.out - stops)), "{}", title.out - stops);
        }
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
                    assert!(turned <= asks.min(140.0 * (seconds + 0.25)) * 1.06, "{speed:?} for {seconds} s at {fps} fps: {turned} of {asks}");
                    // A flick arrives where the camera can come so far, from its run-up and the title's next look on, and it
                    // goes where the hand went.
                    if asks < 0.75 * 140.0 * (seconds + 0.24 - 0.08 - 1.0 / fps) {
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
        (1..).zip(steps).map(|(n, step)| turn.turn(&mut speed, n * 8_000, step, 33_333, gain(1.0, 1.0, 1.0, At::default()), &CAMERA)).collect()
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

    /// With a weapon and on the map the title is slow to get going, so there is something open after every quick step of the
    /// hand. Who corrects a flick by a little, or goes back all the way, arrives where the hand is.
    #[test]
    fn a_flick_that_is_corrected_arrives_where_the_hand_is() {
        for fps in [15.0, 30.0, 60.0] {
            for weapon in [true, false] {
                let title = |seed| if weapon { Title::new(fps, 0.15, seed).with_a_weapon() } else { Title::new(fps, 0.15, seed).with_the_map() };
                let point = if weapon { 0.075 } else { 1.0 / 1800.0 };
                for (there, back) in [([1_000.0, 0.0], [-200.0, 0.0]), ([1_000.0, 0.0], [-1_000.0, 0.0]), ([-500.0, 0.0], [100.0, 0.0]), ([0.0, 300.0], [0.0, -60.0])] {
                    let mut off = [0.0; 2];
                    for seed in 0..24 {
                        let mut title = title(seed);
                        title.goes([0.0; 2], 0.2).goes(there, 0.2).goes(back, 0.2);
                        let stops = title.now;
                        title.goes([0.0; 2], 0.8);
                        assert!(title.out - stops <= (title.moves.latest * 1e6) as u64 + 10_000, "{}", title.out - stops);
                        (0..2).for_each(|i| off[i] += (title.turned[i] / point - title.given[i]) / 24.0);
                    }
                    let way = there[0].hypot(there[1]) * 0.2;
                    assert!(off[0].hypot(off[1]) < 0.05 * way, "{there:?}, {back:?} at {fps} fps, weapon {weapon}: {off:?} points off");
                }
            }
        }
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
        // So it is with a weapon and on the map, up and down each in its own measure.
        for (moves, does, upright, most) in [(&AIM, weapon as fn((f32, f32)) -> [f64; 2], 0.39, 92.0), (&MAP, map, 0.7, 0.46)] {
            for speed in [0.01, 0.05, 0.2, 0.5, 0.8, 1.0].map(|share| share * most) {
                let [side, down] = does(super::stick([0.6 * speed, 0.8 * speed], moves));
                assert!((side - 0.6 * speed).abs() < 0.001 * speed && (down / upright - 0.8 * speed).abs() < 0.001 * speed, "{speed}: {side}, {down}");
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
        let aims = At { aims: true, ..At::default() };
        assert_eq!(gain(1.0, 1.0, 0.5, At::default()), [0.10, 0.10 / 0.6]);
        assert_eq!(gain(2.0, 1.5, 0.5, At::default()), [0.20, 0.20 * 1.5 / 0.6]);
        assert_eq!(gain(2.0, 1.0, 0.5, aims), [0.10, 0.10 / 0.6]);
        // With a weapon the picture is nearer, and up and down the camera is slower still.
        assert_eq!(gain(2.0, 1.5, 0.5, At { near: 0.5, ..aims }), [0.05, 0.05 * 1.5 / 0.39]);
        assert_eq!(gain(1.0, 1.0, 1.0, At { near: 0.9, ..aims }), [0.10 * 0.9, 0.10 * 0.9 / 0.6]);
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
        assert_eq!(gain_now(1.0, aims), [0.10 * 0.25, 0.10 * 0.25 * 1.25 / 0.6]);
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
        assert_eq!(gain_now(1.0, aims), gain(1.0, 1.0, 1.0, aims));
    }

    /// The switches by their names, each time in a process of its own, for they are read once. Where the shares do nothing
    /// the page says so.
    #[test]
    fn the_switches_do_what_their_names_say() {
        use crate::modules::clock_start::tests::{again, in_child};
        use crate::settings::options::Control;
        let set = |name: &str| std::env::var_os(name).is_some();
        if !in_child() {
            let name = "gameinput::look::tests::the_switches_do_what_their_names_say";
            again(name, &[("WINMAC_MOUSE_UPDOWN", "0.75"), ("WINMAC_MOUSE_AIM", "0.3")]);
            again(name, &[("WINMAC_MOUSE_CURVE", "0")]);
            return again(name, &[("WINMAC_MOUSE_DEADZONE", "0.1")]);
        }
        let aims = At { aims: true, ..At::default() };
        let [updown, aim] = if set("WINMAC_MOUSE_AIM") { [0.75, 0.3] } else { [1.0, 1.0] };
        assert_eq!(gain_now(2.0, aims), gain(2.0, updown, aim, aims));
        assert_eq!(gain_now(2.0, At::default()), gain(2.0, updown, 1.0, At::default()));
        let is = !set("WINMAC_MOUSE_CURVE") && !set("WINMAC_MOUSE_DEADZONE");
        assert_eq!(Turn::default().step(&mut MouseSpeed::default(), 8_000, [5.0, 0.0], 33_333, 1.0).is_some(), is);
        for control in [Control::MouseUpDown, Control::MouseAim] {
            assert_eq!(controls::status(control).is_empty(), is, "{control:?}");
        }
        assert!(controls::status(Control::MouseSpeed).is_empty());
    }

    /// The mouse goes by the curve that the title has at that moment.
    #[test]
    fn who_aims_with_a_weapon_has_its_curve() {
        for (at, does, point) in [(At::default(), camera as fn((f32, f32)) -> [f64; 2], 0.10), (WEAPON, weapon, 0.075), (At { near: 0.9, ..WEAPON }, camera, 0.09)] {
            let (mut speed, mut turn) = (MouseSpeed::default(), Turn { at, ..Turn::default() });
            // 250 points a second for a second, by whatever speed another test sets on the page meanwhile.
            let last = (1..=125).map(|n| turn.step(&mut speed, n * 8_000, [2.0, 0.0], 33_333, 1.0).unwrap()).last().unwrap();
            let asks = gain_now(1.0, at)[0] * 250.0;
            assert!((does(last)[0] - asks).abs() < 0.05 * asks && asks <= 1.5 * point * 250.0, "{at:?}: {last:?}, {asks}");
        }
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
            assert!(step(&mut turn, &mut speed, 400.0, 1.0) > 0.2);
        }
        assert!(turn.open[0] > 100.0);
        turn.at.map = true;
        assert_eq!(step(&mut turn, &mut speed, 0.0, 1.0), 0.0);
        assert_eq!((turn.open, turn.map), ([0.0; 2], true));
        // 250 points a second are 0.14 widths of the picture, whatever the camera's speed is.
        for sens in [0.5, 1.0, 3.0] {
            for _ in 0..90 {
                step(&mut turn, &mut speed, 2.0, sens);
            }
            let at = step(&mut turn, &mut speed, 2.0, sens);
            assert!((map((at, 0.0))[0] - 250.0 / 1800.0).abs() < 0.002, "{sens}: {at}");
        }
        for _ in 0..40 {
            step(&mut turn, &mut speed, 40.0, 1.0);
        }
        assert!(turn.open[0] > 100.0);
        turn.at = At { aims: true, ..At::default() };
        assert_eq!(step(&mut turn, &mut speed, 0.0, 1.0), 0.0);
        assert_eq!((turn.open, turn.map, turn.at.aims), ([0.0; 2], false, true));
        // The mouse was given back and comes anew.
        for _ in 0..40 {
            step(&mut turn, &mut speed, 400.0, 1.0);
        }
        assert!(turn.open[0] > 100.0);
        speed = MouseSpeed::default();
        assert_eq!(step(&mut turn, &mut speed, 0.0, 1.0), 0.0);
        assert_eq!((turn.open, turn.at.aims), ([0.0; 2], true));
    }
}
