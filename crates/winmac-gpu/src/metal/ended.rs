//! mac (`WINMAC_METAL_TARGET_EVICT`): title memory that has ended, and the render targets that lay in it.
//!
//! A texture the GPU writes lives in memory of its own beside the title's, and `super::texture` keeps it for every place
//! the title ever had one at: what it holds can be made again by nobody, and a resource placed there later may still ask
//! for it. A title that makes such textures at a new place each time therefore takes more memory for as long as it runs:
//! in the reports of five sessions of an hour and a half to two hours the render-target heaps went from 0.6 to between
//! 1.0 and 1.4 GiB, all of it in use, and never came back.
//!
//! There is one event after which nobody can ask any more: the title's memory under the texture is gone. The bytes of a
//! texture are bytes of that memory on the console, so they went with it, as a ray-tracing structure's do
//! (`super::rt::released`). Told here ([`note`]) are
//! - a block of streamed memory the title gives back (`crate::pager`),
//! - memory the title gives back to the system (`VirtualFree`), not the pages it only shows elsewhere from now on,
//! - the memory of a committed resource or of a heap, which goes with the object.
//!
//! A target goes when all of its bytes ended after it was last asked for ([`Ended::since`]: a look-up, or a kept view that
//! was given to a heap slot), and by the rules there were before: nothing has asked for it for a while, no resource of its
//! size stands there, and no list holds it. And no heap slot names it. A slot holds the textures the title fills, not
//! those the GPU writes, and a slot whose record stays the same is not looked at again: memory that ends and is handed out
//! again for the same texture has the slot go on naming the one there was, and the GPU faults on an entry whose texture is
//! gone. So the entries of the heaps themselves are asked (`crate::descriptor::metal::named_views`), twice: a slot like that
//! may have it written with no look-up too, and be given something else before the next slot shows it ([`clear_for`]). Its
//! Metal objects are released once the GPU has run the work that names them (`super::memory::bury`).
//!
//! With `WINMAC_METAL_TARGET_EVICT=count` ([`Evict::Count`]) nothing goes: what has ended is noted, and `super::targets`
//! says once a minute how much that is. The launcher sets it for an M1 to M4. Those have textures no M5 has, alone in a
//! heap of their own that would go with them (`super::room`), and nobody has seen one of them let any go.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::sync::Mutex;

/// What `WINMAC_METAL_TARGET_EVICT` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Evict {
    /// Nothing is noted and nothing goes.
    Off,
    /// `count`: what has ended is noted and counted for the log, and every target stays.
    Count,
    /// Any other value: targets whose memory has ended go.
    On,
}

impl Evict {
    pub(crate) fn asked(value: Option<&OsStr>) -> Evict {
        match value {
            Some(v) if v == "count" => Evict::Count,
            v if crate::switch::value_is_on(v) => Evict::On,
            _ => Evict::Off,
        }
    }
}

/// Ranges kept until the next look. Past this none is taken in: a target whose memory's end went unseen stays, as before.
const KEPT: usize = 1 << 16;
/// Less than this is no render target's memory (a small page's slots are not told).
pub(crate) const LEAST: usize = 64 << 10;

/// What was told since the last look: start, end and the frame it ended in.
static TOLD: Mutex<Vec<(usize, usize, u64)>> = Mutex::new(Vec::new());

/// The title's memory `[at, at + len)` ends in `frame`. Called before anyone else can be given it, from any thread and
/// under the title's and the pager's locks: takes one lock of its own and nothing under it.
pub(crate) fn note(at: usize, len: usize, frame: u64) {
    let Some(end) = at.checked_add(len).filter(|_| at != 0 && len >= LEAST) else { return };
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if told.len() < KEPT {
        told.push((at, end, frame));
    }
}

/// [`note`] for memory that `free` gives back, if it says that it did: a call that is refused ends nothing. `frame` is the
/// one before the call. Whoever is given the memory next may be ahead of the note, but uses it in that frame or a later one.
pub(crate) fn freed(at: usize, len: usize, frame: u64, free: impl FnOnce() -> bool) -> bool {
    let went = free();
    if went {
        note(at, len, frame);
    }
    went
}

/// What was told since the last call.
pub(crate) fn take() -> Ended {
    Ended::of(std::mem::take(&mut *TOLD.lock().unwrap_or_else(|e| e.into_inner())))
}

/// Memory that ended: pieces that do not overlap, by their start, with their end and the last frame they ended in.
#[derive(Default)]
pub(crate) struct Ended(BTreeMap<usize, (usize, u64)>);

impl Ended {
    fn of(mut told: Vec<(usize, usize, u64)>) -> Ended {
        // The latest last: where two overlap, the later end holds.
        told.sort_by_key(|&(_, _, frame)| frame);
        let mut pieces: BTreeMap<usize, (usize, u64)> = BTreeMap::new();
        for (at, end, frame) in told {
            if let Some((&before, &(stop, then))) = pieces.range(..at).next_back()
                && stop > at
            {
                pieces.insert(before, (at, then));
                if stop > end {
                    pieces.insert(end, (stop, then));
                }
            }
            let inside: Vec<usize> = pieces.range(at..end).map(|(&start, _)| start).collect();
            for start in inside {
                if let Some((stop, then)) = pieces.remove(&start)
                    && stop > end
                {
                    pieces.insert(end, (stop, then));
                }
            }
            pieces.insert(at, (end, frame));
        }
        Ended(pieces)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The frame since which some of `[at, at + len)` is gone, if every byte of it ended: the earliest its pieces ended
    /// in. A texture there went with its memory if that is a later frame than it was last asked for in ([`gone`]).
    pub(crate) fn since(&self, at: usize, len: usize) -> Option<u64> {
        let end = at.checked_add(len).filter(|_| at != 0 && len != 0)?;
        let (_, &(mut reached, mut since)) = self.0.range(..=at).next_back().filter(|(_, piece)| piece.0 > at)?;
        while reached < end {
            let &(stop, frame) = self.0.get(&reached)?;
            (reached, since) = (stop, since.min(frame));
        }
        Some(since)
    }
}

/// Whether memory that ended in frame `ended` (0: it did not) took a texture with it that was last asked for in frame
/// `last`. In the same frame it did not: that may have been for a new resource in the memory handed out again. Any later use
/// says so by its frame alone, wherever it comes from.
pub(crate) fn gone(ended: u64, last: u64) -> bool {
    ended > last
}

/// Whether a target may go: the title gave it up at a frame reset (`orphan`) or the memory under it has ended (`ended`),
/// nothing has asked for it for `least` frames, and its table holds it alone (`holders`: a depth texture's heap slot or a
/// list on its way holds it too). That no resource of its size stands at its place and no heap slot names it is asked apart.
pub(crate) fn may_go(orphan: bool, ended: bool, idle: u64, least: u64, holders: usize) -> bool {
    (orphan || ended) && idle >= least && holders == 1
}

/// For how many frames up to `frame` nothing can have used a texture, since the look in frame `unnamed` that found no heap
/// slot to name it (0: there was none): whoever uses it after that looks it up or gives a slot its view, and is noted. Not
/// said if it was used after the look, or if its memory `ended` after it: the slots were not asked since.
pub(crate) fn clear_for(unnamed: u64, ended: u64, last: u64, frame: u64) -> Option<u64> {
    (unnamed > last && unnamed >= ended).then(|| frame.saturating_sub(unnamed))
}

/// Texture view ids to look for among those the heaps' entries name: a heap has a million of them and hardly one is
/// looked for, so a table of bits says no before the list is asked.
pub(crate) struct Ids {
    sorted: Vec<u64>,
    bits: Vec<u64>,
}

impl Ids {
    const BITS: u32 = 16;

    pub(crate) fn of(ids: &[u64]) -> Ids {
        let mut sorted = ids.to_vec();
        sorted.sort_unstable();
        let mut bits = vec![0; 1 << (Self::BITS - 6)];
        for &id in &sorted {
            let bit = Self::bit(id);
            bits[bit >> 6] |= 1u64 << (bit & 63);
        }
        Ids { sorted, bits }
    }

    #[inline]
    fn bit(id: u64) -> usize {
        (id.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - Self::BITS)) as usize
    }

    #[inline]
    pub(crate) fn has(&self, id: u64) -> bool {
        let bit = Self::bit(id);
        self.bits[bit >> 6] & (1u64 << (bit & 63)) != 0 && self.sorted.binary_search(&id).is_ok()
    }
}

/// Held by a test that tells and takes: what is told is the whole process's.
#[cfg(test)]
pub(crate) static ALONE: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: usize = 1 << 20;

    impl Ended {
        /// Whether a texture of `[at, at + len)` that was last asked for in frame `last` went with its memory.
        fn covers(&self, at: usize, len: usize, last: u64) -> bool {
            self.since(at, len).is_some_and(|frame| gone(frame, last))
        }
    }

    #[test]
    fn a_target_goes_only_with_all_of_its_memory_and_only_if_that_ended_after_its_last_use() {
        let at = 0x100 * MIB;
        let ended = Ended::of(vec![(at, at + 4 * MIB, 50)]);
        assert!(ended.covers(at, 4 * MIB, 49));
        assert!(ended.covers(at + MIB, MIB, 0), "one that lay inside the block");
        assert!(!ended.covers(at, 4 * MIB, 50), "looked up in the same frame: it may be the next resource's");
        assert!(!ended.covers(at, 4 * MIB, 51), "in use again since");
        assert!(!ended.covers(at, 4 * MIB + 1, 0), "its last byte still stands");
        assert!(!ended.covers(at - 1, 2, 0), "its first byte still stands");
        assert!(!ended.covers(at + 4 * MIB, 1, 0));
        assert!(!ended.covers(at, 0, 0) && !ended.covers(0, MIB, 0), "no memory is none that ended");
        assert!(!ended.covers(at, usize::MAX, 0));
    }

    #[test]
    fn pieces_that_touch_cover_what_lies_over_both_and_a_gap_does_not() {
        let at = 0x100 * MIB;
        let touch = Ended::of(vec![(at + 2 * MIB, at + 4 * MIB, 9), (at, at + 2 * MIB, 7)]);
        assert!(touch.covers(at + MIB, 2 * MIB, 6));
        assert!(!touch.covers(at + MIB, 2 * MIB, 7), "one of the two had ended before its last use");
        let gap = Ended::of(vec![(at, at + 2 * MIB, 7), (at + 3 * MIB, at + 4 * MIB, 7)]);
        assert!(!gap.covers(at + MIB, 3 * MIB, 0));
    }

    /// A block handed out again and given back again before the look: the later end holds, whatever the order.
    #[test]
    fn where_two_ends_overlap_the_later_one_holds() {
        let at = 0x100 * MIB;
        let whole = (at, at + 4 * MIB, 10);
        let part = (at + MIB, at + 2 * MIB, 20);
        for told in [vec![whole, part], vec![part, whole]] {
            let ended = Ended::of(told);
            assert!(ended.covers(at + MIB, MIB, 15));
            assert!(!ended.covers(at, MIB, 15) && !ended.covers(at + 2 * MIB, 2 * MIB, 15));
            assert!(ended.covers(at, 4 * MIB, 9));
        }
        let ended = Ended::of(vec![part, (at, at + 4 * MIB, 30)]);
        assert!(ended.covers(at, 4 * MIB, 29));
    }

    /// What says that it is in use again is the frame of that use, not a mark that every way of using it had to take off.
    #[test]
    fn a_later_use_counts_whatever_way_it_came() {
        let at = 0x100 * MIB;
        let ended = Ended::of(vec![(at, at + MIB, 50), (at + MIB, at + 2 * MIB, 40)]).since(at, 2 * MIB);
        assert_eq!(ended, Some(40), "since some of it is gone");
        assert!(gone(40, 39) && !gone(40, 40) && !gone(40, 41));
        assert!(!gone(0, 0), "one whose memory never ended");
    }

    /// Against a byte by byte count, over many ranges in no order.
    #[test]
    fn the_pieces_say_what_a_table_of_every_unit_says() {
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..200 {
            let told: Vec<_> = (0..next(12)).map(|_| {
                let at = 1 + next(40) as usize;
                (at, at + 1 + next(12) as usize, 1 + next(5))
            }).collect();
            let mut units = [0u64; 64];
            for &(at, end, frame) in &told {
                units[at..end].iter_mut().for_each(|u| *u = frame.max(*u));
            }
            let ended = Ended::of(told);
            for at in 1..56usize {
                for len in 1..8usize {
                    for last in 0..6 {
                        assert_eq!(ended.covers(at, len, last), units[at..at + len].iter().all(|&f| f > last));
                    }
                }
            }
        }
    }

    /// Metal's ids are small numbers near each other or addresses: both kinds, and one that is asked for twice.
    #[test]
    fn the_ids_looked_for_are_found_and_no_others() {
        let mut seed = 7u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            seed >> 20
        };
        let near: Vec<u64> = (1..2000).filter(|_| next() % 3 == 0).collect();
        let far: Vec<u64> = (0..300).map(|_| next()).collect();
        for ids in [near.clone(), far.clone(), [near, far].concat(), vec![5, 5], Vec::new()] {
            let looked = Ids::of(&ids);
            assert!(ids.iter().all(|&id| looked.has(id)));
            for id in (0..5000).chain((0..5000).map(|_| next())) {
                assert_eq!(looked.has(id), ids.contains(&id), "{id:#x}");
            }
        }
    }

    #[test]
    fn what_is_told_is_taken_once_and_small_pieces_are_not_kept() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        note(0x1000_0000, LEAST - 1, 3);
        note(0, MIB, 3);
        note(usize::MAX - 5, MIB, 3);
        assert!(take().is_empty());
        note(0x1000_0000, MIB, 3);
        assert!(take().covers(0x1000_0000, MIB, 2));
        assert!(take().is_empty());
    }

    #[test]
    fn memory_the_system_did_not_take_back_stands() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!freed(0x1000_0000, MIB, 3, || false));
        assert!(take().is_empty());
        assert!(freed(0x1000_0000, MIB, 3, || true));
        let ended = take();
        assert!(ended.covers(0x1000_0000, MIB, 2) && !ended.covers(0x1000_0000, MIB, 3));
    }

    #[test]
    fn only_a_look_after_the_last_use_and_the_end_counts() {
        assert_eq!(clear_for(400, 50, 40, 700), Some(300));
        assert_eq!(clear_for(400, 400, 40, 400), Some(0), "the end is taken in before the slots are asked");
        assert_eq!(clear_for(0, 50, 40, 700), None, "no look yet");
        assert_eq!(clear_for(0, 0, 0, 700), None);
        assert_eq!(clear_for(400, 500, 40, 700), None, "its memory ended once more");
        assert_eq!(clear_for(400, 500, 450, 700), None, "used since");
        assert_eq!(clear_for(400, 0, 400, 700), None);
    }

    #[test]
    fn counting_is_not_letting_go() {
        let asked = |v: &str| Evict::asked(Some(OsStr::new(v)));
        assert_eq!([asked("count"), asked("1"), asked("0")], [Evict::Count, Evict::On, Evict::Off]);
        assert_eq!(Evict::asked(None), Evict::Off);
        assert_eq!(asked("yes"), Evict::On, "as every switch: only 0 is off");
    }

    #[test]
    fn a_target_in_use_or_held_stays() {
        assert!(may_go(false, true, 300, 300, 1) && may_go(true, false, 300, 300, 1));
        assert!(!may_go(false, false, 9999, 300, 1), "its memory still stands: it may be asked for again");
        assert!(!may_go(true, true, 299, 300, 1), "asked for a moment ago");
        assert!(!may_go(true, true, 300, 300, 2), "a list or a depth texture's slot holds it");
    }
}
