// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: what happened to ranges of title memory lately, for a crash report (`crate::crash`).
//!
//! A report has the addresses in the registers. That the memory at one was given back a moment before, or that a file was just
//! loaded over it, is not to be seen there any more. So who does such a thing says so here: a few stores into a ring that
//! forgets its oldest entry. Addresses, lengths and times only, nothing of what is in the memory.

use std::sync::Mutex;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicU64, fence};

/// What happened to a range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum What {
    /// The title released it.
    Released,
    /// Its physical pages were taken out.
    Unmapped,
    /// A loading request wrote it.
    Loaded,
    /// A loading request for it failed.
    NotLoaded,
}

const KINDS: [What; 4] = [What::Released, What::Unmapped, What::Loaded, What::NotLoaded];

impl What {
    fn words(self) -> &'static str {
        match self {
            What::Released => "released by the title",
            What::Unmapped => "physical pages taken out",
            What::Loaded => "written by a loading request",
            What::NotLoaded => "named by a loading request that failed",
        }
    }
}

/// An entry that a report found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Found {
    what: What,
    at: u64,
    len: u64,
    /// Milliseconds before the question.
    ago: u64,
}

/// The number of an entry that is being written.
const BUSY: u64 = u64::MAX;

/// The last `N` entries: each its number since the start (0: none), start, length, and time and kind.
struct Ring<const N: usize> {
    next: AtomicU64,
    entries: [[AtomicU64; 4]; N],
}

impl<const N: usize> Ring<N> {
    const fn new() -> Self {
        Ring { next: AtomicU64::new(0), entries: [const { [const { AtomicU64::new(0) }; 4] }; N] }
    }

    fn note(&self, what: What, at: u64, len: u64, now: u64) {
        let number = self.next.fetch_add(1, Relaxed) + 1;
        let [n, start, length, when] = &self.entries[(number % N as u64) as usize];
        if n.swap(BUSY, Acquire) == BUSY {
            return; // someone has been at this one for a whole round: theirs stays
        }
        fence(Release);
        start.store(at, Relaxed);
        length.store(len, Relaxed);
        when.store(now << 8 | what as u64, Relaxed);
        n.store(number, Release);
    }

    /// The last entry whose range holds `address`; one that is being written is passed over.
    fn last_at(&self, address: u64, now: u64) -> Option<Found> {
        let mut last = (0, None);
        for [n, start, length, when] in &self.entries {
            let number = n.load(Acquire);
            let (at, len, then) = (start.load(Relaxed), length.load(Relaxed), when.load(Relaxed));
            fence(Acquire);
            if number != BUSY && number > last.0 && address.wrapping_sub(at) < len && n.load(Relaxed) == number {
                let what = KINDS[(then & 0xff) as usize % KINDS.len()];
                last = (number, Some(Found { what, at, len, ago: now.saturating_sub(then >> 8) }));
            }
        }
        last.1
    }
}

/// Loading makes many more entries than the rest: a ring of its own, so that it does not push the others out.
static LOADED: Ring<4096> = Ring::new();
static GONE: Ring<1024> = Ring::new();

/// Milliseconds since some start; read from a page the system keeps, without a call into it.
#[cfg(windows)]
pub fn now() -> u64 {
    // SAFETY: a plain query.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

#[cfg(not(windows))]
pub fn now() -> u64 {
    0
}

/// `what` happened to `[at, at + len)` now.
pub fn note(what: What, at: usize, len: usize) {
    let (at, len) = (at as u64, len as u64);
    match what {
        What::Loaded | What::NotLoaded => LOADED.note(what, at, len, now()),
        _ => GONE.note(what, at, len, now()),
    }
}

/// What happened last where `address` is, in words, if it is still known.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn known(address: usize) -> Option<String> {
    let now = now();
    let said: Vec<String> = [GONE.last_at(address as u64, now), LOADED.last_at(address as u64, now)]
        .into_iter()
        .flatten()
        .map(|f| format!("{} {} ms ago ({:#x} bytes at {:#x})", f.what.words(), f.ago, f.len, f.at))
        .collect();
    (!said.is_empty()).then(|| said.join(", "))
}

/// What the host refused: how many requests for memory, and of the last one what it was for, its size and when.
static REFUSED: Mutex<(u64, &'static str, usize, u64)> = Mutex::new((0, "", 0, 0));

/// The host refused `bytes` for `what`.
pub fn refused(what: &'static str, bytes: usize) {
    let mut last = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
    *last = (last.0 + 1, what, bytes, now());
}

/// [`refused`] in words. Waits for nobody.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn refusals() -> String {
    match REFUSED.try_lock().as_deref() {
        Ok((0, ..)) => "the host refused no request for memory".into(),
        Ok(&(n, what, bytes, when)) => {
            format!("the host refused {n} requests for memory, the last {} ms ago: {bytes} bytes for {what}", now().saturating_sub(when))
        }
        Err(_) => "a request for memory is being refused right now".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_refusal_is_told() {
        assert_eq!(refusals(), "the host refused no request for memory");
        refused("one thing", 1);
        refused("physical pages", 0x4_0000);
        assert!(refusals().starts_with("the host refused 2 requests for memory, the last "), "{}", refusals());
        assert!(refusals().ends_with(" ms ago: 262144 bytes for physical pages"), "{}", refusals());
    }

    #[test]
    fn the_last_entry_that_holds_the_address_is_found() {
        let ring: Ring<4> = Ring::new();
        assert_eq!(ring.last_at(0, 5), None, "an empty ring knows nothing, not even of address 0");
        ring.note(What::Released, 0x1000, 0x1000, 100);
        ring.note(What::Unmapped, 0x1800, 0x100, 130);
        let found = |address| ring.last_at(address, 150).map(|f| (f.what, f.at, f.len, f.ago));
        assert_eq!(found(0x1000), Some((What::Released, 0x1000, 0x1000, 50)));
        assert_eq!(found(0x1800), Some((What::Unmapped, 0x1800, 0x100, 20)), "the later one of two");
        assert_eq!(found(0x1900), Some((What::Released, 0x1000, 0x1000, 50)));
        assert_eq!((found(0xfff), found(0x2000)), (None, None), "beside it");
    }

    #[test]
    fn the_oldest_entries_are_forgotten() {
        let ring: Ring<4> = Ring::new();
        for i in 0..6 {
            ring.note(What::Loaded, i * 0x100, 0x100, i);
        }
        let known: Vec<bool> = (0..6).map(|i| ring.last_at(i * 0x100, 9).is_some()).collect();
        assert_eq!(known, [false, false, true, true, true, true]);
    }

    /// While others write, a reader gets an entry whole or not at all.
    #[test]
    fn an_entry_being_written_is_no_mixture() {
        let ring: Ring<2> = Ring::new();
        std::thread::scope(|s| {
            for t in 1..=3u64 {
                let ring = &ring;
                s.spawn(move || (0..20_000).for_each(|_| ring.note(KINDS[t as usize], t << 20, t << 4, t)));
            }
            for _ in 0..20_000 {
                for t in 1..=3u64 {
                    if let Some(f) = ring.last_at(t << 20, 10) {
                        assert_eq!(f, Found { what: KINDS[t as usize], at: t << 20, len: t << 4, ago: 10 - t });
                    }
                }
            }
        });
    }

    #[test]
    fn loading_does_not_push_a_release_out() {
        const AT: usize = 0x7000_0000_0000;
        note(What::Released, AT, 0x100);
        for _ in 0..5000 {
            note(What::Loaded, AT, 0x10);
        }
        let said = known(AT).unwrap();
        assert!(said.contains("released by the title") && said.contains("written by a loading request"), "{said}");
        assert!(!known(AT + 0x10).unwrap().contains("loading"));
        assert_eq!(known(AT + 0x100), None);
    }
}
