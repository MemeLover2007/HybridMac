// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! A translated program taken apart so that it can be changed, and put together again.
//!
//! It is LLVM bitcode as our translator writes it (`winmac_shader::emit`): nested blocks of records, none of them shortened, one
//! function. Values have numbers: first the functions, then the constants, then what the instructions give, each in the order they
//! are written. An instruction names a value by how far back it is, so nothing can be put in between without counting anew. Here
//! every value has a [`Name`] that stays, and the numbers are given at the end.
//!
//! What is not known here is an error, never a guess. And a program is only taken if it comes out byte for byte when nothing is
//! changed ([`Module::read`]).

/// The blocks and records used here, by LLVM's numbers.
pub(super) mod is {
    pub const MODULE: u32 = 8;
    pub const CONSTANTS: u32 = 11;
    pub const FUNCTION: u32 = 12;
    pub const SYMBOLS: u32 = 14;
    pub const METADATA: u32 = 15;
    pub const TYPES: u32 = 17;

    // In the module, and the name of a function among its symbols.
    pub const GLOBAL: u32 = 7;
    pub const DECLARED: u32 = 8;
    pub const VALUE_NAME: u32 = 1;
    // Types.
    pub const COUNT: u32 = 1;
    pub const VOID: u32 = 2;
    pub const INT: u32 = 7;
    pub const POINTER: u32 = 8;
    pub const STRUCT_NAME: u32 = 19;
    pub const STRUCT_NAMED: u32 = 20;
    pub const FUNCTION_TYPE: u32 = 21;
    // Constants.
    pub const SET_TYPE: u32 = 1;
    pub const UNDEF: u32 = 3;
    pub const INTEGER: u32 = 4;
    pub const AGGREGATE: u32 = 7;
    // Metadata.
    pub const TEXT: u32 = 1;
    pub const VALUE: u32 = 2;
    pub const NODE: u32 = 3;
    pub const NAME: u32 = 4;
    pub const NAMED: u32 = 10;
    // Instructions.
    pub const BLOCKS: u32 = 1;
    pub const BINARY: u32 = 2;
    pub const CAST: u32 = 3;
    pub const RETURN: u32 = 10;
    pub const BRANCH: u32 = 11;
    pub const PHI: u32 = 16;
    pub const LOAD: u32 = 20;
    pub const EXTRACT: u32 = 26;
    pub const COMPARE: u32 = 28;
    pub const SELECT: u32 = 29;
    pub const CALL: u32 = 34;
    pub const ATOMIC: u32 = 38;
    pub const ELEMENT: u32 = 43;
    pub const STORE: u32 = 44;
    pub const EXCHANGE: u32 = 46;
}

/// Why a program was left as it was.
pub(super) type No = &'static str;

#[derive(Clone, Debug)]
pub(super) enum Item {
    Block(Block),
    Record(u32, Vec<u64>),
}

/// A block with the width of its marks, as it was read.
#[derive(Clone, Debug)]
pub(super) struct Block {
    pub(super) id: u32,
    width: u32,
    pub(super) items: Vec<Item>,
}

struct Reader<'a> {
    data: &'a [u8],
    /// In bits.
    at: usize,
}

impl Reader<'_> {
    /// The next `n` bits, 32 at most.
    fn fixed(&mut self, n: u32) -> Option<u64> {
        if self.at + n as usize > self.data.len() * 8 {
            return None;
        }
        let rest = &self.data[self.at / 8..];
        let mut word = [0; 8];
        let n_bytes = rest.len().min(8);
        word[..n_bytes].copy_from_slice(&rest[..n_bytes]);
        let v = u64::from_le_bytes(word) >> (self.at % 8) & ((1 << n) - 1);
        self.at += n as usize;
        Some(v)
    }

    /// A number in pieces of `n` bits, whose first bit says whether another follows.
    fn pieces(&mut self, n: u32) -> Option<u64> {
        let more = 1u64 << (n - 1);
        let (mut v, mut shift) = (0, 0);
        loop {
            let piece = self.fixed(n)?;
            if shift >= 64 {
                return None;
            }
            v |= (piece & (more - 1)) << shift;
            if piece & more == 0 {
                return Some(v);
            }
            shift += n - 1;
        }
    }

    fn align(&mut self) {
        self.at = self.at.next_multiple_of(32);
    }

    /// The block that begins here, its mark already read.
    fn block(&mut self, depth: u32) -> Option<Block> {
        let id = self.pieces(8)?.try_into().ok()?;
        let width: u32 = self.pieces(4)?.try_into().ok()?;
        self.align();
        self.fixed(32)?;
        if !(2..=32).contains(&width) || depth > 4 {
            return None;
        }
        let mut items = Vec::new();
        loop {
            match self.fixed(width)? {
                0 => {
                    self.align();
                    return Some(Block { id, width, items });
                }
                1 => items.push(Item::Block(self.block(depth + 1)?)),
                3 => {
                    let code = self.pieces(6)?.try_into().ok()?;
                    let n = self.pieces(6)?;
                    let ops = (0..n).map(|_| self.pieces(6)).collect::<Option<_>>()?;
                    items.push(Item::Record(code, ops));
                }
                // The translator shortens no record.
                _ => return None,
            }
        }
    }
}

#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
    word: u64,
    bits: u32,
}

impl Writer {
    fn fixed(&mut self, v: u64, n: u32) {
        self.word |= v << self.bits;
        self.bits += n;
        if self.bits >= 32 {
            self.bytes.extend_from_slice(&(self.word as u32).to_le_bytes());
            self.word >>= 32;
            self.bits -= 32;
        }
    }

    fn pieces(&mut self, mut v: u64, n: u32) {
        let more = 1u64 << (n - 1);
        while v >= more {
            self.fixed(v & (more - 1) | more, n);
            v >>= n - 1;
        }
        self.fixed(v, n);
    }

    fn align(&mut self) {
        if self.bits > 0 {
            self.fixed(0, 32 - self.bits);
        }
    }

    /// `block` inside one whose marks are `outer` bits wide.
    fn block(&mut self, block: &Block, outer: u32) {
        self.fixed(1, outer);
        self.pieces(block.id.into(), 8);
        self.pieces(block.width.into(), 4);
        self.align();
        let length = self.bytes.len();
        self.bytes.extend_from_slice(&[0; 4]);
        for item in &block.items {
            match item {
                Item::Block(b) => self.block(b, block.width),
                Item::Record(code, ops) => {
                    self.fixed(3, block.width);
                    self.pieces((*code).into(), 6);
                    self.pieces(ops.len() as u64, 6);
                    for &op in ops {
                        self.pieces(op, 6);
                    }
                }
            }
        }
        self.fixed(0, block.width);
        self.align();
        let words = ((self.bytes.len() - length) / 4 - 1) as u32;
        self.bytes[length..length + 4].copy_from_slice(&words.to_le_bytes());
    }
}

const MAGIC: &[u8] = b"BC\xC0\xDE";

fn read(bitcode: &[u8]) -> Option<Block> {
    if !bitcode.starts_with(MAGIC) {
        return None;
    }
    let mut r = Reader { data: bitcode, at: 32 };
    if r.fixed(2)? != 1 {
        return None;
    }
    let module = r.block(0)?;
    (module.id == is::MODULE && r.at == bitcode.len() * 8).then_some(module)
}

fn write(module: &Block) -> Vec<u8> {
    let mut w = Writer { bytes: MAGIC.to_vec(), ..Default::default() };
    w.block(module, 2);
    w.bytes
}

/// A value: a function, a constant or what an instruction gives. As numbered in what was read; new ones follow.
pub(super) type Name = u32;
/// A run of instructions with one way in and its branch at the end, the same way.
pub(super) type Run = u32;

/// What an instruction holds at one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Op {
    Plain(u64),
    Value(Name),
    /// A value that comes from another run, maybe a later one (a phi's).
    From(Name),
    Run(Run),
}

#[derive(Clone, Debug)]
pub(super) struct Instruction {
    pub(super) code: u32,
    pub(super) ops: Vec<Op>,
    /// The value it gives, if it gives one.
    pub(super) gives: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Type {
    Void,
    Int(u64),
    Function { gives: u64, takes: Vec<u64> },
    /// Of this name, with these fields.
    Struct(String, Vec<u64>),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Constant {
    Int { ty: u64, value: i64 },
    /// Its first two fields, if they are all it has.
    Pair { ty: u64, fields: [Name; 2] },
    Other { ty: u64 },
}

#[derive(Debug)]
pub(super) struct Module {
    block: Block,
    pub(super) types: Vec<Type>,
    /// Name, type of every function (after `globals` variables), old ones first.
    pub(super) functions: Vec<(String, u64)>,
    globals: u32,
    old_functions: usize,
    /// The old constants, and records for the new ones, each with its name.
    constants: Vec<Constant>,
    new_constants: Vec<(u64, Item, Name)>,
    new_types: Vec<Item>,
    /// `main`: its runs in the order they are written.
    pub(super) runs: Vec<(Run, Vec<Instruction>)>,
    /// The first names and numbers nothing has yet.
    names: Name,
    run_names: Run,
    /// Constants in the metadata that another one takes the place of.
    swapped: Vec<(Name, Name)>,
}

/// LLVM's numbers with a sign: the sign is the lowest bit.
fn signed(v: i64) -> u64 {
    if v >= 0 { (v as u64) << 1 } else { v.unsigned_abs() << 1 | 1 }
}

fn unsigned(v: u64) -> i64 {
    let size = (v >> 1) as i64;
    if v & 1 == 0 { size } else { -size }
}

fn text(ops: &[u64]) -> Option<String> {
    ops.iter().map(|&c| u8::try_from(c).ok().filter(u8::is_ascii).map(char::from)).collect()
}

fn letters(s: &str) -> impl Iterator<Item = u64> {
    s.bytes().map(u64::from)
}

impl Block {
    fn records(&self) -> impl Iterator<Item = (u32, &[u64])> {
        self.items.iter().filter_map(|i| match i {
            Item::Record(code, ops) => Some((*code, ops.as_slice())),
            Item::Block(_) => None,
        })
    }

    fn blocks(&self, id: u32) -> impl Iterator<Item = &Block> {
        self.items.iter().filter_map(move |i| match i {
            Item::Block(b) if b.id == id => Some(b),
            _ => None,
        })
    }

    /// The one block `id` in here.
    fn only(&self, id: u32) -> Result<&Block, No> {
        let mut all = self.blocks(id);
        match (all.next(), all.next()) {
            (Some(b), None) => Ok(b),
            _ => Err("the program is laid out otherwise than the translator does it"),
        }
    }
}

impl Module {
    pub(super) fn read(bitcode: &[u8]) -> Result<Module, No> {
        let block = read(bitcode).ok_or("the program's bitcode is of another kind than the translator's")?;
        if write(&block) != bitcode {
            return Err("the program does not come out as it went in");
        }
        let types = types(block.only(is::TYPES)?)?;
        let globals = block.records().filter(|r| r.0 == is::GLOBAL).count() as u32;
        let declared: Vec<u64> = block
            .records()
            .filter(|r| r.0 == is::DECLARED)
            .map(|(_, ops)| ops.first().copied().ok_or("a function without a type"))
            .collect::<Result<_, _>>()?;
        let mut functions: Vec<(String, u64)> = declared.iter().map(|&ty| (String::new(), ty)).collect();
        for (_, ops) in block.only(is::SYMBOLS)?.records() {
            let (&at, name) = ops.split_first().ok_or("a value without a name")?;
            if let Some(f) = (at as usize).checked_sub(globals as usize).and_then(|at| functions.get_mut(at)) {
                f.0 = text(name).ok_or("a name of other letters")?;
            }
        }
        let constants = constants(block.only(is::CONSTANTS)?)?;
        let base = globals + (functions.len() + constants.len()) as u32;
        let mut module = Module {
            types,
            old_functions: functions.len(),
            functions,
            globals,
            constants,
            new_constants: Vec::new(),
            new_types: Vec::new(),
            runs: Vec::new(),
            names: base,
            run_names: 0,
            swapped: Vec::new(),
            block,
        };
        module.read_runs()?;
        Ok(module)
    }

    fn read_runs(&mut self) -> Result<(), No> {
        let function = self.block.only(is::FUNCTION)?.clone();
        let mut records = function.records();
        let Some((is::BLOCKS, &[count])) = records.next() else { return Err("a function that does not say how long it is") };
        let mut run = Vec::new();
        for (code, ops) in records {
            let i = self.instruction(code, ops).ok_or("an instruction the translator does not write")?;
            self.names += u32::from(i.gives.is_some());
            run.push(i);
            if matches!(code, is::RETURN | is::BRANCH) {
                self.runs.push((self.run_names, std::mem::take(&mut run)));
                self.run_names += 1;
            }
        }
        if !run.is_empty() || u64::from(self.run_names) != count || function.items.len() != function.records().count() {
            return Err("a function of another length than it says");
        }
        Ok(())
    }

    /// The record of an instruction whose value, if it gives one, is the next.
    fn instruction(&self, code: u32, ops: &[u64]) -> Option<Instruction> {
        let next = i64::from(self.names);
        let value = |&v: &u64| {
            let back = i64::try_from(v).ok().filter(|b| (1..=next).contains(b))?;
            Some(Op::Value((next - back) as Name))
        };
        let run = |&v: &u64| v.try_into().ok().map(Op::Run);
        let plain = |&v: &u64| Some(Op::Plain(v));
        // How many values stand first, how many plain numbers after them.
        let all = |values: usize, numbers: usize| -> Option<Vec<Op>> {
            if ops.len() != values + numbers {
                return None;
            }
            ops[..values].iter().map(value).chain(ops[values..].iter().map(plain)).collect()
        };
        let gives = !matches!(code, is::RETURN | is::BRANCH | is::STORE);
        let (ops, gives) = match code {
            is::BINARY | is::COMPARE => (all(2, 1)?, gives),
            is::CAST => (all(1, 2)?, gives),
            is::RETURN => (all(0, 0)?, gives),
            is::LOAD => (all(1, 3)?, gives),
            is::EXTRACT => (all(1, 1)?, gives),
            is::SELECT => (all(3, 0)?, gives),
            is::STORE => (all(2, 2)?, gives),
            is::ATOMIC => (all(2, 4)?, gives),
            is::EXCHANGE => (all(3, 5)?, gives),
            is::BRANCH => match ops {
                [to] => (vec![run(to)?], gives),
                [yes, no, when] => (vec![run(yes)?, run(no)?, value(when)?], gives),
                _ => return None,
            },
            is::PHI => {
                let (ty, from) = ops.split_first()?;
                let mut all = vec![Op::Plain(*ty)];
                let (pairs, []) = from.as_chunks::<2>() else { return None };
                for [v, r] in pairs {
                    let at = next.checked_sub(unsigned(*v)).filter(|&at| at >= 0)?;
                    all.extend([Op::From(at.try_into().ok()?), run(r)?]);
                }
                (all, gives)
            }
            is::ELEMENT => {
                let [inside, ty, values @ ..] = ops else { return None };
                let mut all = vec![Op::Plain(*inside), Op::Plain(*ty)];
                all.extend(values.iter().map(value).collect::<Option<Vec<_>>>()?);
                (all, gives)
            }
            is::CALL => {
                // No attributes at the call, the type of the function told.
                let [0, 0x8000, ty, values @ ..] = ops else { return None };
                let Type::Function { gives, takes } = self.types.get(*ty as usize)? else { return None };
                if values.len() != takes.len() + 1 {
                    return None;
                }
                let mut all = vec![Op::Plain(0), Op::Plain(0x8000), Op::Plain(*ty)];
                all.extend(values.iter().map(value).collect::<Option<Vec<_>>>()?);
                (all, self.types.get(*gives as usize)? != &Type::Void)
            }
            _ => return None,
        };
        Some(Instruction { code, ops, gives: gives.then_some(self.names) })
    }

    pub(super) fn new_name(&mut self) -> Name {
        self.names += 1;
        self.names - 1
    }

    /// The function `at` in the list, as a value.
    fn function_name(&self, at: usize) -> Name {
        // Behind the old ones the numbers are the constants': a new one's name is one of its own.
        if at < self.old_functions { self.globals + at as u32 } else { Name::MAX - (at - self.old_functions) as u32 }
    }

    /// The name of the function an instruction calls, and what it is called with.
    pub(super) fn call<'a>(&'a self, i: &'a Instruction) -> Option<(&'a str, &'a [Op])> {
        let (is::CALL, [_, _, _, Op::Value(f), with @ ..]) = (i.code, i.ops.as_slice()) else { return None };
        let at = f.checked_sub(self.globals)? as usize;
        Some((self.functions.get(at).filter(|_| at < self.old_functions)?.0.as_str(), with))
    }

    /// The function `name` of this type, declared if it is not (with the attributes `with`), as a value.
    pub(super) fn function(&mut self, name: &str, ty: u64, with: u64) -> Result<Name, No> {
        if let Some(at) = self.functions.iter().position(|f| f.0 == name) {
            return if self.functions[at].1 == ty { Ok(self.function_name(at)) } else { Err("a function of another type") };
        }
        self.functions.push((name.to_owned(), ty));
        let record = Item::Record(is::DECLARED, vec![ty, 0, 1, 0, with, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        // Behind the last one that is declared.
        let after = |i: &Item| matches!(i, Item::Record(is::DECLARED, _));
        let at = self.block.items.iter().rposition(after).ok_or("no function in the program")? + 1;
        self.block.items.insert(at, record);
        Ok(self.function_name(self.functions.len() - 1))
    }

    /// The number of a type, added if there is none like it.
    pub(super) fn ty(&mut self, ty: Type) -> Result<u64, No> {
        if let Some(at) = self.types.iter().position(|t| *t == ty) {
            return Ok(at as u64);
        }
        self.new_types.extend(match &ty {
            Type::Void => vec![Item::Record(is::VOID, Vec::new())],
            Type::Int(bits) => vec![Item::Record(is::INT, vec![*bits])],
            Type::Function { gives, takes } => {
                vec![Item::Record(is::FUNCTION_TYPE, [0, *gives].iter().chain(takes).copied().collect())]
            }
            Type::Struct(name, fields) => vec![
                Item::Record(is::STRUCT_NAME, letters(name).collect()),
                Item::Record(is::STRUCT_NAMED, std::iter::once(0).chain(fields.iter().copied()).collect()),
            ],
            Type::Other => return Err("a type of no known kind"),
        });
        self.types.push(ty);
        let at = self.types.len() as u64 - 1;
        if matches!(self.types.last(), Some(Type::Function { .. })) {
            // A function is a pointer to its type, and the translator lists that too.
            self.new_types.push(Item::Record(is::POINTER, vec![at, 0]));
            self.types.push(Type::Other);
        }
        Ok(at)
    }

    /// The old constant `name`.
    pub(super) fn constant(&self, name: Name) -> Option<Constant> {
        let at = name.checked_sub(self.globals + self.old_functions as u32)?;
        self.constants.get(at as usize).copied()
    }

    /// The value of a whole number among the old constants.
    pub(super) fn int(&self, op: Op) -> Option<i64> {
        match op {
            Op::Value(name) => match self.constant(name)? {
                Constant::Int { value, .. } => Some(value),
                _ => None,
            },
            _ => None,
        }
    }

    fn add_constant(&mut self, ty: u64, record: Item) -> Name {
        let name = self.new_name();
        self.new_constants.push((ty, record, name));
        name
    }

    pub(super) fn new_int(&mut self, ty: u64, value: i64) -> Name {
        self.add_constant(ty, Item::Record(is::INTEGER, vec![signed(value)]))
    }

    pub(super) fn new_undef(&mut self, ty: u64) -> Name {
        self.add_constant(ty, Item::Record(is::UNDEF, Vec::new()))
    }

    pub(super) fn new_pair(&mut self, ty: u64, fields: [Name; 2]) -> Name {
        self.add_constant(ty, Item::Record(is::AGGREGATE, fields.map(u64::from).to_vec()))
    }

    /// Splits run `at` behind its first `keep` instructions: they stay, the rest becomes a run of its own right behind it, with
    /// room for `between` others before that. Gives the names of the new runs, the last being the rest's. The first is left
    /// without a branch.
    pub(super) fn split(&mut self, at: usize, keep: usize, between: usize) -> Vec<Run> {
        let old = self.runs[at].0;
        let rest = self.runs[at].1.split_off(keep);
        let names: Vec<Run> = (0..=between as Run).map(|n| self.run_names + n).collect();
        self.run_names += names.len() as Run;
        let last = names[between];
        // What came from the old run comes from its last part now, where its branch is.
        for i in self.runs.iter_mut().flat_map(|r| &mut r.1).filter(|i| i.code == is::PHI) {
            for op in &mut i.ops {
                if *op == Op::Run(old) {
                    *op = Op::Run(last);
                }
            }
        }
        let new = names[..between].iter().map(|&n| (n, Vec::new())).chain([(last, rest)]);
        self.runs.splice(at + 1..at + 1, new);
        names
    }

    /// The whole number of the entry's shader flags in the metadata, and the constant it is.
    pub(super) fn flags(&self) -> Option<(Name, u64, i64)> {
        let node = |at: u64| self.metadata().nth(usize::try_from(at.checked_sub(1)?).ok()?);
        let value = |at: u64| match node(at)? {
            (is::VALUE, &[_, v]) => self.constant(v.try_into().ok()?).map(|c| (v as Name, c)),
            _ => None,
        };
        let entry = node(self.named("dx.entryPoints")? + 1)?;
        let (is::NODE, &[_, _, _, _, more]) = entry else { return None };
        let (is::NODE, more) = node(more)? else { return None };
        more.as_chunks::<2>().0.iter().find_map(|&[what, is]| match (value(what)?.1, value(is)?) {
            (Constant::Int { value: 0, .. }, (name, Constant::Int { ty, value })) => Some((name, ty, value)),
            _ => None,
        })
    }

    /// The input elements with this kind of meaning, by their number.
    pub(super) fn inputs(&self, kind: i64) -> Option<Vec<i64>> {
        let node = |at: u64| self.metadata().nth(usize::try_from(at.checked_sub(1)?).ok()?);
        let int = |at: u64| match node(at)? {
            (is::VALUE, &[_, v]) => self.int(Op::Value(v.try_into().ok()?)),
            _ => None,
        };
        let entry = node(self.named("dx.entryPoints")? + 1)?;
        let (is::NODE, &[_, _, signatures, _, _]) = entry else { return None };
        let (is::NODE, &[inputs, _, _]) = node(signatures)? else { return None };
        let (is::NODE, all) = node(inputs)? else { return None };
        let mut found = Vec::new();
        for &e in all {
            let (is::NODE, &[number, _, _, meaning, ..]) = node(e)? else { return None };
            if int(meaning)? == kind {
                found.push(int(number)?);
            }
        }
        Some(found)
    }

    /// The numbered metadata: texts, values and nodes.
    fn metadata(&self) -> impl Iterator<Item = (u32, &[u64])> {
        self.block
            .blocks(is::METADATA)
            .flat_map(Block::records)
            .filter(|r| matches!(r.0, is::TEXT | is::VALUE | is::NODE))
    }

    /// The first node of the list `name`.
    fn named(&self, name: &str) -> Option<u64> {
        let mut records = self.block.blocks(is::METADATA).flat_map(Block::records);
        while let Some((code, ops)) = records.next() {
            if code == is::NAME && ops.iter().copied().eq(letters(name)) {
                let (is::NAMED, nodes) = records.next()? else { return None };
                return nodes.first().copied();
            }
        }
        None
    }

    /// Where the metadata has the constant `old`, it has `new` from here on.
    pub(super) fn swap_in_metadata(&mut self, old: Name, new: Name) {
        self.swapped.push((old, new));
    }

    /// The program with every value and run numbered anew.
    pub(super) fn write(mut self) -> Result<Vec<u8>, No> {
        let first = self.globals + self.old_functions as u32;
        let new_functions = (self.functions.len() - self.old_functions) as u32;
        let old_constants = self.constants.len() as u32;
        let mut numbers = std::collections::HashMap::new();
        let mut next = first;
        for n in 0..new_functions {
            numbers.insert(Name::MAX - n, next);
            next += 1;
        }
        for n in 0..old_constants {
            numbers.insert(first + n, next);
            next += 1;
        }
        for (_, _, name) in &self.new_constants {
            numbers.insert(*name, next);
            next += 1;
        }
        let begin = next;
        for i in self.runs.iter().flat_map(|r| &r.1) {
            if let Some(name) = i.gives {
                if numbers.insert(name, next).is_some() {
                    return Err("a value twice");
                }
                next += 1;
            }
        }
        let number = |name: Name| if name < first { Ok(name) } else { numbers.get(&name).copied().ok_or("a value that is nowhere") };

        // The function.
        let places: std::collections::HashMap<Run, u64> = self.runs.iter().zip(0..).map(|(r, at)| (r.0, at)).collect();
        let mut items = vec![Item::Record(is::BLOCKS, vec![self.runs.len() as u64])];
        let mut now = begin;
        for i in self.runs.iter().flat_map(|r| &r.1) {
            let ops = i.ops.iter().map(|op| match *op {
                Op::Plain(v) => Ok(v),
                Op::Value(name) => match now.checked_sub(number(name)?) {
                    Some(back @ 1..) => Ok(back.into()),
                    _ => Err("a value before it is there"),
                },
                Op::From(name) => Ok(signed(i64::from(now) - i64::from(number(name)?))),
                Op::Run(run) => places.get(&run).copied().ok_or("a branch to nowhere"),
            });
            items.push(Item::Record(i.code, ops.collect::<Result<_, No>>()?));
            now += u32::from(i.gives.is_some());
        }

        // What lies before it.
        let types = self.types.len() as u64;
        let mut new_types = Some(self.new_types);
        let names = &self.functions[self.old_functions..];
        for item in &mut self.block.items {
            let Item::Block(b) = item else { continue };
            match b.id {
                is::FUNCTION => b.items = std::mem::take(&mut items),
                is::TYPES => {
                    b.items.extend(new_types.take().unwrap_or_default());
                    let Some(Item::Record(is::COUNT, count)) = b.items.first_mut() else { return Err("types that are not counted") };
                    *count = vec![types];
                }
                is::SYMBOLS => {
                    for ((name, _), at) in names.iter().zip(first..) {
                        b.items.push(Item::Record(is::VALUE_NAME, std::iter::once(at.into()).chain(letters(name)).collect()));
                    }
                }
                is::CONSTANTS => {
                    let mut of = None;
                    for (ty, record, _) in &self.new_constants {
                        if of != Some(*ty) {
                            b.items.push(Item::Record(is::SET_TYPE, vec![*ty]));
                            of = Some(*ty);
                        }
                        b.items.push(record.clone());
                    }
                    for i in &mut b.items {
                        if let Item::Record(is::AGGREGATE, ops) = i {
                            for op in ops {
                                *op = number(*op as Name)?.into();
                            }
                        }
                    }
                }
                is::METADATA => {
                    for i in &mut b.items {
                        if let Item::Record(is::VALUE, ops) = i {
                            let [_, value] = ops.as_mut_slice() else { return Err("metadata of another shape") };
                            let old = *value as Name;
                            let new = self.swapped.iter().find(|s| s.0 == old).map_or(old, |s| s.1);
                            *value = number(new)?.into();
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(write(&self.block))
    }
}

fn types(block: &Block) -> Result<Vec<Type>, No> {
    let mut all = Vec::new();
    let mut name = None;
    let mut records = block.records();
    let Some((is::COUNT, &[count])) = records.next() else { return Err("types that are not counted") };
    for (code, ops) in records {
        all.push(match (code, ops) {
            (is::VOID, _) => Type::Void,
            (is::INT, &[bits]) => Type::Int(bits),
            (is::STRUCT_NAME, _) => {
                name = text(ops);
                continue;
            }
            (is::STRUCT_NAMED, [0, fields @ ..]) => Type::Struct(name.take().ok_or("a structure without its name")?, fields.to_vec()),
            (is::FUNCTION_TYPE, [0, gives, takes @ ..]) => Type::Function { gives: *gives, takes: takes.to_vec() },
            _ => Type::Other,
        });
    }
    if all.len() as u64 != count { Err("types that are counted wrong") } else { Ok(all) }
}

fn constants(block: &Block) -> Result<Vec<Constant>, No> {
    let mut all = Vec::new();
    let mut ty = None;
    for (code, ops) in block.records() {
        if let (is::SET_TYPE, &[t]) = (code, ops) {
            ty = Some(t);
            continue;
        }
        let ty = ty.ok_or("a constant without a type")?;
        all.push(match (code, ops) {
            (is::INTEGER, &[v]) => Constant::Int { ty, value: unsigned(v) },
            (is::AGGREGATE, &[a, b]) => Constant::Pair { ty, fields: [a as Name, b as Name] },
            _ => Constant::Other { ty },
        });
    }
    Ok(all)
}
