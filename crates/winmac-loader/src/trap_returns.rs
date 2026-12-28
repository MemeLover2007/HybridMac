// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: a `delete` whose function is nothing but a trap returns, and the title goes on (`WINMAC_TRAP_RETURNS`, off unless set).
//!
//! Such a call ends the title, with all that was not saved. With the switch it returns, as if the function were empty.
//!
//! **Where.** Only where the title would end: in the filter for exceptions that nobody handled, ahead of the title's own, which
//! writes a dump and ends it. Every `__except` of the title's has been asked by then: what it catches itself stays its own.
//!
//! **Which traps.** Those of `crate::traps` that are called as `delete` calls: with an object in rcx and 1 in rdx. A build has such a
//! function for every class that objects are only a part of, never by themselves. An object has that class's table while it is put
//! together or taken apart, and after that until its memory is used again: a second `delete` would meet it, or one of another
//! thread meanwhile. The function would have given the memory back itself, so nobody else does, and the object stays as it is.
//!
//! **Which not.** One inside a function: that one would come back half done. And any other call, because what comes behind it may
//! count on what the function does:
//! - With 0 in rdx the object is only to be destroyed, and its memory is the caller's to give back. It would do so a second time,
//!   and two objects would get the same memory.
//! - Behind the call of a check's handler comes what the check was to prevent.
//! - Behind a pointer whose type says that its function never returns there is the code of another branch.
//!
//! **Why that is a return.** The trap is the first instruction of the function, so everything is as the call left it: the address
//! to go back to is on top of the stack, the 32 bytes above it are the function's to use or not, and the registers a function has
//! to keep (rbx, rbp, rsi, rdi, r12 to r15, xmm6 to xmm15) are the caller's. The system's walk of a stack takes the same step for
//! code without unwind data. An ARM64 Wine loses the upper halves of the 256-bit registers on the way (`crate::raise_again`),
//! which belong to nobody at a return.
//!
//! **What comes back.** 0, as a number and as a float. `delete` does not look at it.
//!
//! **What may go wrong.** Whatever made the title do that is still there: it can wait for something that never comes, or go on in a
//! state that is not right, and save that. A handler that is nothing but a trap and gets something from the heap and a 1 looks the
//! same. A loop around such a call ends at the limit. Each time is a warning in the log, and the report on a later fault says how
//! often it was.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows_sys::Win32::Foundation::EXCEPTION_ILLEGAL_INSTRUCTION;
use windows_sys::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, M128A};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use crate::crash::locate;
use crate::traps;

/// How often a run may go on like this if the switch is `1`. A larger number is that many times.
const USUAL: u32 = 32;
const EXCEPTION_NONCONTINUABLE: u32 = 1;

static LIMIT: OnceLock<u32> = OnceLock::new();
static TIMES: AtomicU32 = AtomicU32::new(0);
/// When the last one was, and where its call returned to.
static LAST: Mutex<Option<(Instant, usize)>> = Mutex::new(None);

/// Reads the switch, before any code of the title's runs.
pub(crate) fn prepare() {
    LIMIT.get_or_init(|| {
        let limit = limit(std::env::var("WINMAC_TRAP_RETURNS").ok().as_deref());
        if limit != 0 {
            tracing::info!(limit, "WINMAC_TRAP_RETURNS: a `delete` whose function is nothing but a trap returns where it would end the title");
        }
        limit
    });
}

fn limit(asked: Option<&str>) -> u32 {
    match asked.and_then(|v| v.trim().parse().ok()) {
        Some(1) => USUAL,
        n => n.unwrap_or(0),
    }
}

/// For the filter for exceptions that nobody handled, ahead of the title's own: whether the thread goes on, behind the call of a
/// function that is nothing but a trap, as `delete` calls.
///
/// # Safety
/// `info` comes from the system, for an exception being dispatched on this thread.
pub(crate) unsafe fn go_on(info: *const EXCEPTION_POINTERS) -> bool {
    let limit = LIMIT.get().copied().unwrap_or(0);
    // SAFETY: the system passes valid exception pointers.
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    let trap = record.ExceptionCode == EXCEPTION_ILLEGAL_INSTRUCTION
        && record.ExceptionAddress as u64 == context.Rip
        && record.ExceptionFlags & EXCEPTION_NONCONTINUABLE == 0;
    if limit == 0 || !trap {
        return false;
    }
    let at = locate(context.Rip as usize);
    let found = match traps::of(context) {
        None => return false,
        Some(Err(why)) => {
            tracing::warn!(at, why, "a trap of the title's ends it: not one that WINMAC_TRAP_RETURNS returns from");
            return false;
        }
        Some(Ok(found)) if !found.delete => {
            tracing::warn!(
                at,
                back_to = locate(found.back as usize),
                rdx = format_args!("{:#x}", context.Rdx),
                "a trap of the title's ends it: it was not called as `delete` calls, and WINMAC_TRAP_RETURNS returns from no other call"
            );
            return false;
        }
        Some(Ok(found)) => found,
    };
    let Ok(before) = TIMES.fetch_update(Relaxed, Relaxed, |n| (n < limit).then_some(n + 1)) else {
        tracing::warn!(at, limit, "a trap of the title's ends it: WINMAC_TRAP_RETURNS has returned from as many as it may");
        return false;
    };
    let back = found.back as usize;
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), back));
    tracing::warn!(
        n = before + 1,
        limit,
        at,
        back_to = locate(back),
        rax = format_args!("{:#x}", context.Rax),
        rcx = format_args!("{:#x}", context.Rcx),
        rdx = format_args!("{:#x}", context.Rdx),
        r8 = format_args!("{:#x}", context.R8),
        r9 = format_args!("{:#x}", context.R9),
        object_table = traps::table_text(&found).as_deref(),
        // SAFETY: a plain query.
        thread = unsafe { GetCurrentThreadId() },
        "the title called a function that is nothing but a trap, as `delete` calls; the call returns 0 and the title goes on (WINMAC_TRAP_RETURNS)"
    );
    context.Rip = found.back;
    context.Rsp += 8;
    context.Rax = 0;
    context.Anonymous.Anonymous.Xmm0 = M128A { Low: 0, High: 0 };
    crate::crash::fault_is_over();
    true
}

/// For a crash report: how often the title went on like this before.
pub(crate) fn so_far() -> Option<String> {
    let n = TIMES.load(Relaxed);
    let last = LAST.try_lock().ok().and_then(|last| *last);
    let last = last.map_or(String::new(), |(when, back)| format!(", the last {:.1} s ago, back to {}", when.elapsed().as_secs_f32(), locate(back)));
    (n != 0).then(|| format!("before this, WINMAC_TRAP_RETURNS returned from {n} calls of functions that are nothing but a trap{last}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_says_how_often() {
        for (asked, times) in [(None, 0), (Some(""), 0), (Some("0"), 0), (Some("1"), 32), (Some(" 1 "), 32), (Some("2"), 2), (Some("100"), 100)] {
            assert_eq!(limit(asked), times, "{asked:?}");
        }
        assert_eq!(limit(Some("on")), 0);
        assert_eq!(limit(Some("-1")), 0);
    }
}
