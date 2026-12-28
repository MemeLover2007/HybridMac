//! mac (`WINMAC_M4_VIS_ALIAS=3`): which GPU addresses of the title's memory work was given, and what for.
//!
//! [`super::one_address`] (`=2`) keeps `MTL4VisibilityOptionResourceAlias` at every barrier about memory that HAS two GPU
//! addresses. The option matters only where work writes bytes through one of them and other work reads or writes the same
//! bytes through another. With `=3` it stays at those barriers alone.
//!
//! **Marks.** Every GPU address of title memory that leaves the layer (a buffer view, a root view, a command's buffer and
//! offset) is noted first, with whether work reads or writes through it ([`mark`]): one bit for 256 bytes, by GPU address, so
//! the buffer over some memory and each span over it have marks of their own. Where a range ends inside such a line, the marks
//! are for 16 bytes there ([`Fine`]): two of the title's buffers side by side, one of them seen through a span, share a line but
//! no byte. A mark stays as long as the Metal buffer. Where a length is not known, it runs to the end of the title's buffer, and
//! where none is known, to where the next one begins, or to the end of what holds the address.
//!
//! **Clash.** Bytes that one address was given for writing and another one for anything are marked as such, for all their
//! addresses. A barrier needs the option if what it names has such bytes ([`clash`]). Stages, accesses and layouts do not matter:
//! whoever reads through an address was given it. Two addresses that only read, and memory with one address, never need it.
//!
//! **Programs and commands.** A program may write through its view whenever it runs, and nobody says when: as long as there are
//! bytes that clash and that a program may write, every barrier about everything needs the option, and so does each between two
//! lists and two submissions, where the title need not name what it wrote ([`none`]). A copy or a clear says what it writes: if
//! that has such bytes, the command itself has the option, before it and behind it ([`Stream::NEAR`]). Where nothing else writes
//! them, that is all they need. (Before this, less than a KiB that two copies wrote in a minute put it on 30 barriers a frame.)
//!
//! **New clashes** count [`changed`] up. What a submission says of its barriers and commands holds for the count it was said at; if
//! it is another one when all its addresses are known, the whole submission has the option everywhere ([`widen`]). And the next
//! ones begin with it: what wrote the bytes before did not know of the other address ([`submission`]).
//!
//! **Addresses that go.** A buffer over title memory, or a span, may go while the title goes on with what was written through
//! it: from then on that has another address, and the marks of the old one are nobody's. If it was given for writing, the next
//! batch of lists begins with the option ([`gone`]); what clashed with nothing but that address does no longer ([`shown_once`]).
//!
//! **Computed addresses.** A program that finds title memory through the page table may reach any page of it, always through the
//! wrap's own address. It has no marks: the library keeps the option before and after it ([`Stream::ANY_MEMORY`]).
//!
//! **Watch.** Every few seconds a thread of its own reads the addresses in the shader-visible heaps, and a submission those of
//! the title's in its arguments, as they go to the library ([`seen`]). One without a mark would be a place this file does not
//! know: from then on every barrier has the option, and the log says so ([`distrust`]).

use super::stream::{Kind, Stream};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Whether marks are kept and barriers go by them: with `WINMAC_M4_VIS_ALIAS=3`; as 2 only with `WINMAC_ECL_BARRIER=1`
/// ([`super::one_address::on`]), and not with the switch whose tags take the bits of a barrier's word that [`Stream::NEAR`]
/// needs. With any other value nothing here runs, and every word is what it was without it.
#[inline]
pub(crate) fn on() -> bool {
    #[cfg(test)]
    if let Some(on) = FORCED.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if std::env::var("WINMAC_M4_VIS_ALIAS").unwrap_or_default().trim() != "3" {
            return false;
        }
        let on = super::one_address::on() && !crate::switch::on("WINMAC_M4_CLAMP_HOIST_DIAG");
        tracing::info!(
            target: "winmac_gpu::metal",
            on,
            "WINMAC_M4_VIS_ALIAS=3: only barriers about bytes written through one GPU address and used through another have MTL4VisibilityOptionResourceAlias (needs WINMAC_ECL_BARRIER=1, not with WINMAC_M4_CLAMP_HOIST_DIAG=1)"
        );
        on
    })
}

#[cfg(test)]
thread_local! {
    /// What [`on`] says on this thread.
    pub(crate) static FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// What an address is given for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Use {
    /// A constant buffer view, a shader-resource view, an unordered one.
    Constants,
    View,
    ViewWrites,
    /// A root view by address, or through the pairs of the heap.
    Root,
    RootWrites,
    Vertices,
    Indices,
    /// The records and the count of an indirect call.
    Counts,
    /// A copy's source (a buffer's, or a texture's upload), its destination (a buffer's, or a texture's download).
    From,
    To,
    Clear,
    /// Read for a ray tracing structure: a build's, a decoding pass's, a copy of positions.
    Rays,
    /// Not said: taken as read and written.
    Any,
}

impl Use {
    const ALL: [Use; 13] = [
        Use::Constants,
        Use::View,
        Use::ViewWrites,
        Use::Root,
        Use::RootWrites,
        Use::Vertices,
        Use::Indices,
        Use::Counts,
        Use::From,
        Use::To,
        Use::Clear,
        Use::Rays,
        Use::Any,
    ];

    /// A view of either kind.
    #[inline]
    pub(crate) fn view(unordered: bool) -> Use {
        if unordered { Use::ViewWrites } else { Use::View }
    }

    #[inline]
    pub(crate) fn root(unordered: bool) -> Use {
        if unordered { Use::RootWrites } else { Use::Root }
    }

    #[inline]
    fn reads(self) -> bool {
        !matches!(self, Use::To | Use::Clear)
    }

    #[inline]
    fn writes(self) -> bool {
        self.any_time() || matches!(self, Use::To | Use::Clear)
    }

    /// Whether a program writes there, or whoever does is not known: nobody says when. ([`Use::To`] and [`Use::Clear`] are of a
    /// command that names the place: `Stream::gives`.)
    #[inline]
    fn any_time(self) -> bool {
        matches!(self, Use::ViewWrites | Use::RootWrites | Use::Any)
    }
}

/// Bytes a row stands for: a page of the GPU's, to which every buffer over title memory is aligned.
const ROW: u64 = 16 << 10;
/// Bytes a bit of a row stands for, and one of [`Fine`].
const LINE: u64 = 256;
const PART: u64 = LINE / 16;
/// Bytes of a chunk of the table, and of a block of a chunk whose marks are known together.
const CHUNK: u64 = 256 << 20;
const BLOCK: u64 = 4 << 20;
const ROWS: usize = (CHUNK / ROW) as usize;
const BLOCKS: usize = (CHUNK / BLOCK) as usize;
/// Chunks of the GPU's address space the table can hold: 16 TiB.
const CHUNKS: usize = 1 << 16;

/// The marks of 16 KiB from one GPU address.
#[repr(C)]
struct Row {
    read: AtomicU64,
    write: AtomicU64,
    /// Of the lines written, those a program may write at any time ([`Use::any_time`]).
    any_time: AtomicU64,
    /// Lines that need the option ([`Twice::settle`]).
    clash: AtomicU64,
    /// Of these, the ones a program may write at any time, through any of their addresses.
    loose: AtomicU64,
    /// 1: the same bytes have another address.
    twice: AtomicU32,
    /// The [`Use`]s it was given for, as bits; for the log.
    uses: AtomicU32,
    /// The marks of lines a range ended in; null as long as there are none.
    fine: AtomicPtr<Fine>,
}

/// The marks of a row's lines that a range covers in part: a bit for 16 bytes. A line's own bit ([`Row::read`], [`Row::write`])
/// stands for all of them.
#[repr(C)]
struct Fine {
    read: [AtomicU16; (ROW / LINE) as usize],
    write: [AtomicU16; (ROW / LINE) as usize],
}

impl Fine {
    /// The lines with any marks.
    fn lines(&self) -> u64 {
        let marked = |k: &usize| (self.read[*k].load(Ordering::SeqCst) | self.write[*k].load(Ordering::SeqCst)) != 0;
        (0..self.read.len()).filter(marked).fold(0, |l, k| l | 1 << k)
    }
}

impl Row {
    #[inline]
    fn fine(&self) -> Option<&'static Fine> {
        // SAFETY: null, or marks that are never freed.
        unsafe { self.fine.load(Ordering::Acquire).as_ref() }
    }

    /// [`Row::fine`], made if there are none.
    fn fine_made(&self) -> &'static Fine {
        if let Some(fine) = self.fine() {
            return fine;
        }
        let none = || std::array::from_fn(|_| AtomicU16::new(0));
        let new = Box::into_raw(Box::new(Fine { read: none(), write: none() }));
        match self.fine.compare_exchange(std::ptr::null_mut(), new, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => {
                FINES.fetch_add(1, Ordering::Relaxed);
                // SAFETY: just made, never freed from here on.
                unsafe { &*new }
            }
            Err(there) => {
                // SAFETY: `new` was seen by nobody; the other one is never freed.
                unsafe {
                    drop(Box::from_raw(new));
                    &*there
                }
            }
        }
    }

    /// Which 16 bytes of line `line` work reads through this address, and which it writes.
    fn parts(&self, line: usize) -> (u16, u16) {
        let whole = |word: &AtomicU64| if word.load(Ordering::SeqCst) >> line & 1 != 0 { !0 } else { 0 };
        let (read, write) = self.fine().map_or((0, 0), |f| (f.read[line].load(Ordering::SeqCst), f.write[line].load(Ordering::SeqCst)));
        (whole(&self.read) | read, whole(&self.write) | write)
    }

    /// Whether anything was given through this address for writing.
    fn written(&self) -> bool {
        self.write.load(Ordering::SeqCst) != 0 || self.fine().is_some_and(|f| f.write.iter().any(|w| w.load(Ordering::SeqCst) != 0))
    }
}

#[repr(C)]
struct Chunk {
    rows: [Row; ROWS],
    /// Of each block, 1: every line is marked as read, 2: as written, 4: as written at any time.
    full: [AtomicU32; BLOCKS],
}

/// How many rows have [`Fine`] marks; for the log.
static FINES: AtomicU64 = AtomicU64::new(0);
static TABLE: [AtomicPtr<Chunk>; CHUNKS] = [const { AtomicPtr::new(std::ptr::null_mut()) }; CHUNKS];

/// The chunk of `gpu`, none if nothing in it was marked yet.
#[inline]
fn chunk(gpu: u64) -> Option<&'static Chunk> {
    let slot = TABLE.get((gpu / CHUNK) as usize)?;
    // SAFETY: null, or a chunk that is never freed.
    unsafe { slot.load(Ordering::Acquire).as_ref() }
}

/// [`chunk`], made if there is none; `None` beyond what the table holds.
#[inline]
fn chunk_made(gpu: u64) -> Option<&'static Chunk> {
    if let Some(c) = chunk(gpu) {
        return Some(c);
    }
    let slot = TABLE.get((gpu / CHUNK) as usize)?;
    // SAFETY: not of size 0; zeros are a chunk without marks.
    let new = unsafe { std::alloc::alloc_zeroed(std::alloc::Layout::new::<Chunk>()) }.cast::<Chunk>();
    if new.is_null() {
        return None;
    }
    if slot.compare_exchange(std::ptr::null_mut(), new, Ordering::AcqRel, Ordering::Acquire).is_err() {
        // SAFETY: allocated above, seen by nobody.
        unsafe { std::alloc::dealloc(new.cast(), std::alloc::Layout::new::<Chunk>()) };
    }
    chunk(gpu)
}

#[inline]
fn row(gpu: u64) -> Option<&'static Row> {
    chunk(gpu).map(|c| &c.rows[(gpu % CHUNK / ROW) as usize])
}

/// The lines of the row of `from` that `[from, to)` touches; `to` no further than the row's end.
#[inline]
fn lines(from: u64, to: u64) -> u64 {
    let (first, last) = (from % ROW / LINE, (to - 1) % ROW / LINE);
    (!0u64 >> (63 - last)) & (!0u64 << first)
}

/// Of [`lines`], the first and the last if `[from, to)` covers it in part, with the 16 bytes of it that it touches.
#[inline]
fn part_lines(from: u64, to: u64) -> [Option<(usize, u16)>; 2] {
    let part = |from: u64, to: u64| {
        let touched = (!0u16 >> (15 - (to - 1) % LINE / PART)) & (!0u16 << (from % LINE / PART));
        (touched != !0).then_some(((from % ROW / LINE) as usize, touched))
    };
    let last = (to - 1) / LINE * LINE;
    if from >= last { [part(from, to), None] } else { [part(from, (from / LINE + 1) * LINE), part(last, to)] }
}

/// Goes through the rows `[gpu, gpu + len)` touches: the address each part starts at, and its lines.
fn rows_of(gpu: u64, len: u64) -> impl Iterator<Item = (u64, u64)> {
    let end = gpu.saturating_add(len);
    let mut at = gpu;
    std::iter::from_fn(move || {
        (at < end).then(|| {
            let (from, to) = (at, end.min((at / ROW + 1) * ROW));
            at = to;
            (from, lines(from, to))
        })
    })
}

/// Which bytes have more than one address, by the number of their row ([`ROW`]).
#[derive(Default)]
struct Twice {
    /// Of the row of the buffer over the memory itself, those of the spans over it.
    spans: HashMap<u64, Vec<u64>>,
    /// Of a span's row, that of the buffer under it.
    under: HashMap<u64, u64>,
    /// What each span (its wrap's id) added: rows under it, its own, how many.
    of: HashMap<u64, Vec<(u64, u64, u64)>>,
    /// Lines that clash, by what the writing address and the other one were given for, and whether the writer was a span.
    pairs: HashMap<(u32, u32, bool), u64>,
    /// The first ones, for the log.
    first: Vec<First>,
}

/// Lines that clash as they were found: the row of the buffer over the memory itself, the lines of it, the row they were written
/// through and the other one, and what [`Twice::pairs`] says of them.
#[derive(Clone, Copy)]
struct First {
    root: u64,
    lines: u64,
    writer: u64,
    other: u64,
    uses: (u32, u32, bool),
}

/// As many of these are kept.
const FIRSTS: usize = 12;

static TWICE: Mutex<Option<Twice>> = Mutex::new(None);
/// Counts up with every new clash.
static CHANGED: AtomicU64 = AtomicU64::new(1);
/// Lines that clash, and those of them that a program may write at any time.
static CLASHES: AtomicU64 = AtomicU64::new(0);
static LOOSE: AtomicU64 = AtomicU64::new(0);
/// Submissions that are to begin with the option because something clashes that did not before. One would do; it costs nothing.
static SOON: AtomicU32 = AtomicU32::new(0);
const SOON_AFTER: u32 = 4;
/// Nothing here is relied on any more ([`distrust`]).
static BROKEN: AtomicBool = AtomicBool::new(false);
/// Counts up before marks are taken away, and after it: what a thread knows to be marked is no longer; odd: under way.
static WIPED: AtomicU64 = AtomicU64::new(0);
/// Held while they are.
static WIPING: Mutex<()> = Mutex::new(());
/// Bytes were written through an address that is gone, and no batch of lists has begun since ([`gone`]).
static GONE: AtomicBool = AtomicBool::new(false);

fn twice() -> MutexGuard<'static, Option<Twice>> {
    TWICE.lock().unwrap_or_else(|e| e.into_inner())
}

fn numbered(number: u64) -> Option<&'static Row> {
    row(number * ROW)
}

impl Twice {
    /// The rows of all addresses of the bytes of row `first`, of a buffer over the memory itself, and whether each is a span's;
    /// none if there is only the one.
    fn rows(&self, first: u64) -> Vec<(&'static Row, bool)> {
        let Some(others) = self.spans.get(&first) else { return Vec::new() };
        std::iter::once((first, false)).chain(others.iter().map(|&n| (n, true))).filter_map(|(n, span)| Some((numbered(n)?, span))).collect()
    }

    /// The lines of `all`, the rows of the same bytes, that clash, but for those in `known`. `each`: what is said of them.
    fn clashing(all: &[(&'static Row, bool)], known: u64, mut each: impl FnMut(usize, usize, u64)) -> u64 {
        let marks: Vec<(u64, u64)> = all.iter().map(|(r, _)| (r.read.load(Ordering::SeqCst), r.write.load(Ordering::SeqCst))).collect();
        let mut new = 0;
        for (i, &(_, wrote)) in marks.iter().enumerate() {
            for (j, &(read, written)) in marks.iter().enumerate().filter(|&(j, _)| j != i) {
                let lines = wrote & (read | written) & !known;
                if lines != 0 {
                    new |= lines;
                    each(i, j, lines);
                }
            }
        }
        // The lines a range ended in, by 16 bytes.
        let ends = all.iter().filter_map(|(r, _)| r.fine()).fold(0, |l, f| l | f.lines()) & !known & !new;
        for line in (0..64).filter(|&l| ends >> l & 1 != 0) {
            for (i, (a, _)) in all.iter().enumerate() {
                for (j, (b, _)) in all.iter().enumerate().filter(|&(j, _)| j != i) {
                    let (read, written) = b.parts(line);
                    if a.parts(line).1 & (read | written) != 0 {
                        new |= 1 << line;
                        each(i, j, 1 << line);
                    }
                }
            }
        }
        new
    }

    /// Looks at the marks of all addresses of the bytes of row `number`, and notes the lines that clash.
    fn settle(&mut self, number: u64) {
        let first = self.under.get(&number).copied().unwrap_or(number);
        let all = self.rows(first);
        let known = all.iter().fold(0, |c, (r, _)| c | r.clash.load(Ordering::Relaxed));
        let number_of = |k: usize| if k == 0 { first } else { self.spans[&first][k - 1] };
        let (pairs, found) = (&mut self.pairs, &mut self.first);
        let new = Self::clashing(&all, known, |i, j, lines| {
            let uses = |k: usize| all[k].0.uses.load(Ordering::Relaxed);
            let uses = (uses(i), uses(j), all[i].1);
            *pairs.entry(uses).or_default() += u64::from(lines.count_ones());
            if found.len() < FIRSTS {
                found.push(First { root: first, lines, writer: number_of(i), other: number_of(j), uses });
            }
        });
        let was = all.iter().fold(0, |l, (r, _)| l | r.loose.load(Ordering::Relaxed));
        let loose = (known | new) & Self::any_time(&all) & !was;
        if new | loose != 0 {
            for (r, _) in &all {
                r.clash.fetch_or(new | known, Ordering::SeqCst);
                r.loose.fetch_or(loose | was, Ordering::SeqCst);
            }
            CLASHES.fetch_add(u64::from(new.count_ones()), Ordering::SeqCst);
            LOOSE.fetch_add(u64::from(loose.count_ones()), Ordering::SeqCst);
            SOON.store(SOON_AFTER, Ordering::SeqCst);
            CHANGED.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// The lines of `all`, the rows of the same bytes, that a program may write at any time, whichever address it has.
    fn any_time(all: &[(&'static Row, bool)]) -> u64 {
        all.iter().fold(0, |l, (r, _)| l | r.any_time.load(Ordering::SeqCst))
    }

    /// One of the addresses of the bytes of row `first` is gone: what clashed with nothing but that does no longer.
    fn settle_again(&mut self, first: u64) {
        let Some(own) = numbered(first) else { return };
        let before = own.clash.load(Ordering::SeqCst);
        if before == 0 {
            return;
        }
        let all = self.rows(first);
        let left = Self::clashing(&all, 0, |_, _, _| {}) & before;
        let before_loose = own.loose.load(Ordering::SeqCst);
        let loose = left & Self::any_time(&all) & before_loose;
        for r in all.iter().map(|&(r, _)| r).chain([own]) {
            r.clash.store(left, Ordering::SeqCst);
            r.loose.store(loose, Ordering::SeqCst);
        }
        CLASHES.fetch_sub(u64::from((before & !left).count_ones()), Ordering::SeqCst);
        LOOSE.fetch_sub(u64::from((before_loose & !loose).count_ones()), Ordering::SeqCst);
    }
}

/// Notes that work is given the GPU address `gpu` of title memory for `len` bytes (none: for one). Before it can be used.
#[inline]
pub(crate) fn mark(gpu: u64, len: u64, what: Use) {
    if on() && gpu != 0 {
        mark_now(gpu, len.max(1), what);
    }
}

thread_local! {
    /// Longer ranges this thread has marked, by where they end: that, whether for reading and writing, what [`WIPED`] was, and
    /// from where on.
    static RECENT: RefCell<[((u64, u32, u64), u64); 256]> = const { RefCell::new([((0, 0, 0), 0); 256]) };
}

fn mark_now(gpu: u64, len: u64, what: Use) {
    if len <= 4 * ROW {
        return mark_rows(gpu, len, what);
    }
    // A root view may reach to the end of the title's buffer, and the next one of that buffer begins somewhere else in it: of
    // all ranges with one end, the longest is kept.
    let end = gpu.saturating_add(len);
    let its = (end, needs(what), WIPED.load(Ordering::Acquire));
    let slot = ((end ^ u64::from(its.1)).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 56) as usize;
    let marked = RECENT.with_borrow(|r| r[slot]);
    let from = if marked.0 == its { marked.1 } else { end };
    if from <= gpu {
        return;
    }
    mark_rows(gpu, from - gpu, what);
    RECENT.with_borrow_mut(|r| r[slot] = (its, gpu));
}

/// Bit 0: reads, bit 1: writes, bit 2: writes at any time.
fn needs(what: Use) -> u32 {
    u32::from(what.reads()) | u32::from(what.writes()) << 1 | u32::from(what.any_time()) << 2
}

fn mark_rows(gpu: u64, len: u64, what: Use) {
    let wiped = WIPED.load(Ordering::SeqCst);
    let end = gpu.saturating_add(len);
    let needs = needs(what);
    let mut at = gpu;
    while at < end {
        let Some(chunk) = chunk_made(at) else { return distrust("an address beyond the table of marks", at) };
        let block = &chunk.full[(at % CHUNK / BLOCK) as usize];
        if at % BLOCK == 0 && end - at >= BLOCK && block.load(Ordering::Acquire) & needs == needs {
            at += BLOCK;
            continue;
        }
        let to = end.min((at / ROW + 1) * ROW);
        set(&chunk.rows[(at % CHUNK / ROW) as usize], at, to, what);
        if to % BLOCK == 0 && to - gpu >= BLOCK {
            block.fetch_or(needs, Ordering::SeqCst);
            // (A range may run on into a buffer that is being made: then its rows may be wiped by now.)
            if wiped % 2 != 0 || WIPED.load(Ordering::SeqCst) != wiped {
                block.store(0, Ordering::SeqCst);
            }
        }
        at = to;
    }
}

/// Marks `[from, to)`, which is in `row`.
#[inline]
fn set(row: &Row, from: u64, to: u64, what: Use) {
    let (lines, parts) = (lines(from, to), part_lines(from, to));
    let read = if what.reads() { lines & !row.read.load(Ordering::Acquire) } else { 0 };
    let written = if what.writes() { lines & !row.write.load(Ordering::Acquire) } else { 0 };
    let any_time = if what.any_time() { lines & !row.any_time.load(Ordering::Acquire) } else { 0 };
    let mut new = read | written | any_time;
    if new != 0
        && let Some(fine) = row.fine()
    {
        for (line, touched) in parts.into_iter().flatten() {
            let has = |asked: u64, marks: &AtomicU16| asked >> line & 1 == 0 || marks.load(Ordering::Acquire) & touched == touched;
            if any_time >> line & 1 == 0 && has(read, &fine.read[line]) && has(written, &fine.write[line]) {
                new &= !(1 << line);
            }
        }
    }
    if new != 0 {
        set_new(row, from / ROW, [read, written, any_time], parts, what);
    }
}

#[cold]
#[inline(never)]
fn set_new(row: &Row, number: u64, [read, written, any_time]: [u64; 3], parts: [Option<(usize, u16)>; 2], what: Use) {
    // With a second address the marks and what follows from them appear together: who finds them set need not ask.
    let held = (row.twice.load(Ordering::SeqCst) != 0).then(twice);
    row.uses.fetch_or(1 << what as u32, Ordering::Relaxed);
    row.any_time.fetch_or(any_time, Ordering::SeqCst);
    let mut whole = !0;
    for (line, touched) in parts.into_iter().flatten() {
        whole &= !(1 << line);
        let fine = row.fine_made();
        for (asked, marks) in [(read, &fine.read[line]), (written, &fine.write[line])] {
            if asked >> line & 1 != 0 {
                marks.fetch_or(touched, Ordering::SeqCst);
            }
        }
    }
    row.read.fetch_or(read & whole, Ordering::SeqCst);
    row.write.fetch_or(written & whole, Ordering::SeqCst);
    // A second one may have come meanwhile.
    let mut held = match held {
        Some(held) => held,
        None if row.twice.load(Ordering::SeqCst) != 0 => twice(),
        None => return,
    };
    if let Some(t) = held.as_mut() {
        t.settle(number);
    }
}

/// `[gpu, gpu + len)` is a new Metal buffer over title memory: what was at its address before had marks of its own. Before
/// anybody is told the address.
pub(crate) fn fresh(gpu: u64, len: u64) {
    if !on() {
        return;
    }
    if gpu % ROW != 0 {
        return distrust("a buffer that does not begin on a page of the GPU's", gpu);
    }
    let _wiping = WIPING.lock().unwrap_or_else(|e| e.into_inner());
    WIPED.fetch_add(1, Ordering::SeqCst);
    for (at, _) in rows_of(gpu, len) {
        if let Some(chunk) = chunk(at) {
            let row = &chunk.rows[(at % CHUNK / ROW) as usize];
            for word in [&row.read, &row.write, &row.any_time, &row.clash, &row.loose] {
                word.store(0, Ordering::SeqCst);
            }
            for word in row.fine().iter().flat_map(|f| f.read.iter().chain(&f.write)) {
                word.store(0, Ordering::SeqCst);
            }
            row.uses.store(0, Ordering::Relaxed);
            row.twice.store(0, Ordering::SeqCst);
            chunk.full[(at % CHUNK / BLOCK) as usize].store(0, Ordering::SeqCst);
        }
    }
    WIPED.fetch_add(1, Ordering::SeqCst);
}

/// The Metal buffer over title memory at `[gpu, gpu + len)` is one no longer: neither its marks nor what clashes with them are
/// asked about from here on, but what was written through it may still be read, through another address. If it was given for
/// writing, the next batch of lists begins with the option ([`submission`]), behind all work that has the old address: this is
/// called while no batch is built ([`super::memory::BUILDING`]).
pub(crate) fn gone(gpu: u64, len: u64) {
    if on() && rows_of(gpu, len).any(|(at, _)| row(at).is_some_and(Row::written)) {
        GONE.store(true, Ordering::SeqCst);
    }
}

/// The span `id`, a new buffer at `gpu`, shows `pieces` (their GPU address and bytes, in order) a second time. Before anybody
/// is told its address.
pub(crate) fn shown_twice(id: u64, gpu: u64, pieces: impl Iterator<Item = (u64, usize)>) {
    if !on() {
        return;
    }
    let mut held = twice();
    let t = held.get_or_insert_with(Twice::default);
    let (mut at, mut all) = (gpu, Vec::new());
    for (under, len) in pieces {
        if under == 0 || under % ROW != 0 || at % ROW != 0 || len as u64 % ROW != 0 {
            return distrust("a span over memory whose address is not known", gpu);
        }
        let (first, own, rows) = (under / ROW, at / ROW, len as u64 / ROW);
        for k in 0..rows {
            // A span over a span: not made.
            let root = t.under.get(&(first + k)).copied().unwrap_or(first + k);
            t.spans.entry(root).or_default().push(own + k);
            t.under.insert(own + k, root);
            for number in [first + k, own + k] {
                let Some(chunk) = chunk_made(number * ROW) else { return distrust("an address beyond the table of marks", number * ROW) };
                chunk.rows[(number * ROW % CHUNK / ROW) as usize].twice.store(1, Ordering::SeqCst);
            }
            // What clashes already does so at this address as well: a command that is given it asks here.
            if let (Some(from), Some(to)) = (numbered(root), numbered(own + k)) {
                to.clash.store(from.clash.load(Ordering::SeqCst), Ordering::SeqCst);
                to.loose.store(from.loose.load(Ordering::SeqCst), Ordering::SeqCst);
            }
        }
        all.push((first, own, rows));
        at += len as u64;
    }
    t.of.insert(id, all);
    // (Marks another thread has just put in without having seen `twice` are looked at with the first of the span's.)
    CHANGED.fetch_add(1, Ordering::SeqCst);
}

/// The span `id` is gone. Bytes that clashed only because of its address do no longer: if it was given for writing, all work
/// that comes from here on is behind a barrier with the option ([`gone`], asked before), and if not, nothing is read that was
/// written through it.
pub(crate) fn shown_once(id: u64) {
    if !on() {
        return;
    }
    let mut held = twice();
    let Some(t) = held.as_mut() else { return };
    for (first, own, rows) in t.of.remove(&id).unwrap_or_default() {
        for k in 0..rows {
            // (What has its address next may be no title memory, and nobody marks that: the watch is not to ask about it.)
            if let Some(row) = numbered(own + k) {
                row.twice.store(0, Ordering::SeqCst);
            }
            let root = t.under.remove(&(own + k)).unwrap_or(first + k);
            if let Some(left) = t.spans.get_mut(&root) {
                left.retain(|&n| n != own + k);
                if left.is_empty() {
                    t.spans.remove(&root);
                    if let Some(row) = numbered(root) {
                        row.twice.store(0, Ordering::SeqCst);
                    }
                }
            }
            t.settle_again(root);
        }
    }
}

/// The title sees `[gpu, gpu + len)` at a new place: what was said of a barrier about that place may not hold any more.
pub(crate) fn placed(gpu: u64, len: u64) {
    if on() && clash(gpu, len) {
        CHANGED.fetch_add(1, Ordering::SeqCst);
    }
}

/// Whether a barrier about `[gpu, gpu + len)` needs the option.
pub(crate) fn clash(gpu: u64, len: u64) -> bool {
    if CLASHES.load(Ordering::SeqCst) == 0 {
        return BROKEN.load(Ordering::Relaxed);
    }
    BROKEN.load(Ordering::Relaxed)
        || rows_of(gpu, len).any(|(at, lines)| row(at).is_some_and(|r| r.clash.load(Ordering::SeqCst) & lines != 0))
}

/// A buffer looked up, and what stood before.
#[derive(Clone, Copy, Default)]
struct Asked {
    va: u64,
    len: u64,
    stood: u64,
    needs: u32,
}

/// How many a thread keeps.
const KEPT: usize = 1024;

thread_local! {
    static ASKED: RefCell<Vec<Asked>> = const { RefCell::new(Vec::new()) };
}

/// What a barrier about the title's buffer `[va, va + len)` needs the option for, as bits of [`why`]. An answer is kept as long
/// as nothing new clashes and no memory is wrapped, unwrapped or spanned (each part of `stood` only counts up).
pub(crate) fn buffer(va: u64, len: u64) -> u32 {
    let stood = changed().wrapping_add(super::memory::added_epoch()).wrapping_add(super::memory::move_epoch());
    ASKED.with_borrow_mut(|all| {
        if all.is_empty() {
            all.resize(KEPT, Asked::default());
        }
        let a = &mut all[(va.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 54) as usize % KEPT];
        if va == 0 || (a.va, a.len, a.stood) != (va, len, stood) {
            *a = Asked { va, len, stood, needs: super::memory::clashes(va, len) };
        }
        a.needs
    })
}

/// Whether a barrier that is about everything goes without the option: a program may write no byte that clashes. (What a command
/// writes it says itself.)
#[inline]
pub(crate) fn none() -> bool {
    LOOSE.load(Ordering::SeqCst) == 0 && !BROKEN.load(Ordering::Relaxed)
}

/// Whether no byte clashes at all: then everything said for `=3` holds, whenever it was.
#[inline]
pub(crate) fn no_clash() -> bool {
    CLASHES.load(Ordering::SeqCst) == 0 && !BROKEN.load(Ordering::Relaxed)
}

/// Differs from an earlier one if a barrier may need the option now that did not then. Asked before what a barrier names is
/// looked up, and again once every address of a submission is.
#[inline]
pub(crate) fn changed() -> u64 {
    CHANGED.load(Ordering::SeqCst)
}

/// From now on every barrier has the option: `why`, at GPU address `at`.
#[cold]
pub(crate) fn distrust(why: &str, at: u64) {
    if !BROKEN.swap(true, Ordering::SeqCst) {
        tracing::warn!(target: "winmac_gpu::metal", at = format_args!("{at:#x}"), "WINMAC_M4_VIS_ALIAS: every barrier has the option from now on: {why}");
    }
    CHANGED.fetch_add(1, Ordering::SeqCst);
}

/// The watch's question about an address found where the GPU reads it: whether it was marked. Memory with one address, and
/// what is no title memory, needs none.
pub(crate) fn seen(gpu: u64) -> bool {
    row(gpu).is_none_or(|r| {
        let (read, written) = r.parts((gpu % ROW / LINE) as usize);
        r.twice.load(Ordering::SeqCst) == 0 || (read | written) >> (gpu % LINE / PART) & 1 != 0
    })
}

/// Of `len` bytes that have the addresses `gpus` (each at the same place in its row, and `len` no further than the row's end): how
/// many work was given for reading through any of them, and how many of those for writing through none.
pub(crate) fn uses_of(gpus: impl Iterator<Item = u64>, len: u64) -> (u64, u64) {
    let marked: Vec<(u64, &'static Row)> = gpus.filter_map(|gpu| row(gpu).map(|r| (gpu, r))).collect();
    let Some(&(gpu, _)) = marked.first() else { return (0, 0) };
    let (mut read, mut unwritten) = (0, 0);
    let mut at = gpu % ROW;
    let end = at + len;
    while at < end {
        let next = end.min((at / LINE + 1) * LINE);
        let of_line = |t: (u16, u16), &(_, r): &(u64, &'static Row)| {
            let p = r.parts((at / LINE) as usize);
            (t.0 | p.0, t.1 | p.1)
        };
        let (r, w) = marked.iter().fold((0, 0), of_line);
        let touched = (!0u16 >> (15 - (next - 1) % LINE / PART)) & (!0u16 << (at % LINE / PART));
        read += u64::from((r & touched).count_ones()) * PART;
        unwritten += u64::from((r & !w & touched).count_ones()) * PART;
        at = next;
    }
    (read, unwritten)
}

/// `WINMAC_METAL_ALIAS_OWN`: says once a minute whether the title's buffers in its alias pool hold what they are read for, and names
/// those of them that do not.
fn look_at_the_pool() {
    for (from, to) in super::poolheap::own_ranges() {
        let (read, mut missing) = super::memory::unwritten(from, to);
        let bytes: u64 = missing.iter().map(|m| m.2).sum();
        missing.sort_by_key(|m| std::cmp::Reverse(m.2));
        let first: String = missing.iter().take(12).map(|&(at, len, n)| format!(" [{:#x}, {len} bytes: {n}]", at - from as u64)).collect();
        tracing::info!(
            target: "winmac_gpu::metal",
            "metal alias pool with memory of its own: its buffers were read through {} KiB, and {bytes} bytes of these nothing had been given for writing, in {} buffers:{first}",
            read >> 10,
            missing.len(),
        );
    }
}

/// Addresses the watch asked about, in heaps and in arguments.
static WATCHED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Whether a submission's arguments are to be looked at: one every two seconds.
pub(crate) fn watch_due() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if !on() {
        return false;
    }
    let Ok(mut last) = LAST.try_lock() else { return false };
    let now = Instant::now();
    let due = last.is_none_or(|at| now.duration_since(at) >= Duration::from_secs(2));
    if due {
        *last = Some(now);
    }
    due
}

/// Looks at the addresses in the arguments of a submission.
pub(crate) fn watch_arguments(addresses: impl Iterator<Item = u64>) {
    for gpu in addresses.filter(|&gpu| gpu != 0) {
        WATCHED[1].fetch_add(1, Ordering::Relaxed);
        if !seen(gpu) {
            return distrust("a root argument whose address has no mark", gpu);
        }
    }
}

/// Starts the thread that looks through the heaps, once.
pub(crate) fn watch() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    if !on() {
        return;
    }
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("winmac alias watch".into()).spawn(|| {
            let mut round = 0u64;
            loop {
                std::thread::sleep(Duration::from_secs(5));
                round += 1;
                let looked = crate::descriptor::metal::watch_entries(&|gpu| {
                    let fine = seen(gpu);
                    if !fine {
                        distrust("a view in a heap whose address has no mark", gpu);
                    }
                    fine
                });
                WATCHED[0].fetch_add(looked, Ordering::Relaxed);
                if round % 6 == 0 {
                    survey();
                }
                if round % 12 == 5 {
                    look_at_the_pool();
                }
            }
        });
    });
}

/// KiB of the bytes with two addresses: written through the buffer itself, through a span, read through the one, the other; all of
/// them; by [`survey`].
static SURVEY: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn survey() {
    let mut n = [0u64; 5];
    let roots: Vec<(u64, Vec<u64>)> = twice().as_ref().map_or_else(Vec::new, |t| t.spans.iter().map(|(&r, s)| (r, s.clone())).collect());
    for (root, spans) in &roots {
        let Some(own) = numbered(*root) else { continue };
        let of = |r: &Row| [r.write.load(Ordering::Relaxed), r.read.load(Ordering::Relaxed)];
        let through = spans.iter().filter_map(|&s| numbered(s)).map(of).fold([0; 2], |a, b| [a[0] | b[0], a[1] | b[1]]);
        let [written, read] = of(own);
        for (n, lines) in n.iter_mut().zip([written, through[0], read, through[1], !0]) {
            *n += u64::from(lines.count_ones()) * LINE;
        }
    }
    for (to, n) in SURVEY.iter().zip(n) {
        to.store(n >> 10, Ordering::Relaxed);
    }
}

/// Takes what is said for `=3` off every command in the `words` of a submission. How many said something.
pub(crate) fn widen(words: &mut [u64]) -> u64 {
    let (mut at, mut said) = (0, 0);
    while let Some(word) = words.get_mut(at) {
        said += u64::from(*word & Stream::NEAR != 0);
        *word &= !Stream::NEAR;
        let len = (*word >> 16 & 0xffff) as usize;
        if len == 0 {
            break;
        }
        at += len;
    }
    said
}

thread_local! {
    /// [`widened_here`].
    static HERE: std::cell::Cell<[u32; 2]> = const { std::cell::Cell::new([0; 2]) };
}

/// How often [`widen`] ran on this thread since it was last asked: for a batch, because of a new clash; for a list at other addresses.
pub(super) fn widened_here() -> [u32; 2] {
    HERE.take()
}

/// What the words of a submission asked the library for, for the log, should it be lost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Wanted {
    /// The barriers in them, the title's and those between its lists, and how many of them have the option.
    pub(super) barriers: u32,
    pub(super) with: u32,
    /// This library's own commands ([`named`]) that have it before and behind them.
    pub(super) commands: u32,
    /// Whether it begins with the option.
    pub(super) begins: bool,
    /// [`widened_here`] of all that was put together for it.
    pub(super) widened: [u32; 2],
}

/// What `words` ask for, as they go to the library ([`start`]); nothing with another value of the switch.
pub(super) fn wanted(words: &[u64], widened: [u32; 2]) -> Option<Wanted> {
    let first = *words.first().filter(|_| on())?;
    let begins = first & Stream::START_WIDE != 0 || first & Stream::START_NEAR == 0;
    let mut wanted = Wanted { begins, widened, ..Wanted::default() };
    let mut at = 0;
    while let Some(word) = words.get(at) {
        let (kind, with) = (word & 0xffff, u32::from(word & Stream::NEAR == 0));
        if kind == Kind::Barrier as u64 {
            wanted.barriers += 1;
            wanted.with += with;
        } else if kind < 64 && NAMED >> kind & 1 != 0 {
            wanted.commands += with;
        }
        match (word >> 16 & 0xffff) as usize {
            0 => break,
            len => at += len,
        }
    }
    Some(wanted)
}

/// [`widen`] for a list that names other addresses now than when it was recorded.
pub(super) fn widen_moved(words: &mut [u64]) {
    HERE.set([HERE.get()[0], HERE.get()[1] + 1]);
    MOVED[0].fetch_add(1, Ordering::Relaxed);
    MOVED[1].fetch_add(widen(words), Ordering::Relaxed);
}

/// What a batch of lists ends with: `words`, all of whose addresses are known now. `since`: [`changed`] before the first of
/// what they say for `=3` was looked up; none: they say nothing.
pub(crate) fn submission(words: &mut [u64], since: Option<u64>) {
    if !on() || words.is_empty() {
        return;
    }
    // Who finds a mark set does not wait for the thread that has just set it, and that may still look for what clashes with it
    // ([`set_new`]). It does so with the lock.
    drop(twice());
    // (A list the title submits again and again was recorded long ago. With no clash at all, what it says holds.)
    if since.is_some_and(|since| since != changed()) && !no_clash() {
        HERE.set([HERE.get()[0] + 1, HERE.get()[1]]);
        WIDENED[0].fetch_add(1, Ordering::Relaxed);
        WIDENED[1].fetch_add(widen(words), Ordering::Relaxed);
    }
    let gone = GONE.swap(false, Ordering::SeqCst);
    // (What ran before a clash was found wrote through one address with nobody knowing of the other.)
    let new = SOON.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok();
    if gone || new || !none() {
        words[0] |= Stream::START_WIDE;
        WIDE[usize::from(gone)].fetch_add(1, Ordering::Relaxed);
    }
}

/// What words of a list say that was right when [`changed`] said `since` is right now too, if nothing clashes, or only bytes that no
/// program may write and none of the commands with [`Stream::NEAR`] name (`given`: their addresses and lengths). As of when it is known
/// to be: now, or as of `since` still.
pub(super) fn stands(since: u64, given: &[(u64, u64)]) -> u64 {
    if since == changed() || no_clash() {
        return since;
    }
    // (As in [`submission`].)
    drop(twice());
    let now = changed();
    if !none() || given.iter().any(|&(gpu, len)| clash(gpu, len)) {
        return since;
    }
    STOOD.fetch_add(1, Ordering::Relaxed);
    now
}

/// Before `words` go to the library as a submission.
pub(crate) fn start(words: &mut [u64]) {
    if on()
        && let Some(first) = words.first_mut()
    {
        *first = *first & !Stream::START_NEAR | if none() { Stream::START_NEAR } else { 0 };
    }
}

/// Commands of this library's that name nothing but what is marked, textures and buffers of its own, or nothing at all, as a
/// drain. (The title's own draws and dispatches are not asked for: their views are marked. A trace into a debug view and an audit
/// are left out.)
pub(super) const fn named(kind: Kind) -> bool {
    (kind as u64) < 64 && NAMED >> kind as u64 & 1 != 0
}

/// [`named`], a bit for each.
const NAMED: u64 = 1 << Kind::Copy as u64
    | 1 << Kind::Fill as u64
    | 1 << Kind::Upload as u64
    | 1 << Kind::Download as u64
    | 1 << Kind::CopyTexture as u64
    | 1 << Kind::SyncDepth as u64
    | 1 << Kind::Ambient as u64
    | 1 << Kind::ClearUav as u64
    | 1 << Kind::ExpandRectsIndirect as u64
    | 1 << Kind::SpatialUpscale as u64
    | 1 << Kind::TemporalUpscale as u64
    | 1 << Kind::BuildBottom as u64
    | 1 << Kind::BuildTop as u64
    | 1 << Kind::RtDecode as u64
    | 1 << Kind::RtPositions as u64
    | 1 << Kind::RtCopy as u64
    | 1 << Kind::RtSize as u64
    | 1 << Kind::Drain as u64
    | 1 << Kind::WireResolve as u64
    | 1 << Kind::KeepWorld as u64
    | 1 << Kind::CloudMotion as u64;

/// What one of the title's barriers needs the option for, as bits.
pub(crate) mod why {
    /// A record about everything, or a group that is not read.
    pub(crate) const GLOBAL: u32 = 1;
    /// A buffer no wrap holds all of.
    pub(crate) const UNKNOWN: u32 = 1 << 1;
    /// Bytes written through one address and used through another.
    pub(crate) const CLASH: u32 = 1 << 2;
    pub(crate) const NAMES: [&str; 3] = ["global", "unknown", "clash"];
}

/// The title's barriers since the last line, those without the option and those with it; the latter by [`why`]; barriers that
/// are this library's and about everything, likewise; dispatches that may reach any memory; submissions [`widen`] was for, and the
/// barriers and commands in them that have the option for nothing else; the same of lists at other addresses ([`widen_moved`]).
static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static NEEDED: [AtomicU64; why::NAMES.len()] = [const { AtomicU64::new(0) }; why::NAMES.len()];
static OURS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static ANYWHERE: AtomicU64 = AtomicU64::new(0);
static OWN_CLASH: AtomicU64 = AtomicU64::new(0);
static WIDENED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MOVED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// Lists recorded before a new clash that had nothing to do with it ([`stands`]).
static STOOD: AtomicU64 = AtomicU64::new(0);
/// Submissions that begin with the option: because some bytes clash, because an address is gone.
static WIDE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Counts a barrier of the title's.
pub(crate) fn count(needs: u32) {
    SEEN[usize::from(needs != 0)].fetch_add(1, Ordering::Relaxed);
    for (i, n) in NEEDED.iter().enumerate() {
        n.fetch_add(u64::from(needs >> i & 1), Ordering::Relaxed);
    }
}

pub(super) fn count_ours(near: bool) {
    OURS[usize::from(!near)].fetch_add(1, Ordering::Relaxed);
}

/// A dispatch of a program that finds title memory through the page table.
pub(crate) fn count_anywhere() {
    ANYWHERE.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn count_own_clash() {
    OWN_CLASH.fetch_add(1, Ordering::Relaxed);
}

/// The names of the [`Use`]s in `uses`.
fn named_uses(uses: u32) -> String {
    Use::ALL.iter().filter(|&&u| uses >> u as u32 & 1 != 0).map(|u| format!("{u:?}")).collect::<Vec<_>>().join("+")
}

/// Once a minute, with the frame summary.
pub(crate) fn log() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if !on() {
        return;
    }
    watch();
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if now.duration_since(*last.get_or_insert(now)) < Duration::from_secs(60) {
            return;
        }
        *last = Some(now);
    }
    let take = |n: &AtomicU64| n.swap(0, Ordering::Relaxed);
    let [without, with] = SEEN.each_ref().map(take);
    let needs: String = NEEDED.iter().zip(why::NAMES).map(|(n, name)| format!(" {name}={}", take(n))).collect();
    let [ours_near, ours] = OURS.each_ref().map(take);
    let [heaps, arguments] = WATCHED.each_ref().map(take);
    let kib = SURVEY.each_ref().map(|n| n.load(Ordering::Relaxed));
    let homes = super::memory::homes();
    let ([widened, for_that], [moved, for_moving]) = (WIDENED.each_ref().map(take), MOVED.each_ref().map(take));
    tracing::info!(
        target: "winmac_gpu::metal",
        "metal barriers by use (WINMAC_M4_VIS_ALIAS=3), as recorded: {with} of the title's are about bytes written through one GPU address and used through another, or may be:{needs}; {without} are not; this library's about everything: {ours} with, {ours_near} without; its commands on such bytes: {}; dispatches at computed addresses: {}; submissions with all as before because of a new clash: {widened} (that alone put it on {for_that} barriers and commands), lists at other addresses while bytes clash: {moved} ({for_moving}), old lists a clash has nothing to do with: {}, beginning with it because bytes clash: {}, because an address is gone: {}; rows with marks by 16 bytes: {}",
        take(&OWN_CLASH),
        take(&ANYWHERE),
        take(&STOOD),
        take(&WIDE[0]),
        take(&WIDE[1]),
        FINES.load(Ordering::Relaxed),
    );
    let mut pairs: Vec<((u32, u32, bool), u64)> = twice().as_ref().map_or_else(Vec::new, |t| t.pairs.iter().map(|(&k, &n)| (k, n)).collect());
    pairs.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
    let pairs: String = pairs
        .iter()
        .take(8)
        .map(|&((wrote, other, span), n)| {
            format!(" [{} bytes: {} {} / {}]", n * LINE, if span { "span" } else { "buffer" }, named_uses(wrote), named_uses(other))
        })
        .collect();
    tell_first(widened, for_that);
    tracing::info!(
        target: "winmac_gpu::metal",
        "metal memory with two GPU addresses: {} MiB, written through the buffer itself {} MiB, through a span {} MiB, read through the one {} MiB, the other {} MiB; {} bytes clash, {} of them a program may write at any time (writer / other):{pairs}; {} title buffers ({} MiB) have a span as their one address, {} MiB beside them too; watched {heaps} views and {arguments} arguments{}",
        kib[4] >> 10,
        kib[0] >> 10,
        kib[1] >> 10,
        kib[2] >> 10,
        kib[3] >> 10,
        CLASHES.load(Ordering::Relaxed) * LINE,
        LOOSE.load(Ordering::Relaxed) * LINE,
        homes.0,
        homes.1 >> 20,
        super::memory::bare_homes() >> 20,
        if BROKEN.load(Ordering::Relaxed) { ", ONE HAD NO MARK: every barrier has the option" } else { "" },
    );
}

/// How far the marks through row `number` go on without a gap from line `line` on, in bytes: ahead of it and from it on, each up
/// to 16 MiB. (A root view has no length. This says how far it was taken to reach.)
fn run_of_marks(number: u64, line: u32) -> (u64, u64) {
    let marked = |at: u64| {
        let line = (at % ROW / LINE) as usize;
        row(at).is_some_and(|r| {
            let (read, written) = r.parts(line);
            read | written != 0
        })
    };
    let from = number * ROW + u64::from(line) * LINE;
    let most = (16 << 20) / LINE;
    let ahead = (1..=most.min(from / LINE)).take_while(|k| marked(from - k * LINE)).count() as u64;
    let on = (0..most).take_while(|k| marked(from + k * LINE)).count() as u64;
    (ahead * LINE, on * LINE)
}

/// For the log: of the first lines that clashed, what they are, and what new ones cost since the last line: so many submissions had the
/// option everywhere (`widened`), so many of their barriers and commands for nothing else (`for_that`).
fn tell_first(widened: u64, for_that: u64) {
    static TOLD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    // (Memory is looked up without the lock: whoever makes a span has the one of the memory first.)
    let all: Vec<First> = twice().as_ref().map_or_else(Vec::new, |t| t.first.clone());
    let told = TOLD.swap(all.len(), Ordering::Relaxed);
    for f in all.iter().skip(told) {
        let line = f.lines.trailing_zeros();
        let place = super::memory::title_place(f.root * ROW + u64::from(line) * LINE);
        let place = match place {
            Some((va, Some((into, len)))) => format!("title address {va:#x}, {into} bytes into a buffer of {len}"),
            Some((va, None)) => format!("title address {va:#x}, in no buffer of the title's"),
            None => "memory that is gone".to_owned(),
        };
        let (wrote, other, _) = f.uses;
        let through = |number: u64, uses: u32| {
            let (ahead, on) = run_of_marks(number, line);
            let which = if number == f.root { "the buffer itself" } else { "a span" };
            format!("{which} as {} (its marks begin {ahead} bytes ahead of them and go on for {on})", named_uses(uses))
        };
        tracing::info!(
            target: "winmac_gpu::metal",
            "metal memory with two GPU addresses: {} bytes clash since the last line ({place}): written through {}, used through {}; since then {widened} submissions had the option everywhere because of such bytes, {for_that} barriers and commands in them for nothing else",
            u64::from(f.lines.count_ones()) * LINE,
            through(f.writer, wrote),
            through(f.other, other),
        );
    }
}

/// Whether work was given the address, whatever other ones its bytes have.
#[cfg(test)]
pub(crate) fn marked(gpu: u64) -> bool {
    row(gpu).is_some_and(|r| {
        let (read, written) = r.parts((gpu % ROW / LINE) as usize);
        (read | written) >> (gpu % LINE / PART) & 1 != 0
    })
}

/// How often marks were taken away ([`fresh`]).
#[cfg(test)]
pub(crate) fn wiped() -> u64 {
    WIPED.load(Ordering::SeqCst) / 2
}

/// Whether anything went that was given for writing ([`gone`]), since it was last asked.
#[cfg(test)]
pub(crate) fn gone_since() -> bool {
    GONE.swap(false, Ordering::SeqCst)
}

/// With 3 on this thread, one test at a time, and nothing known from another.
#[cfg(test)]
pub(crate) fn alone() -> impl Drop {
    static ONE: Mutex<()> = Mutex::new(());
    struct Alone(#[expect(dead_code)] MutexGuard<'static, ()>);
    fn clean() {
        FORCED.set(None);
        CLASHES.store(0, Ordering::SeqCst);
        LOOSE.store(0, Ordering::SeqCst);
        SOON.store(0, Ordering::SeqCst);
        BROKEN.store(false, Ordering::SeqCst);
        GONE.store(false, Ordering::SeqCst);
        *twice() = None;
    }
    impl Drop for Alone {
        fn drop(&mut self) {
            clean();
        }
    }
    let one = Alone(ONE.lock().unwrap_or_else(|e| e.into_inner()));
    // With the switch set, tests of other modules leave something behind.
    clean();
    FORCED.set(Some(true));
    one
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A GPU address of nobody else's: chunk `k` of a part of the table no device gives out here.
    fn at(k: u64) -> u64 {
        (CHUNKS as u64 / 2 + k) * CHUNK
    }

    /// The bytes of a stretch that work was given for reading, and those of them for writing through no address: 16 bytes
    /// exactly, whichever address either was.
    #[test]
    fn what_was_read_and_never_written_is_counted_over_all_addresses() {
        let _one = alone();
        let (a, b) = (at(40), at(41));
        fresh(a, 2 * ROW);
        fresh(b, 2 * ROW);
        let uses = |from: u64, len: u64| uses_of([a + from, b + from].into_iter(), len);
        assert_eq!(uses(0, ROW), (0, 0));
        assert_eq!(uses_of(std::iter::empty(), ROW), (0, 0));
        // Read through the one, written through the other, beside it, and partly over it.
        mark(a + 0x100, 0x300, Use::View);
        assert_eq!(uses(0, ROW), (0x300, 0x300));
        mark(b + 0x100, 0x110, Use::To);
        assert_eq!(uses(0, ROW), (0x300, 0x1f0));
        mark(a + 0x3f0, 0x200, Use::ViewWrites);
        assert_eq!((uses(0, ROW).1, uses(0x100, 0x110).1, uses(0x200, 0x20).1), (0x1e0, 0, 0x10));
        // Written alone: nobody misses anything.
        mark(b + 0x2000, 0x1000, Use::To);
        assert_eq!(uses(0x2000, 0x1000), (0, 0));
        // To the last byte of the stretch, and no further.
        mark(a + ROW - 0x20, 0x40, Use::Vertices);
        assert_eq!((uses(ROW - 0x100, 0x100), uses(ROW, 0x100), uses(ROW - 0x10, 0x10)), ((0x20, 0x20), (0x20, 0x20), (0x10, 0x10)));
        // What was made there anew has no marks.
        fresh(a, 2 * ROW);
        fresh(b, 2 * ROW);
        assert_eq!(uses(0, ROW), (0, 0));
    }

    #[test]
    fn bytes_need_the_option_once_written_through_one_address_and_used_through_the_other() {
        let _one = alone();
        let (a, b, span) = (at(0), at(0) + 0x10_0000, at(1));
        fresh(a, 0x8000);
        fresh(b, 0x8000);
        // Written before anybody saw them twice; and read by many.
        mark(a + 0x1000, 0x200, Use::To);
        mark(b, 0x8000, Use::View);
        fresh(span, 0x1_0000);
        let before = changed();
        shown_twice(1, span, [(a, 0x8000), (b, 0x8000)].into_iter());
        assert!(changed() > before && none());
        // Beside what was written, and what is only read: nothing.
        let before = changed();
        mark(span + 0x1200, 0x100, Use::Constants);
        mark(span + 0x8000, 0x8000, Use::Vertices);
        mark(span + 0xf00, 0x100, Use::ViewWrites);
        assert!(none() && changed() == before);
        assert!(!clash(a, 0x8000) && !clash(span, 0x1_0000));
        // The last byte before what was written, in a line of its own, and the last one of the first line that was. A command wrote
        // it, and nobody else: what is about everything goes without the option all the same.
        mark(span + 0xfff, 1, Use::Counts);
        assert!(no_clash() && changed() == before);
        mark(span + 0x10ff, 1, Use::Counts);
        assert!(!no_clash() && none() && changed() > before);
        assert!(clash(a + 0x1000, 0x100) && clash(span + 0x1000, 0x100) && clash(a, 0x8000) && clash(span + 0x10ff, 0x9000));
        assert!(!clash(a + 0x1100, 0x100) && !clash(a, 0x1000) && !clash(span + 0x1100, 0xe000) && !clash(b, 0x8000));
        // Written through both, read by none.
        mark(span + 0x9000, 0x100, Use::Clear);
        assert!(clash(b + 0x1000, 1) && clash(span + 0x9000, 1));
        // A write to what the other address was given for reading, whenever the program runs.
        assert!(!clash(b + 0x4000, 0x1000) && none());
        mark(span + 0xc000, 0x100, Use::RootWrites);
        assert!(clash(b + 0x4000, 0x1000) && !none());
        let before = changed();
        mark(span + 0xc000, 0x100, Use::RootWrites);
        mark(b, 0x8000, Use::View);
        assert_eq!(changed(), before);
        // It ends with the span; a new buffer at its address has none of its marks.
        shown_once(1);
        assert!(none() && no_clash() && !clash(a, 0x8000) && !clash(b, 0x8000));
        assert_eq!((CLASHES.load(Ordering::SeqCst), LOOSE.load(Ordering::SeqCst)), (0, 0));
        fresh(span, 0x1_0000);
        assert!(!clash(span, 0x1_0000));
        fresh(b, 0x8000);
        mark(b, 0x8000, Use::ViewWrites);
        assert!(!clash(b, 0x8000), "memory with one address");
    }

    /// Bytes only a command writes, and what makes them such that a program may write at any time.
    #[test]
    fn what_only_a_command_writes_is_its_own_to_say() {
        let _one = alone();
        let (a, first, second) = (at(41), at(42), at(43));
        for gpu in [a, first, second] {
            fresh(gpu, ROW);
        }
        let loose = || LOOSE.load(Ordering::SeqCst);
        shown_twice(980, first, std::iter::once((a, ROW as usize)));
        mark(first, ROW, Use::Root);
        mark(a + 0x400, 0x200, Use::To);
        mark(a + 0x900, 0x10, Use::Clear);
        assert_eq!((CLASHES.load(Ordering::SeqCst), loose()), (3, 0));
        assert!(none() && !no_clash() && clash(first + 0x500, 1) && clash(a + 0x900, 1) && !clash(a + 0x600, 0x300));
        // An address that comes later says so from the start, though nobody marks anything.
        shown_twice(981, second, std::iter::once((a, ROW as usize)));
        assert!(clash(second + 0x4ff, 1) && clash(second + 0x900, 1) && !clash(second + 0x600, 0x300));
        // A program writes what a command wrote, through the same address: nothing new clashes, but now nobody says when.
        let before = changed();
        mark(a + 0x440, 0x20, Use::ViewWrites);
        assert_eq!((CLASHES.load(Ordering::SeqCst), loose()), (3, 1));
        assert!(!none() && changed() > before);
        let before = changed();
        mark(a + 0x440, 0x20, Use::ViewWrites);
        assert_eq!(changed(), before);
        // Through a third one, and where a command wrote and nobody reads: that is no clash of its own.
        mark(second + 0x500, 1, Use::Any);
        assert_eq!((CLASHES.load(Ordering::SeqCst), loose()), (3, 2));
        // It goes with its address; the one the command wrote stays.
        shown_once(981);
        assert_eq!((CLASHES.load(Ordering::SeqCst), loose()), (3, 1));
        shown_once(980);
        assert!(none() && no_clash());
        assert_eq!(loose(), 0);
    }

    #[test]
    fn the_log_says_how_far_the_marks_beside_a_clash_go() {
        let _one = alone();
        let a = at(44);
        fresh(a, 4 * ROW);
        mark(a + 0x3f00, ROW + 0x210, Use::Root);
        let row = a / ROW + 1;
        assert_eq!(run_of_marks(row, 2), (0x300, ROW));
        assert_eq!(run_of_marks(a / ROW, 0), (0, 0));
        assert_eq!(run_of_marks(a / ROW, 63), (0, ROW + 0x300));
    }

    #[test]
    fn a_range_covers_the_lines_at_its_ends_in_part() {
        for (from, to, want) in [
            (0, 0x100, [None, None]),
            (0x100, 0x4000, [None, None]),
            (0, 1, [Some((0, 0x1)), None]),
            (0x1ff, 0x200, [Some((1, 0x8000)), None]),
            (0x210, 0x231, [Some((2, 0xe)), None]),
            (0x2f0, 0x310, [Some((2, 0x8000)), Some((3, 0x1))]),
            (0x300, 0x5c1, [None, Some((5, 0x1fff))]),
            (0x380, 0x600, [Some((3, 0xff00)), None]),
            (0x3f01, 0x4000, [None, None]),
            (0x3f10, 0x4000, [Some((63, 0xfffe)), None]),
        ] {
            let got = part_lines(at(30) + from, at(30) + to);
            assert_eq!(got, want, "{from:#x}..{to:#x}");
            for (line, _) in got.into_iter().flatten() {
                assert!(lines(at(30) + from, at(30) + to) >> line & 1 != 0);
            }
        }
    }

    /// The title's buffers lie side by side, and one that runs over the end of a Metal buffer is seen through a span: neighbours
    /// share a line, and no byte.
    #[test]
    fn buffers_side_by_side_do_not_clash() {
        let _one = alone();
        let (a, span) = (at(26), at(27));
        fresh(a, 0x8000);
        fresh(span, 0x8000);
        shown_twice(970, span, std::iter::once((a, 0x8000)));
        // One through the span up to 0x1234, the next from 0x1240 on; one more that ends in the same line it began in.
        mark(span + 0x200, 0x1034, Use::ViewWrites);
        mark(a + 0x1240, 0x40, Use::ViewWrites);
        mark(a + 0x1280, 0x2000, Use::ViewWrites);
        mark(a + 0x1f0, 0x10, Use::To);
        assert!(none() && !clash(a, 0x8000));
        assert!(seen(a + 0x1240) && seen(span + 0x1233) && !seen(span + 0x1240) && !seen(a + 0x1230));
        // The same again changes nothing, and asks nobody.
        let before = (changed(), FINES.load(Ordering::SeqCst));
        mark(span + 0x200, 0x1034, Use::ViewWrites);
        mark(a + 0x1240, 0x40, Use::ViewWrites);
        assert_eq!((changed(), FINES.load(Ordering::SeqCst)), before);
        // 16 bytes both have.
        mark(a + 0x1230, 0x10, Use::View);
        assert!(!none() && clash(a + 0x1200, 1) && clash(span + 0x12ff, 1) && !clash(a + 0x1100, 0x100) && !clash(a + 0x1300, 0x100));
        assert_eq!(CLASHES.load(Ordering::SeqCst), 1);
        // What was written in part goes with its address as well.
        gone(span, 0x8000);
        shown_once(970);
        assert!(gone_since() && none());
        fresh(span, 0x8000);
        assert!(!row(span + 0x1200).unwrap().written() && row(a + 0x1200).unwrap().written());
        // A line written whole through one address, and the end of a range through the other.
        shown_twice(971, span, std::iter::once((a, 0x8000)));
        mark(span + 0x1200, 0x100, Use::View);
        assert_eq!(CLASHES.load(Ordering::SeqCst), 1);
        shown_once(971);
    }

    #[test]
    fn a_long_range_is_marked_whole_and_once() {
        let _one = alone();
        let (a, span, len) = (at(2) + 3 * BLOCK - 0x4000, at(4), 5 * BLOCK);
        fresh(a, len);
        fresh(span, len);
        shown_twice(2, span, [(a, len as usize)].into_iter());
        for _ in 0..3 {
            mark(a + 0x100, len - 0x200, Use::View);
        }
        assert!(none());
        for (place, clashes) in [(0, false), (len - 0x100, false), (0x100, true), (len - 0x200, true), (2 * BLOCK, true)] {
            mark(span + place, 1, Use::To);
            assert_eq!(clash(a + place, 1), clashes, "{place:#x}");
        }
        // Wiped, it is marked anew, though the thread and the blocks had seen the same range.
        shown_once(2);
        fresh(a, len);
        fresh(span, len);
        shown_twice(3, span, [(a, len as usize)].into_iter());
        mark(a + 0x100, len - 0x200, Use::View);
        mark(span + 3 * BLOCK, 1, Use::To);
        assert!(clash(a + 3 * BLOCK, 1));
        shown_once(3);
    }

    /// Buffers, spans over runs of them, spans over spans' memory, addresses given for this and that, spans that go and come:
    /// against a rule that keeps a list of everything given and looks through all of it.
    #[test]
    fn random_uses_agree_with_a_list_of_all_of_them() {
        let _one = alone();
        const BUFFERS: u64 = 6;
        const LEN: u64 = 2 * ROW;
        const LINES: usize = (BUFFERS * LEN / LINE) as usize;
        struct Span {
            id: u64,
            gpu: u64,
            /// Its first buffer, how many.
            first: u64,
            n: u64,
            /// Lines, the 16 bytes of each it was given for reading and for writing, and whether to a program.
            given: Vec<(usize, u16, u16, bool)>,
        }
        let mut seed = 0x1234_5678_9abc_def1u64;
        let mut roll = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) % n
        };
        for round in 0..60u64 {
            let buffer = |k: u64| at(8) + k * 0x40_0000;
            for k in 0..BUFFERS {
                fresh(buffer(k), LEN);
            }
            // Address 0 is that of the buffers themselves.
            let mut spans = vec![Span { id: 0, gpu: 0, first: 0, n: BUFFERS, given: Vec::new() }];
            let mut next = round * 1000 + 100;
            for _ in 0..250 {
                match roll(20) {
                    0 | 1 if spans.len() < 5 => {
                        let first = roll(BUFFERS - 1);
                        let n = 2 + roll(BUFFERS - first - 1);
                        next += 1;
                        // (Addresses are used again.)
                        let gpu = at(9) + (0..5).find(|k| spans.iter().all(|s| s.gpu != at(9) + k * 0x80_0000)).unwrap() * 0x80_0000;
                        fresh(gpu, n * LEN);
                        shown_twice(next, gpu, (first..first + n).map(|k| (buffer(k), LEN as usize)));
                        spans.push(Span { id: next, gpu, first, n, given: Vec::new() });
                    }
                    2 if spans.len() > 1 => {
                        // (Its uses are not looked at any more: whoever waits for what it wrote is told so.)
                        let old = spans.swap_remove(1 + roll(spans.len() as u64 - 1) as usize);
                        gone_since();
                        gone(old.gpu, old.n * LEN);
                        assert_eq!(gone_since(), old.given.iter().any(|&(_, _, written, _)| written != 0), "round {round}");
                        shown_once(old.id);
                    }
                    _ => {
                        let which = roll(spans.len() as u64) as usize;
                        let s = &mut spans[which];
                        // (Of the buffers themselves, one alone.)
                        let (base, from, room) = if s.id == 0 {
                            let k = roll(BUFFERS);
                            (buffer(k), k * LEN, LEN)
                        } else {
                            (s.gpu, s.first * LEN, s.n * LEN)
                        };
                        let start = roll(room);
                        let most = if roll(3) == 0 { room - start } else { (room - start).min(700) };
                        let len = 1 + roll(most);
                        let what = Use::ALL[roll(13) as usize];
                        mark(base + start, len, what);
                        for part in (from + start) / PART..=(from + start + len - 1) / PART {
                            let (line, bit) = ((part * PART / LINE) as usize, 1u16 << (part % (LINE / PART)));
                            s.given.push((line, if what.reads() { bit } else { 0 }, if what.writes() { bit } else { 0 }, what.any_time()));
                        }
                    }
                }
                // Two addresses, one of them given for writing.
                let mut by = vec![vec![(0u16, 0u16); spans.len()]; LINES];
                let mut any_time = [false; LINES];
                for (k, s) in spans.iter().enumerate() {
                    for &(line, read, written, program) in &s.given {
                        by[line][k].0 |= read;
                        by[line][k].1 |= written;
                        any_time[line] |= program;
                    }
                }
                let clashing = |each: &Vec<(u16, u16)>| (0..each.len()).any(|i| (0..each.len()).any(|j| j != i && each[i].1 & (each[j].0 | each[j].1) != 0));
                let clashes: Vec<bool> = by.iter().map(clashing).collect();
                assert_eq!(CLASHES.load(Ordering::SeqCst), clashes.iter().filter(|&&c| c).count() as u64, "round {round}");
                assert_eq!(no_clash(), !clashes.contains(&true), "round {round}");
                let loose = (0..LINES).filter(|&l| clashes[l] && any_time[l]).count() as u64;
                assert_eq!((LOOSE.load(Ordering::SeqCst), none()), (loose, loose == 0), "round {round}");
                for line in 0..LINES {
                    let (k, off) = (line as u64 * LINE / LEN, line as u64 * LINE % LEN);
                    assert_eq!(clash(buffer(k) + off, LINE), clashes[line], "round {round}, line {line} of the buffers");
                }
                for s in &spans[1..] {
                    for line in 0..s.n * LEN / LINE {
                        assert_eq!(clash(s.gpu + line * LINE, 1), clashes[(s.first * LEN / LINE + line) as usize], "round {round}, line {line} of a span");
                    }
                }
            }
            for s in spans.drain(1..) {
                shown_once(s.id);
            }
        }
    }

    /// What it costs to give out an address that has its marks already, and to ask about it.
    #[test]
    #[ignore = "a measurement"]
    fn what_a_mark_costs() {
        let _one = alone();
        let (a, span) = (at(20), at(21));
        fresh(a, 0x40_0000);
        fresh(span, 0x40_0000);
        shown_twice(950, span, std::iter::once((a, 0x40_0000)));
        mark(a, 0x100, Use::ViewWrites);
        mark(span, 0x100, Use::View);
        for (name, len, what) in [("256 bytes", 0x100u64, Use::Constants), ("16 KiB", 0x4000, Use::View), ("1 MiB", 0x10_0000, Use::View)] {
            let places = (0x40_0000 - 0x1000 - len) / 0x100;
            let go = |f: &dyn Fn(u64)| {
                let began = Instant::now();
                for k in 0..200_000u64 {
                    f(a + 0x1000 + k * 7 % places % 64 * 0x100);
                }
                began.elapsed().as_nanos() as f64 / 200_000.0
            };
            let first = go(&|gpu| mark(gpu, len, what));
            let again = go(&|gpu| mark(gpu, len, what));
            let asked = go(&|gpu| assert!(!clash(gpu, len)));
            println!("{name}: marked {first:.1} ns, again {again:.1} ns, asked {asked:.1} ns");
        }
        shown_once(950);
    }

    /// Threads that give out both addresses of the same bytes at once, while they get the second one.
    #[test]
    fn a_clash_is_known_as_soon_as_both_marks_are_there() {
        let _one = alone();
        for round in 0..200u64 {
            let (a, span) = (at(12), at(13));
            fresh(a, 0x1_0000);
            fresh(span, 0x1_0000);
            let since = changed();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    FORCED.set(Some(true));
                    mark(a + 0x4000, 0x4000, Use::ViewWrites);
                });
                FORCED.set(Some(true));
                shown_twice(500 + round, span, std::iter::once((a, 0x1_0000)));
                mark(span + 0x4000, 0x100, Use::Counts);
            });
            assert!(clash(a + 0x4000, 1) && !clash(a + 0x4100, 0x4000 - 0x100) && changed() > since, "round {round}");
            shown_once(500 + round);
            assert!(none(), "round {round}");
        }
    }

    #[test]
    fn what_the_words_of_a_submission_say_goes_with_the_first_new_clash() {
        let _one = alone();
        let near = Stream::BARRIER_WORD | Stream::NEAR;
        // A barrier, a command of three words whose operands look like header words, a barrier.
        let copy = Kind::Copy as u64 | 3 << 16 | Stream::NEAR;
        let words = [near | Stream::BARRIER_NARROW, copy, near, near, Stream::BARRIER_WORD];
        let mut same = words;
        submission(&mut same, Some(changed()));
        assert_eq!(same, words);
        start(&mut same);
        assert_eq!(same[0], words[0] | Stream::START_NEAR);
        assert_eq!(same[1..], words[1..]);
        let (a, span) = (at(14), at(15));
        fresh(a, ROW);
        fresh(span, ROW);
        let since = changed();
        shown_twice(900, span, std::iter::once((a, ROW as usize)));
        mark(a, 1, Use::ViewWrites);
        mark(span, 1, Use::View);
        submission(&mut same, Some(since));
        let wide = Stream::BARRIER_WORD;
        assert_eq!(same, [wide | Stream::BARRIER_NARROW | Stream::START_NEAR | Stream::START_WIDE, copy & !Stream::NEAR, near, near, wide]);
        start(&mut same);
        assert_eq!(same[0], wide | Stream::BARRIER_NARROW | Stream::START_WIDE);
        // Looked up after it, what they say stands; the start is about everything all the same.
        let mut later = words;
        submission(&mut later, Some(changed()));
        assert_eq!(later[0], words[0] | Stream::START_WIDE);
        assert_eq!(later[1..], words[1..]);
        shown_once(900);
    }

    /// What a lost submission is told with: counted by command, whatever its operands look like, and as the library gets it.
    #[test]
    fn what_a_submission_asked_for_is_counted_command_by_command() {
        let _one = alone();
        widened_here();
        let near = Stream::BARRIER_WORD | Stream::NEAR;
        let copy = Kind::Copy as u64 | 3 << 16;
        let draw = Kind::Draw as u64 | 2 << 16;
        let words = [near, copy | Stream::NEAR, near, Stream::BARRIER_WORD, copy, Stream::BARRIER_WORD, 0, draw, Stream::BARRIER_WORD, near, Stream::BARRIER_FRAG_WORD];
        let told = |words: &[u64], widened| {
            let mut words = words.to_vec();
            start(&mut words);
            wanted(&words, widened)
        };
        let all = Wanted { barriers: 3, with: 1, commands: 1, begins: false, widened: [0; 2] };
        assert_eq!(told(&words, widened_here()), Some(all));
        assert_eq!(wanted(&words, [0; 2]), Some(Wanted { begins: true, ..all }), "the start does not say that nothing clashes");
        // A clash takes back what was said before it; a list at other addresses says nothing either.
        let (a, span) = (at(47), at(48));
        fresh(a, ROW);
        fresh(span, ROW);
        let since = changed();
        shown_twice(983, span, std::iter::once((a, ROW as usize)));
        mark(a, 1, Use::To);
        mark(span, 1, Use::View);
        let mut later = words;
        submission(&mut later, Some(changed()));
        assert_eq!(told(&later, widened_here()), Some(Wanted { begins: true, ..all }));
        let mut old = words;
        submission(&mut old, Some(since));
        let mut moved = words;
        widen_moved(&mut moved);
        widen_moved(&mut moved);
        let here = widened_here();
        assert_eq!((here, widened_here()), ([1, 2], [0; 2]));
        assert_eq!(told(&old, here), Some(Wanted { with: 3, commands: 2, begins: true, widened: here, ..all }));
        assert_eq!(told(&[], here), None);
        shown_once(983);
        FORCED.set(Some(false));
        assert_eq!(told(&words, here), None, "another value of the switch");
    }

    /// A clash of what a command writes: the next submissions begin with the option, once, and what was said before it is taken back.
    /// From then on only the command has it.
    #[test]
    fn a_clash_only_a_command_is_behind_is_over_after_the_next_submissions() {
        let _one = alone();
        let (a, span) = (at(45), at(46));
        fresh(a, ROW);
        fresh(span, ROW);
        shown_twice(982, span, std::iter::once((a, ROW as usize)));
        let near = Stream::BARRIER_WORD | Stream::NEAR;
        let since = changed();
        mark(span, 0x1000, Use::Root);
        mark(a + 0x800, 0x10, Use::To);
        for k in 0..SOON_AFTER + 2 {
            // Recorded before it: taken back, whenever it comes. Recorded after it: stands.
            let (mut old, mut new) = ([near; 2], [near; 2]);
            submission(&mut new, Some(changed()));
            let first = if k < SOON_AFTER { near | Stream::START_WIDE } else { near };
            assert_eq!(new, [first, near], "submission {k}");
            start(&mut new);
            assert_eq!(new[0], first | Stream::START_NEAR, "submission {k}");
            let soon = SOON.load(Ordering::SeqCst);
            submission(&mut old, Some(since));
            assert_eq!(old[1], Stream::BARRIER_WORD, "submission {k}");
            SOON.store(soon, Ordering::SeqCst);
        }
        shown_once(982);
    }

    /// A mark another thread has just set, and still looks for what clashes with it, counts for a submission that found it set.
    #[test]
    fn a_submission_waits_for_marks_that_are_being_looked_at() {
        let _one = alone();
        let (since, looking) = (changed(), twice());
        let words = std::thread::scope(|scope| {
            let other = scope.spawn(|| {
                FORCED.set(Some(true));
                let mut words = [Stream::BARRIER_WORD | Stream::NEAR; 2];
                submission(&mut words, Some(since));
                words
            });
            std::thread::sleep(Duration::from_millis(50));
            CLASHES.fetch_add(1, Ordering::SeqCst);
            CHANGED.fetch_add(1, Ordering::SeqCst);
            drop(looking);
            other.join().unwrap()
        });
        assert_eq!(words[1], Stream::BARRIER_WORD);
        // A list recorded long ago: a span has come since, and nothing clashes.
        CLASHES.store(0, Ordering::SeqCst);
        let mut words = [Stream::BARRIER_WORD | Stream::NEAR; 2];
        submission(&mut words, Some(since));
        assert_eq!(words, [Stream::BARRIER_WORD | Stream::NEAR; 2]);
    }

    #[test]
    fn what_was_written_through_an_address_that_is_gone_is_waited_for_once() {
        let _one = alone();
        let (a, span) = (at(22), at(23));
        fresh(a, 2 * ROW);
        fresh(span, 2 * ROW);
        shown_twice(960, span, std::iter::once((a, 2 * ROW as usize)));
        let near = Stream::BARRIER_WORD | Stream::NEAR;
        let waits = || {
            let mut words = [near, near];
            submission(&mut words, Some(changed()));
            assert_eq!((words[0] & !Stream::START_WIDE, words[1]), (near, near), "what it says of itself stands");
            words[0] != near
        };
        // It was only read through, or the part that goes was not written.
        mark(span, 2 * ROW, Use::View);
        gone(span, 2 * ROW);
        assert!(!waits());
        mark(span + ROW + 0x300, 1, Use::To);
        gone(span, ROW);
        assert!(!waits());
        gone(span, 2 * ROW);
        shown_once(960);
        // Nothing clashes, and no submission without a list is told.
        submission(&mut [], None);
        assert!(none() && waits() && !waits());
    }

    /// The title sees memory at one more place: only where its bytes clash may a barrier about that place have been said wrong.
    #[test]
    fn a_new_place_counts_where_its_bytes_clash() {
        let _one = alone();
        let (a, span) = (at(28), at(29));
        fresh(a, 2 * ROW);
        fresh(span, 2 * ROW);
        shown_twice(980, span, std::iter::once((a, 2 * ROW as usize)));
        mark(a + 0x300, 0x100, Use::ViewWrites);
        let said = changed();
        placed(a, 2 * ROW);
        assert_eq!(changed(), said);
        mark(span + 0x300, 0x100, Use::View);
        let said = changed();
        placed(a + ROW, ROW);
        assert_eq!(changed(), said);
        placed(a, ROW);
        assert!(changed() != said);
        shown_once(980);
    }

    /// While marks are taken away, a range is marked, but not known as marked whole: its rows may be among them.
    #[test]
    fn a_range_marked_while_marks_go_is_looked_at_again() {
        let _one = alone();
        let a = at(24);
        fresh(a, BLOCK);
        let whole = || chunk(a).map_or(0, |c| c.full[0].load(Ordering::SeqCst));
        {
            let _wiping = WIPING.lock().unwrap_or_else(|e| e.into_inner());
            WIPED.fetch_add(1, Ordering::SeqCst);
            mark(a, BLOCK, Use::ViewWrites);
            assert_eq!(whole(), 0);
            WIPED.fetch_add(1, Ordering::SeqCst);
            // The thread's own memory of it is of another count.
            mark(a, BLOCK, Use::ViewWrites);
            assert_eq!(whole(), 7, "read and written, at any time");
        }
        fresh(a, BLOCK);
        assert_eq!(whole(), 0);
    }

    /// Of the long ranges that end in one place a thread keeps the longest, for reading and for writing on their own.
    #[test]
    fn what_ends_where_a_marked_range_ends_is_marked_from_there_on_only() {
        let _one = alone();
        let (a, len) = (at(40), 32 * ROW);
        let end = a + len;
        fresh(a, len);
        let row = |n: u64| row(a + n * ROW).unwrap();
        let read = |n: u64| row(n).read.load(Ordering::SeqCst);
        let written = |n: u64| row(n).write.load(Ordering::SeqCst);
        mark(a + 20 * ROW, 12 * ROW, Use::View);
        assert_eq!((read(19), read(20), read(31)), (0, !0, !0));
        // One that begins in it: nothing to do. One that begins ahead of it: what is ahead.
        mark(a + 24 * ROW, 8 * ROW, Use::Root);
        mark(a + 9 * ROW, end - a - 9 * ROW, Use::Root);
        assert_eq!((read(8), read(9), read(19)), (0, !0, !0));
        // Reading says nothing of writing, nor one end of another.
        mark(a + 24 * ROW, 8 * ROW, Use::To);
        assert_eq!((written(23), written(24), written(31)), (0, !0, !0));
        mark(a, 6 * ROW, Use::View);
        assert_eq!((read(5), read(6), read(8)), (!0, 0, 0));
        // Marks that were taken away come back.
        fresh(a, len);
        assert_eq!((read(20), written(24)), (0, 0));
        mark(a + 20 * ROW, 12 * ROW, Use::View);
        mark(a + 24 * ROW, 8 * ROW, Use::To);
        assert_eq!((read(19), read(20), written(23), written(24)), (0, !0, 0, !0));
    }

    #[test]
    fn an_address_nobody_marked_is_seen() {
        let _one = alone();
        let (a, span) = (at(16), at(17));
        fresh(a, ROW);
        fresh(span, ROW);
        assert!(seen(a) && seen(at(18)), "one address, or no title memory");
        shown_twice(901, span, std::iter::once((a, ROW as usize)));
        assert!(!seen(a) && !seen(span + 0x100));
        mark(span + 0x100, 1, Use::View);
        mark(span + 0x200, 0x100, Use::View);
        assert!(seen(span + 0x10f) && !seen(span + 0x110) && seen(span + 0x2ff) && !seen(span + 0x300) && !seen(a + 0x100));
        assert!(none());
        watch_arguments([span + 0x100, 0, at(18)].into_iter());
        assert!(none());
        watch_arguments([span + 0x300].into_iter());
        assert!(!none() && clash(at(18), 1), "nothing is relied on any more");
        shown_once(901);
        assert!(seen(span + 0x300) && seen(a), "whoever has the address now");
    }
}
