// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: what this crate adds to the report on a fault of the title's (the loader's `Witness`; the front end hands these two
//! over): of the memory at an address, whether the GPU can reach it and what streaming holds it for, and how pictures, the GPU
//! and streaming stand.
//!
//! Asked in the exception handler, while the other threads go on or stand anywhere: nothing here waits for a lock.

use std::sync::atomic::Ordering::Relaxed;

/// Of the memory at `address`.
///
/// Where the GPU cannot reach it, no shader writes, not even one that writes behind the end of its buffer: on a Mac whose
/// shaders run without bounds checks that is worth knowing of memory that is found wrong.
pub fn at(address: usize) -> Option<String> {
    use crate::metal::memory::gpu_reaches;
    // Streamed memory of the CPU's half may be shown to the GPU at a second address.
    let reached = match (gpu_reaches(address), crate::pager::second_address(address).map(gpu_reaches)) {
        (Some(true), _) | (_, Some(Some(true))) => "the GPU can reach it",
        (Some(false), None | Some(Some(false))) => "the GPU cannot reach it",
        _ => "whether the GPU can reach it is not known (busy right now)",
    };
    Some(crate::pager::known_at(address).into_iter().chain([reached.into()]).collect::<Vec<_>>().join("; "))
}

/// How things stand.
pub fn state() -> Vec<String> {
    let shown = crate::metal::since_present().map_or("none shown yet".into(), |d| format!("shown {} ms ago", d.as_millis()));
    let first = format!("pictures: {}, the last {shown}; {} command buffers of the GPU ended in an error", crate::queue::presented(), crate::metal::ERRORS[0].load(Relaxed));
    std::iter::once(first).chain(crate::pager::stands()).collect()
}

/// `lock` for a report: what it guards, also after a panic of another thread, or `None` while somebody has it.
pub(crate) fn free<G>(lock: std::sync::TryLockResult<G>) -> Option<G> {
    match lock {
        Ok(guard) => Some(guard),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}
