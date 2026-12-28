// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: what the crash report says of an `ud2` in a title's code: a called function that is nothing but a trap, or none.
//!
//! Every fault here is a real one, in a title of our own (`trap_title`) that ends by it, in a program of its own.
#![cfg(all(windows, target_arch = "x86_64"))]

mod trap_title;

use trap_title::*;

const WHICH: &str = "WINMAC_TEST_TRAP_IN";
const NOTHING_BUT: &str = "a function that is nothing but a trap, called through a pointer, as `delete` calls (WINMAC_TRAP_RETURNS)";

/// Runs the title's function `test` picks, and gives the report's line on the trap.
fn told(test: &str, which: usize) -> String {
    let (said, code) = child(test, &[(WHICH, &which.to_string())]);
    assert_eq!(code, ENDED, "{which}: {said}");
    assert_eq!(said.matches("unhandled exception 0xc000001d").count(), 1, "{which}: {said}");
    let lines: Vec<&str> = said.lines().filter_map(|l| l.strip_prefix("  the trap: ")).collect();
    assert_eq!(lines.len(), 1, "{which}: {said}");
    lines[0].to_string()
}

fn picked() -> usize {
    std::env::var(WHICH).unwrap().parse().unwrap()
}

#[test]
fn a_called_function_that_is_nothing_but_a_trap_is_told() {
    const WAYS: [unsafe extern "C" fn(); 3] = [trap_by_table, trap_by_check, trap_by_tail];
    if let Some(title) = in_child() {
        let object = [title.table()];
        title.call(WAYS[picked()], object.as_ptr() as usize, 1, 0);
        return;
    }
    for which in 0..WAYS.len() {
        let line = told("a_called_function_that_is_nothing_but_a_trap_is_told", which);
        assert!(line.starts_with(&format!("{NOTHING_BUT}; the object in rcx has it in its table, ")), "{which}: {line}");
        assert!(line.contains(".dll+0x") && line.ends_with(" at 1 3"), "{which}: {line}");
    }
}

/// Through a pointer that is in no table, to a trap with unwind data of its own.
#[test]
fn so_is_one_that_is_in_no_table() {
    if let Some(title) = in_child() {
        let mut modes = Box::new([0x1f80u32, 0x027f, 0, 0]);
        title.call(trap_by_modes, modes.as_mut_ptr() as usize, title.code(trap_told), 0);
        return;
    }
    assert_eq!(told("so_is_one_that_is_in_no_table", 0), NOTHING_BUT);
}

/// The same trap, but the object is only to be destroyed: 0 in rdx.
#[test]
fn another_call_than_deletes_is_told_apart() {
    if let Some(title) = in_child() {
        let object = [title.table()];
        title.call(trap_by_table, object.as_ptr() as usize, 0, 0);
        return;
    }
    let line = told("another_call_than_deletes_is_told_apart", 0);
    assert!(line.starts_with("a function that is nothing but a trap, called through a pointer, not as `delete` calls; the object in rcx has it"), "{line}");
}

#[test]
fn a_trap_inside_a_function_is_told_with_the_reason() {
    if let Some(title) = in_child() {
        title.call(NO_FUNCTION[picked()].0, 0, 0, 0);
        return;
    }
    for (which, (_, why)) in NO_FUNCTION.iter().enumerate() {
        let line = told("a_trap_inside_a_function_is_told_with_the_reason", which);
        assert_eq!(line, format!("no called function that is nothing but a trap: {why}"), "{which}");
    }
}
