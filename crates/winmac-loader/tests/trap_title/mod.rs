// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: a title of our own whose code runs into traps, for the tests of what an `ud2` is (`traps.rs`).
//!
//! A copy of the test program stands for the title: the loader prepares it and maps it as it maps a title, with its unwind data
//! and its imports. What runs in the copy is the x86-64 code below and nothing else.
#![allow(dead_code)]

use std::ffi::CString;
use std::path::Path;
use std::process::{Command, Output};

use winmac_loader::{ImportResolver, Provenance, Resolution, UnimplementedPolicy, prepare};
use winmac_pe::ImportSymbol;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryA};

std::arch::global_asm!(
    r#"
    .macro trap_fn name
    .globl \name
    .def \name; .scl 2; .type 32; .endef
    .p2align 4, 0xcc
\name:
    .endm

    # A function with room for the ones it calls, and its end.
    .macro trap_frame name
    trap_fn \name
    .seh_proc \name
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    .endm
    .macro trap_end
    add rsp, 0x28
    ret
    .seh_endproc
    .endm

    .text
    trap_fn trap_five
    mov eax, 5
    ret

    # Nothing but a trap.
    trap_fn trap_only
    ud2

    # The same with unwind data of its own.
    trap_fn trap_told
    .seh_proc trap_told
    .seh_endprologue
    ud2
    .seh_endproc

    # Calls: a function in rax; place 1 of the table that the object in rcx has; the same with a check of every pointer; the
    # same by a function that ends in the call.
    trap_frame trap_by_rax
    call rax
    trap_end

    trap_frame trap_by_table
    mov rax, qword ptr [rcx]
    call qword ptr [rax + 8]
    trap_end

    trap_frame trap_by_check
    mov rax, qword ptr [rcx]
    mov rax, qword ptr [rax + 8]
    call qword ptr [rip + trap_check]
    trap_end
    trap_fn trap_jump
    jmp rax

    trap_frame trap_by_tail
    call trap_tail
    trap_end
    trap_fn trap_tail
    mov rax, qword ptr [rcx]
    jmp qword ptr [rax + 8]

    # Calls the function in rdx, with 1 there as `delete` does, and with the modes for numbers at rcx (mxcsr, and the x87's word),
    # and puts those it finds afterwards behind them.
    trap_frame trap_by_modes
    mov qword ptr [rsp + 0x30], rcx
    stmxcsr dword ptr [rsp + 0x20]
    fnstcw word ptr [rsp + 0x24]
    ldmxcsr dword ptr [rcx]
    fldcw word ptr [rcx + 4]
    mov rax, rdx
    mov edx, 1
    call rax
    mov rcx, qword ptr [rsp + 0x30]
    stmxcsr dword ptr [rcx + 8]
    fnstcw word ptr [rcx + 12]
    ldmxcsr dword ptr [rsp + 0x20]
    fldcw word ptr [rsp + 0x24]
    trap_end

    # Calls the function in rdx as a check calls its handler: with a text, and with a 1.
    trap_frame trap_by_text
    mov rax, rdx
    lea rcx, [rip + trap_text]
    mov edx, 1
    call rax
    trap_end

    # A call that names the trap.
    trap_frame trap_by_name
    call trap_only
    trap_end

    # A trap inside a function with a frame, in a place like that of a function, and a jump through rax to it.
    trap_frame trap_inside
    lea rax, [rip + .Ltrap_inside]
    jmp rax
    .p2align 4, 0xcc
.Ltrap_inside:
    ud2
    .p2align 4, 0xcc
    .seh_endproc

    # The same in a part of a function that has unwind data of its own.
    trap_frame trap_in_part
    lea rax, [rip + .Ltrap_part]
    jmp rax
    .p2align 4, 0xcc
    .seh_startchained
    .seh_endprologue
.Ltrap_part:
    ud2
    .p2align 4, 0xcc
    .seh_endchained
    .seh_endproc

    # The same in one without a frame: the last case of a `switch`, right behind the `ret` of the one before.
    trap_fn trap_case
    lea rax, [rip + .Ltrap_case]
    test ecx, ecx
    jne .Ltrap_fine
    jmp rax
    .p2align 4, 0x90
    .skip 10, 0x90
.Ltrap_fine:
    mov eax, 5
    ret
.Ltrap_case:
    ud2
    trap_frame trap_by_case
    xor ecx, ecx
    lea r10, [rip + trap_case]
    call r10
    trap_end

    # Calls the function in rcx, and answers 77 if it faults.
    trap_fn trap_guarded
    .seh_proc trap_guarded
    .seh_handler __C_specific_handler, @except
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, rcx
.Ltrap_from:
    call rax
    nop
.Ltrap_to:
    add rsp, 0x28
    ret
.Ltrap_caught:
    mov eax, 77
    jmp .Ltrap_to
    .seh_handlerdata
    .long 1
    .long .Ltrap_from@IMGREL, .Ltrap_to@IMGREL, 1, .Ltrap_caught@IMGREL
    .text
    .seh_endproc

    # What only AMD's processors have, or not every other: clwb and clzero of the line in rcx, monitorx, mwaitx, rdpru into the
    # numbers at r8, and with rdx insertq and extrq.
    trap_fn trap_amd
    mov r9, rdx
    mov rax, rcx
    .byte 0x66, 0x0f, 0xae, 0x30
    .byte 0x0f, 0x01, 0xfc
    xor ecx, ecx
    xor edx, edx
    .byte 0x0f, 0x01, 0xfa
    .byte 0x0f, 0x01, 0xfb
    .byte 0x0f, 0x01, 0xfd
    mov qword ptr [r8], rax
    mov qword ptr [r8 + 8], rdx
    movq xmm0, r9
    mov eax, 0xabcd
    movq xmm1, rax
    .byte 0xf2, 0x0f, 0x78, 0xc1, 0x10, 0x10
    .byte 0x66, 0x0f, 0x78, 0xc0, 0x08, 0x14
    movq rax, xmm0
    ret
    .p2align 4, 0xcc

    .section .rdata, "dr"
    .p2align 3
    .globl trap_table
trap_table:
    .quad trap_five, trap_only, trap_five, trap_only, 0
trap_check:
    .quad trap_jump
trap_text:
    .asciz "a place that is too far"
    .text
    "#
);

unsafe extern "C" {
    pub fn trap_five();
    pub fn trap_only();
    pub fn trap_told();
    pub fn trap_by_rax();
    pub fn trap_by_table();
    pub fn trap_by_check();
    pub fn trap_by_tail();
    pub fn trap_by_modes();
    pub fn trap_by_text();
    pub fn trap_by_name();
    pub fn trap_inside();
    pub fn trap_in_part();
    pub fn trap_by_case();
    pub fn trap_guarded();
    pub fn trap_amd();
    pub static trap_table: [usize; 5];
}

/// The host's DLLs, for every import.
struct Host;
impl ImportResolver for Host {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        let ImportSymbol::Name { name, .. } = symbol else { return Resolution::Missing };
        let (dll, name) = (CString::new(dll).unwrap(), CString::new(name.as_str()).unwrap());
        // SAFETY: NUL-terminated names of system DLLs.
        let found = unsafe {
            let module = LoadLibraryA(dll.as_ptr().cast());
            (!module.is_null()).then(|| GetProcAddress(module, name.as_ptr().cast())).flatten()
        };
        found.map_or(Resolution::Missing, |f| Resolution::Found { address: f as *const () as usize, provenance: Provenance::Host })
    }
}

/// How much further the title's code lies than this program's own.
#[derive(Clone, Copy)]
pub struct Title(usize);

impl Title {
    /// Maps the copy; it stays until the program ends.
    pub fn load(dir: &Path) -> Title {
        let mut file = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        // As a DLL: in a title's executable the loader would also change how code finds its thread-locals.
        let header = u32::from_le_bytes(file[0x3c..0x40].try_into().unwrap()) as usize;
        file[header + 23] |= 0x20;
        let image = winmac_loader::load(&prepare(&file).unwrap(), dir).unwrap();
        let bound = image.bind_imports(&Host, UnimplementedPolicy::ReturnZero).unwrap();
        assert!(bound.missing.is_empty(), "{:?}", bound.missing);
        // SAFETY: a plain query for this program's own place.
        let own = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
        Title(image.base().wrapping_sub(own))
    }

    /// Where the title has what is at `own` in this program.
    pub fn at(self, own: usize) -> usize {
        own.wrapping_add(self.0)
    }

    pub fn code(self, function: unsafe extern "C" fn()) -> usize {
        self.at(function as *const () as usize)
    }

    /// Calls the title's `function` with up to three numbers.
    pub fn call(self, function: unsafe extern "C" fn(), a: usize, b: usize, c: usize) -> usize {
        // SAFETY: a function of the code above, which takes no more.
        unsafe { std::mem::transmute::<usize, extern "system" fn(usize, usize, usize) -> usize>(self.code(function))(a, b, c) }
    }

    /// The first word of an object with the title's [`trap_table`].
    pub fn table(self) -> usize {
        self.at((&raw const trap_table) as usize)
    }
}

/// Prints what goes to the log, a line each: `LOG` and the level, then the fields and the message.
pub fn log_to_stderr() {
    use tracing::field::{Field, Visit};
    use tracing::{Event, Metadata, Subscriber, span};
    struct Printer;
    struct Line(String);
    impl Visit for Line {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            self.0.push_str(&format!(" {}={value:?}", field.name()));
        }
    }
    impl Subscriber for Printer {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
            span::Id::from_u64(1)
        }
        fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
        fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
        fn event(&self, event: &Event<'_>) {
            let mut line = Line(format!("LOG {}", event.metadata().level()));
            event.record(&mut line);
            eprintln!("{}", line.0);
        }
        fn enter(&self, _: &span::Id) {}
        fn exit(&self, _: &span::Id) {}
    }
    tracing::subscriber::set_global_default(Printer).unwrap();
}

/// Set for the program that a test starts to run its title in: a folder for the title's copy.
const CHILD: &str = "WINMAC_TEST_TRAPS";

/// In the program that a test has started: its title, with the crash handlers installed and the log on stderr. `None` in the
/// test itself.
pub fn in_child() -> Option<Title> {
    let dir = std::env::var_os(CHILD)?;
    log_to_stderr();
    let title = Title::load(Path::new(&dir));
    winmac_loader::report_crashes();
    Some(title)
}

/// What the program said that runs `test` with `switches`, and how it ended.
pub fn child(test: &str, switches: &[(&str, &str)]) -> (String, Option<i32>) {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", test, "--nocapture"]).env_remove("WINMAC_TRAP_RETURNS").env(CHILD, dir.path()).envs(switches.iter().copied());
    let Output { status, stderr, stdout } = command.output().unwrap();
    (format!("{}{}", String::from_utf8_lossy(&stdout), String::from_utf8_lossy(&stderr)), status.code())
}

/// How a program ends that nobody helps out of a trap.
pub const ENDED: Option<i32> = Some(0xc000_001d_u32 as i32);

/// The title's functions that run into a trap which is no called function by itself, and why it is none.
pub const NO_FUNCTION: [(unsafe extern "C" fn(), &str); 4] = [
    (trap_inside, "it may be the end of a longer function"),
    (trap_in_part, "it may be the end of a longer function"),
    (trap_by_case, "it may be the end of a longer function"),
    (trap_by_name, "it was called by its name, and behind such a call there may be nothing for its return"),
];

/// The log's lines on traps that a call returned from.
pub fn returns(said: &str) -> Vec<&str> {
    said.lines().filter(|l| l.starts_with("LOG WARN") && l.contains("; the call returns 0 and the title goes on")).collect()
}

/// The field `name` in a line of the log, as far as the first blank.
pub fn field<'a>(line: &'a str, name: &str) -> &'a str {
    line.split_once(&format!(" {name}=")).map_or("", |(_, rest)| rest.split(' ').next().unwrap())
}
