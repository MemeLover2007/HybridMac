// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: whose turn it is to report a fault (`crate::crash`).

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::GetCurrentThreadId;

/// Threads that fault together report one after the other: otherwise their lines mix, and nobody can tell whose is whose. It is
/// no lock that could stop one for good. Who has waited for [`Turn::LONGEST`] reports all the same, and so does a thread that
/// faults in its own report.
///
/// Such a report may never go on: the title may catch the fault in it. So the turn ends with the report on the inner fault, and
/// one that a thread took with it when it was ended goes to the first who has waited for it: only that one waits in vain.
pub(crate) struct Turn(How);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum How {
    Won,
    /// Waited in vain.
    Late,
    /// A fault in this thread's own report.
    Inside,
}

/// The thread whose turn it is (0: nobody's), and how many wait for theirs.
static TALKING: AtomicU32 = AtomicU32::new(0);
static WAITING: AtomicU32 = AtomicU32::new(0);

impl Turn {
    const LONGEST: Duration = Duration::from_secs(2);

    pub(crate) fn take() -> Turn {
        Turn::take_within(Turn::LONGEST)
    }

    fn take_within(longest: Duration) -> Turn {
        // SAFETY: a plain query.
        let me = unsafe { GetCurrentThreadId() };
        if TALKING.load(Ordering::Relaxed) == me {
            return Turn(How::Inside);
        }
        WAITING.fetch_add(1, Ordering::Relaxed);
        let since = Instant::now();
        let mut first = 0;
        let how = loop {
            let Err(other) = TALKING.compare_exchange(0, me, Ordering::Acquire, Ordering::Relaxed) else { break How::Won };
            if first == 0 {
                first = other;
            }
            if since.elapsed() >= longest {
                let gone = other == first && TALKING.compare_exchange(other, me, Ordering::Acquire, Ordering::Relaxed).is_ok();
                break if gone { How::Won } else { How::Late };
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        WAITING.fetch_sub(1, Ordering::Relaxed);
        Turn(how)
    }

    /// Whether this is a fault in the thread's own report.
    pub(crate) fn inside(&self) -> bool {
        self.0 == How::Inside
    }

    /// Before the process ends: lets those who wait say what they have to, but for no longer than a second.
    pub(crate) fn let_others() {
        let since = Instant::now();
        while (WAITING.load(Ordering::Relaxed) != 0 || TALKING.load(Ordering::Relaxed) != 0) && since.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if self.0 != How::Late {
            // SAFETY: a plain query.
            let me = unsafe { GetCurrentThreadId() };
            // Not where somebody else has it by now.
            let _ = TALKING.compare_exchange(me, 0, Ordering::Release, Ordering::Relaxed);
        }
    }
}

#[cfg(all(test, any(target_arch = "x86_64", target_arch = "arm64ec")))]
mod tests {
    use super::*;

    /// Three threads that report at once: whole reports, one after the other. And whatever a report comes to, the next one's
    /// thread has its turn in the end.
    #[test]
    fn reports_take_turns_and_nobody_waits_for_good() {
        let said = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for t in 0..3 {
                let said = &said;
                s.spawn(move || {
                    let _turn = Turn::take();
                    for _ in 0..5 {
                        said.lock().unwrap().push(t);
                        std::thread::sleep(Duration::from_millis(2));
                    }
                });
            }
        });
        let mut said = said.into_inner().unwrap();
        said.dedup();
        assert_eq!(said.len(), 3, "{said:?}");

        // A fault in one's own report: it does not wait, and the turn ends with it, whether or not the outer report goes on.
        let outer = Turn::take();
        assert_eq!(outer.0, How::Won);
        let inner = Turn::take();
        assert!(inner.inside());
        drop(inner);
        let other = std::thread::spawn(|| {
            let turn = Turn::take_within(Duration::ZERO);
            std::mem::forget(turn); // ended in its report
        });
        other.join().unwrap();
        drop(outer);
        assert_ne!(TALKING.load(Ordering::Relaxed), 0, "the outer report gives back no turn of another thread");

        // Who waits for a turn that nobody gives back has it in the end, and gives it back.
        let since = Instant::now();
        assert_eq!(Turn::take_within(Duration::from_millis(30)).0, How::Won);
        assert!(since.elapsed() >= Duration::from_millis(30));
        assert_eq!(Turn::take_within(Duration::ZERO).0, How::Won);
        Turn::let_others();
    }
}
