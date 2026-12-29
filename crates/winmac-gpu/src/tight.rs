//! mac (`WINMAC_METAL_TIGHT=1`, off unless set): when the graphics chip's
//! memory is nearly full, and what may go then. Plain numbers; what does it is
//! `crate::metal::tight`.
//!
//! **Why.** macOS names how much memory a device may use
//! (`recommendedMaxWorkingSetSize`, 11.8 GiB of 16). It refuses nothing past it
//! when memory is asked for. It ends the work of the graphics chip that needs
//! the memory, with "out of memory". In a session of 57 minutes on an M4 with
//! 16 GB none of 541 looks with less than 98 % of it in use had such an error
//! beside it, and 13 of the 15 with 99 % and more had. 131 pieces of work were
//! lost in the last five minutes, what they were to draw stayed black, and the
//! game ended for too many errors within a minute. Two more sessions on such
//! Macs ended with a hang at 99 and 100 %. Nothing gave way before that, and
//! nothing did after the first error.
//!
//! **Who sees nothing of it.** In 58 sessions of players only Macs with 16 GB
//! came past [`NEAR`], in 5 of their 11, and one of these only for a moment as
//! the world loaded. The most of the others were 74 % (18 GB, one session of
//! three minutes), 82 % (24 GB), 54 % (32 GB), 61 % (36 GB), 45 % (48 GB) and
//! 31 % (64 GB). Below it nothing here changes anything. In the session above it
//! would have held for 6 of the 52 minutes before the first error, a few at a time.
//!
//! **What it brings.** Hardly any memory goes back to macOS: textures that go
//! leave holes in the heaps, and a heap goes only when it is empty. In nine
//! sessions a tenth of what went was off the device after 5 seconds and less
//! than a third after 30. But the next textures need no new heaps then, so what
//! is used stops growing. That puts a loss off, and it does not rule one out.
//!
//! **What goes**, by what it costs the picture ([`Level`]):
//! - past [`NEAR`]: half of the textures kept in case they are shown again,
//!   memory for uploads and commands at rest, and empty heaps;
//! - past [`CLOSE`]: three quarters of the kept textures;
//! - after an order was lost for want of memory: seven eighths of them, and if
//!   more are lost once that had its time ([`SHARE_MS`]) the title is told that
//!   it has less room for what it streams ([`Guard::share`]). It then leaves out
//!   the finest levels itself, those of what matters least first, as it does
//!   whenever its room is full.
//!
//! None of it takes anything the GPU may still read, and nothing waits for less.
//! Pictures the title drew into are not among it: whether they go says
//! `WINMAC_METAL_TARGET_EVICT` alone (`crate::metal::ended`), and an M1 to M4
//! only counts them, however full it is. A run of three minutes on an M5 Pro let
//! one of 31 MiB go. That is no reason to be the first to try it on a Mac that
//! has not lost anything yet.
//!
//! **What counts as used** ([`used`]): what the device has allocated. While a
//! world loads that holds gigabytes of the title's memory that is wrapped and
//! not resident, which nothing is refused for: so not more than what is
//! resident and [`BESIDE`], or a fifth of the limit where that is more. In 12
//! sessions on Macs with 16 and 18 GB that leaves out 52 looks at a world that
//! loads with 96 % of the limit allocated. No order was lost beside any of them.

/// How full it is. In the order of what goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) enum Level {
    #[default]
    Calm,
    Near,
    Close,
    /// An order was lost with "out of memory" a short while ago.
    Lost,
}

impl Level {
    pub(crate) fn of(n: u8) -> Level {
        [Level::Calm, Level::Near, Level::Close, Level::Lost][usize::from(n.min(3))]
    }
}

/// Shares of the limit in thousandths: from where on a level holds, and below which it ends.
const NEAR: [u64; 2] = [960, 950];
const CLOSE: [u64; 2] = [975, 965];
/// So long the use has to be low before a level ends.
const QUIET_MS: u64 = 20_000;
/// So long after the last lost order [`Level::Lost`] holds.
const LOST_MS: u64 = 120_000;
/// The least the title is left of its room for what it streams, in thousandths, how much goes at a time, and how long
/// each step gets to show.
const SHARE_LEAST: u64 = 800;
const SHARE_STEP: u64 = 100;
const SHARE_MS: u64 = 5_000;

/// One look at the device's memory.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Look {
    pub(crate) at_ms: u64,
    pub(crate) allocated: u64,
    /// What of it is resident (0: not known).
    pub(crate) resident: u64,
    /// The working set macOS names (0: not known).
    pub(crate) limit: u64,
    /// Orders lost with "out of memory" since the start.
    pub(crate) lost: u64,
}

/// What a device holds beside what is resident here, and may use all the same (its upscaler, frame generation and the window
/// have textures of their own). Once the world had loaded that was 2.8 GiB at most in 47 sessions. In the first two minutes
/// it was 3.9 to 9 GiB at some time in each of them.
const BESIDE: u64 = 3 << 30;

/// The use of a look (module comment).
pub(crate) fn used(look: &Look) -> u64 {
    match look.resident {
        0 => look.allocated,
        resident => look.allocated.min(resident.saturating_add(BESIDE.max(look.limit / 5))),
    }
}

fn part(of: u64, thousandths: u64) -> u64 {
    (u128::from(of) * u128::from(thousandths) / 1000) as u64
}

#[derive(Default)]
pub(crate) struct Guard {
    level: Level,
    lost: u64,
    lost_at: Option<u64>,
    /// Since when a lower level would do.
    lower: Option<u64>,
    /// The use at which an order was lost, the lowest so far (0: none), if that was near what macOS names: the limit that
    /// holds on this Mac, as other programs use the graphics chip too.
    met: u64,
    /// Thousandths of its room for what it streams that the title is left. Not raised again in a session: a Mac that has
    /// lost work is at its edge until the end, and textures that come and go cost more than they bring.
    share: Option<u64>,
    /// Since when what went last has its time to show, and how many orders were lost by the end of that.
    share_at: u64,
    share_lost: u64,
    use_now: u64,
    limit_now: u64,
}

impl Guard {
    /// The level from this look on.
    pub(crate) fn look(&mut self, look: &Look) -> Level {
        if look.limit == 0 {
            return self.level;
        }
        let (now, before) = (look.at_ms, self.level);
        let used = used(look);
        if look.lost > self.lost {
            self.lost = look.lost;
            self.lost_at = Some(now);
            // Below that something else was in the way: this device's own limit is higher up, and what was in the way may be
            // gone in a minute.
            if used >= part(look.limit, NEAR[0]) {
                let met = used.min(look.limit);
                self.met = if self.met == 0 { met } else { self.met.min(met) };
            }
        }
        self.use_now = used;
        self.limit_now = if self.met == 0 { look.limit } else { self.met.min(look.limit) };
        let wanted = if self.lost_at.is_some_and(|at| now.saturating_sub(at) < LOST_MS) {
            Level::Lost
        } else {
            let past = |[from, to]: [u64; 2], held: bool| used >= part(self.limit_now, if held { to } else { from });
            if past(CLOSE, self.level >= Level::Close) {
                Level::Close
            } else if past(NEAR, self.level >= Level::Near) {
                Level::Near
            } else {
                Level::Calm
            }
        };
        if wanted >= self.level {
            self.level = wanted;
            self.lower = None;
        } else if now.saturating_sub(*self.lower.get_or_insert(now)) >= QUIET_MS {
            self.level = wanted;
            self.lower = None;
        }
        self.step(now, before);
        self.level
    }

    /// The title's room gets smaller only if work is lost again when what goes first had its time. That it is still nearly
    /// full by then is no reason: a session may be that for an hour and lose nothing, and what the title leaves out stays out.
    fn step(&mut self, now: u64, before: Level) {
        if self.level != Level::Lost {
            return;
        }
        if before != Level::Lost {
            self.share_at = now;
        }
        if now.saturating_sub(self.share_at) < SHARE_MS {
            // An error seldom comes alone. What is lost before what went has had its time says nothing about it.
            self.share_lost = self.lost;
            return;
        }
        if self.lost > self.share_lost && self.share() > SHARE_LEAST {
            self.share = Some(self.share() - SHARE_STEP);
            (self.share_at, self.share_lost) = (now, self.lost);
        }
    }

    /// Thousandths of its room for what it streams that the title is to have.
    pub(crate) fn share(&self) -> u64 {
        self.share.unwrap_or(1000)
    }

    /// What to stay under, in bytes: 0 while it is not tight.
    pub(crate) fn target(&self) -> u64 {
        if self.level == Level::Calm { 0 } else { part(self.limit_now, NEAR[1]) }
    }

    /// The bytes past that.
    pub(crate) fn over(&self) -> u64 {
        if self.level == Level::Calm { 0 } else { self.use_now.saturating_sub(self.target()) }
    }

    /// The use and the limit it is held against, of the last look.
    pub(crate) fn figures(&self) -> (u64, u64) {
        (self.use_now, self.limit_now)
    }
}

/// How many bytes of textures nobody shows are kept, of the `usual` ones.
pub(crate) fn kept(usual: u64, level: Level) -> u64 {
    match level {
        Level::Calm => usual,
        Level::Near => usual / 2,
        Level::Close => usual / 4,
        Level::Lost => usual / 8,
    }
}

/// How many upload buffers of each size may rest (`None`: as ever).
pub(crate) fn chunks(level: Level) -> Option<usize> {
    match level {
        Level::Calm => None,
        Level::Near => Some(4),
        Level::Close | Level::Lost => Some(1),
    }
}

/// One of the title's budgets for what it streams.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Budget {
    own: u64,
    put: u64,
}

impl Budget {
    pub(crate) const NEW: Budget = Budget { own: 0, put: 0 };

    /// The title's own.
    pub(crate) fn own(&self) -> u64 {
        self.own
    }

    /// What to put in the place of `now`, as it stands there, for the title to have `share` thousandths of its own. One
    /// it has set anew meanwhile is its own again. A budget is a multiple of 64 KiB, as the title counts its use.
    pub(crate) fn lower(&mut self, now: u64, share: u64) -> u64 {
        if self.put == 0 || now != self.put {
            self.own = now;
        }
        self.put = part(self.own, share) & !0xffff;
        self.put
    }
}

/// The working set to go by: macOS', or a smaller one asked for (`WINMAC_METAL_TIGHT_GB`, for a run that is to behave as
/// on a Mac with less memory).
pub(crate) fn limit(system: u64, asked: Option<&str>) -> u64 {
    match asked.and_then(|v| v.trim().parse::<f64>().ok()) {
        Some(gib) if gib.is_finite() && gib > 0.0 => system.min((gib * (1u64 << 30) as f64) as u64),
        _ => system,
    }
}

/// How many orders the bridge says were lost for want of memory: it answers in the word that asked for details, under a
/// mark (tight-memory.h). `None` from a bridge that does not count them.
pub(crate) fn lost_in(word: u64) -> Option<u64> {
    const MARK: u64 = 0x4c4f_5354;
    (word >> 32 == MARK).then_some(word & 0xffff_ffff)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;
    /// The working set macOS names on an M4 with 16 GB.
    const SMALL: u64 = 12_124 * MIB;

    fn at(seconds: u64, mib: u64, lost: u64) -> Look {
        Look { at_ms: seconds * 1000, allocated: mib * MIB, resident: (mib - 1900) * MIB, limit: SMALL, lost }
    }

    /// The use of a session that ran out of memory, rebuilt in round numbers: seconds, MiB. It is steady for the better
    /// part of an hour with three peaks, half a gigabyte comes within seconds, and from then on it stays there.
    const CURVE: [(u64, u64); 35] = [
        (0, 10_730), (180, 11_100), (600, 11_170), (940, 11_500), (960, 11_670), (1020, 11_720), (1080, 11_350), (1350, 11_040), (1800, 11_400), (1830, 11_750), (1880, 11_650), (1920, 11_350),
        (2400, 11_400), (2820, 11_450), (2835, 11_740), (2865, 11_640), (2890, 11_390), (3000, 11_200), (3100, 11_180), (3130, 11_230), (3137, 11_520), (3142, 11_740), (3147, 11_300),
        (3152, 11_840), (3157, 12_050), (3167, 12_050), (3173, 12_010), (3200, 11_920), (3230, 12_050), (3300, 11_880), (3367, 12_090), (3400, 12_030), (3430, 12_030), (3460, 12_200), (3472, 12_240)];
    /// From here on orders were lost in it (98.7 % of what macOS names).
    const GIVES_OUT: u64 = 11_970;

    fn on_curve(second: u64) -> u64 {
        let i = CURVE.iter().rposition(|&(s, _)| s <= second).unwrap();
        let (from, a) = CURVE[i];
        let Some(&(to, b)) = CURVE.get(i + 1) else { return a };
        (a as i64 + (b as i64 - a as i64) * (second - from) as i64 / (to - from) as i64) as u64
    }

    #[test]
    fn it_is_near_before_the_first_order_is_lost() {
        let mut guard = Guard::default();
        let level: Vec<Level> = (0..=3472).map(|s| guard.look(&at(s, on_curve(s), 0))).collect();
        let lost = (0..=3472).find(|&s| on_curve(s) >= GIVES_OUT).unwrap() as usize;
        // In the rise that ends it: how long before?
        let since = level[..lost].iter().rposition(|&l| l == Level::Calm).expect("never calm") + 1;
        assert!(since + 15 <= lost, "near since {since} s, the first order is lost at {lost} s");
        // For most of the time before nothing was needed.
        let near = level[..3100].iter().filter(|&&l| l > Level::Calm).count();
        assert!((60..600).contains(&near), "near for {near} s of 3100");
    }

    /// Only reckoned: a tenth of what goes is off the device at once, and what is then made anew fills the holes first. About a
    /// fifth of each rise in that session was heaps for textures. That puts the first loss off by minutes, and there are fewer.
    /// It does not rule them out, and a rise with no textures in it would end as before.
    #[test]
    fn what_goes_puts_the_first_loss_off() {
        let play = |on: bool| {
            let (mut guard, mut before, mut spared) = (Guard::default(), on_curve(0), 0);
            let (mut lost, mut first) = (0, None);
            for s in 0..=3472 {
                let room = if on { 320 - kept(320, guard.level) } else { 0 };
                spared = (spared + on_curve(s).saturating_sub(before) / 5).clamp(room / 10, room);
                before = on_curve(s);
                if before - spared >= GIVES_OUT {
                    lost += 1;
                    first.get_or_insert(s);
                }
                guard.look(&at(s, before - spared, lost));
            }
            (lost, first.expect("the end is full with it too"))
        };
        let (without, with) = (play(false), play(true));
        assert!(with.0 * 3 < without.0, "seconds past the limit: {with:?} with it, {without:?} without");
        assert!(with.1 > without.1 + 120, "the first of them: {with:?} with it, {without:?} without");
    }

    #[test]
    fn a_mac_with_enough_memory_sees_nothing_of_it() {
        // What macOS names with 16 GB (raised by the player), 18, 24, 32, 36, 48 and 64 GB, and the most a player's session took
        // there, in thousandths.
        for (limit, most) in [(13_312, 915), (13_640, 741), (18_186, 824), (25_559, 540), (28_754, 613), (38_339, 450), (53_084, 313)] {
            let mut guard = Guard::default();
            for s in 0..7200 {
                let allocated = part(limit * MIB, most - s % 40);
                assert_eq!(guard.look(&Look { at_ms: s * 1000, allocated, resident: allocated - 900 * MIB, limit: limit * MIB, lost: 0 }), Level::Calm, "{limit} MiB, second {s}");
            }
            assert_eq!((guard.target(), guard.over(), guard.share()), (0, 0, 1000));
            // The edge itself: a byte below it is calm, and it is not.
            let edge = part(limit * MIB, NEAR[0]);
            assert_eq!(guard.look(&Look { at_ms: 7_200_000, allocated: edge - 1, resident: 0, limit: limit * MIB, lost: 0 }), Level::Calm);
            assert_eq!((guard.target(), guard.over()), (0, 0), "nothing is asked for just below the edge");
            assert_eq!(guard.look(&Look { at_ms: 7_201_000, allocated: edge, resident: 0, limit: limit * MIB, lost: 0 }), Level::Near);
        }
        assert_eq!((kept(1536 * MIB, Level::Calm), chunks(Level::Calm)), (1536 * MIB, None));
        // Less is kept only from there on, and less at each step.
        assert_eq!([Level::Near, Level::Close].map(|level| kept(320, level)), [160, 80]);
    }

    /// A world that loads holds far more than macOS names, but it is not resident, and nothing was ever refused for it.
    #[test]
    fn a_world_that_loads_is_not_tight() {
        let mut guard = Guard::default();
        let load = Look { at_ms: 1000, allocated: 14_700 * MIB, resident: 5_000 * MIB, limit: SMALL, lost: 0 };
        assert_eq!(guard.look(&load), Level::Calm);
        // One that does not say what is resident goes by what is allocated.
        assert_eq!(guard.look(&Look { resident: 0, ..load }), Level::Close);
    }

    /// Once it has loaded, all of it counts. A smaller limit asked for makes what is beside the resident part no less.
    #[test]
    fn a_world_that_has_loaded_counts_whole() {
        // A run that was to behave as on a smaller Mac.
        let look = Look { at_ms: 0, allocated: 10_002 * MIB, resident: 7_782 * MIB, limit: 10_137 * MIB, lost: 0 };
        assert_eq!((used(&look), Guard::default().look(&look)), (look.allocated, Level::Close));
        let look = Look { at_ms: 0, allocated: 11_900 * MIB, resident: (11_900 - 2_881) * MIB, limit: SMALL, lost: 0 };
        assert_eq!((used(&look), Guard::default().look(&look)), (look.allocated, Level::Close));
        // On a Mac with much memory more of it may be beside.
        let look = Look { allocated: 40_000 * MIB, resident: 33_000 * MIB, limit: 38_339 * MIB, ..look };
        assert_eq!(used(&look), look.allocated);
    }

    #[test]
    fn it_ends_only_after_a_while_well_below() {
        let mut guard = Guard::default();
        assert_eq!(guard.look(&at(0, 11_650, 0)), Level::Near);
        assert_eq!(guard.look(&at(1, 11_830, 0)), Level::Close);
        // A little lower is not enough for either.
        assert_eq!(guard.look(&at(100, 11_750, 0)), Level::Close);
        assert_eq!(guard.look(&at(101, 11_600, 0)), Level::Close);
        assert_eq!(guard.look(&at(120, 11_600, 0)), Level::Close);
        assert_eq!(guard.look(&at(121, 11_600, 0)), Level::Near);
        assert_eq!(guard.look(&at(300, 11_530, 0)), Level::Near);
        assert_eq!(guard.look(&at(301, 11_500, 0)), Level::Near);
        // Once more in between starts it over.
        assert_eq!(guard.look(&at(310, 11_600, 0)), Level::Near);
        assert_eq!(guard.look(&at(322, 11_500, 0)), Level::Near);
        assert_eq!(guard.look(&at(342, 11_500, 0)), Level::Calm);
        assert_eq!((guard.target(), guard.over()), (0, 0));
    }

    #[test]
    fn a_lost_order_takes_the_most_at_once() {
        let mut guard = Guard::default();
        // However low the use looks.
        assert_eq!(guard.look(&at(0, 10_600, 0)), Level::Calm);
        assert_eq!(guard.look(&at(1, 10_600, 1)), Level::Lost);
        assert_eq!((kept(320, Level::Lost), chunks(Level::Lost)), (40, Some(1)));
        assert_eq!(guard.look(&at(120, 10_600, 1)), Level::Lost);
        // Two minutes and a while without another.
        assert_eq!(guard.look(&at(122, 9_000, 1)), Level::Lost);
        assert_eq!(guard.look(&at(142, 9_000, 1)), Level::Calm);
        assert_eq!(guard.look(&at(143, 9_000, 2)), Level::Lost);
    }

    /// Where orders were lost is where the memory ends on this Mac, whatever macOS names.
    #[test]
    fn the_limit_is_where_an_order_was_lost() {
        let mut guard = Guard::default();
        guard.look(&at(0, 11_900, 1));
        assert_eq!(guard.figures(), (11_900 * MIB, 11_900 * MIB));
        assert_eq!(guard.target(), part(11_900 * MIB, NEAR[1]));
        assert_eq!(guard.over(), 11_900 * MIB - guard.target());
        guard.look(&at(1, 11_800, 2));
        assert_eq!(guard.figures().1, 11_800 * MIB);
        // A later one higher up does not raise it.
        guard.look(&at(2, 12_000, 3));
        assert_eq!(guard.figures().1, 11_800 * MIB);
        guard.look(&at(3, 13_000, 4));
        assert_eq!(guard.figures().1, 11_800 * MIB);
        // And never more than what macOS names.
        let mut guard = Guard::default();
        guard.look(&at(0, 13_000, 1));
        assert_eq!(guard.figures().1, SMALL);
    }

    /// One well below it says nothing about where that is. The whole Mac was short of memory then, as while a world loads and
    /// other programs are open. What can go goes for two minutes, and then it is as if nothing had been. If it were taken for
    /// the limit, a Mac with 16 GB would do with a quarter of the kept textures for the rest of the session.
    #[test]
    fn a_loss_far_below_the_limit_is_none_of_its_own() {
        let mut guard = Guard::default();
        guard.look(&at(150, 10_240, 1));
        guard.look(&at(152, 10_240, 2));
        assert_eq!((guard.level, guard.figures().1), (Level::Lost, SMALL));
        let level: Vec<Level> = (153..3600).map(|s| guard.look(&at(s, 11_300, 2))).collect();
        assert!(level[..110].iter().all(|&l| l == Level::Lost));
        assert_eq!(level[150..].iter().filter(|&&l| l != Level::Calm).count(), 0, "seconds it was not calm later on");
        assert_eq!(guard.share(), 1000);
    }

    #[test]
    fn the_title_gets_less_room_only_after_a_loss_and_in_steps() {
        let mut guard = Guard::default();
        for s in 0..600 {
            guard.look(&at(s, 12_050, 0));
        }
        assert_eq!((guard.level, guard.share()), (Level::Close, 1000));
        for s in 600..630 {
            guard.look(&at(s, 12_050, 1));
        }
        assert_eq!((guard.level, guard.share()), (Level::Lost, 1000), "still full, but nothing more was lost");
        guard.look(&at(630, 12_050, 2));
        assert_eq!(guard.share(), 900);
        guard.look(&at(634, 12_050, 9));
        assert_eq!(guard.share(), 900, "that step had no time to show yet");
        // Low enough, and nothing more was lost: it stays there.
        for s in 635..700 {
            guard.look(&at(s, 11_500, 9));
        }
        assert_eq!(guard.share(), 900);
        guard.look(&at(700, 11_500, 10));
        assert_eq!(guard.share(), 800);
        for s in 701..720 {
            guard.look(&at(s, 12_050, s));
        }
        assert_eq!(guard.share(), 800);
        // It is not raised again.
        for s in 1000..2000 {
            guard.look(&at(s, 9_000, 719));
        }
        assert_eq!((guard.level, guard.share()), (Level::Calm, 800));
    }

    /// What goes first gets its time after every loss, also after one much later. If the use is low by then and nothing more
    /// is lost, the title keeps its room, however much was lost at once.
    #[test]
    fn the_title_keeps_its_room_where_what_goes_first_is_enough() {
        let mut guard = Guard::default();
        for (s, lost) in [(0, 0), (1, 1), (2, 7), (5, 10)] {
            guard.look(&at(s, 12_000, lost));
        }
        for s in 6..300 {
            guard.look(&at(s, 11_300, 10));
        }
        assert_eq!((guard.level, guard.share()), (Level::Calm, 1000));
        guard.look(&at(900, 11_900, 11));
        guard.look(&at(904, 11_900, 12));
        assert_eq!(guard.share(), 1000, "nothing had its time yet");
        guard.look(&at(905, 11_300, 12));
        guard.look(&at(1000, 11_300, 12));
        assert_eq!((guard.level, guard.share()), (Level::Lost, 1000));
        // Low, and lost all the same.
        guard.look(&at(1001, 11_300, 13));
        assert_eq!(guard.share(), 900);
    }

    #[test]
    fn a_budget_is_lowered_from_the_titles_own_each_time() {
        let mut budget = Budget::default();
        let own = 1000 * MIB;
        let first = budget.lower(own, 900);
        assert_eq!(first, 900 * MIB);
        assert_eq!(budget.lower(first, 800), 800 * MIB);
        assert_eq!(budget.lower(800 * MIB, 800), 800 * MIB);
        // The title has set another.
        assert_eq!(budget.lower(500 * MIB, 800), 400 * MIB);
        assert_eq!(Budget::default().lower(0, 900), 0);
        assert_eq!(Budget::default().lower(3_333_333, 900) % 65_536, 0);
    }

    #[test]
    fn numbers_from_outside() {
        assert_eq!(limit(SMALL, None), SMALL);
        assert_eq!(limit(SMALL, Some(" 8 ")), 8 << 30);
        for none in ["", "0", "-1", "many", "NaN", "64"] {
            assert_eq!(limit(SMALL, Some(none)), SMALL, "{none:?}");
        }
        // A bridge of before leaves the word as it was asked.
        assert_eq!((lost_in(0), lost_in(1)), (None, None));
        assert_eq!((lost_in(0x4c4f_5354 << 32), lost_in(0x4c4f_5354 << 32 | 131)), (Some(0), Some(131)));
        // Without a limit nothing is said about it.
        assert_eq!(Guard::default().look(&Look { allocated: SMALL, ..Default::default() }), Level::Calm);
    }
}
