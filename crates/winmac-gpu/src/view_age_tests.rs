//! The rules of [`super`] with heaps, threads and a graphics chip that are only numbers.

use super::*;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, RwLock};

/// Views with few places for marks: they are used again and again.
type Few = Views<u64, 64>;

fn none(_: &[u64]) -> HashSet<u64> {
    HashSet::new()
}

/// Every one of `views` that is among those asked for.
fn these(views: &[u64]) -> impl FnOnce(&[u64]) -> HashSet<u64> {
    move |ids| ids.iter().copied().filter(|id| views.contains(id)).collect()
}

/// View `n` of wrap `wrap` at key `n`, its handle a thousand more than its id.
fn make<const MARKS: usize>(views: &Views<u64, MARKS>, wrap: u64, n: u64) -> u32 {
    let (id, era) = views.ask_or_make(wrap, n, || Some((n + 1000, n))).unwrap();
    assert_eq!(id, n);
    era
}

const ERAS: u32 = 4;

impl<const MARKS: usize> Views<u64, MARKS> {
    /// A look for which nobody has to be waited for too long, and with nobody there to let in between: the handles of those that
    /// went at it.
    fn looks(&self, eras: u32, settle: impl FnOnce(), named: impl FnOnce(&[u64]) -> HashSet<u64>) -> (Vec<u64>, Found) {
        let settle = || {
            settle();
            true
        };
        let found = self.look(eras, settle, named, || {}).expect("a look");
        (std::mem::take(&mut *self.left.lock().unwrap()).into_iter().map(|one| one.handle).collect(), found)
    }
}

#[test]
fn a_view_goes_at_the_second_look_that_finds_it_unasked_and_unnamed() {
    let views = Few::new();
    make(&views, 3, 7);
    for _ in 0..ERAS - 1 {
        assert_eq!(views.looks(ERAS, || {}, none), (vec![], Found::default()), "asked for a moment ago");
    }
    assert_eq!(views.looks(ERAS, || {}, none), (vec![], Found { old: 1, named: 0, waiting: 1 }), "the first look only notes it");
    assert_eq!(views.ask(3, &8), None);
    assert_eq!(views.looks(ERAS, || {}, none), (vec![1007], Found { old: 1, named: 0, waiting: 0 }));
    assert_eq!((views.ask(3, &7), views.counts()), (None, [1, 0, 1]));
    assert_eq!(views.looks(ERAS, || {}, none), (vec![], Found::default()));
    assert!(views.shards.iter().all(|s| s.read().unwrap().as_ref().is_none_or(HashMap::is_empty)), "and its wrap's table with it");
}

#[test]
fn a_view_that_is_asked_for_now_and_then_stays() {
    let views = Few::new();
    make(&views, 3, 7);
    for _ in 0..20 {
        for _ in 0..ERAS {
            assert_eq!(views.looks(ERAS, || {}, none).0, vec![]);
        }
        assert_eq!(views.ask(3, &7).map(|(id, _)| id), Some(7));
    }
}

/// Asked for between the two looks, it is counted anew from there on.
#[test]
fn the_first_look_does_not_count_once_it_was_asked_for_again() {
    let views = Few::new();
    make(&views, 3, 7);
    for _ in 0..ERAS {
        views.looks(ERAS, || {}, none);
    }
    views.ask(3, &7).unwrap();
    for _ in 0..ERAS {
        assert_eq!(views.looks(ERAS, || {}, none).0, vec![]);
    }
    assert_eq!(views.looks(ERAS, || {}, none).0, vec![1007]);
}

#[test]
fn a_view_that_an_entry_names_stays_however_long_nobody_asks() {
    let views = Few::new();
    make(&views, 3, 7);
    make(&views, 3, 8);
    for k in 0..50 {
        let (gone, found) = views.looks(ERAS, || {}, these(&[7]));
        assert_eq!(gone, if k == ERAS { vec![1008] } else { vec![] });
        assert!(k < ERAS || found.named == 1);
    }
    assert_eq!(views.looks(ERAS, || {}, none).0, vec![], "its last name went a moment ago: a list may still have it");
    assert_eq!(views.looks(ERAS, || {}, none).0, vec![1007]);
}

/// The name was on its way through the GPU at one look and stands in an entry at the next: that takes the first look back.
#[test]
fn an_entry_that_names_it_at_the_second_look_takes_the_first_back() {
    let views = Few::new();
    make(&views, 3, 7);
    for _ in 0..ERAS {
        views.looks(ERAS, || {}, none);
    }
    assert_eq!(views.looks(ERAS, || {}, these(&[7])).0, vec![]);
    assert_eq!(views.looks(ERAS, || {}, none).0, vec![]);
    assert_eq!(views.looks(ERAS, || {}, none).0, vec![1007]);
}

/// While the heaps are looked at a thread asks for it, and writes a slot the look has passed.
#[test]
fn a_view_asked_for_during_the_look_stays() {
    let views = Few::new();
    make(&views, 3, 7);
    for _ in 0..ERAS {
        views.looks(ERAS, || {}, none);
    }
    let asks = |ids: &[u64]| {
        assert_eq!(ids, [7]);
        assert_eq!(views.ask(3, &7).map(|(id, _)| id), Some(7));
        HashSet::new()
    };
    assert_eq!(views.looks(ERAS, || {}, asks).0, vec![]);
    assert_eq!(views.ask(3, &7).map(|(id, _)| id), Some(7));
}

/// The era has begun, and whoever writes a slot in a hold from before it is waited for, before the heaps are looked at.
#[test]
fn a_new_era_then_the_waiting_then_the_look() {
    let views = Few::new();
    make(&views, 3, 7);
    let order = Mutex::new(Vec::new());
    let note = |what| order.lock().unwrap().push((what, views.era.0.load(Ordering::Relaxed)));
    let look = |_: &[u64]| {
        note("look");
        HashSet::new()
    };
    views.looks(1, || note("wait"), look);
    assert_eq!(*order.lock().unwrap(), [("wait", 2), ("look", 2)]);
}

/// What a thread has kept of a view is as good as asking for it, and says so when the view is gone, whatever view has the
/// place of its mark now.
#[test]
fn what_was_kept_of_a_view_holds_it_and_does_not_find_the_next_one() {
    // One place for a mark.
    let views = Views::<u64, 2>::new();
    let mark = make(&views, 3, 7);
    for _ in 0..3 * ERAS {
        views.looks(ERAS, || {}, none);
        assert!(views.again(mark), "wanted from what was kept in every era");
    }
    for _ in 0..ERAS + 1 {
        views.looks(ERAS, || {}, none);
    }
    assert_eq!(views.counts(), [1, 0, 1]);
    assert!(!views.again(mark));
    let next = make(&views, 3, 7);
    assert_eq!((next & 0x3ffff, next == mark), (mark & 0x3ffff, false), "the same place under another name");
    assert!(!views.again(mark) && views.again(next));
    views.wrap_gone(3);
    assert!(!views.again(mark) && !views.again(next) && views.again(0));
}

/// A name is used again as late as can be: what was kept under it must not find another view.
#[test]
fn the_place_that_was_free_for_longest_is_taken_first() {
    let views = Views::<u64, 4>::new();
    let place = |mark: u32| mark & 0x3ffff;
    let marks = [1, 2, 3].map(|n| make(&views, n, n));
    for wrap in [2, 3, 1] {
        views.wrap_gone(wrap);
    }
    let next = [4, 5, 6].map(|n| make(&views, n, n));
    assert_eq!(next.map(place), [1, 2, 0].map(|k: usize| place(marks[k])));
    assert!(marks.iter().all(|&mark| !views.again(mark)));
}

/// Asked for from what was kept at the last moment, when the heaps have been looked at.
#[test]
fn a_view_kept_and_wanted_during_the_look_stays() {
    let views = Few::new();
    let mark = make(&views, 3, 7);
    for _ in 0..ERAS {
        views.looks(ERAS, || {}, none);
    }
    let asks = |_: &[u64]| {
        assert!(views.again(mark));
        HashSet::new()
    };
    assert_eq!(views.looks(ERAS, || {}, asks).0, vec![]);
    assert!(views.again(mark));
}

/// Wanted between the last check and the taking away: whoever wanted it was told that it stands, so it does.
#[test]
fn a_mark_is_not_taken_from_who_was_told_that_it_stands() {
    let views = Few::new();
    let mark = make(&views, 3, 7);
    let word = views.place(mark).load(Ordering::Relaxed);
    views.looks(ERAS, || {}, none);
    assert!(views.again(mark));
    assert!(!views.take_away(mark, word) && views.again(mark));
    let word = views.place(mark).load(Ordering::Relaxed);
    assert!(views.take_away(mark, word) && !views.again(mark));
}

/// More views than marks: those without one stay for as long as their wrap, as all did before.
#[test]
fn a_view_without_a_mark_never_goes_by_age() {
    let views = Few::new();
    let marks: Vec<u32> = (0..80).map(|n| make(&views, 3, n)).collect();
    assert_eq!(marks.iter().filter(|&&m| m == 0).count(), 80 - 63);
    let mut gone = Vec::new();
    for _ in 0..3 * ERAS {
        gone.extend(views.looks(ERAS, || {}, none).0);
    }
    gone.sort_unstable();
    assert_eq!(gone, (1000..1063).collect::<Vec<u64>>());
    assert!((63..80).all(|n| views.ask(3, &n) == Some((n, 0))));
    let again: HashSet<u32> = (100..163).map(|n| make(&views, 3, n)).collect();
    assert!(again.len() == 63 && !again.contains(&0) && marks.iter().all(|m| *m == 0 || !again.contains(m)), "the places are used again, under new names");
    assert_eq!(views.wrap_gone(3).len(), 80);
}

/// A thread that read the era a moment before the next began does not turn the clock back.
#[test]
fn a_late_note_does_not_undo_a_newer_one() {
    let views = Few::new();
    let mark = make(&views, 3, 7);
    views.looks(ERAS, || {}, none);
    assert!(views.again(mark));
    let word = views.place(mark).load(Ordering::Relaxed);
    assert_eq!(word as u32, 2);
    views.era.0.store(1, Ordering::Relaxed);
    assert!(views.again(mark));
    assert_eq!(views.place(mark).load(Ordering::Relaxed), word);
}

#[test]
fn a_wrap_takes_its_views_with_it_and_no_others() {
    let views = Few::new();
    for (wrap, n) in [(3, 1), (3, 2), (19, 3), (4, 4)] {
        make(&views, wrap, n);
    }
    let mut gone = views.wrap_gone(3);
    gone.sort_unstable();
    assert_eq!((gone, views.wrap_gone(3)), (vec![1001, 1002], vec![]));
    assert_eq!((views.ask(3, &1), views.ask(19, &3).map(|v| v.0), views.ask(4, &4).map(|v| v.0)), (None, Some(3), Some(4)));
    assert_eq!(views.counts(), [4, 2, 0]);
    // It goes while the heaps are looked at: nothing goes twice.
    for _ in 0..ERAS {
        views.looks(ERAS, || {}, none);
    }
    let (gone, _) = views.looks(ERAS, || {}, |_| {
        assert_eq!(views.wrap_gone(19), [1003]);
        HashSet::new()
    });
    assert_eq!((gone, views.counts()), (vec![1004], [4, 3, 1]));
}

#[test]
fn many_views_of_many_wraps_go_each_once() {
    let views = Views::<u64, 8192>::new();
    for n in 0..5000 {
        make(&views, n % 37, n);
    }
    let kept: Vec<u64> = (0..5000).filter(|n| n % 7 == 0).collect();
    let mut gone = Vec::new();
    for _ in 0..ERAS + 3 {
        gone.extend(views.looks(ERAS, || {}, these(&kept)).0);
    }
    gone.sort_unstable();
    assert_eq!(gone, (0..5000).filter(|n| n % 7 != 0).map(|n| n + 1000).collect::<Vec<u64>>());
    assert!((0..5000).all(|n| views.ask(n % 37, &n).is_some() == (n % 7 == 0)));
}

/// A slot writer stays inside for too long: this look is none. Nothing is looked for, nothing goes, and the next one is as good.
#[test]
fn a_look_that_waited_in_vain_lets_nothing_go() {
    let views = Few::new();
    make(&views, 3, 7);
    for _ in 0..ERAS {
        views.looks(ERAS, || {}, none);
    }
    views.held();
    for _ in 0..3 {
        assert_eq!(views.look(ERAS, || false, |_| panic!("the heaps are looked at"), || panic!("a lock is taken")), None);
        assert_eq!((views.counts(), views.held()), ([1, 0, 0], Duration::ZERO));
    }
    assert_eq!(views.looks(ERAS, || {}, none), (vec![1007], Found { old: 1, named: 0, waiting: 0 }));
}

/// Whoever makes a view while many go gets the lock after a few of them, and what it wants meanwhile stays.
#[test]
fn between_a_few_views_the_others_come_in() {
    let views = Views::<u64, 4096>::new();
    let (wrap, all) = (3, 1000);
    let marks: Vec<u32> = (0..all).map(|n| make(&views, wrap, n)).collect();
    for _ in 0..ERAS {
        views.looks(ERAS, || {}, none);
    }
    let left = |views: &Views<u64, 4096>| views.shard(wrap).try_write().expect("no lock is held in a pause").as_ref().unwrap()[&wrap].len();
    let (before, wanted) = (std::cell::Cell::new(all as usize), std::cell::RefCell::new(HashSet::new()));
    let pause = || {
        let now = left(&views);
        assert!(before.get() - now <= 64, "{} went in one hold", before.get() - now);
        // One of those still there, from what a thread has kept of it.
        let one = (0..all).find(|n| !wanted.borrow().contains(n) && views.again(marks[*n as usize])).unwrap();
        wanted.borrow_mut().insert(one);
        before.set(now);
    };
    views.look(ERAS, || true, none, pause).unwrap();
    let gone = views.left();
    let wanted = wanted.into_inner();
    assert!(wanted.len() as u64 > all / 100 && gone.len() as u64 == all - wanted.len() as u64, "{} pauses, {} gone", wanted.len(), gone.len());
    assert!(gone.iter().all(|n| !wanted.contains(n)));
    assert!(views.held() > Duration::ZERO && views.held() == Duration::ZERO, "told once");
}

/// What went is looked for once more at the next look, and only then released; one that an entry names all the same is not.
#[test]
fn what_went_is_looked_for_once_more() {
    let views = Few::new();
    let looks = |named: &[u64]| {
        let asked = views.left();
        views.look(1, || true, none, || {}).unwrap();
        let (mut fine, stay) = views.release(&these(named)(&asked));
        fine.sort_unstable();
        (asked, fine, stay)
    };
    let marks = [7, 8, 9].map(|n| make(&views, 3, n));
    assert_eq!((looks(&[]), views.counts()), ((vec![], vec![], 0), [3, 0, 0]), "noted");
    assert_eq!((looks(&[]), views.counts()), ((vec![], vec![], 0), [3, 0, 3]), "gone, and not released");
    assert!(marks.iter().all(|&mark| !views.again(mark)) && views.ask(3, &7).is_none());
    // Another one goes at the look that releases these.
    let mut left = views.left();
    left.sort_unstable();
    assert_eq!(left, [7, 8, 9]);
    make(&views, 4, 10);
    looks(&[7, 8, 9]);
    let (_, fine, stay) = looks(&[8]);
    assert_eq!((fine, stay), (vec![1007, 1009], 1), "a slot names what is gone");
    assert_eq!(looks(&[8]).1, [1010]);
    // It goes with its wrap, as the buffer under it does.
    assert_eq!((views.left(), views.wrap_gone(4), views.wrap_gone(3), views.left()), (vec![8], vec![], vec![1008], vec![]));
    assert_eq!(views.counts(), [4, 0, 4]);
}

/// A wrap goes between the look at which some of its views went and the next: they go with it, and are not handed out twice.
#[test]
fn what_went_goes_with_its_wrap() {
    let views = Few::new();
    for (wrap, n) in [(3, 1), (3, 2), (19, 3)] {
        make(&views, wrap, n);
    }
    for _ in 0..2 {
        views.look(1, || true, these(&[2]), || {}).unwrap();
    }
    let mut left = views.left();
    left.sort_unstable();
    assert_eq!(left, [1, 3]);
    let mut gone = views.wrap_gone(3);
    gone.sort_unstable();
    assert_eq!((gone, views.wrap_gone(3)), (vec![1001, 1002], vec![]));
    views.look(1, || true, none, || {}).unwrap();
    assert_eq!((views.release(&HashSet::new()), views.left(), views.counts()), ((vec![1003], 0), vec![], [3, 1, 2]));
}

#[test]
fn a_view_that_cannot_be_made_is_asked_for_again() {
    let views = Few::new();
    assert_eq!(views.ask_or_make(3, 7, || None), None);
    assert_eq!(views.ask_or_make(3, 7, || Some((1, 2))).map(|v| v.0), Some(2));
    assert_eq!(views.ask_or_make(3, 7, || panic!("there is one")).map(|v| v.0), Some(2));
    assert_eq!(views.counts(), [1, 0, 0]);
}

#[test]
fn the_switch_says_seconds() {
    for off in [None, Some(""), Some("0"), Some(" 0 "), Some("no"), Some("-5")] {
        assert_eq!(Pace::asked(off), None, "{off:?}");
    }
    let of = |v| Pace::asked(Some(v)).map(|p| (p.every.as_secs(), p.eras));
    assert_eq!(of("60"), Some((15, 4)));
    assert_eq!(of(" 20 "), Some((5, 4)));
    assert_eq!((of("1"), of("10")), (Some((2, 5)), Some((2, 5))), "never shorter than ten seconds");
    assert_eq!(of("300"), Some((15, 20)));
    assert_eq!(of("99999999"), of("3600"));
    // From the last use, at the end of its era, to the release are so many whole eras.
    for s in 10..=3600u64 {
        let p = Pace::asked(Some(&s.to_string())).unwrap();
        assert!(p.every.as_secs() * u64::from(p.eras) >= s && p.eras >= 4, "{s}");
    }
}

#[test]
fn an_era_ends_when_time_frames_and_new_views_have_come_together() {
    let p = Pace::asked(Some("60")).unwrap();
    let s = Duration::from_secs;
    assert!(p.over(s(15), 100, 500) && p.over(s(900), 50_000, 90_000));
    assert!(!p.over(s(14), 3000, 20_000));
    assert!(!p.over(s(900), 99, 20_000), "the title stood still");
    assert!(!p.over(s(900), 50_000, 499), "hardly a new one: nothing to gain");
}

#[test]
fn the_line_says_what_stands_and_what_went() {
    let mut looks = Looks::default();
    looks.add(Duration::from_micros(7300), Found { old: 9, named: 8, waiting: 1 });
    looks.add(Duration::from_micros(2100), Found { old: 5000, named: 3000, waiting: 1200 });
    let line = looks.line(true, [90_000, 10_000, 50_000], [80_000, 9_000, 42_000], Duration::from_micros(41));
    assert_eq!(
        line,
        "metal buffer views: 30000 stand; since the last line 10000 made, 1000 gone with their memory, 8000 let go (50000 since the start); 2 looks, \
         the longest 7.3 ms with no lock held for more than 0.04; at the last one 5000 had not been asked for in a while, 3000 of them still shown by a \
         heap slot, 1200 to be looked for once more"
    );
    looks.given_up = 3;
    let line = looks.line(true, [90_000, 10_000, 50_000], [80_000, 9_000, 42_000], Duration::from_micros(41));
    assert!(line.contains("; 2 looks and 3 given up, the longest 7.3 ms"), "{line}");
    let line = Looks::default().line(false, [90_000, 10_000, 0], [80_000, 9_000, 0], Duration::ZERO);
    assert_eq!(line, "metal buffer views: 80000 stand; since the last line 10000 made, 1000 gone with their memory, none let go (WINMAC_METAL_VIEW_AGE)");
}

/// The slots of a heap, entries on their way through the GPU, and the threads that write them, as in
/// `crate::descriptor::metal`: from what a thread has kept, or by asking, in a hold of its lane of the gate.
struct Play {
    views: Views<u64, 1024>,
    gate: [RwLock<()>; 4],
    slots: Vec<AtomicU64>,
    late: Mutex<Vec<(usize, u64)>>,
    /// By id: released.
    gone: Vec<AtomicBool>,
    ids: AtomicU64,
    stop: AtomicBool,
}

impl Play {
    fn named(&self, ids: &[u64]) -> HashSet<u64> {
        let ids: HashSet<u64> = ids.iter().copied().collect();
        let mut named: HashSet<u64> = self.late.lock().unwrap().iter().map(|l| l.1).filter(|id| ids.contains(id)).collect();
        for slot in &self.slots {
            let id = slot.load(Ordering::Acquire);
            if ids.contains(&id) {
                named.insert(id);
            }
        }
        named
    }

    fn settle(&self) {
        self.gate.iter().for_each(|lane| drop(lane.write().unwrap()));
    }

    fn stands(&self, id: u64) {
        assert!(!self.gone[id as usize].load(Ordering::SeqCst), "view {id} is in use and was let go");
    }

    fn writer(&self, t: usize) {
        let mut kept: HashMap<u64, (u64, u32)> = HashMap::new();
        let mut seed = t as u64 + 1;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut turn = 0u64;
        while !self.stop.load(Ordering::Relaxed) {
            turn += 1;
            let _hold = self.gate[t % self.gate.len()].read().unwrap();
            for _ in 0..1 + next(8) {
                // A ring's places, which move on, and some that are shown again after a long time.
                let key = if next(50) == 0 { next(400) } else { turn / 64 % 300 + next(6) };
                // The last quarter of the slots is hardly ever written: they show a view long after anybody asked for it.
                let n = self.slots.len() as u64;
                let any = next(2000) == 0;
                let slot = next(if any { n } else { n * 3 / 4 }) as usize;
                let id = match kept.get(&key) {
                    Some(&(id, mark)) if self.views.again(mark) => id,
                    _ => {
                        let made = || {
                            let id = self.ids.fetch_add(1, Ordering::Relaxed);
                            ((id as usize) < self.gone.len()).then_some((id, id))
                        };
                        let Some((id, mark)) = self.views.ask_or_make(key % 5, key, made) else { return };
                        kept.insert(key, (id, mark));
                        id
                    }
                };
                self.stands(id);
                if next(4) == 0 {
                    std::thread::yield_now();
                }
                if next(16) == 0 {
                    self.late.lock().unwrap().push((slot, id));
                } else {
                    self.slots[slot].store(id, Ordering::Release);
                }
                self.stands(id);
            }
        }
    }
}

/// Threads write slots from what they have kept while views go: none that goes is named by a slot then or later.
#[test]
fn no_slot_ever_names_a_view_that_went() {
    let play = Play {
        views: Views::new(),
        gate: Default::default(),
        slots: (0..256).map(|_| AtomicU64::new(0)).collect(),
        late: Mutex::default(),
        gone: (0..1 << 22).map(|_| AtomicBool::new(false)).collect(),
        ids: AtomicU64::new(1),
        stop: AtomicBool::new(false),
    };
    let (mut let_go, mut looks) = (0, 0);
    std::thread::scope(|s| {
        struct Stop<'a>(&'a AtomicBool);
        impl Drop for Stop<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let _stop = Stop(&play.stop);
        for t in 0..6 {
            let play = &play;
            s.spawn(move || play.writer(t));
        }
        let began = std::time::Instant::now();
        // What the GPU has been given to write and has not written yet: no list and no slot names it for one look.
        let mut flying: Vec<(usize, u64)> = Vec::new();
        // Until enough has gone to have met the other threads often, however busy the machine is.
        let done = |looks, let_go| looks > 300 && let_go > 300 || began.elapsed() > Duration::from_secs(60);
        while !done(looks, let_go) && !play.stop.load(Ordering::Relaxed) {
            let taken = std::mem::take(&mut *play.late.lock().unwrap());
            for (slot, id) in std::mem::replace(&mut flying, taken) {
                play.stands(id);
                play.slots[slot].store(id, Ordering::Release);
            }
            let (gone, _) = play.views.looks(2, || play.settle(), |ids| play.named(ids));
            looks += 1;
            let_go += gone.len();
            for id in &gone {
                play.gone[*id as usize].store(true, Ordering::SeqCst);
            }
            assert_eq!(play.named(&gone), HashSet::new(), "let go and still named");
            assert!(flying.iter().all(|(_, id)| !gone.contains(id)), "let go, and the GPU is about to write its name");
            std::thread::sleep(Duration::from_micros(300));
        }
    });
    assert!(looks > 50 && let_go > 100, "{looks} looks, {let_go} let go");
}
