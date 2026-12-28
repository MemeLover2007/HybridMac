// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: a title's calls of functions that are nothing but a trap, with and without `WINMAC_TRAP_RETURNS`.
//!
//! Every fault here is a real one: it goes through the handlers, the title's own `__except`, and the filter for what nobody
//! handled. Each test starts this program once more for its title (`trap_title`), because most of these titles end.
#![cfg(all(windows, target_arch = "x86_64"))]

mod bath;
mod trap_title;

use std::sync::Barrier;

use bath::{RAX, RCX, RDX, Regs};
use trap_title::*;
use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_GUARD, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc, VirtualProtect,
};

const ON: (&str, &str) = ("WINMAC_TRAP_RETURNS", "1");

/// The title's functions that call a trap through a pointer, and the trap each gets to.
const WAYS: [(&str, unsafe extern "C" fn(), unsafe extern "C" fn()); 5] = [
    ("by rax", trap_by_rax, trap_only),
    ("by the table", trap_by_table, trap_only),
    ("by a check", trap_by_check, trap_only),
    ("by the last call", trap_by_tail, trap_only),
    ("a trap with unwind data", trap_by_rax, trap_told),
];

/// Calls a trap with every register set from `seed`, and says what is another one afterwards than a call may leave.
fn call_a_trap(title: Title, way: usize, seed: u64) -> Result<(), String> {
    let (name, by, trap) = WAYS[way];
    let object = Box::new([title.table(), seed as usize]);
    let mut regs = Regs::filled(seed);
    regs.gpr[RAX] = title.code(trap) as u64;
    regs.gpr[RCX] = object.as_ptr() as u64;
    regs.gpr[RDX] = 1;
    let mut after = regs;
    // SAFETY: the title's function takes these registers and returns, if the trap does.
    unsafe { after.run(title.code(by)) };
    // Nothing else has run: the registers that a call may change are the same, too.
    let mut expected = regs;
    expected.gpr[RAX] = 0;
    expected.xmm[0] = [0; 2];
    expected.flags = after.flags; // of the caller's `add rsp, 28h`
    if after == expected { Ok(()) } else { Err(format!("{name}, seed {seed}: {after:x?} is not {expected:x?}")) }
}

/// The call returns 0, and everything else is as it was, whichever way the title calls: registers, stack, and the modes for
/// numbers (here: tiny ones are zeros, and all are cut, not rounded).
#[test]
fn a_call_of_a_trap_returns_nothing_and_changes_nothing_else() {
    const MODES: [u32; 2] = [0xffc0, 0x0e7f];
    if let Some(title) = in_child() {
        for way in 0..WAYS.len() {
            println!("\ncame back: {:?}", call_a_trap(title, way, 7 + way as u64));
        }
        let mut modes = Box::new([MODES[0], MODES[1], 0, 0]);
        let answer = title.call(trap_by_modes, modes.as_mut_ptr() as usize, title.code(trap_only), 0);
        println!("\ncame back with {answer} and the modes {:x?}", &modes[2..]);
        return;
    }
    // An ARM64 Wine goes other ways without the second raise.
    for more in [None, Some(("WINMAC_ARM_RERAISE", "0"))] {
        let (said, code) = child("a_call_of_a_trap_returns_nothing_and_changes_nothing_else", &[&[ON], more.as_slice()].concat());
        assert_eq!((code, said.matches("came back: Ok(())").count()), (Some(0), WAYS.len()), "{more:?}\n{said}");
        assert!(said.contains(&format!("came back with 0 and the modes {MODES:x?}")), "{more:?}\n{said}");
        let lines = returns(&said);
        assert_eq!(lines.len(), WAYS.len() + 1, "{said}");
        for (i, line) in lines.iter().enumerate() {
            assert_eq!((field(line, "n"), field(line, "limit")), ((i + 1).to_string().as_str(), "32"), "{line}");
            assert!(field(line, "at").contains(".dll+0x") && field(line, "back_to").contains(".dll+0x"), "{line}");
            // `trap_told` is in no table, and the last call has no object in rcx.
            assert_eq!(field(line, "object_table").contains(".dll+0x"), i < 4, "{line}");
            assert!(i == WAYS.len() || field(line, "rdx") == "0x1", "{line}");
        }
        // Each fault has a report with all its details, and nothing is said of an end.
        assert_eq!(said.matches("  the trap: a function that is nothing but a trap, called through a pointer").count(), lines.len(), "{said}");
        assert!(!said.contains("unhandled exception"), "{said}");
    }
}

/// Threads that run into the same trap in the same moment all come back, each with its own registers, and each is counted once.
#[test]
fn threads_in_the_same_trap_all_come_back() {
    const ROUNDS: [(usize, usize); 2] = [(2, 12), (8, 4)];
    if let Some(title) = in_child() {
        for (threads, rounds) in ROUNDS {
            let together = Barrier::new(threads);
            std::thread::scope(|s| {
                for t in 0..threads {
                    let together = &together;
                    s.spawn(move || {
                        for round in 0..rounds {
                            together.wait();
                            let back = call_a_trap(title, (t + round) % WAYS.len(), (1000 * t + round) as u64);
                            println!("\ncame back: {back:?}");
                        }
                    });
                }
            });
        }
        return;
    }
    let calls: usize = ROUNDS.iter().map(|(threads, rounds)| threads * rounds).sum();
    let (said, code) = child("threads_in_the_same_trap_all_come_back", &[("WINMAC_TRAP_RETURNS", "1000")]);
    assert_eq!((code, said.matches("came back: Ok(())").count()), (Some(0), calls), "{said}");
    let mut counted: Vec<usize> = returns(&said).iter().map(|l| field(l, "n").parse().unwrap()).collect();
    counted.sort_unstable();
    assert_eq!(counted, (1..=calls).collect::<Vec<_>>());
}

/// The run ends at the limit, as it would have without the switch, and the report on that says what was before.
#[test]
fn the_title_ends_at_the_limit() {
    if let Some(title) = in_child() {
        for time in 1..9 {
            println!("\nback for the {time}. time, {:?}", call_a_trap(title, 0, time));
        }
        return;
    }
    let (said, code) = child("the_title_ends_at_the_limit", &[("WINMAC_TRAP_RETURNS", "3")]);
    assert_eq!(code, ENDED, "{said}");
    assert_eq!((said.matches(". time, Ok(())").count(), returns(&said).len()), (3, 3), "{said}");
    assert_eq!(said.matches("WINMAC_TRAP_RETURNS has returned from as many as it may").count(), 1, "{said}");
    assert_eq!(said.matches("unhandled exception 0xc000001d").count(), 1, "{said}");
    assert!(said.contains("before this, WINMAC_TRAP_RETURNS returned from 3 calls of functions that are nothing but a trap, the last "), "{said}");
}

/// Traps that are no called function by themselves end the title, whatever the switch says.
#[test]
fn a_trap_inside_a_function_ends_the_title() {
    const WHICH: &str = "WINMAC_TEST_TRAP_IN";
    if let Some(title) = in_child() {
        let which: usize = std::env::var(WHICH).unwrap().parse().unwrap();
        println!("\nand on: {}", title.call(NO_FUNCTION[which].0, 0, 0, 0));
        return;
    }
    for (i, (_, why)) in NO_FUNCTION.iter().enumerate() {
        let (said, code) = child("a_trap_inside_a_function_ends_the_title", &[ON, (WHICH, &i.to_string())]);
        assert_eq!(code, ENDED, "{i}: {said}");
        assert!(!said.contains("and on: ") && returns(&said).is_empty(), "{i}: {said}");
        let warnings: Vec<&str> = said.lines().filter(|l| l.starts_with("LOG WARN")).collect();
        assert!(matches!(warnings[..], [w] if w.contains("not one that WINMAC_TRAP_RETURNS returns from") && w.contains(why)), "{i}: {said}");
        assert_eq!(said.matches("unhandled exception 0xc000001d").count(), 1, "{i}: {said}");
    }
}

/// So does a call of the same trap that is not the one of `delete`: what comes behind it may count on what the function does.
#[test]
fn another_call_than_deletes_ends_the_title() {
    const RDX_IS: &str = "WINMAC_TEST_TRAP_RDX";
    if let Some(title) = in_child() {
        let object = [title.table()];
        println!("\nand on: {}", title.call(trap_by_table, object.as_ptr() as usize, std::env::var(RDX_IS).unwrap().parse().unwrap(), 0));
        return;
    }
    // 0 only destroys the object, and its memory is the caller's to give back.
    for (rdx, goes_on) in [("0", false), ("1", true), ("5", false)] {
        let (said, code) = child("another_call_than_deletes_ends_the_title", &[ON, (RDX_IS, rdx)]);
        assert_eq!((code, said.contains("and on: 0"), returns(&said).len()), (if goes_on { Some(0) } else { ENDED }, goes_on, usize::from(goes_on)), "{rdx}: {said}");
        assert_eq!(said.matches("it was not called as `delete` calls, and WINMAC_TRAP_RETURNS returns from no other call").count(), usize::from(!goes_on), "{rdx}: {said}");
    }
}

/// And one with a 1 as `delete` has it, but with a text of the title's or something on the caller's stack, not with an object: so a
/// check calls its handler, and behind that comes what it was to prevent.
#[test]
fn a_call_without_an_object_ends_the_title() {
    const WITH: &str = "WINMAC_TEST_TRAP_WITH";
    if let Some(title) = in_child() {
        let mut modes = [0x1f80u32, 0x027f, 0, 0];
        let by = if std::env::var(WITH).unwrap() == "text" { trap_by_text } else { trap_by_modes };
        println!("\nand on: {}", title.call(by, modes.as_mut_ptr() as usize, title.code(trap_only), 0));
        return;
    }
    for with in ["text", "stack"] {
        let (said, code) = child("a_call_without_an_object_ends_the_title", &[ON, (WITH, with)]);
        assert_eq!((code, said.contains("and on"), returns(&said).len()), (ENDED, false, 0), "{with}: {said}");
        assert_eq!(said.matches("it was not called as `delete` calls, and WINMAC_TRAP_RETURNS returns from no other call").count(), 1, "{with}: {said}");
    }
}

/// Nor does one with a text on the heap, an address in the middle of something or memory that nobody may read. Our own look at what is
/// there must not fault either: then the report would name a place of ours and not the title's.
#[test]
fn a_call_with_something_else_ends_the_title() {
    const WITH: &str = "WINMAC_TEST_TRAP_WITH";
    if let Some(title) = in_child() {
        let page = |protection| {
            // SAFETY: two fresh pages of nobody else's, never given back; the second one stays without access.
            let page = unsafe { VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
            assert!(!page.is_null());
            // SAFETY: as above.
            assert_ne!(unsafe { VirtualProtect(page, 0x1000, protection, &mut 0) }, 0);
            page as u64
        };
        let text = Box::new(*b"This is not so, and it is long enough");
        let object = Box::new([title.table() as u64, 1]);
        let with = std::env::var(WITH).unwrap();
        let mut regs = Regs::filled(3);
        regs.gpr[RAX] = title.code(trap_only) as u64;
        regs.gpr[RDX] = 1;
        regs.gpr[RCX] = match &with[..] {
            "a text" => (text.as_ptr() as u64).next_multiple_of(8),
            "a crooked address" => object.as_ptr() as u64 + 1,
            "a number" => 0x1_2345,
            "nothing" => 0,
            "a locked page" => page(PAGE_NOACCESS),
            "a guard page" => page(PAGE_READWRITE | PAGE_GUARD),
            "a page's end" => page(PAGE_READWRITE) + 0xffc,
            "an object" => object.as_ptr() as u64,
            _ => unreachable!(),
        };
        // SAFETY: the title's function takes these registers; it returns only for the object.
        unsafe { regs.run(title.code(trap_by_rax)) };
        println!("\nand on: {}", regs.gpr[RAX]);
        return;
    }
    for with in ["a text", "a crooked address", "a number", "nothing", "a locked page", "a guard page", "a page's end"] {
        let (said, code) = child("a_call_with_something_else_ends_the_title", &[ON, (WITH, with)]);
        assert_eq!((code, said.contains("and on"), returns(&said).len()), (ENDED, false, 0), "{with}: {said}");
        assert_eq!(said.matches("it was not called as `delete` calls, and WINMAC_TRAP_RETURNS returns from no other call").count(), 1, "{with}: {said}");
        assert_eq!(said.matches("unhandled exception 0xc000001d").count(), 1, "{with}: {said}");
    }
    let (said, code) = child("a_call_with_something_else_ends_the_title", &[ON, (WITH, "an object")]);
    assert_eq!((code, said.contains("and on: 0"), returns(&said).len()), (Some(0), true, 1), "{said}");
}

/// What the title's thread last had as an error is still that behind the call, although a report was written in between.
#[test]
fn the_threads_last_error_stays() {
    if let Some(title) = in_child() {
        let object = [title.table()];
        // SAFETY: plain calls, and the title's function returns.
        let after = unsafe {
            SetLastError(5);
            title.call(trap_by_table, object.as_ptr() as usize, 1, 0);
            GetLastError()
        };
        println!("\nthe last error: {after}");
        return;
    }
    let (said, code) = child("the_threads_last_error_stays", &[ON]);
    assert_eq!((code, said.contains("the last error: 5"), returns(&said).len()), (Some(0), true, 1), "{said}");
}

/// Without the switch every trap ends the title.
#[test]
fn without_the_switch_the_title_ends() {
    if let Some(title) = in_child() {
        println!("\ncame back: {:?}", call_a_trap(title, 0, 1));
        return;
    }
    for switch in [&[][..], &[("WINMAC_TRAP_RETURNS", "0")]] {
        let (said, code) = child("without_the_switch_the_title_ends", switch);
        assert_eq!(code, ENDED, "{said}");
        assert!(!said.contains("came back") && !said.contains("LOG WARN"), "{said}");
    }
}

/// What the title catches itself stays the title's.
#[test]
fn a_title_that_catches_the_trap_gets_it() {
    if let Some(title) = in_child() {
        println!("\nthe title says {}", title.call(trap_guarded, title.code(trap_only), 0, 0));
        println!("\nthe title says {}", title.call(trap_guarded, title.code(trap_five), 0, 0));
        return;
    }
    let (said, code) = child("a_title_that_catches_the_trap_gets_it", &[ON]);
    assert_eq!((code, said.matches("the title says 77").count(), said.matches("the title says 5\n").count()), (Some(0), 1, 1), "{said}");
    assert!(returns(&said).is_empty() && !said.contains("LOG WARN"), "{said}");
}

/// Instructions that only AMD's processors have are done as before, not taken for traps.
#[test]
fn instructions_of_amds_processors_run_as_before() {
    if let Some(title) = in_child() {
        #[repr(align(64))]
        struct Lines([u8; 128]);
        for _ in 0..3 {
            let (mut lines, mut counter) = (Lines([0xff; 128]), [0u64; 2]);
            let at = lines.0.as_mut_ptr() as usize + 5;
            let bits = title.call(trap_amd, at, 0x2222_3333_4444, counter.as_mut_ptr() as usize);
            let cleared = lines.0[..64].iter().all(|&b| b == 0) && lines.0[64..].iter().all(|&b| b == 0xff);
            println!("\nbits {bits:#x}, cleared {cleared}, counted {}", counter[1] << 32 | counter[0] != 0);
        }
        return;
    }
    // Done each time, or put into the code as instructions that every processor has.
    for rewrite in ["0", "1"] {
        let (said, code) = child("instructions_of_amds_processors_run_as_before", &[ON, ("WINMAC_REWRITE_TRAPS", rewrite)]);
        assert_eq!((code, said.matches("bits 0xbc, cleared true, counted true").count()), (Some(0), 3), "{rewrite}: {said}");
        assert!(!said.contains("LOG WARN") && !said.contains("exception 0x"), "{rewrite}: {said}");
    }
}
