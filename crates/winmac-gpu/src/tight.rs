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
//! Macs ended with a hang at 99 and 100 %. Nothing gave way before that.
//!
//! **Who sees nothing of it.** In 50 sessions of players only Macs with 16 GB
//! came past [`NEAR`]. The most of the others were 91 % (18 GB), 82 % (24 GB),
//! 57 % (36 GB) and 45 % (48 GB). Below it nothing here changes anything. The
//! session above was past it for about 8 of the 52 minutes before the first
//! error, in short peaks.
//!
//! **What goes**, by what it costs the picture ([`Level`]):
//! - past [`NEAR`]: half of the textures kept in case they are shown again,
//!   memory for uploads and commands at rest, empty heaps, and pictures the
//!   title drew into memory it has given back (by all the rules of
//!   `crate::metal::ended`; without this an M1 to M4 only counts them);
//! - past [`CLOSE`]: three quarters of the kept textures.
//!
//! None of it takes anything the GPU may still read, and nothing waits for less.
//!
//! **What counts as used** ([`used`]): what the device has allocated. While a
//! world loads that holds gigabytes of the title's memory that is wrapped and
//! not resident, which nothing is refused for: so not more than what is
//! resident and a fifth of the limit.

/// How full it is. In the order of what goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) enum Level {
    #[default]
    Calm,
    Near,
    Close,
}

impl Level {
    pub(crate) fn of(n: u8) -> Level {
        [Level::Calm, Level::Near, Level::Close][usize::from(n.min(2))]
    }
}

/// Shares of the limit in thousandths: from where on a level holds, and below which it ends.
const NEAR: [u64; 2] = [960, 950];
const CLOSE: [u64; 2] = [975, 965];
/// So long the use has to be low before a level ends.
const QUIET_MS: u64 = 20_000;
/// One look at the device's memory.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Look {
    pub(crate) at_ms: u64,
    pub(crate) allocated: u64,
    /// What of it is resident (0: not known).
    pub(crate) resident: u64,
    /// The working set macOS names (0: not known).
    pub(crate) limit: u64,
}

/// The use of a look (module comment).
pub(crate) fn used(look: &Look) -> u64 {
    match look.resident {
        0 => look.allocated,
        resident => look.allocated.min(resident.saturating_add(look.limit / 5)),
    }
}

fn part(of: u64, thousandths: u64) -> u64 {
    (u128::from(of) * u128::from(thousandths) / 1000) as u64
}

#[derive(Default)]
pub(crate) struct Guard {
    level: Level,
    /// Since when a lower level would do.
    lower: Option<u64>,
    use_now: u64,
    limit_now: u64,
}

impl Guard {
    /// The level from this look on.
    pub(crate) fn look(&mut self, look: &Look) -> Level {
        if look.limit == 0 {
            return self.level;
        }
        let now = look.at_ms;
        let used = used(look);
        self.use_now = used;
        self.limit_now = look.limit;
        let past = |[from, to]: [u64; 2], held: bool| used >= part(self.limit_now, if held { to } else { from });
        let wanted = if past(CLOSE, self.level >= Level::Close) {
            Level::Close
        } else if past(NEAR, self.level >= Level::Near) {
            Level::Near
        } else {
            Level::Calm
        };
        if wanted >= self.level {
            self.level = wanted;
            self.lower = None;
        } else if now.saturating_sub(*self.lower.get_or_insert(now)) >= QUIET_MS {
            self.level = wanted;
            self.lower = None;
        }
        self.level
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
    }
}

/// How many upload buffers of each size may rest (`None`: as ever).
pub(crate) fn chunks(level: Level) -> Option<usize> {
    match level {
        Level::Calm => None,
        Level::Near => Some(4),
        Level::Close => Some(1),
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

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;
    /// The working set macOS names on an M4 with 16 GB.
    const SMALL: u64 = 12_124 * MIB;

    fn at(seconds: u64, mib: u64) -> Look {
        Look { at_ms: seconds * 1000, allocated: mib * MIB, resident: (mib - 1900) * MIB, limit: SMALL }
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
        let level: Vec<Level> = (0..=3472).map(|s| guard.look(&at(s, on_curve(s)))).collect();
        let lost = (0..=3472).find(|&s| on_curve(s) >= GIVES_OUT).unwrap() as usize;
        // In the rise that ends it: how long before?
        let since = level[..lost].iter().rposition(|&l| l == Level::Calm).expect("never calm") + 1;
        assert!(since + 15 <= lost, "near since {since} s, the first order is lost at {lost} s");
        // For most of the time before nothing was needed.
        let near = level[..3100].iter().filter(|&&l| l > Level::Calm).count();
        assert!((60..600).contains(&near), "near for {near} s of 3100");
    }

    /// Only reckoned: with what goes at once and what goes within the minute in which nearly every streamed texture is
    /// made anew, how many seconds stand where orders were lost? 60 MiB of upload buffers, and the share of the 320 MiB
    /// of kept textures.
    #[test]
    fn what_goes_keeps_the_use_below_where_orders_were_lost() {
        let play = |on: bool| {
            let (mut guard, mut gone, mut out) = (Guard::default(), 0u64, 0u32);
            for s in 0..=3472 {
                let used = on_curve(s) - if on { gone } else { 0 };
                if used >= GIVES_OUT {
                    out += 1;
                }
                let level = guard.look(&at(s, used));
                let may = 320 - kept(320, level) + if chunks(level).is_some() { 60 } else { 0 };
                gone = if may > gone { gone + (may - gone).div_ceil(20) } else { gone - (gone - may).div_ceil(20) };
            }
            out
        };
        assert!(play(false) > 100, "{} s without it", play(false));
        assert!(play(true) <= 5, "{} s with it", play(true));
    }

    #[test]
    fn a_mac_with_enough_memory_sees_nothing_of_it() {
        // What macOS names with 18, 24, 32, 36, 48 and 64 GB, and the most a player's session took there, in thousandths.
        for (limit, most) in [(13_312, 911), (18_227, 822), (25_600, 529), (28_774, 569), (38_298, 451), (53_043, 284)] {
            let mut guard = Guard::default();
            for s in 0..7200 {
                let allocated = part(limit * MIB, most - s % 40);
                assert_eq!(guard.look(&Look { at_ms: s * 1000, allocated, resident: allocated - 900 * MIB, limit: limit * MIB }), Level::Calm, "{limit} MiB, second {s}");
            }
            assert_eq!((guard.target(), guard.over()), (0, 0));
            // The edge itself: a byte below it is calm, and it is not.
            let edge = part(limit * MIB, NEAR[0]);
            assert_eq!(guard.look(&Look { at_ms: 7_200_000, allocated: edge - 1, resident: 0, limit: limit * MIB }), Level::Calm);
            assert_eq!(guard.look(&Look { at_ms: 7_201_000, allocated: edge, resident: 0, limit: limit * MIB }), Level::Near);
        }
        assert_eq!((kept(1536 * MIB, Level::Calm), chunks(Level::Calm)), (1536 * MIB, None));
        // Less is kept only from there on, and less at each step.
        assert_eq!([Level::Near, Level::Close].map(|level| kept(320, level)), [160, 80]);
    }

    /// A world that loads holds far more than macOS names, but it is not resident, and nothing was ever refused for it.
    #[test]
    fn a_world_that_loads_is_not_tight() {
        let mut guard = Guard::default();
        let load = Look { at_ms: 1000, allocated: 14_700 * MIB, resident: 5_000 * MIB, limit: SMALL };
        assert_eq!(guard.look(&load), Level::Calm);
        // One that does not say what is resident goes by what is allocated.
        assert_eq!(guard.look(&Look { resident: 0, ..load }), Level::Close);
    }

    #[test]
    fn it_ends_only_after_a_while_well_below() {
        let mut guard = Guard::default();
        assert_eq!(guard.look(&at(0, 11_650)), Level::Near);
        assert_eq!(guard.look(&at(1, 11_830)), Level::Close);
        // A little lower is not enough for either.
        assert_eq!(guard.look(&at(100, 11_750)), Level::Close);
        assert_eq!(guard.look(&at(101, 11_600)), Level::Close);
        assert_eq!(guard.look(&at(120, 11_600)), Level::Close);
        assert_eq!(guard.look(&at(121, 11_600)), Level::Near);
        assert_eq!(guard.look(&at(300, 11_530)), Level::Near);
        assert_eq!(guard.look(&at(301, 11_500)), Level::Near);
        // Once more in between starts it over.
        assert_eq!(guard.look(&at(310, 11_600)), Level::Near);
        assert_eq!(guard.look(&at(322, 11_500)), Level::Near);
        assert_eq!(guard.look(&at(342, 11_500)), Level::Calm);
        assert_eq!((guard.target(), guard.over()), (0, 0));
    }

    #[test]
    fn numbers_from_outside() {
        assert_eq!(limit(SMALL, None), SMALL);
        assert_eq!(limit(SMALL, Some(" 8 ")), 8 << 30);
        for none in ["", "0", "-1", "many", "NaN", "64"] {
            assert_eq!(limit(SMALL, Some(none)), SMALL, "{none:?}");
        }
        // Without a limit nothing is said about it.
        assert_eq!(Guard::default().look(&Look { allocated: SMALL, ..Default::default() }), Level::Calm);
    }
}
