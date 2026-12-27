//! First person in the title's own way: it has a view of its own for that,
//! chosen by a number in the state of its view. While the option is on, the
//! number is that one each time the title is about to choose its camera; off
//! again, the view the title last wanted comes back.
//!
//! Which function chooses, where the number is and which one it has to be is
//! said by a title profile alone (`[first_person]`, placed by `apps/winmac`
//! `hooks.rs`). Without one there is nothing here to switch.
//!
//! On and off: the settings' `first_person`, F7, and on a pad both shoulders
//! with the d-pad down (`crate::modules::gameinput`).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the title's choice passes by here in this run.
static PLACED: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(false);
/// Something of the title's still has to be given back.
static OWED: AtomicBool = AtomicBool::new(false);
static HELD: Mutex<Held> = Mutex::new(Held(None));

/// The number the title's view had before it was changed, as long as it is owed.
struct Held(Option<u32>);

impl Held {
    /// The number to write into the view, which has `now`, if it is to change.
    fn settle(&mut self, on: bool, first: u32, now: u32) -> Option<u32> {
        if on {
            // Whatever the title has chosen meanwhile is what it gets back. Where first person is there already, the number is
            // ours, also in a view the title has made anew out of the one before: what is owed stays owed, or nobody could
            // leave first person again.
            if now != first {
                self.0 = Some(now);
            }
            (now != first).then_some(first)
        } else {
            // Not over a choice the title has made since.
            self.0.take().filter(|_| now == first)
        }
    }
}

/// The title's choice of camera passes by here from now on.
pub fn placed() {
    PLACED.store(true, Ordering::Release);
}

/// Whether this run can switch it at all.
pub fn available() -> bool {
    PLACED.load(Ordering::Acquire)
}

pub fn set(on: bool) {
    ON.store(on, Ordering::Release);
}

pub fn on() -> bool {
    ON.load(Ordering::Acquire)
}

/// The other way round, for this run only; nothing where it cannot be switched.
pub fn toggle() {
    if available() {
        let on = !ON.fetch_xor(true, Ordering::AcqRel);
        println!("first person   {}", if on { "on" } else { "off" });
    }
}

/// Just before the title chooses its camera, on its own thread. `view` gives where the number is, or null; it is only
/// asked while there is something to do, and no lock is held meanwhile.
///
/// # Safety
/// What `view` gives is null or the title's number, which this thread may read and write.
pub unsafe fn choosing(first: u32, view: impl FnOnce() -> *mut u32) {
    if !on() && !OWED.load(Ordering::Acquire) {
        return;
    }
    let number = view();
    if number.is_null() {
        return;
    }
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: by contract.
    if let Some(new) = held.settle(on(), first, unsafe { number.read_unaligned() }) {
        // SAFETY: by contract.
        unsafe { number.write_unaligned(new) };
    }
    OWED.store(held.0.is_some(), Ordering::Release);
}

/// Held by every test that switches it: they run at the same time.
#[cfg(test)]
pub(crate) static TESTED: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up view: the title's own numbers are 0 to 3, first person is 7.
    fn after(held: &mut Held, on: bool, number: &mut u32) -> u32 {
        if let Some(new) = held.settle(on, 7, *number) {
            *number = new;
        }
        *number
    }

    #[test]
    fn the_titles_view_comes_back() {
        let (mut held, mut number) = (Held(None), 1);
        assert_eq!(after(&mut held, false, &mut number), 1);
        assert_eq!(after(&mut held, true, &mut number), 7);
        // Its own number is not taken for the title's at the second look.
        assert_eq!(after(&mut held, true, &mut number), 7);
        // The title chooses another view meanwhile: first person stays, and that one comes back.
        number = 3;
        assert_eq!(after(&mut held, true, &mut number), 7);
        assert_eq!(after(&mut held, false, &mut number), 3);
        assert!(held.0.is_none());
        assert_eq!(after(&mut held, false, &mut number), 3);
    }

    /// The title makes its view anew, after a scene or a death say, and takes the number over from the one before.
    #[test]
    fn the_titles_view_comes_back_in_a_new_view_too() {
        for seen_in_between in [true, false] {
            let (mut held, mut old) = (Held(None), 1);
            assert_eq!(after(&mut held, true, &mut old), 7);
            let mut new = old;
            if seen_in_between {
                assert_eq!(after(&mut held, true, &mut new), 7);
            }
            assert_eq!(after(&mut held, false, &mut new), 1);
            assert!(held.0.is_none());
        }
    }

    #[test]
    fn nothing_is_written_over_a_later_choice() {
        // The title chose again between the last look and the switch.
        let (mut held, mut number) = (Held(None), 1);
        after(&mut held, true, &mut number);
        number = 2;
        assert_eq!(after(&mut held, false, &mut number), 2);
        assert!(held.0.is_none());
        // Its own first person, chosen while nothing was owed, stays its own.
        number = 7;
        assert_eq!(after(&mut held, false, &mut number), 7);
        assert_eq!((after(&mut held, true, &mut number), after(&mut held, false, &mut number)), (7, 7));
    }

    #[test]
    fn the_view_is_asked_only_while_there_is_something_to_do() {
        let _alone = TESTED.lock().unwrap_or_else(|e| e.into_inner());
        let mut number = 1u32;
        let at: *mut u32 = &mut number;
        let asked = |on: bool| {
            set(on);
            let mut asked = false;
            // SAFETY: a number of this test's own.
            unsafe {
                choosing(7, || {
                    asked = true;
                    at
                })
            };
            // SAFETY: as above.
            (asked, unsafe { at.read() })
        };
        assert_eq!(asked(false), (false, 1));
        assert_eq!(asked(true), (true, 7));
        // SAFETY: null is allowed: there is no view for a moment.
        unsafe { choosing(7, std::ptr::null_mut) };
        assert_eq!(asked(false), (true, 1));
        assert_eq!(asked(false), (false, 1));
    }
}
