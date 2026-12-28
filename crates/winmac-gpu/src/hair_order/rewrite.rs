// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! A translated pixel program whose 64-bit minima and maxima on images are read, compared and written in order
//! ([`in_order`]; `crate::hair_order` says why).
//!
//! It begins with the translation that has the GPU's own operation in one place,
//!
//! ```text
//! atomicBinOp.i64(image, maximum, x, y, value)
//! ```
//!
//! and that place becomes
//!
//! ```text
//! old = textureLoad.i32(image, x, y)      the image is a rasterizer ordered view now, of two numbers
//! if value > old
//!     textureStore.i32(image, x, y, value)
//! ```
//!
//! Nothing else changes: not when the program gets there, not what it computes before and after, and no other image and no buffer
//! is ordered. What cannot be done that way is left alone, with a reason:
//!
//! - The old value is read, or it is no minimum or maximum.
//! - The texel is not the pixel that is drawn. The GPU puts in order what is drawn at one place, and nothing else.
//!
//! "Make native" makes shaders ahead from what comes out here, and the game has to find them again. So the same program always gives the
//! same bytes. Whoever changes them gives the word `order` in `tools/shader-werkstatt/werkstatt.py` another name, and the shaders are
//! made anew.

use super::module::{Constant, Instruction, Module, Name, No, Op, Type, is};

/// DXIL's numbers for its functions.
mod dx {
    pub const LOAD_INPUT: i64 = 4;
    pub const TEXTURE_LOAD: i64 = 66;
    pub const TEXTURE_STORE: i64 = 67;
    pub const ATOMIC: i64 = 78;
    pub const ANNOTATE: i64 = 216;
    pub const FROM_HEAP: i64 = 218;
    /// Minimum and maximum without a sign, among the operations of [`ATOMIC`].
    pub const UMIN: i64 = 6;
    pub const UMAX: i64 = 7;
    /// What an input is: the place of the pixel.
    pub const POSITION: i64 = 3;
}

// What an image's handle says of it: its kind in the lowest byte, then marks, and in a second number what a texel holds.
const FLAT: i64 = 2;
const LAYERS: i64 = 7;
const WRITTEN: i64 = 0x1000;
const ORDERED: i64 = 0x2000;
const ONE_NUMBER: i64 = 0x105;
const TWO_NUMBERS: i64 = 0x205;

// LLVM's numbers for what instructions do.
const TRUNCATE: u64 = 0;
const EXTEND: u64 = 1;
const TO_UNSIGNED: u64 = 3;
const TO_SIGNED: u64 = 4;
const SAME_BITS: u64 = 11;
const SHIFT_LEFT: u64 = 7;
const SHIFT_RIGHT: u64 = 8;
const OR: u64 = 11;
const ABOVE: u64 = 34;
const BELOW: u64 = 36;

// The translator's attributes of functions: only read, no exception.
const READS: u64 = 3;
const PLAIN: u64 = 2;

/// What a program needs of a GPU, in its entry's flags and in the container's part `SFI0`: 64-bit atomics on images, on those from
/// the heap; ordered views, and reading images of more than one number that it writes.
const FLAGS: [i64; 2] = [1 << 27 | 1 << 32, 1 << 18 | 1 << 13];
const FEATURES: [u64; 2] = [0x40_0000 | 0x1000_0000, 0x1000 | 0x800];

/// `container`, a translation without locks, with its 64-bit minima and maxima on images in order, and how many there were.
pub(super) fn in_order(container: &[u8]) -> Result<(Vec<u8>, u32), No> {
    let parts = parts(container).ok_or("no container")?;
    let part = |name: &[u8; 4]| parts.iter().find(|p| p.0 == name).map(|p| p.1);
    let (code, features) = (part(b"DXIL").ok_or("a container without a program")?, part(b"SFI0").ok_or("a container without features")?);
    let word = |at: usize| code.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")));
    // Pixel programs are kind 0. The order is among pixels: no other stage has one.
    if word(0).ok_or("no program")? >> 16 != 0 {
        return Err("only a pixel program can go in order");
    }
    let (Some(16), Some(length)) = (word(16), word(20)) else { return Err("a program with something before its code") };
    let bitcode = code.get(24..24 + length as usize).ok_or("a program that is cut off")?;

    let mut module = Module::read(bitcode)?;
    let n = every_one(&mut module)?;
    let bitcode = module.write()?;

    let mut program = code[..24].to_vec();
    program[4..8].copy_from_slice(&((24 + bitcode.len()) as u32 / 4).to_le_bytes());
    program[20..24].copy_from_slice(&(bitcode.len() as u32).to_le_bytes());
    program.extend_from_slice(&bitcode);
    let features = u64::from_le_bytes(features.try_into().map_err(|_| "features of another size")?);
    let features = (features & !FEATURES[0] | FEATURES[1]).to_le_bytes();
    let new: Vec<(&[u8; 4], &[u8])> = parts
        .iter()
        .map(|&(name, data)| match name {
            b"DXIL" => (name, program.as_slice()),
            b"SFI0" => (name, features.as_slice()),
            // Made again below.
            b"HASH" => (name, &[0; 20][..]),
            _ => (name, data),
        })
        .collect();
    let mut new = container_of(&new);
    winmac_shader::emit::sign_container(&mut new).map_err(|_| "the new container takes no hash")?;
    Ok((new, n))
}

fn every_one(m: &mut Module) -> Result<u32, No> {
    let mut n = 0;
    while let Some((run, at)) = find(m, |m, i| m.call(i).is_some_and(|c| c.0 == "dx.op.atomicBinOp.i64")) {
        one(m, run, at)?;
        n += 1;
    }
    if n == 0 {
        return Err("no 64-bit minimum or maximum in it");
    }
    let (name, ty, flags) = m.flags().ok_or("no flags of the program")?;
    let flags = m.new_int(ty, flags & !FLAGS[0] | FLAGS[1]);
    m.swap_in_metadata(name, flags);
    Ok(n)
}

/// Where the first instruction is that `wanted` says yes to.
fn find(m: &Module, wanted: impl Fn(&Module, &Instruction) -> bool) -> Option<(usize, usize)> {
    m.runs.iter().enumerate().find_map(|(run, (_, all))| Some((run, all.iter().position(|i| wanted(m, i))?)))
}

/// The instruction that gives a value.
fn giver(m: &Module, value: Op) -> Option<&Instruction> {
    let Op::Value(name) = value else { return None };
    let (run, at) = find(m, |_, i| i.gives == Some(name))?;
    Some(&m.runs[run].1[at])
}

fn uses(m: &Module, name: Name) -> usize {
    let holds = |op: &&Op| matches!(op, Op::Value(n) | Op::From(n) if *n == name);
    m.runs.iter().flat_map(|r| &r.1).flat_map(|i| &i.ops).filter(holds).count()
}

/// Whether `value` is the drawn pixel's own place along `axis` (0 across, 1 down), as a whole number.
fn own_pixel(m: &Module, value: Op, axis: i64) -> bool {
    let Some(Instruction { code: is::CAST, ops, .. }) = giver(m, value) else { return false };
    let [mut from, _, Op::Plain(TO_UNSIGNED | TO_SIGNED)] = ops[..] else { return false };
    // The same bits, taken for a whole number and for a float again.
    while let Some(&Instruction { code: is::CAST, ref ops, .. }) = giver(m, from)
        && let [other, _, Op::Plain(SAME_BITS)] = ops[..]
    {
        from = other;
    }
    let Some(("dx.op.loadInput.f32", &[code, input, row, column, _])) = giver(m, from).and_then(|i| m.call(i)) else { return false };
    m.int(code) == Some(dx::LOAD_INPUT)
        && m.int(row) == Some(0)
        && m.int(column) == Some(axis)
        && m.inputs(dx::POSITION).is_some_and(|all| m.int(input).is_some_and(|i| all.contains(&i)))
}

/// The 64-bit atomic that is instruction `at` of run `run`.
fn one(m: &mut Module, run: usize, at: usize) -> Result<(), No> {
    let atomic = m.runs[run].1[at].clone();
    let Some((_, &[code, Op::Value(handle), operation, x, y, z, value])) = m.call(&atomic) else {
        return Err("an atomic of another shape");
    };
    let above = match m.int(operation) {
        Some(dx::UMAX) => ABOVE,
        Some(dx::UMIN) => BELOW,
        _ => return Err("it is no minimum or maximum"),
    };
    if m.int(code) != Some(dx::ATOMIC) || atomic.gives.is_none_or(|old| uses(m, old) > 0) {
        return Err("it reads the old value");
    }
    if !own_pixel(m, x, 0) || !own_pixel(m, y, 1) {
        return Err("it is not the pixel's own texel");
    }

    // The image: from the heap, written, of one 32-bit number a texel, which is what a 64-bit atomic says.
    let annotate = giver(m, Op::Value(handle)).ok_or("an image from nowhere")?.clone();
    let Some(("dx.op.annotateHandle", &[number, raw, Op::Value(says)])) = m.call(&annotate) else {
        return Err("an image from another place");
    };
    let heap = giver(m, raw).and_then(|i| m.call(i));
    if m.int(number) != Some(dx::ANNOTATE)
        || !heap.is_some_and(|(name, with)| name == "dx.op.createHandleFromHeap" && m.int(with[0]) == Some(dx::FROM_HEAP))
    {
        return Err("an image from another place");
    }
    let Some(Constant::Pair { ty: says_ty, fields: [kind, holds] }) = m.constant(says) else { return Err("an image that says nothing") };
    let (Some(kind), Some(ONE_NUMBER)) = (m.int(Op::Value(kind)), m.int(Op::Value(holds))) else { return Err("an image of another kind") };
    if ![FLAT | WRITTEN, LAYERS | WRITTEN].contains(&kind) {
        return Err("an image of another kind");
    }

    // The types and functions it takes.
    let Type::Function { takes, .. } = m.types[plain(annotate.ops[2]) as usize].clone() else { return Err("a handle of no type") };
    let (int, long, byte) = (m.ty(Type::Int(32))?, m.ty(Type::Int(64))?, m.ty(Type::Int(8))?);
    let (void, handle_ty) = (m.ty(Type::Void)?, takes[1]);
    let texel = m.ty(Type::Struct("dx.types.ResRet.i32".into(), vec![int; 5]))?;
    let load_ty = m.ty(Type::Function { gives: texel, takes: [&[int, handle_ty][..], &[int; 7]].concat() })?;
    let store_ty = m.ty(Type::Function { gives: void, takes: [&[int, handle_ty][..], &[int; 7], &[byte]].concat() })?;
    let load = m.function("dx.op.textureLoad.i32", load_ty, READS)?;
    let store = m.function("dx.op.textureStore.i32", store_ty, PLAIN)?;

    // The numbers.
    let none = m.new_undef(int);
    let [load_is, store_is, kind, two] = [dx::TEXTURE_LOAD, dx::TEXTURE_STORE, kind | ORDERED, TWO_NUMBERS].map(|v| m.new_int(int, v));
    let all_four = m.new_int(byte, 15);
    let half = m.new_int(long, 32);
    let says = m.new_pair(says_ty, [kind, two]);

    // The rest of the run gets one of its own, and so does the write.
    let [write, rest] = m.split(run, at + 1, 1)[..] else { unreachable!("two new runs") };
    m.runs[run].1.pop();
    let mut code = Code { m, into: run };
    let image = code.call(plain(annotate.ops[2]), annotate.ops[3], &[number, raw, Op::Value(says)]);
    let nothing = Op::Value(none);
    let old = code.call(load_ty, Op::Value(load), &[Op::Value(load_is), image, nothing, x, y, z, nothing, nothing, nothing]);
    let [low, high] = [0, 1].map(|n| code.put(is::EXTRACT, &[old, Op::Plain(n)]));
    let [low, high] = [low, high].map(|v| code.put(is::CAST, &[v, Op::Plain(long), Op::Plain(EXTEND)]));
    let high = code.put(is::BINARY, &[high, Op::Value(half), Op::Plain(SHIFT_LEFT)]);
    let old = code.put(is::BINARY, &[low, high, Op::Plain(OR)]);
    let wins = code.put(is::COMPARE, &[value, old, Op::Plain(above)]);
    code.end(&[Op::Run(write), Op::Run(rest), wins]);

    code.into = run + 1;
    let low = code.put(is::CAST, &[value, Op::Plain(int), Op::Plain(TRUNCATE)]);
    let high = code.put(is::BINARY, &[value, Op::Value(half), Op::Plain(SHIFT_RIGHT)]);
    let high = code.put(is::CAST, &[high, Op::Plain(int), Op::Plain(TRUNCATE)]);
    // DXIL writes all four numbers of a texel; one of two keeps two.
    let with = [Op::Value(store_is), image, x, y, z, low, high, low, high, Op::Value(all_four)];
    code.call_for_nothing(store_ty, Op::Value(store), &with);
    code.end(&[Op::Run(rest)]);

    // The image as it was, if nothing else takes it.
    if uses(m, handle) == 0 {
        for (_, all) in &mut m.runs {
            all.retain(|i| i.gives != Some(handle));
        }
    }
    Ok(())
}

fn plain(op: Op) -> u64 {
    match op {
        Op::Plain(v) => v,
        _ => u64::MAX,
    }
}

/// Instructions put at the end of a run.
struct Code<'a> {
    m: &'a mut Module,
    into: usize,
}

impl Code<'_> {
    fn put(&mut self, code: u32, ops: &[Op]) -> Op {
        let name = self.m.new_name();
        self.m.runs[self.into].1.push(Instruction { code, ops: ops.to_vec(), gives: Some(name) });
        Op::Value(name)
    }

    fn call(&mut self, ty: u64, function: Op, with: &[Op]) -> Op {
        self.put(is::CALL, &[&[Op::Plain(0), Op::Plain(0x8000), Op::Plain(ty), function], with].concat())
    }

    fn call_for_nothing(&mut self, ty: u64, function: Op, with: &[Op]) {
        self.call(ty, function, with);
        self.m.runs[self.into].1.last_mut().expect("the call").gives = None;
    }

    fn end(&mut self, ops: &[Op]) {
        self.m.runs[self.into].1.push(Instruction { code: is::BRANCH, ops: ops.to_vec(), gives: None });
    }
}

pub(super) type Parts<'a> = Vec<(&'a [u8; 4], &'a [u8])>;

/// The parts of a container, in order.
pub(super) fn parts(container: &[u8]) -> Option<Parts<'_>> {
    let word = |at: usize| Some(u32::from_le_bytes(container.get(at..at + 4)?.try_into().ok()?) as usize);
    if !container.starts_with(b"DXBC") || word(24)? != container.len() {
        return None;
    }
    (0..word(28)?)
        .map(|n| {
            let at = word(32 + 4 * n)?;
            let name = container.get(at..at + 4)?.try_into().ok()?;
            Some((name, container.get(at + 8..at + 8 + word(at + 4)?)?))
        })
        .collect()
}

/// A container of these parts, without its hash.
fn container_of(parts: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let begin = 32 + 4 * parts.len();
    let length = begin + parts.iter().map(|p| 8 + p.1.len()).sum::<usize>();
    let mut out = b"DXBC".to_vec();
    out.extend_from_slice(&[0; 16]);
    for word in [1, length as u32, parts.len() as u32] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    let mut at = begin;
    for (_, data) in parts {
        out.extend_from_slice(&(at as u32).to_le_bytes());
        at += 8 + data.len();
    }
    for (name, data) in parts {
        out.extend_from_slice(*name);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}
