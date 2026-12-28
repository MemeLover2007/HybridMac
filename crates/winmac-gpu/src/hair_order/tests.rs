// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! Small pixel programs of our own go through the translator and are drawn here, fragment by fragment, by a little machine for
//! what the translator writes: once with the 64-bit operation, once in order. Images and colours have to be the same.

use std::collections::HashMap;

use winmac_shader::emit::{Options, translate_with};

use super::module::{Constant, Instruction, Module, Name, Op, Run, Type, is};
use super::rewrite::{in_order, parts};
use super::{layered, wanted};
use crate::small_program::pixel_container;

/// The UAVs at entry 0 and 1 in s8 and s16, the pixel's place in v5 and v6, its first number and its depth in v3 and v4, the
/// second number in v7.
const LOADS: [u32; 13] = [
    0xBEFC_0305, // s_mov_b32 m0, s5
    0xBE86_0304, // s_mov_b32 s6, s4
    0xBE87_0380, // s_mov_b32 s7, 0
    0xF40C_0203,
    0xFA00_0000, // s_load_dwordx8 s[8:15], s[6:7], 0
    0xF40C_0403,
    0xFA00_0020, // s_load_dwordx8 s[16:23], s[6:7], 0x20
    0xC80E_0002, // v_interp_mov_f32 v3, p0, attr0.x
    0xC81E_0102, // v_interp_mov_f32 v7, p0, attr0.y
    0x7E0A_0F00, // v_cvt_u32_f32 v5, v0
    0x7E0C_0F01, // v_cvt_u32_f32 v6, v1
    0x7E08_0302, // v_mov_b32 v4, v2
    0xBF80_0000, // s_nop 0
];
/// The 64-bit maximum of v3 and v4 at the place in v5 and v6, on the image in s8.
const MAXIMUM: [u32; 2] = [0xF05C_1308, 0x0002_0305];
/// The same, and what was there goes to v3 and v4.
const MAXIMUM_READS: [u32; 3] = [0xF05C_3308, 0x0002_0305, 0xBF8C_3F70];
const COLOUR: [u32; 3] = [
    0xF800_180F,
    0x0303_0303, // exp mrt0 v3, v3, v3, v3 done vm
    0xBF81_0000, // s_endpgm
];

fn program(pieces: &[&[u32]]) -> Vec<u8> {
    pixel_container(&[&LOADS[..], &pieces.concat(), &COLOUR].concat(), 2)
}

/// A maximum on one image where the pixel's place and the second number say so, a minimum on the other where the first number is
/// odd, and colours that tell which of the two was done.
fn both() -> Vec<u8> {
    let words = [
        0x3A10_0D05, // v_xor_b32 v8, v5, v6
        0x3610_1087, // v_and_b32 v8, 7, v8
        0x7E12_0280, // v_mov_b32 v9, 0
        0x7D82_0F08, // v_cmp_lt_u32 vcc_lo, v8, v7
        0xBE80_3C6A, // s_and_saveexec_b32 s0, vcc_lo
        0xBF88_0003, // s_cbranch_execz L1
        0xF05C_1308,
        0x0002_0305, // image_atomic_umax v[3:4], v[5:6], s[8:15] dmask:0x3
        0x7E12_02F2, // v_mov_b32 v9, 1.0
        0xBEFE_0300, // L1: s_mov_b32 exec_lo, s0
        0x7E14_0280, // v_mov_b32 v10, 0
        0x3610_0681, // v_and_b32 v8, 1, v3
        0x7D84_1081, // v_cmp_eq_u32 vcc_lo, 1, v8
        0xBE80_3C6A, // s_and_saveexec_b32 s0, vcc_lo
        0xBF88_0003, // s_cbranch_execz L2
        0xF054_1308,
        0x0004_0305, // image_atomic_umin v[3:4], v[5:6], s[16:23] dmask:0x3
        0x7E14_02F2, // v_mov_b32 v10, 1.0
        0xBEFE_0300, // L2: s_mov_b32 exec_lo, s0
        0xF800_180F,
        0x0A09_0A09, // exp mrt0 v9, v10, v9, v10 done vm
        0xBF81_0000, // s_endpgm
    ];
    pixel_container(&[&LOADS[..], &words].concat(), 2)
}

/// Three maxima, one a round of a loop, the first number one more each time.
fn round_and_round() -> Vec<u8> {
    let rounds = [
        0xBE81_0380, // s_mov_b32 s1, 0
        0xF05C_1308,
        0x0002_0305, // L: image_atomic_umax v[3:4], v[5:6], s[8:15] dmask:0x3
        0x4A06_0681, // v_add_nc_u32 v3, 1, v3
        0x8101_8101, // s_add_i32 s1, s1, 1
        0xBF0A_8301, // s_cmp_lt_u32 s1, 3
        0xBF85_FFFA, // s_cbranch_scc1 L
    ];
    program(&[&rounds])
}

/// Only fragments whose second number is not 0 are drawn; the others are given up before the maximum.
fn some_given_up() -> Vec<u8> {
    let keep = [
        0x7D8A_0E80, // v_cmp_ne_u32 vcc_lo, 0, v7
        0x877E_6A7E, // s_and_b32 exec_lo, exec_lo, vcc_lo
    ];
    program(&[&keep, &MAXIMUM])
}

/// Bare, and as the runtime does it for the title's.
fn options() -> [Options; 2] {
    [Options::default(), Options { m5_exact: true, ..Options::default() }]
}

fn part<'a>(container: &'a [u8], name: &[u8; 4]) -> &'a [u8] {
    parts(container).unwrap().into_iter().find(|p| p.0 == name).unwrap().1
}

fn read(container: &[u8]) -> Module {
    let code = part(container, b"DXIL");
    Module::read(&code[24..]).unwrap()
}

#[derive(Clone, Debug, PartialEq)]
enum Is {
    Int { bits: u64, value: u64 },
    Float(f32),
    /// A constant buffer, all zeros: the table is the heap's first.
    Zeros,
    Image { slot: u64, says: Option<[i64; 2]> },
    Numbers(Vec<u32>),
    Nothing,
}

#[derive(Clone, Copy, Debug)]
struct Fragment {
    at: [u32; 2],
    depth: f32,
    numbers: [u32; 2],
}

type Images = HashMap<(u64, u32, u32), u64>;

struct Machine<'a> {
    m: &'a Module,
    values: HashMap<Name, Is>,
    images: &'a mut Images,
    colour: [f32; 4],
    given_up: bool,
    /// Reads and writes of images in the order they happen: slot, whether it is a write, or `None` for the operation.
    done: Vec<(u64, Option<bool>)>,
}

impl Machine<'_> {
    fn of(&self, op: Op) -> Is {
        let (Op::Value(name) | Op::From(name)) = op else { panic!("no value: {op:?}") };
        if let Some(v) = self.values.get(&name) {
            return v.clone();
        }
        match self.m.constant(name) {
            Some(Constant::Int { ty, value }) => {
                let Type::Int(bits) = self.m.types[ty as usize] else { panic!("a number of no width") };
                Is::Int { bits, value: value as u64 & mask(bits) }
            }
            _ => Is::Nothing,
        }
    }

    fn int(&self, op: Op) -> u64 {
        match self.of(op) {
            Is::Int { value, .. } => value,
            other => panic!("{op:?} is no whole number but {other:?}"),
        }
    }

    fn call(&mut self, name: &str, with: &[Op], f: &Fragment) -> Is {
        let small = |v: u64| u32::try_from(v).unwrap();
        let word = |v: u32| Is::Int { bits: 32, value: v.into() };
        match name {
            "loadInput.f32" => {
                assert_eq!(self.int(with[1]), 0);
                Is::Float(match self.int(with[3]) {
                    // The middle of the pixel.
                    axis @ 0..=1 => f.at[axis as usize] as f32 + 0.5,
                    2 => f.depth,
                    other => panic!("channel {other} of the place"),
                })
            }
            "loadInput.i32" => {
                assert_eq!(self.int(with[1]), 1);
                word(f.numbers[self.int(with[3]) as usize])
            }
            "createHandleFromBinding" => Is::Zeros,
            "createHandleFromHeap" => Is::Image { slot: self.int(with[1]), says: None },
            "annotateHandle" => match self.of(with[1]) {
                Is::Image { slot, .. } => {
                    let Op::Value(says) = with[2] else { panic!() };
                    let Some(Constant::Pair { fields, .. }) = self.m.constant(says) else { panic!("an image that says nothing") };
                    Is::Image { slot, says: Some(fields.map(|n| self.m.int(Op::Value(n)).unwrap())) }
                }
                other => other,
            },
            "cbufferLoadLegacy.i32" => Is::Numbers(vec![0; 4]),
            "atomicBinOp.i64" => {
                let Is::Image { slot, says: Some([4098, 0x105]) } = self.of(with[1]) else { panic!("{:?}", self.of(with[1])) };
                let (x, y, value) = (small(self.int(with[3])), small(self.int(with[4])), self.int(with[6]));
                let old = self.images.get(&(slot, x, y)).copied().unwrap_or(0);
                let new = match self.int(with[2]) {
                    6 => old.min(value),
                    7 => old.max(value),
                    other => panic!("operation {other}"),
                };
                self.images.insert((slot, x, y), new);
                self.done.push((slot, None));
                Is::Int { bits: 64, value: old }
            }
            "textureLoad.i32" => {
                let Is::Image { slot, says: Some([12290, 0x205]) } = self.of(with[1]) else { panic!("{:?}", self.of(with[1])) };
                assert_eq!((self.int(with[0]), self.of(with[2])), (66, Is::Nothing));
                let texel = self.images.get(&(slot, small(self.int(with[3])), small(self.int(with[4])))).copied().unwrap_or(0);
                self.done.push((slot, Some(false)));
                Is::Numbers(vec![texel as u32, (texel >> 32) as u32, 0, 1, 1])
            }
            "textureStore.i32" => {
                let Is::Image { slot, says: Some([12290, 0x205]) } = self.of(with[1]) else { panic!("{:?}", self.of(with[1])) };
                let at = (slot, small(self.int(with[2])), small(self.int(with[3])));
                let [low, high, again, once_more, channels] = [5, 6, 7, 8, 9].map(|i| self.int(with[i]));
                assert_eq!((self.int(with[0]), again, once_more, channels), (67, low, high, 15));
                self.images.insert(at, high << 32 | low);
                self.done.push((slot, Some(true)));
                Is::Nothing
            }
            "discard" => {
                self.given_up |= self.int(with[1]) != 0;
                Is::Nothing
            }
            "storeOutput.f32" => {
                let Is::Float(v) = self.of(with[4]) else { panic!("a colour that is no float") };
                self.colour[self.int(with[3]) as usize] = v;
                Is::Nothing
            }
            "isHelperLane.i1" => Is::Int { bits: 1, value: 0 },
            other => panic!("the machine does not know {other}"),
        }
    }

    fn step(&mut self, i: &Instruction, came_from: Option<Run>, f: &Fragment) -> Is {
        let plain = |n: usize| match i.ops[n] {
            Op::Plain(v) => v,
            other => panic!("{other:?} in place of a plain number"),
        };
        let bits_of = |ty: u64| match self.m.types[ty as usize] {
            Type::Int(bits) => Some(bits),
            _ => None,
        };
        match i.code {
            is::CALL => {
                let (name, with) = self.m.call(i).map(|(n, w)| (n.to_owned(), w.to_vec())).expect("a function of a name");
                self.call(name.strip_prefix("dx.op.").unwrap(), &with, f)
            }
            is::EXTRACT => {
                let Is::Numbers(all) = self.of(i.ops[0]) else { panic!("no numbers to take one from") };
                Is::Int { bits: 32, value: all[plain(1) as usize].into() }
            }
            is::CAST => match (plain(2), self.of(i.ops[0]), bits_of(plain(1))) {
                (0 | 1, Is::Int { value, .. }, Some(bits)) => Is::Int { bits, value: value & mask(bits) },
                (3, Is::Float(v), Some(32)) => Is::Int { bits: 32, value: (v as u32).into() },
                (11, Is::Float(v), Some(32)) => Is::Int { bits: 32, value: v.to_bits().into() },
                (11, Is::Int { bits: 32, value }, None) => Is::Float(f32::from_bits(value as u32)),
                (11, same @ Is::Int { bits: 32, .. }, Some(32)) => same,
                other => panic!("the machine does not know the cast {other:?}"),
            },
            is::BINARY => {
                let (Is::Int { bits, value: a }, Is::Int { bits: same, value: b }) = (self.of(i.ops[0]), self.of(i.ops[1])) else {
                    panic!("arithmetic without whole numbers: {i:?}")
                };
                assert_eq!(bits, same);
                let value = match plain(2) {
                    0 => a.wrapping_add(b),
                    1 => a.wrapping_sub(b),
                    7 => a << b,
                    8 => a >> b,
                    10 => a & b,
                    11 => a | b,
                    12 => a ^ b,
                    other => panic!("the machine does not know the operation {other}"),
                };
                Is::Int { bits, value: value & mask(bits) }
            }
            is::COMPARE => {
                let (a, b) = (self.int(i.ops[0]), self.int(i.ops[1]));
                let holds = match plain(2) {
                    32 => a == b,
                    33 => a != b,
                    34 => a > b,
                    35 => a >= b,
                    36 => a < b,
                    37 => a <= b,
                    other => panic!("the machine does not know the comparison {other}"),
                };
                Is::Int { bits: 1, value: holds.into() }
            }
            is::SELECT => self.of(i.ops[if self.int(i.ops[2]) != 0 { 0 } else { 1 }]),
            is::PHI => {
                let from = i.ops[1..].chunks(2).find(|p| p[1] == Op::Run(came_from.unwrap()));
                self.of(from.expect("a value for the run it comes from")[0])
            }
            other => panic!("the machine does not know the instruction {other}"),
        }
    }

    fn draw(&mut self, f: &Fragment) {
        let (mut at, mut came_from) = (0, None);
        for _ in 0..1000 {
            let (run, all) = &self.m.runs[at];
            // The phis at the beginning of a run take their values at once.
            let phis = all.iter().take_while(|i| i.code == is::PHI).count();
            let values: Vec<_> = all[..phis].iter().map(|i| (i.gives.unwrap(), self.step(i, came_from, f))).collect();
            self.values.extend(values);
            let (last, rest) = all[phis..].split_last().unwrap();
            for i in rest {
                let v = self.step(i, came_from, f);
                if let Some(name) = i.gives {
                    self.values.insert(name, v);
                }
            }
            let to = match (last.code, &last.ops[..]) {
                (is::RETURN, []) => return,
                (is::BRANCH, [to]) => *to,
                (is::BRANCH, [yes, no, when]) => if self.int(*when) != 0 { *yes } else { *no },
                other => panic!("a run that ends with {other:?}"),
            };
            came_from = Some(*run);
            at = self.m.runs.iter().position(|r| Op::Run(r.0) == to).expect("the run it goes to");
        }
        panic!("it does not end");
    }
}

fn mask(bits: u64) -> u64 {
    if bits == 64 { u64::MAX } else { (1 << bits) - 1 }
}

/// What is drawn over each other: few places, few depths, so that many meet.
fn fragments(n: u32) -> impl Iterator<Item = Fragment> {
    let mut state = 0x9E37_79B9u32;
    let mut next = move |below: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 8) % below
    };
    (0..n).map(move |_| Fragment {
        at: [next(4), next(3)],
        depth: next(6) as f32 / 8.0,
        numbers: [next(1000), next(9)],
    })
}

/// The colour of a fragment, whether it was given up, and what it did to which image.
type Drawn = ([f32; 4], bool, Vec<(u64, Option<bool>)>);

/// The images after all of `fragments`, and what became of each.
fn drawn(m: &Module, fragments: impl Iterator<Item = Fragment>) -> (Images, Vec<Drawn>) {
    let mut images: Images = (0..4).flat_map(|x| (0..3).map(move |y| ((1, x, y), u64::MAX))).collect();
    let each = fragments.map(|f| {
        let mut machine = Machine { m, values: HashMap::new(), images: &mut images, colour: [f32::NAN; 4], given_up: false, done: Vec::new() };
        machine.draw(&f);
        (machine.colour, machine.given_up, machine.done)
    });
    let each = each.collect();
    (images, each)
}

#[test]
fn in_order_the_picture_is_the_same() {
    for (console, places) in [(both(), 2), (program(&[&MAXIMUM]), 1), (round_and_round(), 1), (some_given_up(), 1)] {
        for options in options() {
            let own = translate_with(&console, options).expect("a translation").dxil;
            let (ordered, n) = in_order(&own).expect("a program in order");
            assert_eq!(n, places);
            let (before, after) = (read(&own), read(&ordered));
            let (a, b) = (drawn(&before, fragments(3000)), drawn(&after, fragments(3000)));
            assert!(a.0 == b.0, "other images");
            let mut written = 0;
            for ((colour, given_up, was), (same_colour, same_given_up, is)) in a.1.iter().zip(&b.1) {
                assert_eq!((colour.map(f32::to_bits), given_up), (same_colour.map(f32::to_bits), same_given_up));
                // Each operation is a read, and a write or none, of the same image and in the same place among the others.
                let mut is = is.iter().peekable();
                for (slot, what) in was {
                    assert_eq!((what, is.next()), (&None, Some(&(*slot, Some(false)))));
                    written += u32::from(is.next_if_eq(&&(*slot, Some(true))).is_some());
                }
                assert_eq!(is.next(), None);
            }
            // Both ways were taken: some fragments win, more do not.
            let all = b.1.iter().map(|d| d.2.len() as u32).sum::<u32>() - written;
            assert!(written > 20 && written < all / 2, "{written} of {all} written");
        }
    }
}

/// The machine itself against the same picture made without any program.
#[test]
fn the_picture_is_the_right_one() {
    let console = both();
    let (ordered, _) = in_order(&translate_with(&console, Options::default()).unwrap().dxil).unwrap();
    let (images, each) = drawn(&read(&ordered), fragments(3000));
    let mut want: Images = images.keys().map(|&at| (at, if at.0 == 1 { u64::MAX } else { 0 })).collect();
    for (f, (colour, ..)) in fragments(3000).zip(&each) {
        let value = u64::from(f.depth.to_bits()) << 32 | u64::from(f.numbers[0]);
        let nearest = ((f.at[0] ^ f.at[1]) & 7) < f.numbers[1];
        let farthest = f.numbers[0] & 1 == 1;
        if nearest {
            want.entry((0, f.at[0], f.at[1])).and_modify(|t| *t = value.max(*t));
        }
        if farthest {
            want.entry((1, f.at[0], f.at[1])).and_modify(|t| *t = value.min(*t));
        }
        let [a, b] = [nearest, farthest].map(|yes| f32::from(u8::from(yes)));
        assert_eq!(colour, &[a, b, a, b]);
    }
    assert!(images == want);
    assert_eq!(images.len(), 24);
}

#[test]
fn what_has_no_order_is_left_alone() {
    let of = |console: Vec<u8>| in_order(&translate_with(&console, Options::default()).expect("a translation").dxil).map(|r| r.1);
    assert_eq!(of(program(&[&MAXIMUM_READS])), Err("it reads the old value"));
    // One that does and one that does not.
    assert_eq!(of(program(&[&MAXIMUM, &MAXIMUM_READS])), Err("it reads the old value"));
    // The texel beside the pixel, and the one with x and y changed over.
    assert_eq!(of(program(&[&[0x4A0A_0A81], &MAXIMUM])), Err("it is not the pixel's own texel"));
    assert_eq!(of(program(&[&[0x7E0A_0F01, 0x7E0C_0F00], &MAXIMUM])), Err("it is not the pixel's own texel"));
    // `image_atomic_add` on 64 bits, and on 32.
    assert_eq!(of(program(&[&[0xF044_1308, 0x0002_0305]])), Err("it is no minimum or maximum"));
    assert_eq!(of(program(&[&[0xF044_1108, 0x0002_0305]])), Err("no 64-bit minimum or maximum in it"));
    // With locks there is no such operation in it.
    let locks = Options { atomic_locks: true, ..Options::default() };
    let with = translate_with(&program(&[&MAXIMUM]), locks).unwrap();
    assert!(with.view_marks);
    assert_eq!(in_order(&with.dxil).map(|r| r.1), Err("no 64-bit minimum or maximum in it"));
    // A compute program.
    use crate::small_program::{END, LOAD_UAV, UMAX, container, image_atomic};
    let compute = container(&[&LOAD_UAV[..], &image_atomic(UMAX, 3, false), &[END]].concat());
    assert_eq!(of(compute), Err("only a pixel program can go in order"));
}

#[test]
fn the_container_says_what_the_program_needs() {
    let own = translate_with(&both(), Options::default()).unwrap().dxil;
    let (ordered, _) = in_order(&own).unwrap();
    let features = |c: &[u8]| u64::from_le_bytes(part(c, b"SFI0").try_into().unwrap());
    // 64-bit atomics on images and on those from the heap go; ordered views and typed loads of written images come.
    assert_eq!(features(&own) ^ features(&ordered), 0x40_0000 | 0x1000_0000 | 0x1000 | 0x800);
    assert_eq!(features(&ordered) & 0x1000, 0x1000);
    let flags = |c: &[u8]| read(c).flags().unwrap().2;
    assert_eq!(flags(&own) ^ flags(&ordered), 1 << 27 | 1 << 32 | 1 << 18 | 1 << 13);
    assert_eq!(flags(&ordered) & 1 << 18, 1 << 18);
    // The other parts are the same, in the same order.
    let names = |c: &[u8]| parts(c).unwrap().iter().map(|p| *p.0).collect::<Vec<_>>();
    assert_eq!(names(&own), names(&ordered));
    for name in names(&own).iter().filter(|n| !matches!(*n, b"SFI0" | b"DXIL" | b"HASH")) {
        assert!(part(&own, name) == part(&ordered, name), "{name:?}");
    }
    // The hashes are its own.
    let mut again = ordered.clone();
    again[4..20].fill(0);
    winmac_shader::emit::sign_container(&mut again).unwrap();
    assert!(again == ordered && part(&own, b"HASH") != part(&ordered, b"HASH"));
    // It can be read and has nothing left to do.
    assert_eq!(in_order(&ordered).map(|r| r.1), Err("no 64-bit minimum or maximum in it"));
}

#[test]
fn a_program_comes_out_as_it_went_in() {
    for console in [both(), round_and_round(), some_given_up()] {
        for options in options() {
            let own = translate_with(&console, options).unwrap().dxil;
            for container in [&in_order(&own).unwrap().0, &own] {
                let code = &part(container, b"DXIL")[24..];
                assert!(Module::read(code).unwrap().write().unwrap() == code);
            }
        }
    }
}

/// Bytes that are no program are an error, not the end of the game. (A bit of a name, a hash or a number can change and leave a
/// program.)
#[test]
fn a_broken_program_is_an_error() {
    let own = translate_with(&both(), Options::default()).unwrap().dxil;
    let mut errors = 0;
    for at in 0..own.len() {
        let mut broken = own.clone();
        broken[at] ^= 1 << (at % 8);
        errors += u32::from(in_order(&broken).is_err());
        assert!(in_order(&own[..at]).is_err());
    }
    assert!(errors > own.len() as u32 / 4, "{errors} of {}", own.len());
}

#[test]
fn the_switch_gives_way_to_the_gpus_own_atomics() {
    assert_eq!(wanted(Some("1"), false, true), Ok(true));
    assert_eq!(wanted(Some(" 1 "), false, true), Ok(true));
    for off in [None, Some("0"), Some(""), Some("yes")] {
        for (own, locks) in [(false, true), (true, true), (false, false)] {
            assert_eq!(wanted(off, own, locks), Ok(false));
        }
    }
    assert!(wanted(Some("1"), true, true).is_err());
    assert!(wanted(Some("1"), false, false).is_err());
}

#[test]
fn a_layer_for_each_primitive_has_no_order() {
    // A signature of a place and one more output of the meaning given.
    let container = |name: &[u8; 4], meaning: u32| {
        let row = |meaning: u32| [0, 72, 0, meaning, 3, 0, 0x0F, 0];
        let words = [&[2, 8][..], &row(1), &row(meaning), &[u32::from_le_bytes(*b"OUT\0")]].concat();
        let data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let head = [1, 36 + 8 + data.len() as u32, 1, 36];
        let head: Vec<u8> = head.iter().flat_map(|w| w.to_le_bytes()).collect();
        [&b"DXBC"[..], &[0; 16], &head, name, &(data.len() as u32).to_le_bytes(), &data].concat()
    };
    for name in [b"OSG1", b"PSG1"] {
        assert!(layered(&container(name, 4)));
        // Another viewport is the same picture, a clip distance is nothing.
        for other in [0, 2, 5] {
            assert!(!layered(&container(name, other)));
        }
    }
    // What goes into the pixel program does not matter.
    assert!(!layered(&container(b"ISG1", 4)));
    assert!(layered(b"no container"));
}
