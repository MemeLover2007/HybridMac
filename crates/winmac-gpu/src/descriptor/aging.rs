//! mac (`WINMAC_METAL_VIEW_AGE`): the typed buffer views ([`super::typed_view`]), and the thread that lets go of those no
//! slot shows and nobody has asked for in a while. The rules are [`crate::view_age`]'s; here they meet the heaps.
//!
//! Where the number of such a view can stand, and what keeps the view then:
//! - in an entry of a live heap, also one the title only copies from: [`super::named_views`] goes through all of them;
//! - in an entry the GPU has yet to write (`super::LATE`): there, too;
//! - in one that is recorded for the GPU (`super::OnTheWay`), until the GPU has run it, also if it lost it and it is recorded
//!   again (`crate::metal::once`): there, too;
//! - in a thread's kept buffer entries (`super::BUFFER_CACHE`): with the view's mark, which is asked for before each use.
//!   No other cache has them: those of textures, samplers and null views keep entries of no wrap, and what `super::direct`
//!   and `super::bulk` keep of a buffer view names a stand-in, which is made once and never goes;
//! - on its way from there into a slot: whoever writes one holds `crate::metal::memory::BUILDING` from asking on;
//! - what is not written yet (`WINMAC_SLOT_LATE`, a list that is recorded and not submitted) names the title's records and
//!   not the views: the entries are made later, by asking;
//! - in work the GPU has: `crate::metal::memory::bury`.

use crate::metal::Handle;
use crate::thread_class::Above;
use crate::view_age::{Found, Looks, Pace, Views};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// By the wrap: the buffer, the offset in it, the texels and the Metal format.
type Key = (Handle, u64, u64, u64);

/// The typed views that stand.
pub(super) static TYPED: Views<Key, { 1 << 18 }> = Views::new();

/// Said by the bridge with a view: its release leaves the list of what the GPU keeps in memory alone. The view is not on it,
/// but the buffer under it is, which stays.
pub(crate) static RELEASES_ALONE: AtomicBool = AtomicBool::new(false);

/// How often it is looked whether an era is over.
const TICK: Duration = Duration::from_secs(1);
const LINE: Duration = Duration::from_secs(60);
/// Views given up for release a frame: each takes the thread that releases them a microsecond or two.
const A_FRAME: usize = 64;
/// How long a slot writer is waited for before a look is given up. One of them is not inside for more than a few ms.
const PATIENCE: Duration = Duration::from_secs(1);

/// A view was made: starts the thread, once.
pub(super) fn begin() {
    #[cfg(not(test))]
    {
        static BEGUN: std::sync::Once = std::sync::Once::new();
        BEGUN.call_once(|| {
            let _ = std::thread::Builder::new().name("winmac-metal-views".into()).spawn(run);
        });
    }
}

#[cfg_attr(test, allow(dead_code))]
fn run() {
    crate::thread_class::enter(crate::thread_class::Group::Reaper);
    // (The first view is made: the bridge has said what it does.)
    let mut pace = Pace::asked(std::env::var("WINMAC_METAL_VIEW_AGE").ok().as_deref()).filter(|_| {
        let fine = RELEASES_ALONE.load(Ordering::Relaxed);
        if !fine {
            tracing::warn!("WINMAC_METAL_VIEW_AGE: this bridge is older than winmac.exe, every typed buffer view stays until its buffer goes");
        }
        fine
    });
    if let Some(pace) = pace {
        tracing::info!(
            "WINMAC_METAL_VIEW_AGE: a typed buffer view that no heap slot shows is let go once nobody has asked for it in {} s",
            pace.every.as_secs() * u64::from(pace.eras)
        );
    }
    let above = pace.map(|_| Above::enter());
    let mut era = (Instant::now(), crate::frame::current(), TYPED.counts()[0]);
    let (mut looks, mut said, mut before) = (Looks::default(), Instant::now(), TYPED.counts());
    loop {
        std::thread::sleep(TICK);
        let (now, frame, made) = (Instant::now(), crate::frame::current(), TYPED.counts()[0]);
        let due = pace.zip(above.as_ref()).filter(|(p, _)| p.over(now - era.0, frame.saturating_sub(era.1), made - era.2));
        if let Some((asked, above)) = due {
            era = (now, frame, made);
            if let Some((fine, stay, found)) = look(&TYPED, asked.eras, above) {
                looks.add(now.elapsed(), found);
                release(&fine);
                if stay != 0 {
                    tracing::warn!(
                        "WINMAC_METAL_VIEW_AGE: {stay} buffer views that went are named by a heap slot all the same. They stay, and from now on \
                         so does every other: something writes slots in a way that is not known here"
                    );
                    pace = None;
                }
            } else {
                looks.given_up += 1;
            }
        }
        if said.elapsed() >= LINE {
            let counts = TYPED.counts();
            tracing::info!("{}", looks.line(pace.is_some(), counts, before, TYPED.held()));
            (looks, said, before) = (Looks::default(), Instant::now(), counts);
        }
    }
}

/// One look at the views: those to release now, which went at the look before and have been looked for once more, and how many of
/// these an entry names all the same. The thread is `above` the title's while it may hold a lock they wait for, and beside them
/// while it reads the heaps.
fn look<const MARKS: usize>(views: &Views<Key, MARKS>, eras: u32, above: &Above) -> Option<(Vec<Handle>, usize, Found)> {
    let before = views.left();
    let heaps = |ids: &[u64]| super::named_views_by(&[ids, &before].concat(), |read| above.aside(read));
    let mut named = None;
    let found = views.look(
        eras,
        || crate::metal::memory::BUILDING.settle(PATIENCE),
        |ids| named.insert(heaps(ids)).clone(),
        || std::thread::sleep(Duration::from_millis(1)),
    )?;
    let (fine, stay) = views.release(&named.unwrap_or_else(|| heaps(&[])));
    Some((fine, stay, found))
}

/// Gives the views up for release once the GPU has run what is submitted by now, a few each frame.
fn release(views: &[Handle]) {
    for some in views.chunks(A_FRAME) {
        some.iter().for_each(|&view| crate::metal::memory::bury_view(view));
        let (frame, began) = (crate::frame::current(), Instant::now());
        while crate::frame::current() == frame && began.elapsed() < Duration::from_millis(100) {
            std::thread::sleep(Duration::from_millis(4));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    /// A wrap no other test has, with a view of it that is made of nothing.
    fn view(wrap: u64, id: u64) -> u32 {
        let (got, mark) = TYPED.ask_or_make(wrap, (1, 0, 16, 53), || Some((0, id))).unwrap();
        assert!(got == id && mark != 0);
        mark
    }

    fn kept(wrap: u64, id: u64, mark: u32) -> CachedMetalView {
        let epoch = crate::metal::memory::move_epoch();
        CachedMetalView {
            generation: 11,
            sampler: false,
            entry: Entry { gpu: 0x4000, view: id, metadata: 64 },
            words: [0; 4],
            stride_val: 4,
            null_view: 7,
            level: 0,
            owner: None,
            texture: None,
            depth: None,
            wrap: Some(BufferWrap { wrap_id: wrap, handle: 9, epoch, forgot_at: 0, named: (0x4000, 64), mark }),
            mip: None,
        }
    }

    /// Whichever of its three ways the cache goes, an entry it kept is not used once the typed view it names is gone, from
    /// the older generation neither, and an entry of no typed view is not touched by that.
    #[test]
    fn an_entry_kept_of_a_typed_view_goes_with_the_view() {
        struct Reset(Option<bool>, Option<bool>, Option<usize>);
        impl Drop for Reset {
            fn drop(&mut self) {
                TEST_BUFFER_CACHE_V2.with(|c| c.set(self.0));
                TEST_CITY_HITCH_OPT.with(|c| c.set(self.1));
                TEST_CITY_BUFFER_CACHE_CAP.with(|c| c.set(self.2));
            }
        }
        let _reset = Reset(
            TEST_BUFFER_CACHE_V2.with(|c| c.get()),
            TEST_CITY_HITCH_OPT.with(|c| c.get()),
            TEST_CITY_BUFFER_CACHE_CAP.with(|c| c.replace(Some(1024))),
        );
        for (way, (v2, city)) in [(true, true), (false, true), (false, false)].into_iter().enumerate() {
            TEST_BUFFER_CACHE_V2.with(|c| c.set(Some(v2)));
            TEST_CITY_HITCH_OPT.with(|c| c.set(Some(city)));
            BUFFER_CACHE.with(|c| *c.borrow_mut() = None);
            let (wrap, other, id) = (380_000 + way as u64, 380_010 + way as u64, 0xabc0 + way as u64);
            let mark = view(wrap, id);
            let key = 0x5_0000_0000u64;
            insert_buffer_cache(&mut vec![(key, kept(wrap, id, mark)), (key + 1, kept(wrap, id, mark)), (key + 2, kept(other, 7, 0))]);
            let found = |key| lookup_buffer_cache(key).map(|hit| (hit.entry.view, hit.wrap.unwrap().mark));
            assert_eq!([found(key), found(key + 2)], [Some((id, mark)), Some((7, 0))], "way {way}");
            if city {
                // Into the older generation, where `key + 1` stays.
                insert_buffer_cache(&mut (0..1024).map(|k| (key + 100 + k, kept(other, 7, 0))).collect());
                assert_eq!(found(key), Some((id, mark)));
            }
            // The view goes, the wrap does not.
            TYPED.wrap_gone(wrap);
            assert_eq!([found(key), found(key + 1), found(key + 2)], [None, None, Some((7, 0))], "way {way}");
            // What was made before and is kept only now.
            insert_buffer_cache(&mut vec![(key + 3, kept(wrap, id, mark))]);
            assert_eq!(found(key + 3), None);
            // The next view of the same place, and its entry.
            let next = view(wrap, id + 0x100);
            assert_ne!(next, mark);
            insert_buffer_cache(&mut vec![(key, kept(wrap, id + 0x100, next))]);
            assert_eq!(found(key), Some((id + 0x100, next)));
            TYPED.wrap_gone(wrap);
        }
        BUFFER_CACHE.with(|c| *c.borrow_mut() = None);
    }

    /// While a look reads the heaps it holds no lock: that is the long part of it, for which the thread steps back behind the
    /// title's. It is done once.
    #[test]
    fn the_heaps_are_read_with_no_lock_held() {
        // (Other tests may hold one for a moment.)
        let free = |what: &dyn Fn() -> bool| {
            (0..2000).any(|_| {
                what() || {
                    std::thread::sleep(Duration::from_millis(1));
                    false
                }
            })
        };
        let times = std::cell::Cell::new(0);
        let read_by = |read: &mut dyn FnMut()| {
            assert!(free(&|| LATE.try_lock().is_ok()) && free(&|| LIVE.try_lock().is_ok()));
            read();
            times.set(times.get() + 1);
        };
        assert_eq!((named_views_by(&[0x7777_0000_abcd], read_by), times.get()), (HashSet::new(), 1));
        assert_eq!(named_views_by(&[], |_| panic!("nothing to look for")), HashSet::new());
    }

    /// An entry the GPU has yet to write names its view as one in a slot does.
    #[test]
    fn an_entry_still_to_be_written_names_its_view() {
        const HEAP: usize = 0x10;
        let (id, other) = (0x7777_0000_1234u64, 0x7777_0000_5678u64);
        assert!(named_views(&[id, other]).is_empty());
        LATE.lock().unwrap().push((HEAP, 3, Entry { gpu: 1, view: id, metadata: 1 }, None));
        let named = named_views(&[id, other]);
        LATE.lock().unwrap().retain(|late| late.0 != HEAP);
        assert_eq!(named, HashSet::from([id]));
        assert!(named_views(&[id, other]).is_empty());
    }

    /// A view that went is released one look later, when the heaps have been read once more. If an entry names it by then,
    /// written by somebody who did not ask for it, it is not.
    #[test]
    fn a_view_that_went_and_is_named_all_the_same_is_not_released() {
        static VIEWS: Views<Key, 64> = Views::new();
        const HEAP: usize = 0x20;
        let ids = [0x7777_0000_1111u64, 0x7777_0000_2222];
        for (n, id) in ids.into_iter().enumerate() {
            VIEWS.ask_or_make(9, (1, n as u64 * 256, 16, 53), || Some((id + 1, id))).unwrap();
        }
        // (In a thread of its own: it stays above the others.)
        std::thread::spawn(move || {
            let above = Above::enter();
            let looked = || look(&VIEWS, 1, &above).map(|(fine, stay, found)| (fine, stay, found.old, found.waiting)).expect("a look");
            assert_eq!(looked(), (vec![], 0, 2, 2), "noted");
            assert_eq!(looked(), (vec![], 0, 2, 0), "gone, and not yet released");
            LATE.lock().unwrap().push((HEAP, 3, Entry { gpu: 1, view: ids[1], metadata: 1 }, None));
            let last = looked();
            LATE.lock().unwrap().retain(|late| late.0 != HEAP);
            assert_eq!(last, (vec![ids[0] + 1], 1, 0, 0));
        })
        .join()
        .unwrap();
        assert_eq!((VIEWS.wrap_gone(9), VIEWS.counts()), (vec![ids[1] + 1], [2, 0, 2]));
    }

    /// Taken from that list to be recorded for the GPU, it goes on naming its view, however often it is recorded, until the
    /// submission that has it is done with. Each submission has its own.
    #[test]
    fn an_entry_on_its_way_through_the_gpu_names_its_view() {
        const HEAP: usize = 0x18;
        let ids = [0x7777_0000_9abcu64, 0x7777_0000_9abdu64];
        let sent = ids.map(|id| {
            LATE.lock().unwrap().push((HEAP, 3, Entry { gpu: 1, view: id, metadata: 1 }, None));
            let (taken, on_the_way) = take_waiting();
            assert!(LATE.lock().unwrap().iter().all(|late| late.2.view != id));
            // (Those of other tests go back.)
            let others: Vec<LateEntry> = taken.into_iter().filter(|late| late.0 != HEAP).collect();
            LATE_COUNT.fetch_add(others.len() as u64, Ordering::Release);
            LATE.lock().unwrap().extend(others);
            Published(Vec::new(), on_the_way)
        });
        assert_eq!(named_views(&ids), HashSet::from(ids));
        let [first, second] = sent;
        drop(first);
        assert_eq!(named_views(&ids), HashSet::from([ids[1]]));
        drop(second);
        assert!(named_views(&ids).is_empty());
        assert_eq!(OnTheWay::of(&[]).0, 0);
    }
}
