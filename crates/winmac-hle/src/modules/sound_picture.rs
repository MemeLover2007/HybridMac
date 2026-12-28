//! macOS port, diagnostics (`WINMAC_SOUND_PICTURE=1`; off unless set): whether
//! the title's sound and its picture stay together, above all after a pause.
//!
//! A player saw voices that did not fit the picture for a second or two once
//! the pause menu was closed. Each of the two has a clock of its own in the
//! title, and neither is the wall clock:
//! * The sound goes on by 5.33 ms with each block of the title's mixer. A
//!   mixer that takes longer than that for a block falls behind, and the
//!   output fills up with silence (seen on a hot Mac without a fan: 1.4 s in
//!   20 s).
//! * The picture goes on by the title's step: the time of a frame, but at
//!   least 1/30 and at most 1/15 s (`winmac_loader::time_step`). Below 15
//!   frames a second it falls behind, and after a frame that took seconds by
//!   nearly all of it. A pause can do that by itself: the graphics chip slows
//!   down for the menu, and where macOS took six seconds to speed it up again,
//!   the first frames of the world cost that clock 0.7 to 0.8 s (seen on an M4
//!   Pro and an M4 Max). Whether the scenes of the story go by it is not known.
//!
//! Or both keep time, and one of them only starts later. So a thread of its own
//! looks at both twenty times a second and writes
//! * when a pause begins and ends, and which of the two stopped or came first;
//! * for 30 seconds after it a line a second: what both clocks did, and how far
//!   each of them is from the wall clock since the pause;
//! * a line a minute while the world is on the screen.
//!
//! How a pause is told: all voices stop at once, and three to five seconds later
//! the music of the menu sets in, 400 Opus packets a second and a few more for each
//! sound of the menu. A scene takes 1700 and more in 9 of 10 stretches of 2.5 s. So
//! a pause is only called one once that music was heard for two seconds. A shorter
//! silence may be a cut of the title's own; it is told as what it is, with the draws
//! of the page that stood in place of the world, and so is the half minute after it.
//!
//! The title's threads only count in atomics here, and with the switch off each
//! call is one test of a flag. Neither a key nor a sound goes into the log.

#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::VecDeque;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use super::audio_watch::{BLOCK_NS, now};

/// The switch.
pub(crate) const SWITCH: &str = "WINMAC_SOUND_PICTURE";

const MS: u64 = 1_000_000;
const SECOND: u64 = 1000 * MS;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os(SWITCH).is_some_and(|v| v == "1");
        if on {
            let _ = std::thread::Builder::new().name("winmac sound picture".into()).spawn(|| {
                let mut watch = Watch::default();
                loop {
                    std::thread::sleep(LOOK);
                    for line in watch.look(sample()) {
                        // Asked for by the switch, so it is written whatever `WINMAC_LOG` lets through.
                        if tracing::enabled!(tracing::Level::INFO) {
                            tracing::info!("sound and picture: {line}");
                        } else {
                            eprintln!("winmac sound and picture: {line}");
                        }
                    }
                }
            });
        }
        on
    })
}

// What the title's threads count.

/// The title's steps, when the last one began, and the longest since it was last asked.
static STEPS: AtomicU64 = AtomicU64::new(0);
static STEP_AT: AtomicU64 = AtomicU64::new(0);
static LONGEST: AtomicU64 = AtomicU64::new(0);
/// How far the picture's clock went ahead of the wall clock, in nanoseconds; below 0 it fell behind.
static DRIFT: AtomicI64 = AtomicI64::new(0);
/// The mixer's blocks, and the packets it had decoded for them.
static BLOCKS: AtomicU64 = AtomicU64::new(0);
static PACKETS: AtomicU64 = AtomicU64::new(0);

/// The title's longest step: its own 1/15 s, or what `WINMAC_TIME_STEP_MAX` made of it.
static MOST: AtomicU64 = AtomicU64::new(SECOND / 15);

/// The title's clamped timers step up to this many `seconds` a frame.
pub fn longest_step(seconds: f32) {
    MOST.store((f64::from(seconds) * 1e9) as u64, Relaxed);
}

/// The title looks at the controller more than once for a frame, all within this time
/// (`winmac_gpu::anti_lag::looks`).
const ONE_LOOK: u64 = 4 * MS;

/// The title looks at the controller, as it does at the start of each step.
pub(crate) fn looked() {
    if !on() {
        return;
    }
    let (now, last) = (now(), STEP_AT.load(Relaxed));
    if now.saturating_sub(last) < ONE_LOOK || STEP_AT.compare_exchange(last, now, Relaxed, Relaxed).is_err() {
        return;
    }
    if last != 0 {
        let took = now - last;
        let least = (f64::from(winmac_gpu::frame::least_step()) * 1e9) as u64;
        STEPS.fetch_add(1, Relaxed);
        DRIFT.fetch_add(ahead(took, least, MOST.load(Relaxed)), Relaxed);
        LONGEST.fetch_max(took, Relaxed);
    }
}

/// How far a frame that `took` so long puts the title's clock ahead of the wall clock.
fn ahead(took: u64, least: u64, most: u64) -> i64 {
    took.max(least).min(most) as i64 - took as i64
}

/// The title's mixer begins a block.
pub(crate) fn mixed() {
    if on() {
        BLOCKS.fetch_add(1, Relaxed);
    }
}

/// The title hands a packet of a voice to its decoder.
pub(crate) fn packet() {
    if on() {
        PACKETS.fetch_add(1, Relaxed);
    }
}

// What the thread makes of it.

/// So often it looks, and so many looks it remembers: four seconds.
const LOOK: Duration = Duration::from_millis(50);
const KEPT: usize = 80;
/// So many looks in a row are a change of the picture or of the voices; a silence with a page in place of the
/// world; a silence by itself, or a world after a loading screen.
const FEW: usize = 3;
const BOTH: usize = 10;
const SURE: usize = 30;

/// A frame of the world has this many draws at least; one of the menu's pages fewer, one of loading ten or so.
const WORLD: u64 = 1000;
const PAGE: u64 = 30;
/// Fewer packets a block than this are a silence, more than the second are voices for sure. Where a scene had few,
/// half of them do, but never fewer than the third: the menu's music alone has 2.1, by turns 1.6 and 2.7 a look.
const SILENT: f64 = 1.0;
const LOUD: f64 = 5.0;
const LEAST_LOUD: f64 = 3.2;
/// The music of the menu in packets a second, with its other sounds, in each of two seconds of so many looks.
const MUSIC: std::ops::Range<f64> = 380.0..600.0;
const HEARD: usize = 20;

/// For so long after a pause it tells of every second, and so long it waits for the later of picture and voices.
const AFTER: u64 = 30 * SECOND;
const WAIT: u64 = 3 * SECOND;
/// The first frame of the world may take long, and the title has counted it by the time it is shown. So the clocks
/// after a pause are compared from this long before.
const LEAD: u64 = 300 * MS;

/// What was counted until a look, all since the start but `draws` (the last frame's) and `longest`.
#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    at: u64,
    frames: u64,
    draws: u64,
    steps: u64,
    longest: u64,
    drift: i64,
    blocks: u64,
    packets: u64,
}

fn sample() -> Sample {
    let (frames, draws) = winmac_gpu::queue::last_presented();
    Sample {
        at: now(),
        frames,
        draws,
        steps: STEPS.load(Relaxed),
        longest: LONGEST.swap(0, Relaxed),
        drift: DRIFT.load(Relaxed),
        blocks: BLOCKS.load(Relaxed),
        packets: PACKETS.load(Relaxed),
    }
}

impl Sample {
    /// Packets a block since the look `before`; `None` if the mixer made no block.
    fn packets_a_block(&self, before: &Self) -> Option<f64> {
        let blocks = self.blocks - before.blocks;
        (blocks > 0).then(|| (self.packets - before.packets) as f64 / blocks as f64)
    }

    /// How far picture and sound went ahead of the wall clock since the look `before`, in seconds.
    fn clocks(&self, before: &Self) -> (f64, f64) {
        let sound = ((self.blocks - before.blocks) * BLOCK_NS) as f64 - (self.at - before.at) as f64;
        ((self.drift - before.drift) as f64 / 1e9, sound / 1e9)
    }

    fn seconds_since(&self, before: &Self) -> f64 {
        (self.at as f64 - before.at as f64) / 1e9
    }
}

/// What is on the screen.
#[derive(Clone, Copy, Debug, Default)]
enum Place {
    /// No world yet, or no more: the start, loading.
    #[default]
    Elsewhere,
    World,
    Silent(Silence),
}

/// The voices stopped: a pause, or a cut of the title's own.
#[derive(Clone, Copy, Debug)]
struct Silence {
    /// The last look before the voices stopped, or before the page came if that was earlier.
    since: Sample,
    /// Packets a block until then.
    before: f64,
    /// The draws of the page in place of the world, if there was one, and when the voices stopped after it came.
    page: Option<(u64, Option<f64>)>,
    /// The menu's music was heard: it is a pause.
    pause: bool,
    /// The voices are back since this look, the picture is not yet.
    back: Option<Sample>,
}

impl Silence {
    /// So many packets a block are the voices of its scene again.
    fn loud(&self) -> f64 {
        (self.before / 2.0).clamp(LEAST_LOUD, LOUD)
    }

    /// The line for its beginning, told at the look `s`.
    fn begins(&self, s: &Sample) -> String {
        let shown = match self.page {
            Some((draws, Some(later))) => format!("{} the picture, a page with {draws} draws in place of the world", order(later)),
            Some((draws, None)) => format!("while the world was drawn, now a page with {draws} draws"),
            None => format!("while the world was drawn, and still is: {} draws", s.draws),
        };
        format!("a pause began {:.1} s ago, the voices ({:.0} packets a block) stopped {shown}", s.seconds_since(&self.since), self.before)
    }

    /// The line for its end: when the picture and the voices came back, as far as that is known.
    fn ends(&self, first: &Sample, picture: Option<Sample>, voices: Option<Sample>) -> String {
        let long = first.seconds_since(&self.since);
        let what = match self.page {
            _ if self.pause => format!("the pause ends after {long:.1} s"),
            Some((draws, _)) => format!("no voice for {long:.1} s and a page with {draws} draws, a short pause or a cut of the title's own"),
            None => format!("no voice for {long:.1} s, a short pause or a cut of the title's own"),
        };
        match (picture, voices) {
            (Some(p), Some(v)) => format!("{what}; the voices came back {} the picture", order(v.seconds_since(&p))),
            (Some(_), None) => format!("{what}; the picture is back, when the voices came is not known"),
            (None, _) if self.page.is_none() => format!("{what}; the voices are back, the world was drawn all the time"),
            (None, _) => format!("{what}; the voices are back, when the picture came is not known"),
        }
    }
}

/// A stretch the log is told of: where it began, up to where it is told, and the longest frame since then.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    from: Sample,
    told: Sample,
    longest: u64,
}

impl Stretch {
    /// The line for what came since the last one, once that is `length`.
    fn line(&mut self, s: &Sample, length: u64) -> Option<String> {
        self.longest = self.longest.max(s.longest);
        if s.at - self.told.at < length {
            return None;
        }
        let (picture, sound) = s.clocks(&self.told);
        let wall = s.seconds_since(&self.told);
        let line = format!(
            "{wall:.2} s: {} frames in {} steps, longest {:.0} ms, the picture's clock {:.2} s; {} of {:.0} blocks, the sound's clock {:.2} s, {:.0} packets a block",
            s.frames - self.told.frames,
            s.steps - self.told.steps,
            self.longest as f64 / 1e6,
            wall + picture,
            s.blocks - self.told.blocks,
            wall * 1e9 / BLOCK_NS as f64,
            wall + sound,
            s.packets_a_block(&self.told).unwrap_or_default()
        );
        (self.told, self.longest) = (*s, 0);
        Some(line)
    }
}

#[derive(Default)]
struct Watch {
    /// The last looks, the newest at the end.
    seen: VecDeque<Sample>,
    place: Place,
    /// Since the last pause, and the running minute of the world.
    after: Option<Stretch>,
    minute: Option<Stretch>,
}

impl Watch {
    /// Since when `holds` was true of each look and the one before it: the first of them and how many there are.
    fn since(&self, holds: impl Fn(&Sample, &Sample) -> bool) -> Option<(Sample, usize)> {
        let pairs = self.seen.iter().zip(self.seen.iter().skip(1)).rev();
        let n = pairs.take_while(|(before, s)| holds(s, before)).count();
        (n > 0).then(|| (self.seen[self.seen.len() - n], n))
    }

    fn drawn(&self, draws: std::ops::Range<u64>) -> Option<(Sample, usize)> {
        self.since(|s, _| draws.contains(&s.draws))
    }

    fn voices(&self, packets: std::ops::Range<f64>) -> Option<(Sample, usize)> {
        self.since(|s, before| s.packets_a_block(before).is_some_and(|p| packets.contains(&p)))
    }

    /// Whether the title decoded the menu's music and no scene in each of the last two seconds, all of them after
    /// the look `since`.
    fn music(&self, since: &Sample) -> bool {
        let look = |seconds: usize| self.seen.len().checked_sub(1 + seconds * HEARD).map(|i| &self.seen[i]);
        let (Some(first), Some(middle), Some(last)) = (look(2), look(1), look(0)) else { return false };
        let of = |s: &Sample, before: &Sample| MUSIC.contains(&((s.packets - before.packets) as f64 / s.seconds_since(before)));
        first.at >= since.at && of(middle, first) && of(last, middle)
    }

    /// The lines after one more look.
    fn look(&mut self, s: Sample) -> Vec<String> {
        let mut lines = Vec::new();
        if self.seen.len() == KEPT {
            self.seen.pop_front();
        }
        self.seen.push_back(s);
        let at_least = |streak: Option<(Sample, usize)>, n| streak.filter(|&(_, long)| long >= n).map(|(from, _)| from);
        let world = self.drawn(WORLD..u64::MAX);
        let page = at_least(self.drawn(PAGE..WORLD), BOTH);
        let loading = at_least(self.drawn(0..PAGE), SURE).is_some();
        match self.place {
            Place::Elsewhere => {
                if at_least(world, SURE).and(at_least(self.voices(LOUD..f64::INFINITY), FEW)).is_some() {
                    self.enter(s);
                }
            }
            Place::World if loading => self.leave(Place::Elsewhere),
            Place::World => {
                if let Some((stopped, long)) = self.voices(0.0..SILENT)
                    && (long >= SURE || long >= BOTH && page.is_some())
                {
                    // A page that was there long before is a dark scene of the world.
                    let page = page.filter(|p| stopped.seconds_since(p).abs() * 1e9 < WAIT as f64);
                    self.leave(Place::Silent(Silence {
                        since: page.filter(|p| p.at < stopped.at).unwrap_or(stopped),
                        before: stopped.packets_a_block(&self.seen[0]).unwrap_or_default(),
                        page: page.map(|p| (s.draws, Some(stopped.seconds_since(&p)))),
                        pause: false,
                        back: None,
                    }));
                }
            }
            Place::Silent(mut silence) => {
                if page.is_some() && silence.page.is_none() {
                    silence.page = Some((s.draws, None));
                }
                let music = self.music(&silence.since);
                if music && !silence.pause && silence.back.is_none() {
                    silence.pause = true;
                    lines.push(silence.begins(&s));
                }
                silence.back = silence.back.or(at_least(self.voices(silence.loud()..f64::INFINITY), FEW));
                let picture = at_least(world, FEW);
                match (picture, silence.back) {
                    (Some(picture), Some(back)) => {
                        // Drawn for longer than the voices could be late: it was there behind the menu.
                        let picture = Some(picture).filter(|p| silence.page.is_some() && back.at < p.at + WAIT);
                        lines.push(self.over(silence, picture, Some(back)));
                    }
                    (None, Some(back)) if s.at - back.at >= WAIT => lines.push(self.over(silence, None, Some(back))),
                    // A scene of few voices, which do not tell when they are back.
                    (Some(picture), None)
                        if silence.page.is_some() && silence.before < 2.0 * LEAST_LOUD && !music && s.at - picture.at >= WAIT =>
                    {
                        lines.push(self.over(silence, Some(picture), None));
                    }
                    (_, None) if loading => {
                        if silence.pause {
                            lines.push(format!("the pause ends after {:.1} s in a loading screen", s.seconds_since(&silence.since)));
                        }
                        self.leave(Place::Elsewhere);
                    }
                    _ => self.place = Place::Silent(silence),
                }
            }
        }
        if let Some(after) = &mut self.after {
            if let Some(line) = after.line(&s, SECOND) {
                let (picture, sound) = s.clocks(&after.from);
                let since = s.seconds_since(&after.from) - LEAD as f64 / 1e9;
                lines.push(format!("{line}; {since:.1} s after it: picture {picture:+.2} s, sound {sound:+.2} s"));
            }
            if s.at - after.from.at >= AFTER + LEAD {
                self.after = None;
            }
        }
        if let Some(minute) = &mut self.minute
            && let Some(line) = minute.line(&s, 60 * SECOND)
        {
            lines.push(format!("{line}, a minute of the world"));
        }
        lines
    }

    fn enter(&mut self, from: Sample) {
        (self.place, self.minute) = (Place::World, Some(self.stretch(from)));
    }

    /// A stretch from the look `from` on, which may be one of the last ones.
    fn stretch(&self, from: Sample) -> Stretch {
        let longest = self.seen.iter().filter(|s| s.at > from.at).map(|s| s.longest).max().unwrap_or(0);
        Stretch { from, told: from, longest }
    }

    fn leave(&mut self, place: Place) {
        (self.place, self.after, self.minute) = (place, None, None);
    }

    /// The `silence` is over since the `picture` or the `voices` came back, whichever was first: the line for it.
    fn over(&mut self, silence: Silence, picture: Option<Sample>, voices: Option<Sample>) -> String {
        let first = [picture, voices].into_iter().flatten().min_by_key(|s| s.at).unwrap_or_default();
        self.enter(first);
        let from = self.seen.iter().rfind(|s| s.at + LEAD <= first.at).copied().unwrap_or(first);
        self.after = Some(self.stretch(from));
        silence.ends(&first, picture, voices)
    }
}

/// When the voices did something, `seconds` after the picture.
fn order(seconds: f64) -> String {
    format!("{:.2} s {}", seconds.abs(), if seconds < 0.0 { "before" } else { "after" })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A title that makes frames and blocks at a steady rate.
    #[derive(Default)]
    struct Title {
        watch: Watch,
        s: Sample,
        frames: f64,
        blocks: f64,
        packets: f64,
        lines: Vec<String>,
    }

    impl Title {
        fn run(&mut self, seconds: f64, fps: f64, draws: u64, blocks: f64, packets: f64) -> &mut Self {
            let look = LOOK.as_secs_f64();
            for _ in 0..(seconds / look).round() as usize {
                self.frames += fps * look;
                self.blocks += blocks * look;
                self.packets += blocks * look * packets;
                self.s.at += LOOK.as_nanos() as u64;
                self.s.draws = draws;
                self.s.longest = 0;
                while self.s.frames + 1 <= self.frames as u64 {
                    let took = (1e9 / fps) as u64;
                    self.s.frames += 1;
                    self.s.steps += 1;
                    self.s.drift += ahead(took, SECOND / 30, SECOND / 15);
                    self.s.longest = took;
                }
                (self.s.blocks, self.s.packets) = (self.blocks as u64, self.packets as u64);
                self.lines.extend(self.watch.look(self.s));
            }
            self
        }

        fn world(&mut self, seconds: f64) -> &mut Self {
            self.run(seconds, 30.0, 3755, 187.5, 20.0)
        }

        fn silence(&mut self, seconds: f64, draws: u64) -> &mut Self {
            self.run(seconds, 30.0, draws, 187.5, 0.0)
        }

        /// The menu, with its music.
        fn menu(&mut self, seconds: f64, draws: u64) -> &mut Self {
            self.run(seconds, 30.0, draws, 187.5, 400.0 / 187.5)
        }

        /// A scene of few voices.
        fn few(&mut self, seconds: f64, packets: f64) -> &mut Self {
            self.run(seconds, 30.0, 3755, 187.5, packets)
        }

        fn said(&self, what: &str) -> usize {
            self.lines.iter().filter(|l| l.contains(what)).count()
        }
    }

    #[test]
    fn off_unless_asked_for() {
        let asked = std::env::var_os(SWITCH).is_some_and(|v| v == "1");
        assert_eq!(on(), asked);
        looked();
        mixed();
        packet();
        if !asked {
            assert_eq!((STEP_AT.load(Relaxed), BLOCKS.load(Relaxed), PACKETS.load(Relaxed)), (0, 0, 0));
        }
    }

    /// The title's rule: a frame counts for its own time between 1/30 and 1/15 s.
    #[test]
    fn a_frame_counts_for_a_thirtieth_to_a_fifteenth() {
        let of = |ms: u64| ahead(ms * MS, 33 * MS, 66 * MS) / MS as i64;
        assert_eq!((of(20), of(33), of(50), of(66), of(100), of(4000)), (13, 0, 0, 0, -34, -3934));
    }

    #[test]
    fn a_pause_and_the_half_minute_after_it() {
        let mut t = Title::default();
        t.run(5.0, 30.0, 10, 187.5, 0.0).world(10.0);
        assert!(t.lines.is_empty(), "{:?}", t.lines);
        // The voices stop at once, the menu's music comes four seconds later. Only then it is called a pause.
        t.run(4.0, 30.0, 91, 187.5, 0.0);
        assert!(t.lines.is_empty(), "{:?}", t.lines);
        t.menu(13.0, 98);
        assert_eq!(t.lines.len(), 1, "{:?}", t.lines);
        assert_eq!(t.said("a pause began 5.9 s ago"), 1, "{:?}", t.lines);
        assert_eq!(t.said("the voices (20 packets a block) stopped 0.00 s after the picture, a page with 91 draws in place of the world"), 1, "{:?}", t.lines);
        // Then ten frames a second, and a mixer that makes 173 blocks of 187.5.
        t.run(40.0, 10.0, 4100, 173.0, 34.0);
        for l in &t.lines {
            println!("sound and picture: {l}");
        }
        assert_eq!(t.said("the pause ends after 17.0 s; the voices came back 0.00 s after the picture"), 1);
        assert_eq!((t.said(" s after it: picture"), t.lines.len()), (30, 32));
        // A third of the time is missing in the picture, a thirteenth in the sound.
        assert!(t.lines[31].contains("29.7 s after it: picture -9.9"), "{}", t.lines[31]);
        assert!(t.lines[31].contains("sound -2.3"), "{}", t.lines[31]);
        assert!(t.lines[5].contains("10 frames in 10 steps, longest 100 ms, the picture's clock 0.67 s; 173 of 188 blocks"), "{}", t.lines[5]);
    }

    /// The graphics chip comes out of the menu slowly: 6, 10 and 12 frames in the first three seconds.
    #[test]
    fn the_first_frames_after_a_pause() {
        let mut t = Title::default();
        t.world(5.0).silence(4.0, 91).menu(8.0, 91);
        let before = t.s.drift;
        for fps in [6.0, 10.0, 12.0] {
            t.run(1.0, fps, 3755, 187.5, 20.0);
        }
        t.world(10.0);
        // All that they were longer than 1/15 s is in the last line, that of the first one too, and the sound went on.
        let lost = (t.s.drift - before) as f64 / 1e9;
        assert!((-1.2..-1.0).contains(&lost), "{lost}");
        let last = t.lines.last().unwrap();
        assert!(last.contains(&format!(" after it: picture {lost:+.2} s, sound ")) && last.contains("0.00 s"), "{lost}: {:?}", t.lines);
        assert!(t.lines[2].contains("longest 167 ms"), "{:?}", t.lines);
    }

    #[test]
    fn voices_that_come_later_or_sooner_than_the_picture() {
        let mut t = Title::default();
        t.world(5.0).silence(4.0, 91).menu(4.0, 91).menu(1.5, 3755).world(3.0);
        assert_eq!(t.said("the voices came back 1.50 s after the picture"), 1, "{:?}", t.lines);
        t.lines.clear();
        t.silence(4.0, 91).menu(4.0, 91).run(1.0, 30.0, 91, 187.5, 20.0).world(3.0);
        assert_eq!(t.said("the voices came back 1.00 s before the picture"), 1, "{:?}", t.lines);
        // A scene of four packets a block: half of them would do, but the menu's music alone has as many.
        let mut t = Title::default();
        t.world(5.0).few(5.0, 4.0).silence(4.0, 91).menu(4.0, 91).few(5.0, 4.0);
        assert_eq!((t.said("the voices (4 packets a block) stopped"), t.said("came back 0.00 s after")), (1, 1), "{:?}", t.lines);
        // And one of two, which cannot be told from it: only the picture says that the pause is over.
        t.lines.clear();
        t.few(5.0, 1.5).silence(4.0, 91).menu(4.0, 91).few(8.0, 1.5);
        assert_eq!(t.said("the pause ends after 8.0 s; the picture is back, when the voices came is not known"), 1, "{:?}", t.lines);
        assert!(t.lines.last().is_some_and(|l| l.contains(" 7.0 s after it: ")), "{:?}", t.lines);
    }

    #[test]
    fn a_menu_with_the_world_behind_it() {
        let mut t = Title::default();
        t.world(5.0).silence(4.0, 5040).menu(4.0, 5040).world(3.0);
        assert_eq!((t.said("and still is: 5040 draws"), t.said("the world was drawn all the time")), (1, 1), "{:?}", t.lines);
        // A page first, then the settings with the world behind them, for longer than voices are late.
        t.lines.clear();
        t.silence(4.0, 91).menu(9.0, 5040).world(3.0);
        assert_eq!((t.said("a page with 91 draws"), t.said("ends after 13.0 s"), t.said("is not known")), (1, 1, 1), "{:?}", t.lines);
        // The other way round.
        t.lines.clear();
        t.silence(2.0, 5040).silence(2.0, 91).menu(4.0, 91).world(3.0);
        assert_eq!((t.said("now a page with 91 draws"), t.said("came back 0.00 s after the picture")), (1, 1), "{:?}", t.lines);
    }

    /// The menu's sounds come on top of its music, and a scene that comes back is no music on its way there.
    #[test]
    fn the_music_of_the_menu() {
        let mut t = Title::default();
        t.world(5.0).silence(4.0, 5040).run(9.0, 30.0, 5040, 187.5, 2.7).world(3.0);
        assert_eq!((t.said("a pause began"), t.said("the pause ends after 13.0 s")), (1, 1), "{:?}", t.lines);
        for packets in [3.3, 4.0, 6.0, 9.0, 20.0, 34.0] {
            let mut t = Title::default();
            t.world(5.0).few(5.0, packets).silence(2.0, 91).run(1.0, 30.0, 91, 187.5, packets).few(5.0, packets);
            // Too few voices to tell when they are back: then it is the picture that ends it, a second later here.
            let long = if packets < 3.5 { "3.0" } else { "2.0" };
            assert_eq!((t.said("pause began"), t.said(&format!("no voice for {long} s and a page with 91 draws"))), (0, 1), "{packets}: {:?}", t.lines);
        }
    }

    /// Too short for the menu's music: nobody can tell whether it was a pause, so the log does not say so.
    #[test]
    fn a_short_silence_is_not_called_a_pause() {
        let mut t = Title::default();
        t.world(5.0).silence(2.0, 91).world(32.0);
        assert!(t.lines[0].starts_with("no voice for 2.0 s and a page with 91 draws, a short pause or a cut of the title's own; the voices came back"), "{:?}", t.lines);
        assert_eq!((t.said(" s after it: "), t.lines.len()), (30, 31), "{:?}", t.lines);
        t.lines.clear();
        t.silence(2.0, 3000).world(1.5);
        assert!(t.lines[0].starts_with("no voice for 2.0 s, a short pause or a cut of the title's own; the voices are back, the world"), "{:?}", t.lines);
    }

    #[test]
    fn what_is_no_silence() {
        let mut t = Title::default();
        t.world(5.0)
            // A dark picture between two scenes, half a second without a voice, and a scene of few voices.
            .run(2.0, 30.0, 150, 187.5, 20.0)
            .world(5.0)
            .silence(0.5, 3000)
            .world(5.0)
            .few(8.0, 2.13)
            .world(5.0)
            // The mixer stands still: no block says nothing of the voices.
            .run(3.0, 30.0, 3000, 0.0, 0.0)
            .world(5.0)
            // Loading, and the world after it.
            .silence(20.0, 11)
            .world(5.0);
        assert!(t.lines.is_empty(), "{:?}", t.lines);
        // Out of a pause into loading, as with another saved game.
        t.silence(4.0, 91).menu(4.0, 91).silence(10.0, 11).world(5.0);
        assert_eq!((t.lines.len(), t.said("in a loading screen")), (2, 1), "{:?}", t.lines);
    }

    #[test]
    fn a_line_a_minute_for_the_world() {
        let mut t = Title::default();
        t.world(1.0).run(125.0, 25.0, 3755, 187.5, 20.0);
        assert_eq!((t.lines.len(), t.said("a minute of the world")), (2, 2), "{:?}", t.lines);
        // Shorter frames than the title's least step: each counts for 1/30 s all the same, so its clock is a fifth too fast.
        let mut t = Title::default();
        t.run(62.0, 36.0, 3755, 187.5, 20.0);
        assert!(t.lines[0].contains("2160 frames in 2160 steps") && t.lines[0].contains("the picture's clock 72.00 s"), "{:?}", t.lines);
    }
}
