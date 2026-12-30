// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: entries of the title's tables that the graphics chip changes for one program and then puts back (`crate::air_whole`,
//! `crate::vignette`), and what an error of the chip means for them.
//!
//! A submission that was cut short may have ended before an entry was what it was, and that entry is made again. The lists that were on their
//! way then put back what they find, and that may be the wrong name. So the entry is made again once more when they are through. Until the
//! next start no entry is lent any more.

use std::collections::VecDeque;

/// Slots remembered in [`Lent::last`], and asks after which no list that was on its way at an error still is: more than such lists have.
pub(crate) const REMEMBERED: usize = 64;

pub(crate) struct Lent {
    /// Errors of the graphics chip when the first one was lent.
    errors: Option<u64>,
    /// Where the last ones are: heap (its address) and slot.
    pub(crate) last: VecDeque<(usize, u32)>,
    /// None is lent since an error, and how many asks came since.
    stopped: Option<u64>,
}

impl Lent {
    pub(crate) const fn new() -> Self {
        Lent { errors: None, last: VecDeque::new(), stopped: None }
    }

    /// After the first error of the graphics chip since the first one was lent: the slots whose entries have to be made again, at once
    /// (`true`), and the same ones when the lists that were on their way are through (`false`).
    pub(crate) fn stop(&mut self, errors: u64) -> Option<(bool, Vec<(usize, u32)>)> {
        let first = *self.errors.get_or_insert(errors);
        self.stopped = match self.stopped {
            None if first == errors => return None,
            None => Some(0),
            Some(asks) => Some(asks + 1),
        };
        let at_once = match self.stopped {
            Some(0) => true,
            Some(asks) if asks == REMEMBERED as u64 => false,
            _ => return None,
        };
        Some((at_once, self.last.iter().copied().collect()))
    }

    /// Whether no more is lent.
    pub(crate) fn stopped(&self) -> bool {
        self.stopped.is_some()
    }

    pub(crate) fn remember(&mut self, heap: usize, slot: u32) {
        self.last.retain(|&s| s != (heap, slot));
        self.last.push_back((heap, slot));
        while self.last.len() > REMEMBERED {
            self.last.pop_front();
        }
    }
}
