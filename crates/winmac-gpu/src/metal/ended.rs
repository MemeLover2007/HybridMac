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
//! A target goes when all of its bytes ended after it was last looked up ([`Ended::covers`]), and by the rules there were
//! before: nothing has looked it up for a while, no resource of its size stands there, and nothing holds it, no heap slot
//! and no list. Its Metal objects are released once the GPU has run the work that names them (`super::memory::bury`).

use std::collections::BTreeMap;
use std::sync::Mutex;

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

    /// Whether every byte of `[at, at + len)` ended in a later frame than `last`, the one its texture was last looked up
    /// in. In the same frame is not later: the look-up may have been for a new resource in the memory handed out again.
    pub(crate) fn covers(&self, at: usize, len: usize, last: u64) -> bool {
        let Some(end) = at.checked_add(len).filter(|_| at != 0 && len != 0) else { return false };
        let mut reached = match self.0.range(..=at).next_back() {
            Some((_, &(stop, frame))) if stop > at && frame > last => stop,
            _ => return false,
        };
        while reached < end {
            match self.0.get(&reached) {
                Some(&(stop, frame)) if frame > last => reached = stop,
                _ => return false,
            }
        }
        true
    }
}

/// Whether a target may go: the title gave it up at a frame reset (`orphan`) or the memory under it has ended (`ended`),
/// nothing has looked it up for `least` frames, and its table holds it alone (`holders`: a heap slot's view or a list on
/// its way holds it too). That no resource of its size stands at its place is asked apart.
pub(crate) fn may_go(orphan: bool, ended: bool, idle: u64, least: u64, holders: usize) -> bool {
    (orphan || ended) && idle >= least && holders == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: usize = 1 << 20;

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

    #[test]
    fn what_is_told_is_taken_once_and_small_pieces_are_not_kept() {
        note(0x1000_0000, LEAST - 1, 3);
        note(0, MIB, 3);
        note(usize::MAX - 5, MIB, 3);
        assert!(take().is_empty());
        note(0x1000_0000, MIB, 3);
        assert!(take().covers(0x1000_0000, MIB, 2));
        assert!(take().is_empty());
    }

    #[test]
    fn a_target_in_use_or_held_stays() {
        assert!(may_go(false, true, 300, 300, 1) && may_go(true, false, 300, 300, 1));
        assert!(!may_go(false, false, 9999, 300, 1), "its memory still stands: it may be asked for again");
        assert!(!may_go(true, true, 299, 300, 1), "looked up a moment ago");
        assert!(!may_go(true, true, 300, 300, 2), "a heap slot or a list holds it");
    }
}
