// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac (`WINMAC_METAL_ATOMIC_LAYERS`): the GPU's atomics on 32-bit textures reach every slice and level.
//!
//! An Apple GPU before family 10 has no such instruction for a texture. Apple's compiler works out where the texel lies in
//! memory, and takes the way from one slice to the next, and to the level a view starts at, from the lower half of the
//! texture's resource ID. The drivers of families 7 to 9 put 0 there unless the texture was made with
//! `MTLTextureUsageShaderAtomic`. Without it every atomic on a volume, an array or a smaller level lands in slice 0 of
//! level 0. (Read in ten drivers of macOS 27.2; with the compiler's own routine run on a CPU 1 of 192 slices came out
//! right without the usage and all with it. Not measured on an M1 to M4: we have none. An M5 has the instruction.)
//!
//! **Which textures** ([`takes`]): Metal has 32-bit atomics on `R32Uint` and `R32Sint` alone and ends the process where
//! the usage is asked for with any other format, so it is asked for only where the title's own format is one of these.
//! An RGB9E5 texture is made in `R32Uint` too (`crate::metal::texture`), but nothing does atomics on one and it is never
//! asked for, nor is a texture of 32 bits without a type (39), which is made in `R32Float`. A flat texture of one
//! level has only the slice an atomic lands in anyway: it stays as it is. The memory of all these is the GPU's own
//! (private), alone or in the alias pool's heap; both ways take their usage from one place (`described`).
//!
//! No program changes, and no key of one.
//!
//! **Whether it is so** the GPU itself says, once a run where the usage is asked for ([`filled`]): an atomic marks each texel
//! of two small volumes, one made for atomics and one without, and the log tells how many slices of each filled. By the
//! drivers an M1 to M4 fills one of the second. An M5 Pro filled them all.

#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::hair_atomic::ATOMIC;
use crate::small_program::{END, LOAD_UAV, OR, container, volume_atomic};

/// The log target of what is only told: the Metal backend's lines are shown (`winmac_gpu::metal=info`).
const LOG: &str = "winmac_gpu::metal::atomic_layers";

/// `MTLPixelFormatR32Uint` and `MTLPixelFormatR32Sint` (`crate::metal::format` is there on Windows only).
const R32_UINT: u64 = 53;
const R32_SINT: u64 = 54;

/// The last Apple GPU family whose drivers want to be asked: M3 and M4.
const LAST: u32 = 1009;

/// Most textures the log tells of.
const TOLD: usize = 64;

/// Whether the usage is asked for: up to family [`LAST`], given as `WINMAC_METAL_GPU_FAMILY`; `0` nowhere, `1` everywhere.
fn wanted(value: Option<&str>, family: Option<&str>) -> bool {
    match value.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => family.and_then(|f| f.trim().parse::<u32>().ok()).is_some_and(|f| f <= LAST),
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let var = |name| std::env::var(name).ok();
        wanted(var("WINMAC_METAL_ATOMIC_LAYERS").as_deref(), var("WINMAC_METAL_GPU_FAMILY").as_deref())
    })
}

/// Metal made a texture without the usage that it had not made with it.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// Whether a texture made in Metal format `format`, for a title's whose own format is `own`, can have the usage and has a
/// use for it: `layered`, more than one slice or level.
pub(crate) fn takes(own: u64, format: u64, samples: u32, layered: bool) -> bool {
    matches!(format, R32_UINT | R32_SINT) && own == format && samples <= 1 && layered
}

/// The usage a title's texture of Metal format `own` asks for beyond the usual: [`ATOMIC`] or nothing.
pub(crate) fn usage(own: u64, unordered: bool, samples: u32, layered: bool) -> u64 {
    // Asked at every look for a texture: the cheap part first.
    if takes(own, own, samples, layered) && unordered && on() && !REFUSED.load(Ordering::Relaxed) { ATOMIC } else { 0 }
}

/// What to try a texture with that Metal did not make, if it was asked for with the usage of these: `usage` without it.
pub(crate) fn without(format: u64, usage: u64) -> Option<u64> {
    (matches!(format, R32_UINT | R32_SINT) && usage & ATOMIC != 0).then_some(usage & !ATOMIC)
}

/// Metal made that one [`without`]: no texture is asked for it from here on (one that lacks it would be made again at
/// every look). The atomics of hair are another matter (`crate::hair_atomic`) and stay.
pub(crate) fn refused(format: u64, shape: Shape) {
    if !REFUSED.swap(true, Ordering::Relaxed) {
        tracing::error!(
            format,
            ?shape,
            "WINMAC_METAL_ATOMIC_LAYERS: Metal makes no such texture for atomics: they land in its first slice, and so they do in \
             all that are made from here on"
        );
    }
}

/// Width, height, slices (of a volume or an array) and levels.
pub(crate) type Shape = [u32; 4];

/// The title's texture of DXGI format `dxgi` and this shape was made for unordered access, a volume or not: told once a
/// shape, on every chip, with whether it has the usage. Those without a type or of floats are told too: whether the title
/// does its atomics on such ones is not known, and they are made as before.
pub(crate) fn made(dxgi: u32, volume: bool, shape: Shape, usage: u64, placed: bool) {
    let layered = shape[2] > 1 || shape[3] > 1;
    if !layered || !matches!(dxgi, 39 | 41 | 42 | 43) {
        return;
    }
    static SEEN: Mutex<BTreeSet<(u32, bool, Shape, bool)>> = Mutex::new(BTreeSet::new());
    let atomics = usage & ATOMIC != 0;
    if !first(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()), (dxgi, volume, shape, atomics)) {
        return;
    }
    let [width, height, slices, levels] = shape;
    #[cfg(all(windows, not(test)))]
    if atomics {
        tell_filled();
    }
    tracing::info!(
        target: LOG,
        dxgi,
        volume,
        width,
        height,
        slices,
        levels,
        atomics,
        placed,
        "a texture of one 32-bit number with slices or levels that the title's programs write (WINMAC_METAL_ATOMIC_LAYERS)"
    );
}

/// A texture with the usage is about to be viewed as RGB9E5: another title texture of that format lies at the same memory.
/// Metal makes such a view (macOS 27.2: its check of views does not look at the usage, and an M5 Pro made one). Told once and
/// before, as Metal ends the process for what it does not make.
pub(crate) fn seen_as_rgb9e5(shape: Shape) {
    static TOLD: AtomicBool = AtomicBool::new(false);
    if !TOLD.swap(true, Ordering::Relaxed) {
        tracing::info!(
            target: LOG,
            ?shape,
            "a texture made for atomics is viewed as RGB9E5 as well; if this is the last line of the log, start with WINMAC_METAL_ATOMIC_LAYERS=0"
        );
    }
}

/// The small volumes: texels across (one up), and slices. A thread for each texel.
const ACROSS: usize = 4;
const SLICES: usize = 8;

/// A small console program whose 32 threads each OR a 1 into the texel `(i & 3, 0, i >> 2)` of a volume.
fn marks() -> Vec<u8> {
    let mut words = LOAD_UAV.to_vec();
    words.extend([
        0x7E02_0281, // v_mov_b32 v1, 1
        0x3604_0083, // v_and_b32 v2, 3, v0
        0x7E06_0280, // v_mov_b32 v3, 0
        0x2C08_0082, // v_lshrrev_b32 v4, 2, v0
    ]);
    words.extend(volume_atomic(OR, 1));
    words.push(END);
    container(&words)
}

/// The slices with a mark in every texel.
fn full(texels: &[u32]) -> usize {
    texels.chunks(ACROSS).filter(|slice| slice.iter().all(|&t| t == 1)).count()
}

/// How many of [`SLICES`] slices the GPU fills by [`marks`]: of a volume made for atomics, and of one made without.
#[cfg(windows)]
fn filled() -> Result<[usize; 2], String> {
    use crate::descriptor::metal::Entry;
    use crate::metal::{Stream, TextureArgs};
    // In one buffer: the two views, zeros, and what the volumes hold in the end.
    const ZEROS: u64 = 0x100;
    const HELD: [u64; 2] = [0x200, 0x300];
    let m = crate::metal::metal().ok_or("no Metal backend")?;
    let program = crate::small_program::pipeline(&marks(), crate::shader_cache::runtime_options())?;
    let args = TextureArgs {
        kind: 7,
        format: R32_UINT,
        width: ACROSS as u64,
        height: 1,
        depth: SLICES as u64,
        layers: 1,
        levels: 1,
        samples: 1,
        // Read, write, views of other formats; private: as the title's.
        usage: 0x13,
        storage: 2,
        ..Default::default()
    };
    let volumes = [args.usage | ATOMIC, args.usage].map(|usage| m.texture(TextureArgs { usage, ..args }));
    let (Some(buffer), [Some(with), Some(without)]) = (m.new_buffer(0x400), volumes) else {
        return Err("no memory for two small volumes".into());
    };
    let volumes = [with, without];
    let (size, row) = ([ACROSS as u32, 1, SLICES as u32], 4 * ACROSS as u64);
    let mut s = Stream::default();
    for (slot, volume) in volumes.iter().enumerate() {
        let entry = Entry { view: volume.resource_id, ..Entry::default() };
        // SAFETY: the start of our own buffer, which the GPU has not seen yet.
        unsafe { (buffer.cpu as *mut Entry).add(slot).write_unaligned(entry) };
        s.upload(buffer.handle, ZEROS, row, row, volume.handle, 0, 0, [0; 3], size);
    }
    s.barrier();
    for slot in 0..2 {
        s.dispatch(program.handle, program.threads, (buffer.handle, 0), &crate::small_program::arguments(slot), [1; 3]);
    }
    s.barrier();
    for (volume, at) in volumes.iter().zip(HELD) {
        s.download(volume.handle, 0, 0, [0; 3], size, buffer.handle, at, row, row);
    }
    let serial = m.submit(&mut s).map_err(|word| format!("the stream stopped at word {word}"))?;
    if m.wait(serial, std::time::Duration::from_secs(10)) < serial {
        // Nothing is released: the GPU may still come to it.
        return Err("the GPU did not finish in ten seconds".into());
    }
    // SAFETY: our own buffer, and the GPU is through with it.
    let held = HELD.map(|at| full(unsafe { std::slice::from_raw_parts((buffer.cpu + at as usize) as *const u32, ACROSS * SLICES) }));
    for handle in [with.handle, without.handle, buffer.handle, program.handle] {
        m.release(handle);
    }
    Ok(held)
}

/// Tells what [`filled`] found, once, from a thread of its own: the title goes on.
#[cfg(all(windows, not(test)))]
fn tell_filled() {
    static BEGUN: AtomicBool = AtomicBool::new(false);
    if BEGUN.swap(true, Ordering::Relaxed) {
        return;
    }
    let _ = std::thread::Builder::new().name("winmac atomic layers".into()).spawn(|| match filled() {
        Ok([with, without]) => tracing::info!(
            target: LOG,
            of = SLICES,
            with,
            without,
            "WINMAC_METAL_ATOMIC_LAYERS: slices that atomics filled, of a small volume made with the usage and of one made without"
        ),
        Err(why) => tracing::warn!(why, "WINMAC_METAL_ATOMIC_LAYERS: whether atomics fill every slice is not known"),
    });
}

/// Whether `one` is new, and one of the first [`TOLD`].
fn first<T: Ord>(seen: &mut BTreeSet<T>, one: T) -> bool {
    seen.len() < TOLD && seen.insert(one)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asked_for_up_to_the_m4_unless_said_otherwise() {
        for family in ["1007", "1008", " 1009 "] {
            assert!(wanted(None, Some(family)) && wanted(Some(""), Some(family)), "{family}");
            assert!(!wanted(Some("0"), Some(family)) && !wanted(Some(" 0 "), Some(family)), "{family}");
        }
        for family in [Some("1010"), Some("1011"), Some(""), Some("M4"), None] {
            assert!(!wanted(None, family), "{family:?}");
            assert!(wanted(Some("1"), family), "{family:?}");
        }
    }

    #[test]
    fn only_whole_numbers_of_32_bits_with_slices_or_levels_take_it() {
        for format in 0..=600 {
            assert_eq!(takes(format, format, 1, true), format == 53 || format == 54, "Metal format {format}");
        }
        assert!(takes(53, 53, 0, true), "no number of samples is one sample");
        assert!(!takes(53, 53, 4, true) && !takes(54, 54, 2, true));
        assert!(!takes(53, 53, 1, false), "one slice of one level");
        // RGB9E5 (93) stands in R32Uint, and one of no type in R32Float (55).
        assert!(!takes(93, 53, 1, true) && !takes(55, 55, 1, true));
        // Made again in another's format, with the usage it had.
        assert!(!takes(53, 55, 1, true) && !takes(70, 53, 1, true));
    }

    #[test]
    fn a_refused_texture_is_tried_without_it_once() {
        assert_eq!(without(53, 0x33), Some(0x13));
        assert_eq!(without(54, 0x37), Some(0x17));
        assert_eq!(without(53, 0x13), None);
        // Hair's (RG32Uint) go their own way.
        assert_eq!(without(103, 0x33), None);
    }

    #[test]
    fn the_log_tells_of_each_shape_once_and_ends() {
        let mut seen = BTreeSet::new();
        assert!(first(&mut seen, 7) && !first(&mut seen, 7) && first(&mut seen, 8));
        let more = (100..1000).filter(|&n| first(&mut seen, n)).count();
        assert_eq!(more + 2, TOLD);
    }

    /// The small program is what its comments say, and its translation has atomics on a volume.
    #[test]
    fn the_small_program_marks_each_texel_of_a_volume() {
        use winmac_shader::gfx10::{Fields, decode};
        let words: Vec<u8> = volume_atomic(OR, 1).into_iter().chain([END]).flat_map(u32::to_le_bytes).collect();
        let all = decode(&words).expect("an instruction");
        assert_eq!(all[0].name(), Some("image_atomic_or"));
        let Fields::Image { dim, dmask, .. } = all[0].fields(false) else { panic!("no image instruction") };
        assert_eq!((dim, dmask), (2, 1), "a volume, one word");
        let host = winmac_shader::emit::translate_with(&marks(), Default::default()).expect("a translation");
        assert!(!host.view_marks && crate::small_program::table_alone(&host));
        assert_eq!(crate::small_program::arguments(7).len(), 4 * host.user_data_dwords() as usize);
    }

    #[test]
    fn a_slice_is_full_with_a_mark_in_every_texel() {
        let mut texels = [0; ACROSS * SLICES];
        assert_eq!(full(&texels), 0);
        texels[..ACROSS].fill(1);
        assert_eq!(full(&texels), 1, "all marks in one slice");
        texels.fill(1);
        assert_eq!(full(&texels), SLICES);
        texels[9] = 0;
        assert_eq!(full(&texels), SLICES - 1);
    }

    /// The GPU's own answer. An M5 needs no usage for it; before family 10 the second number is one by what the drivers say.
    #[cfg(windows)]
    #[test]
    fn atomics_fill_every_slice_of_a_volume_made_for_them() {
        let name = "atomics_fill_every_slice_of_a_volume_made_for_them";
        if crate::metal::metal().is_none() {
            println!("SKIPPED {name}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
            return;
        }
        let [with, without] = filled().expect("an answer");
        println!("{name}: {with} of {SLICES} slices with the usage, {without} without");
        assert_eq!(with, SLICES);
    }

    /// Nothing is asked for in a run of the tests: no family is told.
    #[test]
    fn nothing_is_asked_for_without_a_family() {
        if on() {
            println!("SKIPPED: asked for in this run");
            return;
        }
        assert_eq!(usage(53, true, 1, true), 0);
    }
}
