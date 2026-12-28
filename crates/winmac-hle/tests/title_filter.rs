// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: a title's own filter for exceptions that nobody handled is asked only where the title does not go on
//! (`WINMAC_TRAP_RETURNS`).
//!
//! The title sets it as titles do, through its import `SetUnhandledExceptionFilter`, and it ends the process, as theirs do.
#![cfg(all(windows, target_arch = "x86_64"))]

#[path = "../../winmac-loader/tests/trap_title/mod.rs"]
mod trap_title;

use trap_title::*;
use winmac_hle::HleResolver;
use winmac_loader::{ImportResolver, Resolution};
use winmac_pe::ImportSymbol;

/// How the title's filter ends the process.
const BY_TITLE: i32 = 99;

extern "system" fn the_titles(_: *const core::ffi::c_void) -> i32 {
    println!("\nthe title's own filter");
    std::process::exit(BY_TITLE)
}

#[test]
fn the_titles_filter_is_asked_where_it_ends() {
    if let Some(title) = in_child() {
        let symbol = ImportSymbol::Name { hint: 0, name: "SetUnhandledExceptionFilter".into() };
        let Resolution::Found { address, .. } = HleResolver::default().resolve("kernel32.dll", &symbol) else { panic!("no such import") };
        // SAFETY: the import's own form.
        let set: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(address) };
        assert_eq!(set(the_titles as *const () as usize), 0);
        assert_eq!(set(the_titles as *const () as usize), the_titles as *const () as usize, "the title gets its own back");
        let object = [title.table()];
        for time in 1..5 {
            println!("\nback for the {time}. time with {}", title.call(trap_by_table, object.as_ptr() as usize, 1, 0));
        }
        return;
    }
    for (switch, times) in [(None, 0), (Some("0"), 0), (Some("2"), 2), (Some("4"), 4)] {
        let switches: Vec<_> = switch.map(|s| ("WINMAC_TRAP_RETURNS", s)).into_iter().collect();
        let (said, code) = child("the_titles_filter_is_asked_where_it_ends", &switches);
        let ends = times < 4;
        assert_eq!(code, Some(if ends { BY_TITLE } else { 0 }), "{switch:?}: {said}");
        assert_eq!((said.matches(". time with 0\n").count(), returns(&said).len()), (times, times), "{switch:?}: {said}");
        assert_eq!(said.matches("the title's own filter").count(), usize::from(ends), "{switch:?}: {said}");
        assert_eq!(said.matches("unhandled exception 0xc000001d").count(), usize::from(ends), "{switch:?}: {said}");
    }
}
