//! mac (`WINMAC_METAL_ATOMIC_ROOM=whole|1|2`, off unless set): the Metal side of
//! `crate::atomic_room`, which says why, how much and behind which textures.
//!
//! In the alias pool's heap the room is part of what a target takes: the
//! packing keeps it clear of every target that shares no page with this one,
//! and the heap holds it at its end too (`super::poolheap`, which asks
//! [`behind`]). A target that does share a page may lie over the room as it may
//! over the texture itself: the title does not use the two at one time.
//!
//! Outside the pool such a texture is the only thing in a placement heap of its
//! own ([`Apart`]), at its start, with the room as the rest of the heap. The
//! bridge needs nothing new for it (its entry 21); the heaps count among its
//! "alias pool heaps".

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use super::format::mtl;
use super::texture::MetalTexture;
use super::{Handle, Metal, Object, TextureArgs};
use crate::atomic_room::{self, Level};
use crate::resource::ResourceDesc;

/// `MTLTextureUsageShaderWrite`.
const SHADER_WRITE: u64 = 2;

/// `D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS`.
const UNORDERED: u32 = 4;

/// The title has written a texture without room as whole numbers ([`written`]).
static WRITTEN: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// On this thread: what the switch says, and whether the title has written a texture without room.
    pub(crate) static HERE: std::cell::Cell<Option<(Level, bool)>> = const { std::cell::Cell::new(None) };
}

fn level() -> Level {
    #[cfg(test)]
    if let Some((level, written)) = HERE.get() {
        return level.now(written);
    }
    static LEVEL: OnceLock<Level> = OnceLock::new();
    let level = *LEVEL.get_or_init(|| {
        let level = Level::asked(std::env::var("WINMAC_METAL_ATOMIC_ROOM").ok().as_deref());
        if level != Level::Off {
            tracing::info!(
                level = level.name(),
                "WINMAC_METAL_ATOMIC_ROOM: textures of 8 and 16 bits a texel that shaders write get memory of nobody's behind \
                 them, as much as they would take with 32 bits a texel or more (whole: those of whole numbers and of no type)"
            );
        }
        level
    });
    level.now(WRITTEN.load(Relaxed))
}

/// Whether textures get room at all.
pub(super) fn on() -> bool {
    level() != Level::Off
}

/// Notes that the title has written a texture without room as whole numbers; whether that was known.
fn note_written() -> bool {
    #[cfg(test)]
    if let Some((level, written)) = HERE.get() {
        HERE.set(Some((level, true)));
        return written;
    }
    WRITTEN.swap(true, Relaxed)
}

/// A shader may write texture `t` as DXGI format `view`. With `whole`, if that is one of whole numbers and `t` was made
/// without room, every texture made from here on gets some, as with `1`. `t` itself stays as it is ([`lacks`]).
pub(crate) fn written(t: &MetalTexture, view: u32) {
    if level().lacks(t.roomy, view) {
        told(t, view);
    }
}

/// `t`, which has no room, stands for one that is written as DXGI format `view`, of whole numbers.
fn told(t: &MetalTexture, view: u32) {
    if !note_written() {
        tracing::warn!(
            made = t.console_format,
            view,
            width = t.width,
            height = t.height,
            "WINMAC_METAL_ATOMIC_ROOM=whole: a texture of another kind is written as whole numbers: from here on all get room, as with 1"
        );
    }
}

/// Whether a texture the title makes in DXGI format `dxgi` gets room, if it is one that needs it.
pub(super) fn gives(dxgi: u32) -> bool {
    level().gives(dxgi)
}

/// Whether a texture of `args` is one that atomics may write past the end of: 8 or 16 bits a texel, and shaders write it.
fn needs(args: &TextureArgs) -> bool {
    atomic_room::per_word(args.format) != 0 && args.usage & SHADER_WRITE != 0
}

/// The DXGI format that says whether the texture of `args` for the title's `desc` at `memory` gets room: its own, or with
/// `whole` that of another texture the title has over the same memory, if that is one of whole numbers or of no type. One
/// Metal texture stands for both (`crate::resource::memory_key`), and whichever is asked for first has it made.
pub(super) fn decides(memory: usize, desc: &ResourceDesc, args: &TextureArgs) -> u32 {
    if level() != Level::Whole || atomic_room::whole(desc.format) || !needs(args) {
        return desc.format;
    }
    crate::resource::format_at(memory as u64, desc, |d| d.flags & UNORDERED != 0 && atomic_room::whole(d.format)).unwrap_or(desc.format)
}

/// Whether texture `t`, found for the title's `desc` at `memory`, is made again as it has no room and that one needs some. Not
/// while the title has another texture that `t` is good for: the slots of that one go on naming `t`, but a pass into it, a
/// clear or a copy of it would find the new one, and its picture would stand still for good. Then the slots of this one name
/// `t` too, so it stays when that one is gone, and every texture made from here on gets room ([`told`]). A depth texture has
/// no room in any case: shaders write its twin.
pub(super) fn lacks(t: &MetalTexture, memory: usize, desc: &ResourceDesc) -> bool {
    let level = level();
    let short = |d: &ResourceDesc| d.flags & UNORDERED != 0 && level.lacks(t.roomy, d.format);
    if atomic_room::per_word(t.format) == 0 || !short(desc) {
        return false;
    }
    let alone = crate::resource::format_at(memory as u64, desc, |d| !short(d)).is_none();
    if !alone {
        told(t, desc.format);
    }
    alone
}

/// The bytes to keep free behind a texture of `args`, made by the title in DXGI format `dxgi`, that takes `own` bytes
/// in a heap; 0 for one that needs none or gets none.
pub(super) fn behind(m: &Metal, args: &TextureArgs, dxgi: u32, own: u64) -> u64 {
    if gives(dxgi) { behind_any(m, args, own) } else { 0 }
}

/// [`behind`] for one that gets room.
pub(super) fn behind_any(m: &Metal, args: &TextureArgs, own: u64) -> u64 {
    if !needs(args) {
        return 0;
    }
    let per_word = atomic_room::per_word(args.format);
    let wide = m.heap_texture_size(&TextureArgs { format: mtl::R32_UINT, ..*args }).map_or(0, |(size, _)| size);
    atomic_room::room(own, wide, per_word)
}

/// The placement heap one texture lies in alone, with its room. Dropped after
/// the texture's handle was buried, so that it leaves the residency set after it.
pub(crate) struct Apart {
    heap: Handle,
    room: u64,
}

impl Apart {
    #[cfg(test)]
    pub(super) fn room(&self) -> u64 {
        self.room
    }
}

impl Drop for Apart {
    fn drop(&mut self) {
        APART[ALIVE].fetch_sub(1, Relaxed);
        APART[ROOM].fetch_sub(self.room, Relaxed);
        super::memory::bury(self.heap);
    }
}

// Textures in heaps of their own: alive now and their room, those of whole numbers or of no type made since the start,
// and those Metal gave no such heap (made without room).
const ALIVE: usize = 0;
const ROOM: usize = 1;
const WHOLE: usize = 2;
const REFUSED: usize = 3;
/// Writable planes of depth textures left without room (below `=2`), and what it would take.
const PLANES: usize = 4;
const PLANES_ROOM: usize = 5;
static APART: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
/// Of the alias pool's last layout: targets with room, those of whole numbers or of no type among them, the room of all,
/// and the pool's bytes with it and without.
static POOL: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// A texture of `args`: alone in a heap with `room` bytes behind it.
pub(super) fn apart(m: &Metal, args: &TextureArgs) -> Option<(Object, Apart)> {
    let (own, _) = m.heap_texture_size(args)?;
    let room = behind_any(m, args, own);
    let (heap, _) = m.placement_heap(own.checked_add(room)?)?;
    let Some(made) = m.placed_texture(heap, 0, args) else {
        super::memory::bury(heap);
        return None;
    };
    APART[ALIVE].fetch_add(1, Relaxed);
    APART[ROOM].fetch_add(room, Relaxed);
    Some((made, Apart { heap, room }))
}

/// A texture of `args` with room behind it if it needs any, else (or if Metal gives no such heap) as ever.
fn made(m: &Metal, args: &TextureArgs) -> Option<(Object, Option<Apart>)> {
    if needs(args) {
        if let Some((made, apart)) = apart(m, args) {
            return Some((made, Some(apart)));
        }
        let n = APART[REFUSED].fetch_add(1, Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::warn!(
                n,
                format = args.format,
                width = args.width,
                height = args.height,
                "WINMAC_METAL_ATOMIC_ROOM: no heap for a texture and the room behind it: it is made without"
            );
        }
    }
    m.texture(*args).map(|made| (made, None))
}

/// `super::texture`'s making of a title texture of DXGI format `dxgi` outside the alias pool.
pub(super) fn texture(m: &Metal, args: &TextureArgs, dxgi: u32) -> Option<(Object, Option<Apart>)> {
    if !gives(dxgi) {
        return m.texture(*args).map(|made| (made, None));
    }
    let made = made(m, args)?;
    if made.1.is_some() && atomic_room::whole(dxgi) {
        APART[WHOLE].fetch_add(1, Relaxed);
    }
    Some(made)
}

/// `super::texture`'s making of a writable plane of a depth texture.
pub(super) fn plane(m: &Metal, args: &TextureArgs) -> Option<(Object, Option<Apart>)> {
    if level() == Level::Planes {
        return made(m, args);
    }
    if on()
        && let Some((own, _)) = m.heap_texture_size(args)
    {
        let room = behind_any(m, args, own);
        APART[PLANES].fetch_add(u64::from(room != 0), Relaxed);
        APART[PLANES_ROOM].fetch_add(room, Relaxed);
    }
    m.texture(*args).map(|made| (made, None))
}

/// The alias pool was laid out: the room behind each target and its DXGI format, and the bytes the pool packs to with it
/// and without.
pub(super) fn laid_out(rooms: &[(u64, u32)], with: u64, without: u64) {
    let has = |r: &&(u64, u32)| r.0 != 0;
    POOL[0].store(rooms.iter().filter(has).count() as u64, Relaxed);
    POOL[1].store(rooms.iter().filter(has).filter(|r| atomic_room::whole(r.1)).count() as u64, Relaxed);
    POOL[2].store(rooms.iter().map(|r| r.0).sum(), Relaxed);
    POOL[3].store(with, Relaxed);
    POOL[4].store(without, Relaxed);
    line("the alias pool was laid out");
}

/// Once a pass of `super::texture::evict_unused`, every 300 frames: the line, if anything changed since the last.
pub(super) fn frame(frame: u64) {
    if on() && frame.is_multiple_of(300) {
        line("now");
    }
}

/// How many textures have room behind them and the memory it takes.
fn line(when: &str) {
    static SAID: std::sync::Mutex<[u64; 11]> = std::sync::Mutex::new([0; 11]);
    let a: [u64; 6] = std::array::from_fn(|i| APART[i].load(Relaxed));
    let p: [u64; 5] = std::array::from_fn(|i| POOL[i].load(Relaxed));
    let all: [u64; 11] = std::array::from_fn(|i| if i < 6 { a[i] } else { p[i - 6] });
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if *said == all {
            return;
        }
        *said = all;
    }
    tracing::info!("{}", text(level(), when, &a, &p));
}

fn text(level: Level, when: &str, a: &[u64; 6], p: &[u64; 5]) -> String {
    let mib = |bytes: u64| bytes as f64 / f64::from(1u32 << 20);
    // Below 0 it can be too: the packing is no exact one.
    let pool = mib(p[3]) - mib(p[4]);
    format!(
        "metal atomic room (WINMAC_METAL_ATOMIC_ROOM={}), {when}: {} textures of 8 or 16 bits a texel that shaders write have \
         room behind them, {:.1} MiB more in all: {} targets of the alias pool ({} of whole numbers or of no type), {:.1} MiB of \
         room, the pool {:.1} instead of {:.1} MiB; {} in heaps of their own ({} of whole numbers or of no type made so far), \
         {:.1} MiB of room; made without because Metal gave no heap: {}; writable planes of depth textures without room (=2 \
         gives them some too): {} made so far, {:.1} MiB",
        level.name(),
        p[0] + a[ALIVE],
        pool + mib(a[ROOM]),
        p[0],
        p[1],
        mib(p[2]),
        mib(p[3]),
        mib(p[4]),
        a[ALIVE],
        a[WHOLE],
        mib(a[ROOM]),
        a[REFUSED],
        a[PLANES],
        mib(a[PLANES_ROOM]),
    )
}

/// The line as it would be said now.
#[cfg(test)]
pub(super) fn now() -> String {
    text(level(), "now", &std::array::from_fn(|i| APART[i].load(Relaxed)), &std::array::from_fn(|i| POOL[i].load(Relaxed)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metal::texture::bare;

    /// `desc` in another format, width and with other flags.
    fn like(desc: &ResourceDesc, format: u32, width: u64, flags: u32) -> ResourceDesc {
        let mut d = *desc;
        (d.format, d.width, d.flags) = (format, width, flags);
        d
    }

    /// A texture that was made for one of R8_UNORM, with room (`roomy`) or without.
    fn there(roomy: bool) -> MetalTexture {
        let mut t = bare();
        (t.console_format, t.format, t.roomy) = (61, mtl::R8_UNORM, roomy);
        t
    }

    /// [`HERE`] set for `run`, and what it says after it.
    fn with(level: Level, run: impl FnOnce()) -> (Level, bool) {
        HERE.set(Some((level, false)));
        run();
        HERE.take().expect("set above")
    }

    /// With `whole`, a view of whole numbers of a texture that was made without room has every texture made from then on get
    /// some. No other view does, none of a texture with room, and with no other value of the switch.
    #[test]
    fn a_view_of_whole_numbers_of_a_texture_without_room_gives_all_room() {
        // R8 as UNORM, UINT, SINT, SNORM; R16 as UINT, SINT, FLOAT; RG8 as UNORM, UINT.
        for (view, whole) in [(61, false), (62, true), (64, true), (63, false), (57, true), (59, true), (54, false), (49, false), (50, false)] {
            let after = with(Level::Whole, || {
                assert!(!gives(61) && gives(62));
                written(&there(true), view);
                assert!(!gives(61), "it has room");
                written(&there(false), view);
                assert_eq!((gives(61), gives(62), on()), (whole, true, true), "{view}");
            });
            assert_eq!(after, (Level::Whole, whole), "{view}");
            for level in [Level::Off, Level::All, Level::Planes] {
                assert_eq!(with(level, || written(&there(false), view)), (level, false), "{view}");
            }
        }
    }

    /// The DXGI formats that get room with `whole` are those Metal has as one channel of 8 or 16 bits of whole numbers, and
    /// those of no type that may be viewed so; room is for no format that has none behind it with `1`.
    #[test]
    fn whole_numbers_are_the_same_formats_for_metal() {
        let metal = |dxgi: u32| super::super::format::pixel(crate::resource::pc_format(dxgi));
        for dxgi in 1..=191 {
            let whole = matches!(metal(dxgi), mtl::R8_UINT | mtl::R8_SINT | mtl::R16_UINT | mtl::R16_SINT);
            assert_eq!(atomic_room::whole(dxgi), whole || matches!(dxgi, 53 | 60), "DXGI {dxgi}, Metal {}", metal(dxgi));
            assert!(!atomic_room::whole(dxgi) || atomic_room::per_word(metal(dxgi)) != 0, "DXGI {dxgi}");
        }
    }

    /// The texture that is there is made again for one of whole numbers that shaders write, but not while the title has another
    /// one that it is good for.
    #[test]
    fn a_texture_without_room_is_made_again_only_where_no_other_shows_it() {
        let first = crate::resource::test_texture_for(104, 40, 61, 0, 4);
        let (memory, its) = crate::resource::texture_memory(first).expect("a texture");
        let memory = memory as usize;
        let desc = |format: u32, flags: u32| like(&its, format, its.width, flags);
        with(Level::Whole, || {
            // At another address, or in another shape, it stands for another memory.
            let other = memory + (1 << 16);
            assert!(lacks(&there(false), other, &desc(62, 4)) && lacks(&there(false), other, &desc(60, 5)));
            assert!(lacks(&there(false), memory, &like(&its, 62, 105, 4)));
            assert!(!lacks(&there(false), other, &desc(62, 1)) && !lacks(&there(false), other, &desc(62, 0)), "no shader writes it");
            assert!(!lacks(&there(false), other, &desc(61, 4)) && !lacks(&there(false), other, &desc(28, 4)), "not whole numbers");
            assert!(!lacks(&there(true), other, &desc(62, 4)) && !lacks(&there(true), memory, &desc(62, 4)), "it has room");
            assert!(!gives(61), "nothing without room is written as whole numbers yet");
            // The slots of the first one name it, and from here on those of the second one too: it stays when the first is gone.
            assert!(!lacks(&there(false), memory, &desc(62, 4)));
            assert!(gives(61), "all get room from here on");
            assert_eq!(crate::object::release_ref(first), 0);
            assert!(!lacks(&there(false), memory, &desc(62, 4)));
        });
        assert_eq!(with(Level::Whole, || assert!(lacks(&there(false), memory, &desc(62, 4)), "nothing else is there")), (Level::Whole, false));
        // One of whole numbers that no shader writes shows it too; one that shaders write is made again itself.
        for (flags, again) in [(0, false), (1, false), (4, true)] {
            // Linear: the layout the library picks for a target is another one, and so another memory.
            let beside = crate::resource::test_texture_for(104, 40, 62, 1, flags);
            let (at, its) = crate::resource::texture_memory(beside).expect("a texture");
            let after = with(Level::Whole, || assert_eq!(lacks(&there(false), at as usize, &like(&its, 62, 104, 4)), again, "flags {flags}"));
            assert_eq!(after, (Level::Whole, !again), "flags {flags}");
            assert_eq!(crate::object::release_ref(beside), 0);
        }
        // Depth of 16 bits (DXGI 55), and one of no type in the same memory that shaders write: the first one's texture does.
        let depth = crate::resource::test_texture_for(104, 40, 55, 1, 2);
        let (at, its) = crate::resource::texture_memory(depth).expect("a texture");
        let mut of_depth = there(false);
        (of_depth.console_format, of_depth.format) = (55, mtl::DEPTH16_UNORM);
        for memory in [at as usize, at as usize + (1 << 16)] {
            assert_eq!(with(Level::Whole, || assert!(!lacks(&of_depth, memory, &like(&its, 53, 104, 2 | 4)))), (Level::Whole, false));
        }
        assert_eq!(crate::object::release_ref(depth), 0);
        for level in [Level::Off, Level::All, Level::Planes] {
            with(level, || assert!(!lacks(&there(false), memory, &desc(62, 4)), "{level:?}"));
        }
    }

    /// Whichever of the title's textures over one memory is asked for first: what is made for it has room if one of them is of
    /// whole numbers, for as long as the title has that one.
    #[test]
    fn a_texture_is_made_with_room_for_the_others_over_its_memory() {
        let whole = crate::resource::test_texture_for(96, 40, 62, 0, 4);
        let (memory, its) = crate::resource::texture_memory(whole).expect("a texture");
        let memory = memory as usize;
        let first = |format: u32, width: u64| like(&its, format, width, its.flags);
        let args = |format: u64, usage: u64| TextureArgs { format, usage, ..Default::default() };
        let written = args(mtl::R8_UNORM, 1 | SHADER_WRITE);
        with(Level::Whole, || {
            assert_eq!(decides(memory, &its, &args(mtl::R8_UINT, 1 | SHADER_WRITE)), 62);
            assert_eq!(decides(memory, &first(61, 96), &written), 62, "R8_UINT stands there too");
            assert_eq!(decides(memory, &first(61, 96), &args(mtl::R8_UNORM, 1 | 4)), 61, "no shader writes this one");
            assert_eq!(decides(memory, &first(61, 97), &written), 61, "another shape is another memory");
            assert_eq!(decides(memory, &first(54, 96), &args(mtl::R16_FLOAT, 1 | SHADER_WRITE)), 54, "and so are 16 bits a texel");
            assert_eq!(decides(memory + (1 << 16), &first(61, 96), &written), 61, "another address");
            assert_eq!(decides(0, &first(61, 96), &written), 61, "a mip handle's texture has no address");
        });
        for level in [Level::Off, Level::All, Level::Planes] {
            with(level, || assert_eq!(decides(memory, &first(61, 96), &written), 61, "{level:?}: the format does not matter"));
        }
        assert_eq!(crate::object::release_ref(whole), 0);
        with(Level::Whole, || assert_eq!(decides(memory, &first(61, 96), &written), 61, "it is gone"));
        let read = crate::resource::test_texture_for(96, 40, 62, 0, 0);
        let (at, _) = crate::resource::texture_memory(read).expect("a texture");
        with(Level::Whole, || assert_eq!(decides(at as usize, &first(61, 96), &written), 61, "no shader writes the one of whole numbers"));
        assert_eq!(crate::object::release_ref(read), 0);
    }
}
