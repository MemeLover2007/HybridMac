// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: what a crash report says behind the registers and the frames: which thread it is and when, what kind of stop a
//! breakpoint is, what lies at the addresses in the registers and happened there lately, and how things stand in the layers
//! above ([`Witness`]).
//!
//! All of it is found out once the title has faulted; a run without a fault pays nothing. It names addresses, sizes, times and
//! states, never what is in the title's memory.

use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{EXCEPTION_BREAKPOINT, EXCEPTION_ILLEGAL_INSTRUCTION, EXCEPTION_STACK_OVERFLOW};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_IMAGE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
};
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, GetCurrentThreadStackLimits};

use crate::crash::{CODE_END, locate, memory_at, title_image_with, zeroes_a_register};
use crate::stacks::{name_of, start_of};

/// What a layer above the loader knows when the title has faulted.
///
/// Both are asked in the exception handler, on the thread that faulted, while the others go on or stand anywhere: they must wait
/// for no lock (`try_lock`) and tell no contents of the title's memory.
#[derive(Clone, Copy)]
pub struct Witness {
    /// Of the memory at an address, in a few words.
    pub at: fn(usize) -> Option<String>,
    /// How things stand, a line each.
    pub state: fn() -> Vec<String>,
}

static WITNESSES: [OnceLock<Witness>; 4] = [const { OnceLock::new() }; 4];

/// Has `witness` asked in every crash report from now on.
pub fn call_witness(witness: Witness) {
    let _ = WITNESSES.iter().find(|place| place.set(witness).is_ok());
}

/// The time of day, as the log's other lines have it.
fn time_of_day() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) % 86_400_000;
    let (s, ms) = (ms / 1000, ms % 1000);
    format!("{:02}:{:02}:{:02}.{ms:03}Z", s / 3600, s / 60 % 60, s % 60)
}

/// Says the rest of the report on the fault of this thread, line by line. `caller` is where the function that faulted returns
/// to, `last_error` the thread's last error when it faulted.
#[inline(never)]
pub(crate) fn say(record: &EXCEPTION_RECORD, context: &CONTEXT, caller: Option<usize>, last_error: u32, line: &mut dyn FnMut(String)) {
    // SAFETY: the pseudo handle of this thread, and its number.
    let (thread, id) = unsafe { (GetCurrentThread(), GetCurrentThreadId()) };
    line(format!(
        "  thread {id} \"{}\", start {}, last error {last_error}, {}",
        name_of(thread),
        locate(start_of(thread)),
        time_of_day()
    ));
    if record.ExceptionCode == EXCEPTION_STACK_OVERFLOW {
        return; // there is hardly any stack left
    }
    if record.ExceptionCode == EXCEPTION_BREAKPOINT
        && let Some(stop) = stop(title_code(record.ExceptionAddress as usize, 4), caller.and_then(|c| title_code(c, 3)))
    {
        line(format!("  the breakpoint: {stop}"));
    }
    if record.ExceptionCode == EXCEPTION_ILLEGAL_INSTRUCTION
        && let Some(trap) = crate::traps::told(context)
    {
        line(format!("  the trap: {trap}"));
    }
    let mut stack = (0, 0);
    // SAFETY: writes the current thread's stack bounds.
    unsafe { GetCurrentThreadStackLimits(&mut stack.0, &mut stack.1) };
    let mut images = Vec::new();
    for (address, names) in addresses(context, stack.0..stack.1) {
        match lies(address) {
            Lies::Image => images.push(format!("{names} {}", locate(address))),
            Lies::Nowhere if address >> 32 == 0 => {} // a number
            place => {
                let place = match place {
                    Lies::In(text) => text,
                    _ => "nothing mapped there".into(),
                };
                let more = crate::recent::known(address);
                let told = WITNESSES.iter().filter_map(OnceLock::get).filter_map(|w| (w.at)(address));
                let text: Vec<String> = std::iter::once(place).chain(more).chain(told).collect();
                line(format!("  {names} {address:#x}: {}", text.join("; ")));
            }
        }
    }
    if !images.is_empty() {
        line(format!("  in images: {}", images.join(", ")));
    }
    line(format!("  {}", crate::recent::refusals()));
    if let Some(before) = crate::trap_returns::so_far() {
        line(format!("  {before}"));
    }
    for text in WITNESSES.iter().filter_map(OnceLock::get).flat_map(|w| (w.state)()) {
        line(format!("  {text}"));
    }
}

/// The `n` bytes at `at`, if they are a title image's code.
pub(crate) fn title_code(at: usize, n: usize) -> Option<&'static [u8]> {
    title_image_with(at, n)?;
    let info = query(at)?;
    let code = matches!(info.Protect, PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY);
    (code && at + n <= info.BaseAddress as usize + info.RegionSize).then(|| {
        // SAFETY: readable bytes of an image that stays mapped while a thread runs in it.
        unsafe { std::slice::from_raw_parts(at as *const u8, n) }
    })
}

/// Whether the `n` bytes at `at` can be read. They may lie in several regions one behind the other.
pub(crate) fn readable(at: usize, n: usize) -> bool {
    let Some(end) = at.checked_add(n) else { return false };
    let mut next = at;
    while next < end {
        let open = |info: &MEMORY_BASIC_INFORMATION| info.State == MEM_COMMIT && info.Protect & (PAGE_GUARD | PAGE_NOACCESS | PAGE_EXECUTE) == 0;
        let Some(info) = query(next).filter(open) else { return false };
        next = info.BaseAddress as usize + info.RegionSize;
    }
    true
}

/// Whether `at` is in a module's image: its code, its constants, or data it has from the start.
pub(crate) fn in_image(at: usize) -> bool {
    query(at).is_some_and(|info| info.Type == MEM_IMAGE)
}

/// What kind of stop a breakpoint in the title's code is, by the code behind it and, where the function does nothing but stop,
/// behind its call (`caller`). A pool without a free element stops and then goes on to return nothing: `xor r, r` comes next
/// (`WINMAC_STEP_OVER=pool`). Only this shape is told, no code.
fn stop(code: Option<&[u8]>, caller: Option<&[u8]>) -> Option<&'static str> {
    const RET: u8 = 0xc3;
    let [0xcc, behind @ ..] = code? else { return None };
    Some(if zeroes_a_register(behind) {
        "the code behind it goes on with nothing, as a pool without a free element does (WINMAC_STEP_OVER=pool)"
    } else if behind.first() != Some(&RET) {
        "the code behind it is not that of a pool without a free element"
    } else if caller.is_some_and(zeroes_a_register) {
        "its function only stops, and the caller goes on with nothing, as a pool without a free element does"
    } else {
        "its function only stops, and the caller is not that of a pool without a free element"
    })
}

/// The registers that may hold an address, those of one value together, in the order the report has them. Not the ones into the
/// thread's own `stack`.
fn addresses(c: &CONTEXT, stack: std::ops::Range<usize>) -> Vec<(usize, String)> {
    let registers = [
        ("rax", c.Rax), ("rbx", c.Rbx), ("rcx", c.Rcx), ("rdx", c.Rdx), ("rsi", c.Rsi), ("rdi", c.Rdi), ("rbp", c.Rbp),
        ("r8", c.R8), ("r9", c.R9), ("r10", c.R10), ("r11", c.R11), ("r12", c.R12), ("r13", c.R13), ("r14", c.R14), ("r15", c.R15),
    ];
    let mut found: Vec<(usize, String)> = Vec::new();
    for (name, value) in registers {
        let address = value as usize;
        if !(0x1_0000..CODE_END).contains(&value) || stack.contains(&address) {
            continue;
        }
        match found.iter_mut().find(|(a, _)| *a == address) {
            Some((_, names)) => {
                names.push(' ');
                names.push_str(name);
            }
            None => found.push((address, name.into())),
        }
    }
    found
}

/// Where an address lies.
enum Lies {
    Nowhere,
    /// In a module's image: [`locate`] says where.
    Image,
    /// In other memory: its state, its place in the allocation, and how far it goes on like this.
    In(String),
}

fn query(address: usize) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: reads the address space's bookkeeping, not what is at `address`.
    let n = unsafe { VirtualQuery(address as *const _, &mut info, size_of_val(&info)) };
    (n != 0 && info.State != MEM_FREE).then_some(info)
}

fn lies(address: usize) -> Lies {
    let Some(info) = query(address) else { return Lies::Nowhere };
    if info.Type == MEM_IMAGE {
        return Lies::Image;
    }
    let base = info.AllocationBase as usize;
    let end = info.BaseAddress as usize + info.RegionSize;
    let behind = match query(end) {
        Some(next) if next.AllocationBase as usize != base => "another allocation",
        Some(next) if next.State == MEM_RESERVE => "reserved",
        Some(_) => "other protection",
        None => "nothing",
    };
    Lies::In(format!("{}, {:#x} into the allocation at {base:#x}, {:#x} before {behind}", memory_at(address), address - base, end - address))
}

#[cfg(all(test, any(target_arch = "x86_64", target_arch = "arm64ec")))]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{MEM_RELEASE, PAGE_READWRITE, VirtualAlloc, VirtualFree};

    #[test]
    fn a_full_pool_is_told_by_what_follows_the_stop() {
        const NOTHING: &[u8] = &[0x33, 0xc0, 0x48]; // xor eax, eax
        const OTHER: &[u8] = &[0x48, 0x8b, 0xc8];
        let pool = |code: &[u8], caller: Option<&[u8]>| stop(Some(code), caller).map(|s| s.contains("nothing, as a pool"));
        assert_eq!(pool(&[0xcc, 0x31, 0xc0, 0xc3], None), Some(true));
        assert_eq!(pool(&[0xcc, 0x45, 0x33, 0xc0], Some(OTHER)), Some(true));
        assert_eq!(pool(&[0xcc, 0xc3, 0xcc, 0xcc], Some(NOTHING)), Some(true));
        assert_eq!(pool(&[0xcc, 0xc3, 0xcc, 0xcc], Some(OTHER)), Some(false));
        assert_eq!(pool(&[0xcc, 0xc3, 0xcc, 0xcc], None), Some(false));
        assert_eq!(pool(&[0xcc, 0x48, 0x8b, 0xc8], Some(NOTHING)), Some(false), "it goes on in the same function");
        assert_eq!(pool(&[0x90, 0x31, 0xc0, 0xc3], None), None, "no breakpoint there: it was raised");
        assert_eq!(stop(None, None), None, "not in a title image");
    }

    #[test]
    fn registers_of_one_value_are_told_once_and_numbers_not_at_all() {
        const STACK: u64 = 0x50_0000_0000;
        let mut c = CONTEXT { Rax: 12, Rcx: 0x4000_1230, R9: 0xffff_ffff_0000_0000, ..Default::default() };
        (c.Rdx, c.Rsi, c.R10) = (0x12_3456_7890, 0x12_3456_7890, 0x12_3456_7000);
        (c.Rsp, c.Rbp, c.R14) = (STACK + 0x8000, STACK + 0x8100, STACK + 0x8040);
        let told = addresses(&c, STACK as usize..STACK as usize + 0x1_0000);
        let told: Vec<(usize, &str)> = told.iter().map(|(a, n)| (*a, n.as_str())).collect();
        assert_eq!(told, [(0x4000_1230, "rcx"), (0x12_3456_7890, "rdx rsi"), (0x12_3456_7000, "r10")]);
    }

    #[test]
    fn an_address_is_told_with_its_allocation_and_what_ends_it() {
        // SAFETY: a fresh reservation, its first two pages committed; released below.
        unsafe {
            let base = VirtualAlloc(std::ptr::null(), 0x1_0000, MEM_RESERVE, PAGE_NOACCESS);
            assert!(!VirtualAlloc(base, 0x2000, MEM_COMMIT, PAGE_READWRITE).is_null());
            let base = base as usize;
            let Lies::In(text) = lies(base + 0x1230) else { panic!() };
            assert_eq!(text, format!("read-write, 0x1230 into the allocation at {base:#x}, 0xdd0 before reserved"));
            let Lies::In(text) = lies(base + 0x3000) else { panic!() };
            assert!(text.starts_with("reserved, never committed, 0x3000 into") && text.contains(", 0xd000 before "), "{text}");
            VirtualFree(base as *mut _, 0, MEM_RELEASE);
        }
        assert!(matches!(lies(stop as *const () as usize), Lies::Image));
        assert!(matches!(lies(0x10), Lies::Nowhere));
    }
}
