//! mac (`WINMAC_METAL_VIEW_AGE=<seconds>`, off unless set): typed buffer views nobody needs any more are let go.
//!
//! A typed view of a buffer is a Metal texture of its own, and each new place, length and format needs one. They were
//! kept for as long as the memory under them stood. The title's ring buffers stand for the whole session and have views
//! at new places all the time, so on an M5 Pro some 10,000 more stood each minute, 14 MiB of the Mac's own memory, and
//! after two hours a Mac with 16 GB had none left.
//!
//! What makes this delicate: a heap's entry names a view by a number, the entry stays until the title gives the slot
//! another view, and the GPU faults on one whose view is gone. Nothing counts the entries that name a view, and counting
//! would cost something at each of the 60,000 to 90,000 slots written a frame. So time is cut into eras, and each view has
//! a mark with the era it was last wanted in. Whoever writes a slot with a view asks for it first, in the same hold of the
//! slot builders' lock: by what the view shows ([`Views::ask`]), or by the mark's name where a thread has kept the view's
//! entry ([`Views::again`]). Either sets the mark or finds the view gone. A view goes by these steps ([`Views::look`]):
//!
//! 1. A new era begins.
//! 2. Whoever was between asking and writing its slot is waited for (`settle`). From here on a view can come into a slot
//!    only by one who sets its mark to this era. If one stays for too long, nothing goes this time.
//! 3. The views whose mark is so many eras old are looked for in the heaps (`named`), entries the GPU has yet to write
//!    among them.
//! 4. One that no entry names is noted. If the look an era later finds the same, it goes, if its mark still is what it was:
//!    comparing and taking the mark away is one step, so whoever asks for the view comes before and it stays, or after and
//!    makes a new one. The second look is for a name on its way through the GPU at the first.
//! 5. The next look goes through the heaps for it once more ([`Views::release`]). By now nothing finds it, so no entry can name
//!    it. If one does, somebody writes slots in a way this file does not know: the view stays, and so does every other from then on.
//!
//! The caller releases it once the GPU has run what was submitted (`crate::metal::memory::bury`).
//!
//! The picture waits for none of it: the slot writers are not held up in step 2, the heaps are read with no lock held, and
//! the views are gone through a few at a time ([`AT_ONCE`]), with a pause between that lets in who waits for the lock.
//!
//! An era ends only once enough views were made in it ([`Pace`]): where no new ones come, nothing is looked at.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

/// How long a view stays that nobody asks for, and how often that is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pace {
    /// An era is at least this long.
    pub(crate) every: Duration,
    /// Eras in which nobody asked for a view before the first look for it.
    pub(crate) eras: u32,
}

impl Pace {
    /// Frames an era has at least: a title that stands still asks for nothing, and needs all of it when it goes on.
    const FRAMES: u64 = 100;
    /// Views made in an era at least.
    const MADE: u64 = 500;

    /// What `WINMAC_METAL_VIEW_AGE` asks for: seconds, 10 at least; 0, nothing or no number: every view stays.
    pub(crate) fn asked(value: Option<&str>) -> Option<Pace> {
        let seconds = value?.trim().parse::<u64>().ok().filter(|&s| s != 0)?.clamp(10, 3600);
        let every = (seconds / 4).min(15);
        // The last use may have been at the end of its era, and the second look comes an era after the first: so many eras
        // are between that use and the release.
        Some(Pace { every: Duration::from_secs(every), eras: seconds.div_ceil(every) as u32 })
    }

    /// Whether an era ends that has taken `passed` and `frames` and in which `made` views were made.
    pub(crate) fn over(&self, passed: Duration, frames: u64, made: u64) -> bool {
        passed >= self.every && frames >= Self::FRAMES && made >= Self::MADE
    }
}

struct One {
    handle: u64,
    /// What a heap's entry names it by.
    id: u64,
    /// Its mark's name, 0: it has none, and stays for as long as its wrap.
    mark: u32,
    /// The era of the look that found no entry to name it, 0: there was none since an entry did.
    unnamed: u32,
}

/// One that went and is still to be released: its wrap, and the era of the look that let it go.
struct Left {
    wrap: u64,
    era: u32,
    handle: u64,
    id: u64,
}

/// Read at every slot that shows a view: in a cache line of its own (128 bytes on Apple's cores).
#[repr(align(128))]
struct Era(AtomicU32);

/// Of a mark's name: its place among the marks, and above that how often the place was used before, so that what was kept
/// of a view that went does not find the next one there. The count begins anew after 16,384 times; the place that has been
/// free for the longest is used first, so that this takes weeks and not a session.
const PLACE_BITS: u32 = 18;

/// The first place never used, and the names under which the others are free, the longest first.
struct Free {
    unused: usize,
    names: VecDeque<u32>,
}

const SHARDS: usize = 16;
/// Views judged in one hold of a shard's lock: who makes a view meanwhile waits for so many.
const AT_ONCE: usize = 64;

type Shard<K> = RwLock<Option<HashMap<u64, HashMap<K, One>>>>;

/// The views by the wrap they are of (its instance id, never given twice) and what they show of it, and `MARKS` places for
/// their marks.
pub(crate) struct Views<K, const MARKS: usize> {
    shards: [Shard<K>; SHARDS],
    era: Era,
    /// A mark's name (0: free) above the era the view was last asked for in, in one word. The first place stays unused.
    marks: [AtomicU64; MARKS],
    free: Mutex<Free>,
    /// Those that went at the last look. Nothing finds them any more. Taken with a shard's lock held, or alone.
    left: Mutex<Vec<Left>>,
    made: AtomicU64,
    /// Gone with their wrap, and let go by [`Views::look`].
    ended: AtomicU64,
    let_go: AtomicU64,
    /// The longest hold of a lock by a look since [`Views::held`] was last asked, in ns.
    held: AtomicU64,
}

/// What a look came to.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    /// Not asked for in so many eras; of those, how many an entry names, and how many wait for the second look.
    pub(crate) old: u64,
    pub(crate) named: u64,
    pub(crate) waiting: u64,
}

impl<K: Copy + Eq + Hash, const MARKS: usize> Views<K, MARKS> {
    pub(crate) const fn new() -> Views<K, MARKS> {
        assert!(MARKS <= 1 << PLACE_BITS);
        Views {
            shards: [const { RwLock::new(None) }; SHARDS],
            era: Era(AtomicU32::new(1)),
            marks: [const { AtomicU64::new(0) }; MARKS],
            free: Mutex::new(Free { unused: 1, names: VecDeque::new() }),
            left: Mutex::new(Vec::new()),
            made: AtomicU64::new(0),
            ended: AtomicU64::new(0),
            let_go: AtomicU64::new(0),
            held: AtomicU64::new(0),
        }
    }

    #[inline]
    fn shard(&self, wrap: u64) -> &Shard<K> {
        &self.shards[wrap as usize & (SHARDS - 1)]
    }

    #[inline(always)]
    fn place(&self, mark: u32) -> &AtomicU64 {
        &self.marks[mark as usize & ((1 << PLACE_BITS) - 1)]
    }

    /// Whether the view that `mark` was given for still stands: then it is wanted in this era, and may be written into a
    /// slot under the hold this is asked in. 0: what was kept is of no view of these, or of one that has no mark.
    #[inline]
    pub(crate) fn again(&self, mark: u32) -> bool {
        if mark == 0 {
            return true;
        }
        let era = self.era.0.load(Ordering::Relaxed);
        let place = self.place(mark);
        let mut now = place.load(Ordering::Relaxed);
        loop {
            if (now >> 32) as u32 != mark {
                return false;
            }
            // (A thread that read the era before a new one began does not turn the clock back.)
            if now as u32 >= era {
                return true;
            }
            match place.compare_exchange_weak(now, u64::from(mark) << 32 | u64::from(era), Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => return true,
                Err(other) => now = other,
            }
        }
    }

    /// The view of `wrap` at `key`, if there is one: its id, and the mark to keep it with ([`Views::again`]). For a slot
    /// written under the same hold.
    pub(crate) fn ask(&self, wrap: u64, key: &K) -> Option<(u64, u32)> {
        let shard = self.shard(wrap).read().unwrap_or_else(|e| e.into_inner());
        let one = shard.as_ref()?.get(&wrap)?.get(key)?;
        self.wanted(one)
    }

    /// One in the tables has its mark: both go under the shard's lock for writing.
    fn wanted(&self, one: &One) -> Option<(u64, u32)> {
        self.again(one.mark).then_some((one.id, one.mark))
    }

    /// [`Views::ask`], and if there is none, the one `make` gives (its handle and id).
    pub(crate) fn ask_or_make(&self, wrap: u64, key: K, make: impl FnOnce() -> Option<(u64, u64)>) -> Option<(u64, u32)> {
        if let Some(there) = self.ask(wrap, &key) {
            return Some(there);
        }
        let mut shard = self.shard(wrap).write().unwrap_or_else(|e| e.into_inner());
        let of_wrap = shard.get_or_insert_with(HashMap::new).entry(wrap).or_default();
        if let Some(one) = of_wrap.get(&key) {
            return self.wanted(one);
        }
        let (handle, id) = make()?;
        let mark = self.mark();
        of_wrap.insert(key, One { handle, id, mark, unnamed: 0 });
        self.made.fetch_add(1, Ordering::Relaxed);
        Some((id, mark))
    }

    /// A mark of this era; 0 if no place is left.
    fn mark(&self) -> u32 {
        let mark = {
            let mut free = self.free.lock().unwrap_or_else(|e| e.into_inner());
            if free.unused < MARKS {
                free.unused += 1;
                free.unused as u32 - 1
            } else {
                match free.names.pop_front() {
                    Some(name) => name,
                    None => return 0,
                }
            }
        };
        self.place(mark).store(u64::from(mark) << 32 | u64::from(self.era.0.load(Ordering::Relaxed)), Ordering::Relaxed);
        mark
    }

    /// Takes `mark` away if its word still is `word`: not if somebody has wanted its view since, who may be about to write it
    /// into a slot ([`Views::again`] takes no lock).
    fn take_away(&self, mark: u32, word: u64) -> bool {
        self.place(mark).compare_exchange(word, 0, Ordering::SeqCst, Ordering::Relaxed).is_ok()
    }

    /// The places of `marks`, which nothing finds any more, are for other views, under other names.
    fn give_back(&self, marks: impl Iterator<Item = u32>) {
        let mut free = self.free.lock().unwrap_or_else(|e| e.into_inner());
        free.names.extend(marks.filter(|&mark| mark != 0).map(|mark| mark.wrapping_add(1 << PLACE_BITS)));
    }

    /// Wrap `wrap` is gone: the handles of its views, which are no longer kept, those among them that went at the last look and
    /// are not released yet: each keeps the memory under it.
    pub(crate) fn wrap_gone(&self, wrap: u64) -> Vec<u64> {
        let gone = self.shard(wrap).write().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&wrap));
        // (After the shard: whoever lets a view of the wrap go does both with its lock held.)
        let mut handles: Vec<u64> =
            self.left.lock().unwrap_or_else(|e| e.into_inner()).extract_if(.., |one| one.wrap == wrap).map(|one| one.handle).collect();
        let Some(gone) = gone else { return handles };
        for one in gone.values().filter(|one| one.mark != 0) {
            self.place(one.mark).store(0, Ordering::Relaxed);
        }
        self.give_back(gone.values().map(|one| one.mark));
        self.ended.fetch_add(gone.len() as u64, Ordering::Relaxed);
        handles.extend(gone.into_values().map(|one| one.handle));
        handles
    }

    /// Begins an era and lets the views go whose time has come: they are asked for in [`Views::left`] and handed out by
    /// [`Views::release`]. Called by one thread at a time, which is not between asking and writing itself.
    ///
    /// `settle` comes back once all who asked before have written their slot; if it says no, one of them has not, and there is
    /// no look. `named` says which of some ids an entry names, or one that is still to be written. `pause` is called between
    /// two holds of a lock.
    pub(crate) fn look(
        &self,
        eras: u32,
        settle: impl FnOnce() -> bool,
        named: impl FnOnce(&[u64]) -> HashSet<u64>,
        pause: impl Fn(),
    ) -> Option<Found> {
        let now = self.era.0.fetch_add(1, Ordering::SeqCst) + 1;
        if !settle() {
            return None;
        }
        // The word of a view's mark, if it is that old.
        let old = |one: &One| {
            let word = (one.mark != 0).then(|| self.place(one.mark).load(Ordering::Relaxed))?;
            ((word as u32).saturating_add(eras.max(1)) <= now).then_some(word)
        };
        let holds = |since: Instant| self.held.fetch_max(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
        // (Memory is asked for before a lock is taken, not with one held.)
        let [made, ended, let_go] = self.counts();
        // The shards one after the other, so that those of one shard lie together.
        let mut list: Vec<(u64, K, u64)> = Vec::with_capacity(made.saturating_sub(ended + let_go).min(1 << 16) as usize);
        for shard in &self.shards {
            let shard = shard.read().unwrap_or_else(|e| e.into_inner());
            let since = Instant::now();
            for (&wrap, views) in shard.iter().flatten() {
                list.extend(views.iter().filter(|(_, one)| old(one).is_some()).map(|(&key, one)| (wrap, key, one.id)));
            }
            drop(shard);
            holds(since);
        }
        let mut found = Found { old: list.len() as u64, ..Found::default() };
        if list.is_empty() {
            return Some(found);
        }
        let mut marks = Vec::with_capacity(list.len());
        self.left.lock().unwrap_or_else(|e| e.into_inner()).reserve(list.len());
        let named = named(&list.iter().map(|&(_, _, id)| id).collect::<Vec<u64>>());
        for run in list.chunk_by(|a, b| a.0 as usize & (SHARDS - 1) == b.0 as usize & (SHARDS - 1)) {
            for some in run.chunks(AT_ONCE) {
                pause();
                let mut shard = self.shard(some[0].0).write().unwrap_or_else(|e| e.into_inner());
                let since = Instant::now();
                let Some(shard) = shard.as_mut() else { continue };
                for (wrap, key, id) in some {
                    // The wrap may have gone meanwhile, and its views with it.
                    let Some(views) = shard.get_mut(wrap) else { continue };
                    let Some(one) = views.get_mut(key).filter(|one| one.id == *id) else { continue };
                    let Some(word) = old(one) else { continue };
                    if named.contains(id) {
                        found.named += 1;
                        one.unnamed = 0;
                    } else if one.unnamed <= word as u32 {
                        found.waiting += 1;
                        one.unnamed = now;
                    } else if self.take_away(one.mark, word) {
                        let left = Left { wrap: *wrap, era: now, handle: one.handle, id: one.id };
                        self.left.lock().unwrap_or_else(|e| e.into_inner()).push(left);
                        marks.push(one.mark);
                        views.remove(key);
                        if views.is_empty() {
                            shard.remove(wrap);
                        }
                    }
                }
                holds(since);
            }
        }
        self.let_go.fetch_add(marks.len() as u64, Ordering::Relaxed);
        self.give_back(marks.into_iter());
        Some(found)
    }

    /// The ids of the views that went and are not released yet: the next look is to look for them, too.
    pub(crate) fn left(&self) -> Vec<u64> {
        self.left.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|one| one.id).collect()
    }

    /// The heaps have been read in the look that has just been, and `named` are the ids an entry names, of those before it
    /// ([`Views::left`]) too. The handles of these, for the caller to release once the GPU is done with them; and how many an entry
    /// names all the same: they are not among the handles, and stay until their wrap goes.
    pub(crate) fn release(&self, named: &HashSet<u64>) -> (Vec<u64>, usize) {
        let now = self.era.0.load(Ordering::Relaxed);
        let mut left = self.left.lock().unwrap_or_else(|e| e.into_inner());
        let fine = left.extract_if(.., |one| one.era != now && !named.contains(&one.id)).map(|one| one.handle).collect();
        (fine, left.iter().filter(|one| one.era != now).count())
    }

    /// The longest that a look has held a lock since this was last asked.
    pub(crate) fn held(&self) -> Duration {
        Duration::from_nanos(self.held.swap(0, Ordering::Relaxed))
    }

    /// Made, gone with their wrap and let go, since the start.
    pub(crate) fn counts(&self) -> [u64; 3] {
        // Those gone first: none of them is missing among those made.
        let [ended, let_go] = [&self.ended, &self.let_go].map(|n| n.load(Ordering::Acquire));
        [self.made.load(Ordering::Acquire), ended, let_go]
    }
}

/// The looks since the last line.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Looks {
    pub(crate) n: u32,
    /// Looks at which nothing could go, because somebody was between asking and writing whenever that was looked at.
    pub(crate) given_up: u32,
    pub(crate) longest: Duration,
    pub(crate) last: Found,
}

impl Looks {
    pub(crate) fn add(&mut self, took: Duration, found: Found) {
        self.n += 1;
        self.longest = self.longest.max(took);
        self.last = found;
    }

    /// The line once a minute: `counts` as [`Views::counts`] has them now and had them at the last line, `held` what
    /// [`Views::held`] says. `goes`: views are let go in this run.
    pub(crate) fn line(&self, goes: bool, counts: [u64; 3], before: [u64; 3], held: Duration) -> String {
        let [made, ended, let_go] = counts;
        let since: [u64; 3] = std::array::from_fn(|k| counts[k].saturating_sub(before[k]));
        let stand = made.saturating_sub(ended + let_go);
        let head = format!("metal buffer views: {stand} stand; since the last line {} made, {} gone with their memory", since[0], since[1]);
        if !goes {
            return format!("{head}, none let go (WINMAC_METAL_VIEW_AGE)");
        }
        let given_up = if self.given_up == 0 { String::new() } else { format!(" and {} given up", self.given_up) };
        let Found { old, named, waiting } = self.last;
        format!(
            "{head}, {} let go ({let_go} since the start); {} looks{given_up}, the longest {:.1} ms with no lock held for more than {:.2}; at the last one \
             {old} had not been asked for in a while, {named} of them still shown by a heap slot, {waiting} to be looked for once more",
            since[2],
            self.n,
            self.longest.as_secs_f64() * 1e3,
            held.as_secs_f64() * 1e3,
        )
    }
}

#[cfg(test)]
#[path = "view_age_tests.rs"]
mod tests;
