// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: the type of a texture view against the type the program is made for.
//!
//! A Metal texture has a type (flat, array, cube, 3D), and Apple's converter writes a program for the types its DXIL
//! names. The console is not so strict, and a title may well give a program for arrays the view of a flat texture. On Apple
//! GPUs of family 10 the machine code for a flat texture and for an array is the same, and both views work with both
//! programs (measured on an M5 Pro). For families 7 to 9 Apple's compiler makes other code for each (measured), and there
//! such a write is lost without a word, as others report who have these chips. So the views have to fit
//! ([`writable_twin`]), and an M5 does not show that one does not.
//!
//! `WINMAC_METAL_VIEW_KINDS=1` (off unless set, diagnostics) counts them, on any chip. The console code of each program is
//! gone through once, when its translation is there: which places of its tables it takes images from, and of what type
//! ([`Program`]). Every texture and view that is made is noted with its type ([`made`]). Then, in one frame of [`EVERY`],
//! what a stage finds in these places is compared. The first view of another type is told, one line a program at most, all
//! are counted, and the counts stand with the frame summary ([`log`]).
//!
//! Not seen: images a program takes from the heap itself or by an index it works out (their number is told), and programs
//! that have a replacement (`crate::shader_replace`), whose types are its own.

#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, RwLock};

use winmac_shader::gfx10::Fields;
use winmac_shader::resource::{self, Resources, Role, Source};
use winmac_shader::{Container, FourCC, HwStage, NativeProgram, RootParam, RootType, ir};

// `MTLTextureType`.
const FLAT: u8 = 2;
const ARRAY: u8 = 3;
const CUBE: u8 = 5;
const DEEP: u8 = 7;

/// The Metal type of the view a program writes a depth texture's colour twin through (`crate::descriptor::metal`), for a
/// D3D12 view of `dimension` and plane `plane`; `own` is the twin's own type, `console_format` the title's format.
///
/// The title copies its 16-bit shadow maps with a program for arrays, and names a flat view where the map has one slice:
/// an array of that slice is what the program needs.
pub(crate) fn writable_twin(dimension: u32, plane: usize, console_format: u32, own: u64) -> u64 {
    match dimension {
        // R16_TYPELESS and D16_UNORM.
        4 if plane == 0 && matches!(console_format, 53 | 55) => u64::from(ARRAY),
        2 | 4 => u64::from(FLAT),
        3 | 5 => u64::from(ARRAY),
        _ => own,
    }
}

/// The log target of what is only told: a filter that shows the Metal backend's lines shows these.
const LOG: &str = "winmac_gpu::metal::view_kinds";

/// `WINMAC_METAL_VIEW_KINDS`.
#[inline]
pub(crate) fn on() -> bool {
    #[cfg(test)]
    if let Some(on) = FORCED.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::switch::on("WINMAC_METAL_VIEW_KINDS");
        if on {
            tracing::info!(target: LOG, "WINMAC_METAL_VIEW_KINDS=1: the types of the textures programs find are compared with those they are made for");
        }
        on
    })
}

#[cfg(test)]
thread_local! {
    /// [`on`] as a test has it, on its own thread.
    pub(crate) static FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// A program is looked at in one frame of so many, each in a frame of its own.
const EVERY: u64 = 32;

/// An image a program takes from a table of its root signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Image {
    /// The title's root parameter, and the descriptor's bytes from the table's handle on.
    slot: u8,
    offset: u32,
    /// The Metal type its code is made for.
    kind: u8,
    writes: bool,
}

/// The images of a program that is in use.
#[derive(Debug)]
pub(crate) struct Program {
    images: Box<[Image]>,
    /// The frame of [`EVERY`] it is looked at in.
    turn: u64,
    told: AtomicBool,
}

/// The Metal type Apple's converter gives an image access of the console's dimension `dim`: 1D ones are flat and of
/// height 1 there. `None`: the translator refuses it.
fn kind_of(dim: u8) -> Option<u8> {
    match dim {
        0 | 1 => Some(FLAT),
        2 => Some(DEEP),
        3 => Some(CUBE),
        4 | 5 => Some(ARRAY),
        _ => None,
    }
}

/// Root parameter and byte offset of a descriptor from a table's fixed place.
fn place(source: &Source, found: &Resources, layout: &[RootParam]) -> Option<(u8, u32)> {
    let Source::Loaded { load, first } = source else { return None };
    let address = found.scalar.iter().find(|(site, _)| site == load)?.1;
    let param = layout.get(address.param)?;
    (param.root == RootType::Table && address.dynamic.is_none())
        .then(|| (param.slot, address.offset.wrapping_add(4 * u32::from(*first))))
}

/// The images `p` takes from its tables, and how many accesses take theirs from elsewhere. `None`: its code is not
/// understood.
fn images(p: &NativeProgram) -> Option<(Vec<Image>, u64)> {
    let program = ir::build(&p.code, p.wave64, p.vgprs).ok()?;
    let found = resource::track(&program, &p.layout, p.stage, None).ok()?;
    let (mut images, mut elsewhere) = (Vec::<Image>::new(), 0);
    for d in found.descriptors.iter().filter(|d| d.role == Role::Resource) {
        let inst = &program.blocks[d.site.0].insts[d.site.1];
        let (Fields::Image { dim, .. }, name) = (&inst.fields, inst.name()) else { continue };
        if name.starts_with("image_bvh") {
            continue;
        }
        let Some(kind) = kind_of(*dim) else { continue };
        let writes = name.starts_with("image_store") || name.starts_with("image_atomic");
        for leaf in d.source.leaves() {
            let Some((slot, offset)) = place(leaf, &found, &p.layout) else {
                elsewhere += 1;
                continue;
            };
            match images.iter_mut().find(|i| (i.slot, i.offset, i.kind) == (slot, offset, kind)) {
                Some(known) => known.writes |= writes,
                None => images.push(Image { slot, offset, kind, writes }),
            }
        }
    }
    Some((images, elsewhere))
}

// Of the programs in use: gone through, not understood, with accesses that take their image from elsewhere, those accesses.
const THROUGH: usize = 0;
const UNCLEAR: usize = 1;
const LOOSE: usize = 2;
const LOOSE_USES: usize = 3;
static PROGRAMS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

impl Program {
    /// The images of the program in `container`, a console shader container.
    pub(crate) fn of(container: &[u8]) -> Program {
        let native = (|| {
            let c = Container::parse(container).ok()?;
            let part = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC))?;
            let mut all = winmac_shader::native_programs(part.data).ok()?.into_iter();
            all.find(|p| matches!(p.stage, HwStage::Vs | HwStage::Ps | HwStage::Ms | HwStage::Cs))
        })();
        let found = native.as_ref().and_then(images);
        PROGRAMS[if found.is_some() { THROUGH } else { UNCLEAR }].fetch_add(1, Relaxed);
        let (images, elsewhere) = found.unwrap_or_default();
        if elsewhere > 0 {
            PROGRAMS[LOOSE].fetch_add(1, Relaxed);
            PROGRAMS[LOOSE_USES].fetch_add(elsewhere, Relaxed);
        }
        Program { images: images.into(), turn: u64::from(blake3::hash(container).as_bytes()[0]) % EVERY, told: AtomicBool::new(false) }
    }

    /// Whether frame `frame` is one in which it is looked at.
    #[inline]
    pub(crate) fn due(&self, frame: u64) -> bool {
        frame % EVERY == self.turn && !self.images.is_empty()
    }

    /// Compares what the program finds: `shown` gives the resource ID of the texture view at a table's place, `None` where
    /// that is not known at the moment. The first one of another type, if this is the first time, for the log.
    fn compare(&self, noted: &Noted, counts: &Counts, shown: impl Fn(u8, u32) -> Option<u64>) -> Option<(Image, Made)> {
        counts.stages.fetch_add(1, Relaxed);
        let mut first = None;
        for image in &self.images {
            let made = shown(image.slot, image.offset).and_then(|id| noted.get(id));
            match made {
                None => counts.unknown.fetch_add(1, Relaxed),
                Some(m) if m.null => counts.null.fetch_add(1, Relaxed),
                Some(m) if m.kind == image.kind => counts.fits.fetch_add(1, Relaxed),
                Some(m) => {
                    first = first.or(Some((*image, m)));
                    *counts.other.lock().unwrap_or_else(|e| e.into_inner()).entry((image.kind, m.kind, image.writes)).or_insert(0) += 1;
                    0
                }
            };
        }
        first.filter(|_| !self.told.swap(true, Relaxed))
    }

    /// [`Program::compare`] for the program `hash` of stage `stage`, told.
    pub(crate) fn look(&self, stage: &str, hash: &str, shown: impl Fn(u8, u32) -> Option<u64>) {
        static PROGRAMS_TOLD: AtomicU64 = AtomicU64::new(0);
        let Some((image, made)) = self.compare(&NOTED, &COUNTS, shown) else { return };
        tracing::warn!(
            n = PROGRAMS_TOLD.fetch_add(1, Relaxed) + 1,
            stage,
            hash,
            root_parameter = image.slot,
            offset = format_args!("{:#x}", image.offset),
            wants = name(image.kind),
            finds = name(made.kind),
            writes = image.writes,
            format = made.format,
            "WINMAC_METAL_VIEW_KINDS: a program finds a texture of another type than it is made for (on an M1 to M4 what it writes there can be lost)"
        );
    }
}

fn name(kind: u8) -> &'static str {
    match kind {
        FLAT => "2D",
        ARRAY => "2D array",
        4 => "2D multisampled",
        CUBE => "cube",
        6 => "cube array",
        DEEP => "3D",
        8 => "2D multisampled array",
        9 => "texture buffer",
        _ => "1D",
    }
}

/// A texture or view as it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Made {
    kind: u8,
    /// One of ours that stands for nothing: it reads zeros and takes what is written, of whatever type.
    null: bool,
    format: u16,
}

/// The textures and views by their Metal resource IDs. A number that is given again is noted again.
struct Noted([RwLock<Option<HashMap<u64, Made>>>; 16]);

impl Noted {
    const fn new() -> Noted {
        Noted([const { RwLock::new(None) }; 16])
    }

    fn shard(&self, id: u64) -> &RwLock<Option<HashMap<u64, Made>>> {
        &self.0[(id.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 60) as usize]
    }

    fn put(&self, id: u64, made: Made) {
        self.shard(id).write().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(id, made);
    }

    fn get(&self, id: u64) -> Option<Made> {
        self.shard(id).read().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&id).copied()
    }
}

static NOTED: Noted = Noted::new();

/// The texture or view with resource ID `id` was made, of Metal type `kind` and pixel format `format`.
pub(crate) fn made(id: u64, kind: u64, format: u64) {
    if on() {
        NOTED.put(id, Made { kind: kind as u8, null: false, format: format as u16 });
    }
}

/// The texture with resource ID `id` stands for nothing.
pub(crate) fn stands_for_nothing(id: u64) {
    if on()
        && let Some(made) = NOTED.get(id)
    {
        NOTED.put(id, Made { null: true, ..made });
    }
}

/// Since the last line: stages looked at; their images that fit, that are null views, that nothing is known of; and those of
/// another type, by the type wanted, the one found and whether the program writes there.
struct Counts {
    stages: AtomicU64,
    fits: AtomicU64,
    null: AtomicU64,
    unknown: AtomicU64,
    other: Mutex<BTreeMap<(u8, u8, bool), u64>>,
}

impl Counts {
    const fn new() -> Counts {
        Counts {
            stages: AtomicU64::new(0),
            fits: AtomicU64::new(0),
            null: AtomicU64::new(0),
            unknown: AtomicU64::new(0),
            other: Mutex::new(BTreeMap::new()),
        }
    }

    /// The line, and all begins anew; none if nothing was looked at.
    fn line(&self) -> Option<String> {
        let [stages, fits, null, unknown] = [&self.stages, &self.fits, &self.null, &self.unknown].map(|c| c.swap(0, Relaxed));
        let other = std::mem::take(&mut *self.other.lock().unwrap_or_else(|e| e.into_inner()));
        if stages == 0 {
            return None;
        }
        let pairs: Vec<String> = other
            .iter()
            .map(|(&(wants, finds, writes), n)| format!("{n} {} for {}{}", name(finds), name(wants), if writes { " (written)" } else { "" }))
            .collect();
        Some(format!(
            "{stages} stages looked at (each program in one frame of {EVERY}), {fits} images of the right type, {} of another{}{}, {null} null views, \
             {unknown} not known",
            other.values().sum::<u64>(),
            if pairs.is_empty() { "" } else { ": " },
            pairs.join(", "),
        ))
    }
}

static COUNTS: Counts = Counts::new();

/// The line of `WINMAC_METAL_VIEW_KINDS` with the frame summary.
pub(crate) fn log() {
    if !on() {
        return;
    }
    if let Some(line) = COUNTS.line() {
        let [through, unclear, loose, uses] = [THROUGH, UNCLEAR, LOOSE, LOOSE_USES].map(|i| PROGRAMS[i].load(Relaxed));
        tracing::info!(
            target: LOG,
            "metal view kinds (WINMAC_METAL_VIEW_KINDS), since the last line: {line}; programs so far: {through}, {unclear} more not \
             understood, {loose} with images from elsewhere than a table's fixed place ({uses} accesses)"
        );
    }
}

/// A program that writes images of these Metal types, one a slot from the start of the table of root parameter 0 on, and is
/// looked at in this frame.
#[cfg(all(test, windows))]
pub(crate) fn for_test(kinds: &[u8]) -> Program {
    let images = kinds.iter().enumerate().map(|(k, &kind)| Image { slot: 0, offset: 0x20 * k as u32, kind, writes: true }).collect();
    Program { images, turn: crate::frame::current() % EVERY, told: AtomicBool::new(false) }
}

/// The counts since the last call, for a test.
#[cfg(all(test, windows))]
pub(crate) fn line_for_test() -> Option<String> {
    COUNTS.line()
}

#[cfg(test)]
mod tests {
    use super::*;
    use winmac_shader::UsedResource;
    use winmac_shader::native::{ComputeIo, StageIo};

    const LOAD: u32 = 0x00;
    const STORE: u32 = 0x08;

    /// A compute program with a table at user data 4 (root parameter 7) that does `(op, dim)` on the image `0x20 * k` bytes
    /// into it, for the `k`th of `all`.
    fn program(all: &[(u32, u32)]) -> NativeProgram {
        let mut words = vec![0xBE85_0380]; // s_mov_b32 s5, 0
        for (k, &(op, dim)) in all.iter().enumerate() {
            // s_load_dwordx8 s[8:15], s[4:5], 0x20 * k
            words.extend([0xF40C_0202, 0xFA00_0000 | 0x20 * k as u32]);
            // image_<op> v[4:7], v[0:2], s[8:15], dmask:0xf, unorm
            words.extend([0xF000_0000 | op << 18 | 1 << 12 | 0xF << 8 | dim << 3, 4 << 8 | (8 >> 2) << 16]);
        }
        words.push(0xBF81_0000); // s_endpgm
        NativeProgram {
            stage: HwStage::Cs,
            wave64: false,
            vgprs: 8,
            layout: vec![RootParam { root: RootType::Table, table_offset_dwords: 0, sgprs: 1, base_register: 0, user_data: 4, slot: 7 }],
            used: Vec::<UsedResource>::new(),
            io: StageIo::Cs(ComputeIo { rsrc2: 5 << 1, threads: [1, 1, 1] }),
            code: words.into_iter().flat_map(u32::to_le_bytes).collect(),
        }
    }

    fn image(k: u32, kind: u8, writes: bool) -> Image {
        Image { slot: 7, offset: 0x20 * k, kind, writes }
    }

    #[test]
    fn a_programs_code_names_the_types_of_its_images() {
        // 2D, 2D array, 3D, cube, 1D, 1D array.
        let p = program(&[(LOAD, 1), (STORE, 5), (LOAD, 2), (LOAD, 3), (STORE, 0), (LOAD, 4)]);
        let (images, elsewhere) = images(&p).expect("understood");
        assert_eq!(
            images,
            [image(0, FLAT, false), image(1, ARRAY, true), image(2, DEEP, false), image(3, CUBE, false), image(4, FLAT, true), image(5, ARRAY, false)]
        );
        assert_eq!(elsewhere, 0);
    }

    #[test]
    fn an_image_read_and_written_is_one() {
        let mut p = program(&[(LOAD, 5), (STORE, 5)]);
        // The second one from the first one's place.
        p.code[4 * 6..4 * 7].copy_from_slice(&0xFA00_0000u32.to_le_bytes());
        assert_eq!(images(&p).expect("understood"), (vec![image(0, ARRAY, true)], 0));
    }

    #[test]
    fn two_images_of_one_load_have_a_place_each() {
        let mut p = program(&[(LOAD, 1), (STORE, 5)]);
        // One load of both, sixteen words from 0x40 on, in place of the first (into the registers from 8 on), two s_nop in place of
        // the second, and the second image from the registers from 16 on.
        for (at, word) in [(1, 0xF410_0202u32), (2, 0xFA00_0040), (5, 0xBF80_0000), (6, 0xBF80_0000), (8, 4 << 8 | (16 >> 2) << 16)] {
            p.code[4 * at..4 * at + 4].copy_from_slice(&word.to_le_bytes());
        }
        assert_eq!(images(&p).expect("understood"), (vec![image(2, FLAT, false), image(3, ARRAY, true)], 0));
    }

    #[test]
    fn an_image_that_is_in_no_table_is_only_counted() {
        let mut p = program(&[(LOAD, 1)]);
        p.layout[0].root = RootType::ResourceHeap;
        assert_eq!(images(&p).expect("understood"), (vec![], 1));
        p.code = vec![1, 2, 3];
        assert_eq!(images(&p), None);
    }

    fn of(images: Vec<Image>) -> Program {
        Program { images: images.into(), turn: 5, told: AtomicBool::new(false) }
    }

    #[test]
    fn a_program_is_told_once_and_counted_ever_after() {
        let (noted, counts) = (Noted::new(), Counts::new());
        noted.put(10, Made { kind: FLAT, null: false, format: 20 });
        noted.put(11, Made { kind: ARRAY, null: false, format: 20 });
        noted.put(12, Made { kind: FLAT, null: true, format: 125 });
        let p = of(vec![image(0, ARRAY, true), image(1, ARRAY, false), image(2, ARRAY, false), image(3, ARRAY, false)]);
        let shown = |_: u8, offset: u32| [Some(11), Some(11), Some(12), None].get(offset as usize / 0x20).copied().flatten();
        assert_eq!(p.compare(&noted, &counts, shown), None);
        assert_eq!(
            counts.line().unwrap(),
            "1 stages looked at (each program in one frame of 32), 2 images of the right type, 0 of another, 1 null views, 1 not known"
        );
        // The flat view of a map with one slice.
        let shown = |_: u8, offset: u32| Some(if offset == 0 { 10 } else { 11 });
        assert_eq!(p.compare(&noted, &counts, shown), Some((image(0, ARRAY, true), Made { kind: FLAT, null: false, format: 20 })));
        assert_eq!(p.compare(&noted, &counts, shown), None);
        assert_eq!(
            counts.line().unwrap(),
            "2 stages looked at (each program in one frame of 32), 6 images of the right type, 2 of another: 2 2D for 2D array (written), \
             0 null views, 0 not known"
        );
        assert_eq!(counts.line(), None);
        // A number Metal gives again is what it was given for last.
        noted.put(10, Made { kind: ARRAY, null: false, format: 23 });
        assert_eq!(noted.get(10).map(|m| m.kind), Some(ARRAY));
    }

    #[test]
    fn each_program_has_a_frame_of_its_own() {
        let p = of(vec![image(0, FLAT, false)]);
        assert_eq!((0..EVERY).filter(|&f| p.due(f)).collect::<Vec<_>>(), [5]);
        assert!(p.due(EVERY * 1000 + 5) && !of(vec![]).due(5));
    }

    #[test]
    fn a_flat_view_of_a_16_bit_shadow_map_is_an_array_of_one_slice() {
        let (flat, array) = (u64::from(FLAT), u64::from(ARRAY));
        for format in [53, 55] {
            assert_eq!(writable_twin(4, 0, format, flat), array);
            // Another plane is as the title says, and so is what it names as an array.
            assert_eq!(writable_twin(4, 1, format, flat), flat);
            assert_eq!(writable_twin(5, 0, format, flat), array);
        }
        // 32 bits (R32_TYPELESS, D32_FLOAT, R32G8X24_TYPELESS and D32_FLOAT_S8X24), and R16_UNORM.
        for format in [39, 40, 19, 20, 56] {
            assert_eq!(writable_twin(4, 0, format, array), flat);
        }
        assert_eq!((writable_twin(2, 0, 55, array), writable_twin(3, 0, 55, flat), writable_twin(0, 0, 55, array)), (flat, array, array));
    }
}
