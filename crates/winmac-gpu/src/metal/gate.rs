//! mac: the slot builders' lock ([`super::memory::BUILDING`]), in lanes of its own for each thread with
//! `WINMAC_SLOT_RUN=1` (off unless set: one lock, as before).
//!
//! It is read for every draw stage that names new heap slots, some 9,000 times a frame by eight threads and more, and
//! written when wraps go: hardly ever once a scene stands. Every reader of one lock writes the same word twice, and that
//! word's cache line goes from core to core each time. A reader here takes its thread's lane; a writer takes all of
//! them, in their order, and so waits for every reader as before.

use std::sync::{LockResult, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard, TryLockError};
use std::time::{Duration, Instant};

/// Lanes: threads past these share them.
const LANES: usize = 16;

/// A lock in cache lines of its own (128 bytes on Apple's cores).
#[repr(align(128))]
struct Lane(RwLock<()>);

pub(crate) struct Gate {
    lanes: [Lane; LANES],
}

/// A reader's hold.
pub(crate) struct GateRead<'a>(#[allow(dead_code)] RwLockReadGuard<'a, ()>);

/// A writer's hold on every lane in use.
pub(crate) struct GateWrite<'a>(#[allow(dead_code)] [Option<RwLockWriteGuard<'a, ()>>; LANES]);

/// `slotprobe`: 1 or 2 where a run has the lanes off or on. Changed only while no thread is inside.
#[cfg(feature = "slotprobe")]
static FORCED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The lanes on or off for the runs from here on ([`FORCED`]).
#[cfg(feature = "slotprobe")]
pub(crate) fn force_spread(on: bool) {
    FORCED.store(1 + u8::from(on), std::sync::atomic::Ordering::SeqCst);
}

/// Whether each thread reads a lane of its own. Read once: a gate that changed its mind would let a writer in beside a
/// reader.
fn spread() -> bool {
    #[cfg(feature = "slotprobe")]
    match FORCED.load(std::sync::atomic::Ordering::Relaxed) {
        0 => {}
        forced => return forced == 2,
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("WINMAC_SLOT_RUN"))
}

/// The calling thread's lane.
#[inline]
fn lane() -> usize {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    thread_local! {
        static MINE: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
    }
    let mine = MINE.get();
    if mine != usize::MAX {
        return mine;
    }
    let mine = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % LANES;
    MINE.set(mine);
    mine
}

impl Gate {
    pub(crate) const fn new() -> Gate {
        Gate { lanes: [const { Lane(RwLock::new(())) }; LANES] }
    }

    #[inline]
    pub(crate) fn read(&self) -> LockResult<GateRead<'_>> {
        let at = if spread() { lane() } else { 0 };
        match self.lanes[at].0.read() {
            Ok(guard) => Ok(GateRead(guard)),
            Err(e) => Err(PoisonError::new(GateRead(e.into_inner()))),
        }
    }

    pub(crate) fn write(&self) -> LockResult<GateWrite<'_>> {
        self.write_lanes(if spread() { LANES } else { 1 })
    }

    /// Comes back once every reader has left that was inside when this was called, or with `false` if one of the lanes was in
    /// use each time it was looked at within `patience`. Those that come meanwhile may still be inside. The caller is no
    /// reader.
    ///
    /// No reader waits for this. A writer that waits for a lane keeps out all who come to it later, until the one inside has
    /// left and then until a core is free for the writer: on a full machine that was more than 100 ms, and a thread the
    /// picture waits for may be the one that came. So this never waits for a lane, it only looks whether it is free.
    pub(crate) fn settle(&self, patience: Duration) -> bool {
        self.settle_lanes(if spread() { LANES } else { 1 }, patience)
    }

    fn settle_lanes(&self, lanes: usize, patience: Duration) -> bool {
        let began = Instant::now();
        self.lanes[..lanes].iter().all(|lane| {
            loop {
                match lane.0.try_write() {
                    Err(TryLockError::WouldBlock) => {}
                    // Free, or left by one that panicked: whoever was inside has gone.
                    _ => return true,
                }
                if began.elapsed() >= patience {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        })
    }

    fn write_lanes(&self, lanes: usize) -> LockResult<GateWrite<'_>> {
        let mut poisoned = false;
        let guards = std::array::from_fn(|k| {
            (k < lanes).then(|| {
                self.lanes[k].0.write().unwrap_or_else(|e| {
                    poisoned = true;
                    e.into_inner()
                })
            })
        });
        if poisoned { Err(PoisonError::new(GateWrite(guards))) } else { Ok(GateWrite(guards)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// No reader of any lane is inside while a writer is, and no second writer.
    #[test]
    fn a_writer_is_alone_whatever_lane_the_readers_take() {
        static GATE: Gate = Gate::new();
        static READERS: AtomicU64 = AtomicU64::new(0);
        static WRITERS: AtomicU64 = AtomicU64::new(0);
        std::thread::scope(|s| {
            for t in 0..LANES + 3 {
                s.spawn(move || {
                    for _ in 0..2000 {
                        let _hold = GATE.lanes[t % LANES].0.read().unwrap();
                        READERS.fetch_add(1, Ordering::SeqCst);
                        assert_eq!(WRITERS.load(Ordering::SeqCst), 0);
                        READERS.fetch_sub(1, Ordering::SeqCst);
                    }
                });
            }
            for _ in 0..2 {
                s.spawn(|| {
                    for _ in 0..200 {
                        let _hold = GATE.write_lanes(LANES).unwrap();
                        assert_eq!(WRITERS.fetch_add(1, Ordering::SeqCst), 0);
                        assert_eq!(READERS.load(Ordering::SeqCst), 0);
                        WRITERS.fetch_sub(1, Ordering::SeqCst);
                    }
                });
            }
        });
    }

    /// Whoever was inside when the waiting began has left when it ends, whatever lane it took; others may come and go.
    #[test]
    fn the_waiting_ends_once_the_readers_from_before_have_left() {
        static GATE: Gate = Gate::new();
        let inside = |lane: usize| {
            let (told, here) = std::sync::mpsc::channel();
            let left = std::sync::Arc::new(AtomicU64::new(0));
            let mark = left.clone();
            let reader = std::thread::spawn(move || {
                let hold = GATE.lanes[lane].0.read().unwrap();
                told.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(20));
                mark.store(1, Ordering::SeqCst);
                drop(hold);
            });
            here.recv().unwrap();
            (left, reader)
        };
        for lane in 0..LANES {
            let (left, reader) = inside(lane);
            assert!(GATE.settle_lanes(LANES, Duration::from_secs(60)));
            assert_eq!(left.load(Ordering::SeqCst), 1, "lane {lane}");
            reader.join().unwrap();
        }
        // One lane alone, as without `WINMAC_SLOT_RUN`.
        let (left, reader) = inside(0);
        assert!(GATE.settle(Duration::from_secs(60)));
        assert_eq!(left.load(Ordering::SeqCst), 1);
        reader.join().unwrap();
    }

    /// While one is inside and is waited for, others come and go in the same lane, and the one inside comes in once more. The
    /// waiting goes on for as long as its patience, or until the lane is free.
    #[test]
    fn no_reader_waits_for_the_one_that_waits_for_readers() {
        static GATE: Gate = Gate::new();
        static CAME: AtomicU64 = AtomicU64::new(0);
        let inside = GATE.lanes[3].0.read().unwrap();
        let waits = |patience| std::thread::spawn(move || GATE.settle_lanes(LANES, patience));
        let long = waits(Duration::from_secs(60));
        let short = waits(Duration::from_millis(300));
        // Both have come to the lane by now, however busy the machine is; one that waited in it would keep out who comes next.
        std::thread::sleep(Duration::from_millis(100));
        let others = std::thread::spawn(|| {
            for _ in 0..100 {
                drop(GATE.lanes[3].0.read().unwrap());
                CAME.fetch_add(1, Ordering::SeqCst);
            }
        });
        let began = Instant::now();
        while CAME.load(Ordering::SeqCst) < 100 && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(CAME.load(Ordering::SeqCst), 100, "they wait, though nobody but a reader is inside");
        drop(GATE.lanes[3].0.try_read().expect("the one inside comes in once more"));
        assert!(!short.join().unwrap(), "it gives up");
        assert!(!long.is_finished());
        drop(inside);
        assert!(long.join().unwrap());
        others.join().unwrap();
    }

    /// Threads take the lanes in turn, each always its own.
    #[test]
    fn each_thread_keeps_its_lane() {
        let lanes: Vec<usize> = (0..LANES)
            .map(|_| {
                std::thread::spawn(|| {
                    let first = lane();
                    assert!((0..100).all(|_| lane() == first));
                    first
                })
                .join()
                .unwrap()
            })
            .collect();
        assert!(lanes.iter().all(|&l| l < LANES));
    }
}
