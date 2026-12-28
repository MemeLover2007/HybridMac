// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: what an `ud2` in the title's code is: a function that is nothing but a trap, and was called, or a trap inside a function.
//!
//! In the place of a function that must never be called a build can have a trap: `ud2`, and padding up to the next function. A
//! title gets there through a pointer, for example through the table of an object that another thread is taking apart. A trap
//! inside a function is something else, such as an assertion or a case that cannot be. The bytes alone do not tell one from the
//! other, because a small function may end in the same ones. [`look`] says what has to be so.

use std::ops::Range;

use iced_x86::{Decoder, DecoderOptions, FlowControl, Instruction, OpKind, Register};

const UD2: [u8; 2] = [0x0f, 0x0b];
/// `int3`, which fills the room between two functions.
const PADDING: u8 = 0xcc;
/// Functions begin at multiples of it.
const STEP: usize = 16;
/// How far a table of functions is looked through.
const LONGEST_TABLE: u64 = 128;
/// What `delete` hands the function behind the object: it is to give the object's memory back, too.
const GIVE_BACK: u64 = 1;
/// Registers, as instructions number them.
const RAX: usize = 0;
const RCX: usize = 1;
const RDX: usize = 2;
const RSP: usize = 4;

/// A thread that has stopped: its general registers as instructions number them, where it is, and its stack.
pub(crate) struct Thread {
    pub(crate) registers: [u64; 16],
    pub(crate) at: u64,
    pub(crate) stack: Range<u64>,
}

/// What [`look`] asks of the process.
pub(crate) trait Memory {
    /// The `n` bytes at `at`, if they are code of a title image.
    fn code(&self, at: u64, n: usize) -> Option<&[u8]>;
    /// The word at `at`, if it can be read.
    fn word(&self, at: u64) -> Option<u64>;
    /// Whether `at` is in an image: code, constants, or data that is there from the start.
    fn image(&self, at: u64) -> bool;
    /// Where the function begins that the image's unwind data has for `at`. Functions without a frame have none.
    fn function(&self, at: u64) -> Option<u64>;
}

/// A call that has come to a function that is nothing but a trap.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Found {
    /// Where the call returns to.
    pub(crate) back: u64,
    /// The table of functions the object in rcx has, and the places the trap has there, if it has any.
    pub(crate) table: Option<(u64, Vec<u64>)>,
    /// Whether the call is the one of `delete`: an object in rcx, and 1 in rdx.
    pub(crate) delete: bool,
}

/// What `thread` has stopped at: a called function that is nothing but a trap, or why it is none. `None` if it is no `ud2` of the
/// title's at all.
///
/// All of this has to be so, and any doubt is a no:
/// - The trap has the place of a function to itself, from one multiple of 16 to the next.
/// - A function begins there. Unwind data says so, or padding or the end of another function comes before it, or a table of
///   functions names it.
/// - The stack is as a call leaves it, and the address on top is in the title's code, right behind a call. The code there is no
///   trap, which is what a compiler puts behind a call that it knows not to come back.
/// - The call went through a pointer. Behind one that names the function there may be nothing for its return: whoever compiled it
///   could see that there is none.
pub(crate) fn look(thread: &Thread, memory: &dyn Memory) -> Option<Result<Found, &'static str>> {
    (memory.code(thread.at, UD2.len())? == UD2).then(|| found(thread, memory))
}

fn found(thread: &Thread, memory: &dyn Memory) -> Result<Found, &'static str> {
    let at = thread.at;
    let alone = |code: &[u8]| code[UD2.len()..].iter().all(|&b| b == PADDING);
    if !at.is_multiple_of(STEP as u64) || !memory.code(at, STEP).is_some_and(alone) {
        return Err("it does not have the place of a function to itself");
    }
    let table = table(thread, memory);
    let begins = match memory.function(at) {
        Some(begin) => begin == at,
        // The unwind data of the byte before is that of a function which ends there.
        None => table.is_some() || memory.function(at - 1).is_some() || memory.code(at - 1, 1).is_some_and(|c| c == [PADDING]),
    };
    if !begins {
        return Err("it may be the end of a longer function");
    }
    let sp = thread.registers[RSP];
    if sp % 16 != 8 || !thread.stack.contains(&sp) {
        return Err("the stack is not as a call leaves it");
    }
    let Some((back, behind)) = memory.word(sp).and_then(|back| Some((back, memory.code(back, UD2.len())?))) else {
        return Err("the stack has no address in the title's code on top");
    };
    if behind == UD2 || behind[0] == PADDING {
        return Err("its caller does not expect it back");
    }
    let calls = calls_before(back, memory);
    if calls.is_empty() {
        return Err("there is no call in front of the address on top of the stack");
    }
    let ways: Vec<_> = calls.iter().filter_map(|c| way(c, thread, memory)).collect();
    if ways.contains(&Way::Named) {
        return Err("it was called by its name, and behind such a call there may be nothing for its return");
    }
    if thread.registers[RAX] != at && table.is_none() && ways.is_empty() {
        return Err("no pointer to it is found, neither in rax nor in the call nor in the object");
    }
    // Another thread may have given the object's memory back since, and then its table is gone. But an object of `delete`'s is in no
    // image and on no stack, as the texts are that a check hands its handler, does not begin like one, and lies on a multiple of 8.
    let object = thread.registers[RCX];
    let text = |word: u64| word.to_le_bytes().iter().all(|b| (0x20..0x7f).contains(b));
    let elsewhere = || {
        object.is_multiple_of(8) && memory.word(object).is_some_and(|word| !text(word)) && !memory.image(object) && !thread.stack.contains(&object)
    };
    let delete = thread.registers[RDX] == GIVE_BACK && (table.is_some() || elsewhere());
    Ok(Found { back, table, delete })
}

/// How a call gets to the trap.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// It names it, or a jump to it: a linker's, or one to an import.
    Named,
    Pointed,
}

/// How `call` gets to the trap, if the way there is nothing but jumps. One may be the `jmp rax` of the function that a call goes
/// through whose pointer is checked (`/guard:cf`).
fn way(call: &Instruction, thread: &Thread, memory: &dyn Memory) -> Option<Way> {
    let sp = thread.registers[RSP];
    let mut way = if call.is_call_near() { Way::Named } else { Way::Pointed };
    // The call's own push is undone for an operand on the stack.
    let mut to = if call.is_call_near() { call.near_branch_target() } else { target(call, sp + 8, thread, memory)? };
    for _ in 0..4 {
        if to == thread.at {
            return Some(way);
        }
        let jump = decode(to, memory.code(to, 8)?);
        to = match jump.flow_control() {
            FlowControl::UnconditionalBranch => jump.near_branch_target(),
            FlowControl::IndirectBranch => {
                if jump.op0_kind() == OpKind::Register || jump.memory_base().is_gpr64() {
                    way = Way::Pointed;
                }
                target(&jump, sp, thread, memory)?
            }
            _ => return None,
        };
    }
    (to == thread.at).then_some(way)
}

/// The table of functions the object in rcx has, and the trap's places in it. `None` if it is not in there.
fn table(thread: &Thread, memory: &dyn Memory) -> Option<(u64, Vec<u64>)> {
    let table = memory.word(thread.registers[RCX])?;
    let function = |i: u64| memory.word(table.checked_add(8 * i)?).filter(|&f| memory.code(f, 1).is_some());
    let places: Vec<u64> = (0..LONGEST_TABLE).map_while(|i| Some((i, function(i)?))).filter(|&(_, f)| f == thread.at).map(|(i, _)| i).collect();
    (!places.is_empty()).then_some((table, places))
}

fn decode(at: u64, code: &[u8]) -> Instruction {
    Decoder::with_ip(64, code, at, DecoderOptions::NONE).decode()
}

/// The near calls that end at `back`: more than one if the bytes in front of it can be read in more than one way.
fn calls_before(back: u64, memory: &dyn Memory) -> Vec<Instruction> {
    let ending = |len: u64| {
        let from = back.checked_sub(len)?;
        let ins = decode(from, memory.code(from, len as usize)?);
        (ins.len() as u64 == len && (ins.is_call_near() || ins.is_call_near_indirect())).then_some(ins)
    };
    (2..=9).filter_map(ending).collect()
}

/// Where an indirect call or jump goes, with the registers the thread has and `sp` for its stack pointer.
fn target(ins: &Instruction, sp: u64, thread: &Thread, memory: &dyn Memory) -> Option<u64> {
    let value = |r: Register| match r {
        Register::RSP => Some(sp),
        Register::CS | Register::DS | Register::ES | Register::SS => Some(0),
        r => r.is_gpr64().then(|| thread.registers[r.number()]),
    };
    match ins.op0_kind() {
        OpKind::Register => value(ins.op0_register()),
        _ => memory.word(ins.virtual_address(0, 0, |r, _, _| value(r))?),
    }
}

#[cfg(windows)]
pub(crate) use process::{of, table_text, told};

#[cfg(windows)]
mod process {
    use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT;
    use windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits;

    use super::*;
    use crate::crash::{entry_at, locate};
    use crate::details::{in_image, readable, title_code};

    /// This process.
    struct Process;

    impl Memory for Process {
        fn code(&self, at: u64, n: usize) -> Option<&[u8]> {
            title_code(at as usize, n)
        }

        fn word(&self, at: u64) -> Option<u64> {
            // SAFETY: eight bytes that could be read a moment ago.
            readable(at as usize, 8).then(|| unsafe { (at as *const u64).read_unaligned() })
        }

        fn image(&self, at: u64) -> bool {
            in_image(at as usize)
        }

        fn function(&self, at: u64) -> Option<u64> {
            const CHAINED: u8 = 4;
            let mut image = 0;
            let mut entry = entry_at(at, &mut image).cast_const();
            if entry.is_null() {
                return None;
            }
            // A part of a function names the entry of the part before it, behind its unwind codes, up to the function's first.
            for _ in 0..32 {
                // SAFETY: the image's own table and unwind data, which the system reads too: version and flags, prologue,
                // number of codes, frame register, the codes (an even number of them), and here the other entry.
                unsafe {
                    let info = (image as usize + (*entry).Anonymous.UnwindInfoAddress as usize) as *const u8;
                    if info.read() >> 3 & CHAINED == 0 {
                        return Some(image + u64::from((*entry).BeginAddress));
                    }
                    entry = info.add(4 + 2 * usize::from(info.add(2).read()).next_multiple_of(2)).cast();
                }
            }
            Some(0) // somewhere, but not here
        }
    }

    fn thread(c: &CONTEXT) -> Thread {
        let (mut low, mut high) = (0, 0);
        // SAFETY: writes the current thread's stack bounds.
        unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
        let registers = [
            c.Rax, c.Rcx, c.Rdx, c.Rbx, c.Rsp, c.Rbp, c.Rsi, c.Rdi, c.R8, c.R9, c.R10, c.R11, c.R12, c.R13, c.R14, c.R15,
        ];
        Thread { registers, at: c.Rip, stack: low as u64..high as u64 }
    }

    /// [`look`] for the current thread, stopped as `context` says.
    pub(crate) fn of(context: &CONTEXT) -> Option<Result<Found, &'static str>> {
        look(&thread(context), &Process)
    }

    /// The table the trap is in, and at which places.
    pub(crate) fn table_text(found: &Found) -> Option<String> {
        let (table, places) = found.table.as_ref()?;
        let places: Vec<String> = places.iter().map(u64::to_string).collect();
        Some(format!("{} at {}", locate(*table as usize), places.join(" ")))
    }

    /// For a crash report: what an `ud2` of the title's is. `None` for any other fault.
    pub(crate) fn told(context: &CONTEXT) -> Option<String> {
        Some(match of(context)? {
            Ok(found) => {
                let table = table_text(&found).map_or(String::new(), |t| format!("; the object in rcx has it in its table, {t}"));
                let how = if found.delete { "as `delete` calls (WINMAC_TRAP_RETURNS)" } else { "not as `delete` calls" };
                format!("a function that is nothing but a trap, called through a pointer, {how}{table}")
            }
            Err(why) => format!("no called function that is nothing but a trap: {why}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const IMAGE: u64 = 0x4000_0000;
    /// The trap, a multiple of 16, and where the call returns to.
    const TRAP: u64 = IMAGE + 0x200;
    const BACK: u64 = IMAGE + 0x105;
    const TABLE: u64 = IMAGE + 0x1000;
    const OBJECT: u64 = 0x5000_0000;
    const SP: u64 = 0x7000_0f28;

    /// A made-up process: an image with 1 KiB of code, words elsewhere, and functions with unwind data.
    struct Made {
        code: Vec<u8>,
        words: BTreeMap<u64, u64>,
        functions: Vec<Range<u64>>,
        thread: Thread,
    }

    impl Memory for Made {
        fn code(&self, at: u64, n: usize) -> Option<&[u8]> {
            let at = at.checked_sub(IMAGE)? as usize;
            self.code.get(at..at + n)
        }
        fn word(&self, at: u64) -> Option<u64> {
            self.words.get(&at).copied()
        }
        fn image(&self, at: u64) -> bool {
            (IMAGE..IMAGE + 0x2000).contains(&at)
        }
        fn function(&self, at: u64) -> Option<u64> {
            self.functions.iter().find(|f| f.contains(&at)).map(|f| f.start)
        }
    }

    impl Made {
        /// `call` in front of [`BACK`], a trap at [`TRAP`] between two functions, and a thread that has come there with
        /// nothing in its registers but what `delete` hands over.
        fn new(call: &[u8]) -> Made {
            let mut made = Made {
                code: vec![PADDING; 0x400],
                words: BTreeMap::from([(SP, BACK), (OBJECT, 0)]),
                functions: Vec::new(),
                thread: Thread { registers: [0; 16], at: TRAP, stack: 0x7000_0000..0x7000_1000 },
            };
            made.thread.registers[RSP] = SP;
            made.thread.registers[RCX] = OBJECT;
            made.thread.registers[RDX] = GIVE_BACK;
            made.put(BACK - call.len() as u64, call);
            made.put(BACK, &[0x48, 0x83, 0xc4, 0x28, 0xc3]); // add rsp, 28h; ret
            made.put(TRAP, &UD2);
            made
        }

        /// The same with the trap's address in rax, as `call rax` has it.
        fn by_rax() -> Made {
            Made::new(&[0xff, 0xd0]).with(RAX, TRAP)
        }

        fn put(&mut self, at: u64, bytes: &[u8]) {
            let at = (at - IMAGE) as usize;
            self.code[at..at + bytes.len()].copy_from_slice(bytes);
        }

        fn with(mut self, register: usize, value: u64) -> Made {
            self.thread.registers[register] = value;
            self
        }

        /// An object in rcx whose table names the functions `table`.
        fn with_object(self, table: &[u64]) -> Made {
            let mut made = self.with(RCX, OBJECT);
            made.words.insert(OBJECT, TABLE);
            made.words.extend((TABLE..).step_by(8).zip(table.iter().copied()));
            made
        }

        fn look(&self) -> Result<Found, &'static str> {
            look(&self.thread, self).expect("a ud2 of the title's")
        }

        fn back(&self) -> bool {
            self.look().is_ok_and(|f| f.back == BACK)
        }
    }

    #[test]
    fn a_call_through_a_pointer_returns() {
        assert_eq!(Made::by_rax().look(), Ok(Found { back: BACK, table: None, delete: true }));
        // The pointer is in another register, and in memory: at a register, behind one, in an array, on the stack, at a place
        // the call names.
        assert!(Made::new(&[0x41, 0xff, 0xd3]).with(11, TRAP).back(), "call r11");
        let through = |call: &[u8], registers: &[(usize, u64)], at: u64| {
            let mut made = registers.iter().fold(Made::new(call), |m, &(r, v)| m.with(r, v));
            assert!(!made.back(), "nothing is at {at:#x} yet: {call:02x?}");
            made.words.insert(at, TRAP);
            made.back()
        };
        assert!(through(&[0xff, 0x13], &[(3, OBJECT)], OBJECT), "call [rbx]");
        assert!(through(&[0xff, 0x50, 0x18], &[(RAX, TABLE)], TABLE + 0x18), "call [rax + 18h]");
        assert!(through(&[0x41, 0xff, 0x94, 0xc4, 0, 1, 0, 0], &[(12, OBJECT), (RAX, 3)], OBJECT + 0x118), "call [r12 + 8*rax + 100h]");
        assert!(through(&[0xff, 0x54, 0x24, 0x30], &[], SP + 8 + 0x30), "call [rsp + 30h], before its own push");
        assert!(through(&[0xff, 0x15, 0xfb, 0x0e, 0, 0], &[], TABLE), "call [rip + 0efbh]");
    }

    /// With a check of every pointer (`/guard:cf`) the call goes to a function that jumps to rax, through a pointer to that one or
    /// over a jump to it. A function that ends in a call through a pointer jumps, too: what is on the stack then belongs to its
    /// caller, whichever way that called.
    #[test]
    fn a_call_that_gets_there_by_a_jump_returns() {
        const JUMP: u64 = IMAGE + 0x300;
        for call in [&[0xff, 0x15, 0xfb, 0x0e, 0, 0][..], &[0xe8, 0x0b, 2, 0, 0], &[0xe8, 0xfb, 1, 0, 0]] {
            let mut made = Made::new(call);
            made.words.insert(TABLE, JUMP);
            made.put(JUMP, &[0x41, 0xff, 0xe2]); // jmp r10
            made.put(JUMP + 0x10, &[0xff, 0x25, 0xea, 0x0c, 0, 0]); // jmp [rip + 0ceah], the word at TABLE
            assert!(!made.back(), "{call:02x?}");
            assert!(made.with(10, TRAP).back(), "{call:02x?}");
        }
        // call JUMP; there: mov rax, [rcx]; mov rax, [rax]; jmp rax
        let mut made = Made::new(&[0xe8, 0xfb, 1, 0, 0]);
        made.put(JUMP, &[0x48, 0x8b, 0x01, 0x48, 0x8b, 0x00, 0xff, 0xe0]);
        assert!(!made.back());
        assert!(made.with(RAX, TRAP).back());
        // The same with `jmp [rax]`: only the object in rcx still says where it went.
        let mut made = Made::new(&[0xe8, 0xfb, 1, 0, 0]).with(RAX, TABLE).with_object(&[TRAP]);
        made.put(JUMP, &[0x48, 0x8b, 0x01, 0xff, 0x20]);
        assert_eq!(made.look(), Ok(Found { back: BACK, table: Some((TABLE, vec![0])), delete: true }));
    }

    #[test]
    fn the_places_in_the_objects_table_are_told() {
        let other = IMAGE + 0x100;
        let made = Made::by_rax().with_object(&[other, TRAP, other, TRAP, 0x1234, TRAP]);
        assert_eq!(made.look().unwrap().table, Some((TABLE, vec![1, 3])), "up to what is no function");
        assert_eq!(Made::by_rax().with_object(&[other, other]).look().unwrap().table, None);
        assert_eq!(Made::by_rax().with(RCX, 1).look().unwrap().table, None);
    }

    /// Another number behind the object is another call: 0 only destroys it, and then the caller gives the memory back.
    #[test]
    fn a_call_of_delete_has_an_object_and_a_one() {
        for (object, number, delete) in [(OBJECT, 1, true), (OBJECT, 0, false), (OBJECT, 2, false), (OBJECT, u64::MAX, false), (0, 1, false), (OBJECT + 8, 1, false)] {
            let made = Made::by_rax().with(RCX, object).with(RDX, number);
            assert_eq!(made.look(), Ok(Found { back: BACK, table: None, delete }), "{object:#x} {number}");
        }
    }

    /// A check hands its handler a text and a number, and that can be a 1, too. The text is in the image or on the stack.
    #[test]
    fn a_text_is_no_object() {
        const TEXT: u64 = IMAGE + 0x1800;
        for at in [TEXT, SP + 0x40] {
            let mut made = Made::by_rax().with(RCX, at);
            made.words.insert(at, u64::from_le_bytes(*b"too long"));
            assert!(!made.look().unwrap().delete, "{at:#x}");
            // One that has the trap in its table is an object, wherever it is.
            made.words.extend([(at, TABLE), (TABLE, TRAP)]);
            assert!(made.look().unwrap().delete, "{at:#x}");
        }
    }

    /// The bytes are the same as those of a function that is nothing but a trap, and even the way there can be: a `switch` jumps
    /// through a register, too.
    #[test]
    fn a_trap_at_the_end_of_a_function_ends_the_title() {
        const LONGER: &str = "it may be the end of a longer function";
        // A function with a frame says so in its unwind data.
        let mut made = Made::by_rax();
        made.functions.push(TRAP - 0x40..TRAP + 2);
        assert_eq!(made.look(), Err(LONGER));
        // One without has none, and its last `ret` is right in front.
        let mut made = Made::by_rax();
        made.put(TRAP - 1, &[0xc3]);
        assert_eq!(made.look(), Err(LONGER));
        // The same byte ends another function if that one's unwind data ends there, and then the trap is one by itself. So it is
        // if its own unwind data begins there, or a table of functions names it.
        made.functions.push(TRAP - 0x40..TRAP);
        assert!(made.back());
        made.functions[0] = TRAP..TRAP + 2;
        assert!(made.back());
        made.functions.clear();
        assert_eq!(made.look(), Err(LONGER));
        assert!(made.with_object(&[TRAP]).back());
    }

    #[test]
    fn a_trap_that_shares_its_place_ends_the_title() {
        const SHARED: &str = "it does not have the place of a function to itself";
        // Code comes behind it, as far as the next place.
        for behind in [2, 7, 15] {
            let mut made = Made::by_rax();
            made.put(TRAP + behind, &[0xc3]);
            assert_eq!(made.look(), Err(SHARED), "{behind}");
        }
        let mut made = Made::by_rax();
        made.put(TRAP + 16, &[0xc3]);
        assert!(made.back());
        // It is not where a function begins.
        let mut made = Made::by_rax().with(RAX, TRAP + 8);
        made.put(TRAP, &[PADDING; 2]);
        made.put(TRAP + 8, &UD2);
        made.thread.at = TRAP + 8;
        assert_eq!(made.look(), Err(SHARED));
    }

    #[test]
    fn without_a_call_to_return_from_the_title_ends() {
        // The stack: inside a function's frame, and somewhere else.
        assert_eq!(Made::by_rax().with(RSP, SP - 8).look(), Err("the stack is not as a call leaves it"));
        assert_eq!(Made::by_rax().with(RSP, SP + 0x1000).look(), Err("the stack is not as a call leaves it"));
        // What is on top of it: nothing of the title's, and a place in its code that no call is in front of.
        const NO_ADDRESS: &str = "the stack has no address in the title's code on top";
        let mut made = Made::by_rax();
        made.words.insert(SP, OBJECT);
        assert_eq!(made.look(), Err(NO_ADDRESS));
        made.words.clear();
        assert_eq!(made.look(), Err(NO_ADDRESS));
        assert_eq!(Made::new(&[0x90, 0x90]).with(RAX, TRAP).look(), Err("there is no call in front of the address on top of the stack"));
        // The call has nothing behind it but a trap.
        for behind in [&UD2[..], &[PADDING]] {
            let mut made = Made::by_rax();
            made.put(BACK, behind);
            assert_eq!(made.look(), Err("its caller does not expect it back"), "{behind:02x?}");
        }
    }

    #[test]
    fn a_call_by_name_or_of_something_else_ends_the_title() {
        const BY_NAME: &str = "it was called by its name, and behind such a call there may be nothing for its return";
        // call TRAP, also over a linker's jump, and with its address in a register by chance.
        let made = Made::new(&[0xe8, 0xfb, 0, 0, 0]);
        assert_eq!(made.look(), Err(BY_NAME));
        assert_eq!(made.with(RAX, TRAP).look(), Err(BY_NAME));
        let mut made = Made::new(&[0xe8, 0xfb, 1, 0, 0]);
        made.put(IMAGE + 0x300, &[0xe9, 0xfb, 0xfe, 0xff, 0xff]); // jmp TRAP
        assert_eq!(made.look(), Err(BY_NAME));
        made.put(IMAGE + 0x300, &[0xff, 0x25, 0xfa, 0x0c, 0, 0]); // jmp [rip + 0cfah], as to an import
        made.words.insert(TABLE, TRAP);
        assert_eq!(made.look(), Err(BY_NAME));
        // The call went elsewhere, and nothing says how the thread got here.
        const NO_POINTER: &str = "no pointer to it is found, neither in rax nor in the call nor in the object";
        assert_eq!(Made::new(&[0xff, 0xd3]).with(3, IMAGE + 0x100).look(), Err(NO_POINTER));
        assert_eq!(Made::new(&[0xe8, 0xfb, 1, 0, 0]).look(), Err(NO_POINTER));
        // Jumps in a circle.
        let mut made = Made::new(&[0xe8, 0xfb, 1, 0, 0]);
        made.put(IMAGE + 0x300, &[0xeb, 0xfe]);
        assert_eq!(made.look(), Err(NO_POINTER));
    }

    #[test]
    fn other_traps_are_none_of_these() {
        for code in [&[PADDING, 0xc3][..], &[0x0f, 0x01, 0xfc], &[0x0f, 0xff], &[0xcd, 0x29]] {
            let mut made = Made::by_rax();
            made.put(TRAP, code);
            assert_eq!(look(&made.thread, &made), None, "{code:02x?}");
        }
        let mut made = Made::by_rax();
        made.thread.at = OBJECT;
        assert_eq!(look(&made.thread, &made), None, "not the title's code");
    }
}
