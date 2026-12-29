//! The title's output size, set by the layer: `WINMAC_OUTPUT=<w>x<h>`, one of
//! the title's display modes. Off unless set. Its places in the title's code
//! come from the title profile's `[resolution]` (`winmac_game::profile::Resolution`),
//! else from [`built_in`]; every place is compared before anything is written.
//!
//! The title reads its output size from its saved settings and hands it to its
//! screen size in one block of code (`output`): it compares the saved width
//! with the screen's, and either calls the screen size's setter with the saved
//! size, or, when the size changed, calls the setter and then a function that
//! answers a change of height. On the Series S profile the saved size does not
//! decide the output (a smaller one saved stayed 1920x1080), so that block is
//! rewritten: write the size asked for into the settings, then the title's own
//! path for a changed size (the setter, and the height's function if the
//! height differs). Everything that reads the settings after it sees the same
//! size, and the title renders two thirds of it a side as before.
//!
//! Two more places change with it, all three written together or none:
//! - `pool_check`: after the back buffers are made in their pool the title
//!   stops (`int3`) unless less than 2 MB of the pool is left over; a smaller
//!   output leaves more, so the check's `jbe` becomes a `jmp` over it.
//! - `divide`: an upscaler's divide by a count that a smaller output can make
//!   zero (an integer divide by zero stops the title). It becomes a call to a
//!   guard written into unused `int3` padding (`padding`): the same divide,
//!   by 1 where the count is 0. The caller uses the remainder only; the guard
//!   uses `ecx`, which the caller does not read after the divide.
//!
//! Nothing here is a constant of the title's: the settings' fields and the
//! called functions are read from the block's own bytes, after its
//! instructions are checked to be the ones this is written for ([`fits`]),
//! and every site is compared with the image before anything is written.

#[cfg(windows)]
use winmac_pe::ImageInfo;

/// The switch.
pub const SWITCH: &str = "WINMAC_OUTPUT";

/// The places in the title's code (offsets in its image and the bytes found
/// there) and its display modes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub output: (u32, Vec<u8>),
    pub pool_check: (u32, Vec<u8>),
    pub divide: (u32, Vec<u8>),
    pub padding: (u32, Vec<u8>),
    pub modes: Vec<(u32, u32)>,
}

/// The table of the build this was written for, which the title profile's
/// `[resolution]` takes the place of (`apps/winmac` `tables.rs`): the output
/// block, the back buffers' pool check, the divide and the padding for its
/// guard, each with the bytes there, and the title's display modes.
pub fn built_in() -> Table {
    Table {
        output: (
            0x0224_352b,
            vec![
                0x8b, 0x0d, 0x9b, 0x03, 0x70, 0x08, 0x8b, 0x86, 0x04, 0x02, 0x00, 0x00, 0x39, 0xc1, 0x75, 0x0d, 0x8b,
                0x96, 0x08, 0x02, 0x00, 0x00, 0xe8, 0xea, 0x4b, 0x23, 0x00, 0xeb, 0x20, 0x8b, 0xbe, 0x08, 0x02, 0x00,
                0x00, 0x8b, 0x2d, 0x7c, 0x03, 0x70, 0x08, 0x89, 0xc1, 0x89, 0xfa, 0xe8, 0xd3, 0x4b, 0x23, 0x00, 0x39,
                0xfd, 0x74, 0x07, 0xb1, 0x01, 0xe8, 0x38, 0x8e, 0xb4, 0xfe,
            ],
        ),
        pool_check: (0x0247_af25, vec![0x48, 0x3d, 0xff, 0xff, 0x1f, 0x00, 0x76, 0x01, 0xcc]),
        divide: (0x028f_03e8, vec![0xf7, 0xb7, 0x0c, 0x01, 0x00, 0x00]),
        padding: (0x05f4_0966, vec![0xcc; 16]),
        modes: vec![(1280, 720), (1664, 936), (1920, 1080), (2560, 1440), (3840, 2160)],
    }
}

/// The length of the output block.
const OUTPUT_LEN: usize = 61;
/// The guard's length.
const GUARD_LEN: usize = 15;

/// What the output block's bytes say: the settings' width and height fields
/// (offsets from `rsi`) and the image offsets of the screen size's setter,
/// the screen's height and the function that answers a change of height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    width_field: u32,
    height_field: u32,
    setter: u32,
    screen_height: u32,
    height_changed: u32,
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("four bytes"))
}

/// The image offset a `rel32` ending at `end` of the block at `rva` leads to.
fn target(rva: u32, b: &[u8], end: usize) -> u32 {
    rva.wrapping_add(end as u32).wrapping_add(le32(b, end - 4))
}

/// The `rel32` from the end of an instruction at image offset `next` to `to`.
fn rel(to: u32, next: u32) -> [u8; 4] {
    to.wrapping_sub(next).to_le_bytes()
}

/// Reads the output block, if it holds the instructions this is written for:
/// ```text
///  0 mov ecx, [rip+d]        ; the screen's width
///  6 mov eax, [rsi+width]
/// 12 cmp ecx, eax ; jne 29
/// 16 mov edx, [rsi+height]
/// 22 call setter ; jmp 61
/// 29 mov edi, [rsi+height]
/// 35 mov ebp, [rip+d]        ; the screen's height, right after its width
/// 41 mov ecx, eax ; mov edx, edi
/// 45 call setter
/// 50 cmp ebp, edi ; je 61
/// 54 mov cl, 1 ; call height_changed
/// ```
fn block(rva: u32, b: &[u8]) -> Result<Block, &'static str> {
    let shape = b.len() == OUTPUT_LEN
        && b[0..2] == [0x8b, 0x0d]
        && b[6..8] == [0x8b, 0x86]
        && b[12..14] == [0x39, 0xc1]
        && (b[14], 16 + b[15] as usize) == (0x75, 29)
        && b[16..18] == [0x8b, 0x96]
        && b[22] == 0xe8
        && (b[27], 29 + b[28] as usize) == (0xeb, OUTPUT_LEN)
        && b[29..31] == [0x8b, 0xbe]
        && b[35..37] == [0x8b, 0x2d]
        && b[41..45] == [0x89, 0xc1, 0x89, 0xfa]
        && b[45] == 0xe8
        && b[50..52] == [0x39, 0xfd]
        && (b[52], 54 + b[53] as usize) == (0x74, OUTPUT_LEN)
        && b[54..57] == [0xb1, 0x01, 0xe8];
    if !shape {
        return Err("the output block is not the instructions it is written for");
    }
    let block = Block {
        width_field: le32(b, 8),
        height_field: le32(b, 18),
        setter: target(rva, b, 27),
        screen_height: target(rva, b, 41),
        height_changed: target(rva, b, OUTPUT_LEN),
    };
    if le32(b, 31) != block.height_field || target(rva, b, 50) != block.setter {
        return Err("the output block's two paths read different fields or call different setters");
    }
    if target(rva, b, 6) != block.screen_height.wrapping_sub(4) {
        return Err("the output block's screen width is not right before its height");
    }
    Ok(block)
}

/// Whether `table` is what this is written for (the image itself is compared
/// when the patch is placed).
pub fn fits(table: &Table) -> Result<(), &'static str> {
    block(table.output.0, &table.output.1)?;
    let p = &table.pool_check.1;
    if !(p.len() == 9 && p[0..2] == [0x48, 0x3d] && p[6..9] == [0x76, 0x01, 0xcc]) {
        return Err("the pool check is not `cmp rax, imm32 ; jbe +1 ; int3`");
    }
    let d = &table.divide.1;
    if !(d.len() == 6 && d[0..2] == [0xf7, 0xb7]) {
        return Err("the divide is not `div dword [rdi + disp32]`");
    }
    let pad = &table.padding.1;
    if pad.len() < GUARD_LEN || pad.iter().any(|&b| b != 0xcc) {
        return Err("the padding is not 15 or more int3 bytes");
    }
    if table.modes.is_empty() {
        return Err("no display mode");
    }
    Ok(())
}

/// `<w>x<h>`.
fn size(value: &str) -> Option<(u32, u32)> {
    let (w, h) = value.trim().split_once(['x', 'X'])?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// The size the switch's value asks for: `<w>x<h>`, one of the title's modes.
/// Says why where it is refused.
pub fn wanted(value: &str, table: &Table) -> Result<(u32, u32), String> {
    let modes = || table.modes.iter().map(|(w, h)| format!("{w}x{h}")).collect::<Vec<_>>().join(", ");
    size(value)
        .filter(|size| table.modes.contains(size))
        .ok_or_else(|| format!("{SWITCH}={value}: not one of the title's display modes ({})", modes()))
}

/// What goes at the output block for `width` x `height`: the size written
/// into the settings, then the title's own changed-size path.
fn output_code(rva: u32, b: Block, width: u32, height: u32) -> Vec<u8> {
    let mut c = Vec::with_capacity(OUTPUT_LEN);
    c.push(0xb8); // mov eax, width
    c.extend(width.to_le_bytes());
    c.extend([0x89, 0x86]); // mov [rsi+width], eax
    c.extend(b.width_field.to_le_bytes());
    c.push(0xbf); // mov edi, height
    c.extend(height.to_le_bytes());
    c.extend([0x89, 0xbe]); // mov [rsi+height], edi
    c.extend(b.height_field.to_le_bytes());
    title_path(&mut c, rva, b);
    c
}

/// The title's own path for a changed size, after the size is in `eax` and `edi`, up to the block's length.
fn title_path(c: &mut Vec<u8>, rva: u32, b: Block) {
    c.extend([0x8b, 0x2d]); // mov ebp, [the screen's height]
    c.extend(rel(b.screen_height, rva + c.len() as u32 + 4));
    c.extend([0x89, 0xc1, 0x89, 0xfa]); // mov ecx, eax ; mov edx, edi
    c.push(0xe8); // call setter
    c.extend(rel(b.setter, rva + c.len() as u32 + 4));
    c.extend([0x39, 0xfd, 0x74, (OUTPUT_LEN - (c.len() + 4)) as u8]); // cmp ebp, edi ; je end
    c.extend([0xb1, 0x01, 0xe8]); // mov cl, 1 ; call height_changed
    c.extend(rel(b.height_changed, rva + c.len() as u32 + 4));
    c.extend([0xeb, (OUTPUT_LEN - (c.len() + 2)) as u8]); // jmp end
    c.resize(OUTPUT_LEN, 0xcc);
}

/// The guard written into the padding: the divide, by 1 where the count is 0.
fn guard_code(divide: &[u8]) -> Vec<u8> {
    let mut c = vec![0x8b, 0x8f]; // mov ecx, [rdi+disp32]
    c.extend(&divide[2..6]);
    c.extend([0x85, 0xc9, 0x75, 0x02, 0xb1, 0x01]); // test ecx, ecx ; jnz +2 ; mov cl, 1
    c.extend([0xf7, 0xf1, 0xc3]); // div ecx ; ret
    c
}

/// A place to write: its offset, the bytes compared there and the bytes
/// written over them (as long).
pub type Site = (u32, Vec<u8>, Vec<u8>);

/// Every site with the bytes to write over it, for `width` x `height`.
pub fn sites(table: &Table, width: u32, height: u32) -> Result<Vec<Site>, &'static str> {
    fits(table)?;
    let (orva, obytes) = &table.output;
    let output = output_code(*orva, block(*orva, obytes)?, width, height);
    let mut pool = table.pool_check.1.clone();
    pool[6] = 0xeb; // jbe +1 -> jmp +1
    let (drva, dbytes) = &table.divide;
    let mut call = vec![0xe8];
    call.extend(rel(table.padding.0, drva + 5));
    call.push(0x90);
    let mut guard = guard_code(dbytes);
    guard.resize(table.padding.1.len(), 0xcc);
    Ok(vec![
        (*orva, obytes.clone(), output),
        (table.pool_check.0, table.pool_check.1.clone(), pool),
        (table.padding.0, table.padding.1.clone(), guard),
        (*drva, dbytes.clone(), call),
    ])
}

/// Sets the output size of the image mapped at `base` to `width` x `height`,
/// every site or none, before any title thread runs. Says why if nothing
/// was written.
#[cfg(windows)]
pub fn patch(base: u64, width: u32, height: u32, table: &Table) -> Result<(), String> {
    place(base, &sites(table, width, height)?)
}

/// Writes `sites` into the image mapped at `base`, every one or none, before any title thread runs.
#[cfg(windows)]
fn place(base: u64, sites: &[Site]) -> Result<(), String> {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let at = |rva: u32| (base + u64::from(rva)) as *mut u8;
    for (rva, old, _) in sites {
        // SAFETY: the image is mapped and the sites are in its code (the
        // profile's offsets, read before anything is written).
        let now = unsafe { std::slice::from_raw_parts(at(*rva), old.len()) };
        if now != &old[..] {
            return Err(format!("not the build the profile names (the bytes at {rva:#x} differ)"));
        }
    }
    // Every site is made writable before any is written, so a refusal leaves
    // the title as it was.
    let mut prot = vec![0u32; sites.len()];
    for (i, (rva, old, _)) in sites.iter().enumerate() {
        // SAFETY: the title's code; only its protection changes.
        if unsafe { VirtualProtect(at(*rva) as *const _, old.len(), PAGE_EXECUTE_READWRITE, &mut prot[i]) } == 0 {
            for j in (0..i).rev() {
                // SAFETY: as above; put back.
                unsafe { VirtualProtect(at(sites[j].0) as *const _, sites[j].1.len(), prot[j], &mut prot[j]) };
            }
            return Err("the title's code could not be made writable".into());
        }
    }
    // SAFETY: the sites are writable code of the title and no title thread
    // runs yet. Protections go back in reverse order (two sites may share a
    // page).
    unsafe {
        for (rva, _, new) in sites {
            std::ptr::copy_nonoverlapping(new.as_ptr(), at(*rva), new.len());
        }
        for (i, (rva, old, _)) in sites.iter().enumerate().rev() {
            VirtualProtect(at(*rva) as *const _, old.len(), prot[i], &mut prot[i]);
        }
        FlushInstructionCache(GetCurrentProcess(), std::ptr::null(), 0);
    }
    Ok(())
}

/// The switch of the interface's own plane (`1`: on; off by default).
///
/// The title lays its interface out for 3840x2160. On the Series S profile it shows it on a second plane of its own over
/// the world's; on the Series X profile, made for a 3840x2160 output, it draws it into the one plane, so that with a
/// smaller [`SWITCH`] the interface comes out larger than laid out, and parts of its menus lie over each other. With the
/// switch the title shows its interface on a second plane of 3840x2160 there too: its settings have a yes or no and a
/// size for that. The world's plane keeps its size, and the interface is laid over it after the upscale.
///
/// Where the settings keep the two, and the memory for both planes, are read from the title's own code ([`plane_fields`],
/// [`pool_choice`]), as the output size's fields are.
pub const HUD_1080P_SWITCH: &str = "WINMAC_HUD_1080P";

/// Whether [`HUD_1080P_SWITCH`] is `1`.
pub fn hud_1080p_wanted() -> bool {
    std::env::var(HUD_1080P_SWITCH).as_deref() == Ok("1")
}

/// How far back from [`Table::pool_check`] the choice of the shown planes' memory is looked for, in bytes.
const POOL_REACH: u32 = 1024;
/// The least memory that choice is about.
const POOL_LEAST: u32 = 16 << 20;

/// The title's choice of the shown planes' memory in the code before its pool check: one size for two planes and one for
/// a single plane, loaded one right after the other. Gives where the four bytes of each are and the larger size. `None`
/// unless there is exactly one such pair.
fn pool_choice(code: &[u8]) -> Option<([usize; 2], u32)> {
    let load = |at: usize| {
        let b = code.get(at..at + 5)?;
        let size = le32(b, 1);
        ((0xb8..=0xbf).contains(&b[0]) && size >= POOL_LEAST && size.trailing_zeros() >= 20).then_some(size)
    };
    let mut found = None;
    for at in 0..code.len() {
        let (Some(first), Some(second)) = (load(at), load(at + 5)) else { continue };
        if first == second || code[at] == code[at + 5] || found.is_some() {
            return None;
        }
        found = Some(([at + 1, at + 6], first.max(second)));
    }
    found
}

/// The memory for the interface's `plane` and a world of `width` x `height`: the title's own for two planes (`own`) has room
/// for a world of 1920x1080 and for [`PLANE_SIZE`]. Larger ones get what three pictures of them are larger, in steps of 8 MiB.
fn both_planes(own: u32, (width, height): (u32, u32), plane: [u32; 2]) -> u32 {
    let points = |w: u32, h: u32| u64::from(w) * u64::from(h);
    let world = points(width, height).saturating_sub(1920 * 1080);
    let more = (world + points(plane[0], plane[1]).saturating_sub(points(PLANE_SIZE[0], PLANE_SIZE[1]))) * 4 * 3;
    own + (more.div_ceil(8 << 20) << 23) as u32
}

/// How many pages of 64 KiB the title takes for the pool its render targets share, as a Series S and as a Series X
/// (`winmac_gpu`'s `metal::poolheap` knows its pool by them). The first is enough for 1280x720 behind 1920x1080, the second
/// for all that a Series X renders. A frame that needs more stops the title while it loads.
const PAGES: [u32; 2] = [0x1290, 0x2C60];

/// Where the title chooses between [`PAGES`]: both loaded one right after the other, in either order. Gives the place of the
/// smaller one's four bytes. `None` unless there is exactly one such pair.
fn pages_choice(code: &[u8]) -> Option<usize> {
    let load = |at: usize, pages: u32| {
        code.get(at..at + 5).is_some_and(|b| (0xb8..=0xbf).contains(&b[0]) && le32(b, 1) == pages)
    };
    let few = PAGES[0].to_le_bytes();
    let mut found = code.windows(4).enumerate().filter(|(_, b)| *b == few).filter_map(|(at, _)| {
        let first = at.checked_sub(1).filter(|&first| load(first, PAGES[0]))?;
        let other = [Some(first + 5), first.checked_sub(5)].into_iter().flatten().find(|&other| load(other, PAGES[1]))?;
        (code[first] != code[other]).then_some(at)
    });
    let one = found.next();
    one.filter(|_| found.next().is_none())
}

/// How many numbers of eight bytes the title's list of its fixed heaps has for one console: their sum, then a size for each.
const HEAPS: usize = 10;
/// Which of them is the heap of the render targets that share no pages with others.
const TARGETS: usize = 3;
const MIB: u64 = 1 << 20;

/// The title's list of its fixed heaps' sizes: a row for a Series S, right after it one for a Series X. A row begins with the
/// sum of its other numbers, all are whole MiB, and a heap that one console does without the other does without too. Gives
/// where the first row's size for the render targets is, that size and the second row's. The first is enough for 1280x720
/// behind 1920x1080: one target more, and the title stops itself (`int3`) while it loads. `None` unless there is exactly one
/// such list and its second row has more for them.
fn target_heap(data: &[u8]) -> Option<(usize, u64, u64)> {
    let number = |at: usize| data.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().expect("eight bytes")));
    let row = |at: usize| {
        let sum = number(at).filter(|&sum| sum != 0 && sum % MIB == 0 && sum < 1 << 40)?;
        let mut sizes = [0; HEAPS];
        for (i, size) in sizes.iter_mut().enumerate() {
            *size = number(at + 8 * i).filter(|size| size % MIB == 0 && *size <= sum)?;
        }
        (sizes[1..].iter().sum::<u64>() == sum && sizes[1..].iter().filter(|&&size| size != 0).count() > 2).then_some(sizes)
    };
    let mut found = (0..data.len()).step_by(8).filter_map(|at| {
        let (small, large) = (row(at)?, row(at + 8 * HEAPS)?);
        let alike = small.iter().zip(&large).all(|(a, b)| (*a == 0) == (*b == 0));
        (alike && small[0] < large[0]).then_some((at + 8 * TARGETS, small[TARGETS], large[TARGETS]))
    });
    let one = found.next();
    one.filter(|&(_, small, large)| found.next().is_none() && small != 0 && small < large)
}

/// How far before the output size the settings keep the second plane's, in bytes, and the room its fields take.
const PLANE_REACH: std::ops::RangeInclusive<u32> = PLANE_FIELDS..=64;
const PLANE_FIELDS: u32 = 12;

/// Where the title's settings keep whether its interface has a plane of its own: one byte, and 4 bytes after it that
/// plane's width and height, four bytes each. One place in the title's code compares that byte with 0 and right after it
/// takes the addresses of the two numbers, by the same register. Gives the fields (offsets from the settings) of every
/// such place shortly before the output size's (`width_field`).
fn plane_fields(code: &[u8], width_field: u32) -> Vec<u32> {
    let field = |b: &[u8]| {
        // cmp byte ptr [r+field], 0
        if b[0] != 0x80 || b[1] & 0xf8 != 0xb8 || b[1] & 7 == 4 || b[6] != 0 {
            return None;
        }
        let field = le32(b, 2);
        // lea a, [r+field+4]; lea b, [r+field+8]
        let next = |at: usize, after: u32| {
            b[at] & 0xfb == 0x48
                && b[at + 1] == 0x8d
                && b[at + 2] & 0xc7 == 0x80 | b[1] & 7
                && le32(b, at + 3) == field.wrapping_add(after)
        };
        (next(7, 4) && next(14, 8) && PLANE_REACH.contains(&width_field.wrapping_sub(field))).then_some(field)
    };
    code.windows(21).filter_map(field).collect()
}

/// The size of the interface's plane, except in a [`Shape`].
const PLANE_SIZE: [u32; 2] = [3840, 2160];

/// Whether what the settings hold there ([`plane_fields`]) can be those two: a yes or no, and no size or a picture's.
fn plausible(shown: u8, size: [u32; 2]) -> bool {
    shown <= 1 && (size == [0, 0] || size.iter().all(|side| (480..=7680).contains(side)))
}

/// What goes at the output block to have `enter` write the settings: a call of it, then the title's own path for a
/// changed size, with the size read back from the settings.
fn calling_code(rva: u32, b: Block, enter: u64) -> Vec<u8> {
    let mut c = Vec::with_capacity(OUTPUT_LEN);
    c.extend([0x48, 0xb8]); // mov rax, enter
    c.extend(enter.to_le_bytes());
    c.extend([0xff, 0xd0]); // call rax
    c.extend([0x8b, 0x86]); // mov eax, [rsi+width]
    c.extend(b.width_field.to_le_bytes());
    c.extend([0x8b, 0xbe]); // mov edi, [rsi+height]
    c.extend(b.height_field.to_le_bytes());
    title_path(&mut c, rva, b);
    c
}

/// The title's own second plane, asked for in its settings.
#[cfg(windows)]
mod plane {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU8, Ordering};

    /// The output size, and where the settings keep it and what they say of the plane ([`super::plane_fields`]), and that
    /// plane's size.
    pub struct Asked {
        pub size: [u32; 2],
        pub at: [u32; 2],
        pub plane: u32,
        pub plane_size: [u32; 2],
    }
    pub static ASKED: OnceLock<Asked> = OnceLock::new();

    /// Called by the title's output block with its settings in `rsi`: keeps every register the block may still read.
    #[unsafe(naked)]
    pub unsafe extern "system" fn enter() {
        core::arch::naked_asm!(
            "push r8",
            "push r9",
            "push r10",
            "push r11",
            "sub rsp, 0x88",
            "movaps [rsp + 0x20], xmm0",
            "movaps [rsp + 0x30], xmm1",
            "movaps [rsp + 0x40], xmm2",
            "movaps [rsp + 0x50], xmm3",
            "movaps [rsp + 0x60], xmm4",
            "movaps [rsp + 0x70], xmm5",
            "mov rcx, rsi",
            "call {write}",
            "movaps xmm0, [rsp + 0x20]",
            "movaps xmm1, [rsp + 0x30]",
            "movaps xmm2, [rsp + 0x40]",
            "movaps xmm3, [rsp + 0x50]",
            "movaps xmm4, [rsp + 0x60]",
            "movaps xmm5, [rsp + 0x70]",
            "add rsp, 0x88",
            "pop r11",
            "pop r10",
            "pop r9",
            "pop r8",
            "ret",
            write = sym write,
        )
    }

    /// Writes the output size into the title's settings and says yes to its second plane.
    unsafe extern "system" fn write(settings: *mut u8) {
        let Some(asked) = ASKED.get() else { return };
        let at = |field: u32| settings.wrapping_add(field as usize);
        // SAFETY: the title's settings, which its output block has in `rsi`: it reads both fields itself.
        unsafe {
            at(asked.at[0]).cast::<u32>().write_unaligned(asked.size[0]);
            at(asked.at[1]).cast::<u32>().write_unaligned(asked.size[1]);
        }
        let (shown, size) = (at(asked.plane), at(asked.plane + 4).cast::<[u32; 2]>());
        // SAFETY: fields of the same settings, before the ones above.
        let done = unsafe {
            super::plausible(shown.read(), size.read_unaligned()) && {
                size.write_unaligned(asked.plane_size);
                shown.write(1);
                true
            }
        };
        // The title comes here more than once while it starts.
        static SAID: AtomicU8 = AtomicU8::new(0);
        let now = 1 + u8::from(done);
        if SAID.swap(now, Ordering::Relaxed) != now {
            let line = if done {
                "the title's settings now ask for it"
            } else {
                "left out: the title's settings do not hold it where they should, so the interface comes out larger"
            };
            println!("hud 1080p      {line} ({})", super::HUD_1080P_SWITCH);
        }
    }
}

/// The title's choice of the shown planes' memory in the image mapped at `base`, changed so that the interface's `plane` and a
/// world of `size` have room, whichever of its two sizes the title takes. Gives both sites and the new size in bytes.
#[cfg(windows)]
fn room_for_both(base: u64, size: (u32, u32), plane: [u32; 2], table: &Table) -> Result<([Site; 2], u32), String> {
    let first = table.pool_check.0.checked_sub(POOL_REACH).ok_or("the pool check is too near the image's start")?;
    // SAFETY: code of the mapped image, which ends at the pool check.
    let code = unsafe { std::slice::from_raw_parts((base + u64::from(first)) as *const u8, POOL_REACH as usize) };
    let (sizes, own) = pool_choice(code).ok_or("the title's choice of the planes' memory was not found")?;
    let bytes = both_planes(own, size, plane);
    Ok((sizes.map(|at| (first + at as u32, code[at..at + 4].to_vec(), bytes.to_le_bytes().to_vec())), bytes))
}

/// Sets the output size as [`patch`] does for a title that shows its interface on a plane of its own anyway (the Series S
/// profile). What memory it has there is for 1280x720 behind 1920x1080. A larger output gets what it needs beside the
/// interface's plane, and with one, or a larger size to render at (`larger`), the render targets get what a Series X has for
/// them: the pool whose pages they share ([`pages_choice`]) and the heap of those that share none ([`target_heap`]). Gives
/// that heap's size in MiB before and after, or `None` where the title's own memory is enough.
#[cfg(windows)]
pub fn patch_beside_plane(
    base: u64,
    info: &ImageInfo,
    (width, height): (u32, u32),
    larger: bool,
    table: &Table,
) -> Result<Option<(u64, u64)>, String> {
    let mut sites = sites(table, width, height)?;
    let more = u64::from(width) * u64::from(height) > 1920 * 1080;
    if more {
        sites.extend(room_for_both(base, (width, height), PLANE_SIZE, table)?.0);
    }
    let mut heap = None;
    if more || larger {
        let found: Vec<u32> = code_of(base, info).filter_map(|(rva, code)| Some(rva + pages_choice(code)? as u32)).collect();
        let [at] = found[..] else { return Err("the title's choice of its pool's pages was not found".into()) };
        sites.push((at, PAGES[0].to_le_bytes().to_vec(), PAGES[1].to_le_bytes().to_vec()));
        let found: Vec<_> = data_of(base, info).filter_map(|(rva, data)| Some((rva, target_heap(data)?))).collect();
        let [(rva, (at, small, large))] = found[..] else { return Err("the title's list of its heaps was not found".into()) };
        sites.push((rva + at as u32, small.to_le_bytes().to_vec(), large.to_le_bytes().to_vec()));
        heap = Some((small / MIB, large / MIB));
    }
    place(base, &sites)?;
    Ok(heap)
}

/// Whether a section holds code (`true`) or data. Neither, if nothing may be read there, or only while the image is loaded:
/// the title has small ones with no rights at all, and reading one of them ends the program.
fn holds(characteristics: u32) -> Option<bool> {
    use winmac_pe::layout::section_flags::{MEM_DISCARDABLE, MEM_EXECUTE, MEM_READ};
    (characteristics & (MEM_READ | MEM_DISCARDABLE) == MEM_READ).then_some(characteristics & MEM_EXECUTE != 0)
}

/// The code of the image mapped at `base`: where each of its sections begins, and its bytes.
#[cfg(windows)]
fn code_of(base: u64, info: &ImageInfo) -> impl Iterator<Item = (u32, &'static [u8])> + '_ {
    sections_of(base, info, true)
}

/// The same for what is no code.
#[cfg(windows)]
fn data_of(base: u64, info: &ImageInfo) -> impl Iterator<Item = (u32, &'static [u8])> + '_ {
    sections_of(base, info, false)
}

#[cfg(windows)]
fn sections_of(base: u64, info: &ImageInfo, code: bool) -> impl Iterator<Item = (u32, &'static [u8])> + '_ {
    let picked = info.sections.iter().filter(move |s| holds(s.characteristics) == Some(code));
    picked.map(move |s| {
        let len = s.virtual_size.min(s.file_size) as usize;
        // SAFETY: inside the mapped image, whose sections `info` lists. It stays mapped as long as the program runs.
        (s.rva, unsafe { std::slice::from_raw_parts((base + u64::from(s.rva)) as *const u8, len) })
    })
}

/// Sets the output size of the image mapped at `base` to `width` x `height` as [`patch`] does, and has the title show its
/// interface on its own second plane of 3840x2160 over it: beside the output size it writes the title's own settings for
/// that, and it gives the shown planes the memory the title itself has for two. Every site or none, before any title
/// thread runs. Gives the planes' memory in MiB.
#[cfg(windows)]
pub fn patch_with_plane(base: u64, info: &ImageInfo, width: u32, height: u32, table: &Table) -> Result<u32, String> {
    place_with_plane(base, info, (width, height), PLANE_SIZE, Vec::new(), table)
}

/// [`patch_with_plane`] for an interface's plane of `plane_size`, with `more` sites that are placed with the others or not at all.
#[cfg(windows)]
fn place_with_plane(
    base: u64,
    info: &ImageInfo,
    (width, height): (u32, u32),
    plane_size: [u32; 2],
    more: Vec<Site>,
    table: &Table,
) -> Result<u32, String> {
    let mut sites = sites(table, width, height)?;
    let b = block(table.output.0, &table.output.1)?;
    let fields: Vec<u32> = code_of(base, info).flat_map(|(_, code)| plane_fields(code, b.width_field)).collect();
    let [plane] = fields[..] else {
        return Err(format!("{} places in the title's code ask for the second plane, not one", fields.len()));
    };
    let (room, bytes) = room_for_both(base, (width, height), plane_size, table)?;
    sites.extend(room);
    sites.extend(more);
    let asked = plane::Asked { size: [width, height], at: [b.width_field, b.height_field], plane, plane_size };
    plane::ASKED.set(asked).map_err(|_| "asked for twice")?;
    sites[0].2 = calling_code(table.output.0, b, plane::enter as *const () as u64);
    place(base, &sites)?;
    Ok(bytes >> 20)
}

/// The switch of a trial: a picture in another shape than the title's own (`16x10`; off unless set).
///
/// Every display mode of the title is 16:9. The screen of a MacBook is higher, so there is a bar above the picture and one
/// below. With [`SWITCH`] at the one size of a [`Shape`], as a Series X and with [`HUD_1080P_SWITCH`], the title gets that
/// size as its output, and its interface a plane of the same shape. A size that is not in its list of display modes the
/// title gives up for one that is, so the list gets it too ([`mode_sites`]). All of that is placed or nothing.
///
/// That is all this does. What the title computes from its own shape elsewhere, its cameras first of all, stays as it is.
pub const SHAPE_SWITCH: &str = "WINMAC_TRIAL_SHAPE";

/// A shape of the picture that is not the title's own, and the sizes that go with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub name: &'static str,
    /// The title's output.
    pub output: (u32, u32),
    /// What it renders at behind that output.
    pub render: (u32, u32),
    /// Its interface's plane.
    pub plane: [u32; 2],
}

/// The only one so far.
const TRIAL: Shape = Shape { name: "16x10", output: (1920, 1200), render: (1280, 800), plane: [3840, 2400] };

/// The shape that [`SHAPE_SWITCH`] at `value` asks for beside [`SWITCH`] at `output`: `None` unless it is set, and why where
/// it is refused. `own_plane`: [`hud_1080p_wanted`].
pub fn shape_wanted(value: Option<&str>, output: Option<&str>, series_x: bool, own_plane: bool) -> Result<Option<Shape>, String> {
    let value = value.unwrap_or_default().trim();
    if matches!(value, "" | "16x9") {
        return Ok(None);
    }
    let (w, h) = TRIAL.output;
    if value != TRIAL.name {
        return Err(format!("there is no shape {value}, only {}", TRIAL.name));
    }
    if !series_x {
        return Err("only the Series X profile has it".into());
    }
    if output.and_then(size) != Some(TRIAL.output) {
        return Err(format!("it goes with {SWITCH}={w}x{h} alone"));
    }
    if !own_plane {
        return Err(format!("it needs {HUD_1080P_SWITCH}=1"));
    }
    Ok(Some(TRIAL))
}

/// How far apart the rows of the title's list of its display modes are, in bytes. Each begins with a width and a height.
const MODE_ROW: usize = 16;

/// Every place in the title's data that has the list of its display modes: a row for each of `modes`, in whatever order.
fn mode_lists(data: &[u8], modes: &[(u32, u32)]) -> Vec<usize> {
    let mode = |at: usize| data.get(at..at + 8).map(|b| (le32(b, 0), le32(b, 4))).filter(|mode| modes.contains(mode));
    let whole = |at: usize| {
        mode(at).is_some() && modes.len() > 1 && {
            let rows: Vec<_> = (0..modes.len()).filter_map(|i| mode(at + i * MODE_ROW)).collect();
            modes.iter().all(|mode| rows.contains(mode))
        }
    };
    let (mut found, mut at) = (Vec::new(), 0);
    while at < data.len() {
        if whole(at) {
            found.push(at);
            at += modes.len() * MODE_ROW;
        } else {
            at += 4;
        }
    }
    found
}

/// What makes `size` one of the title's display modes: every row of their list with as many points or more gets it, so that
/// neither the largest one nor the one the title falls back on is of another shape. The rows keep what else is in them.
/// `data`: where each part of the title's data begins, and its bytes. Refused unless there is exactly one such list.
fn mode_sites<'a>(
    data: impl Iterator<Item = (u32, &'a [u8])>,
    modes: &[(u32, u32)],
    size: (u32, u32),
) -> Result<Vec<Site>, String> {
    let lists: Vec<_> = data.flat_map(|(rva, data)| mode_lists(data, modes).into_iter().map(move |at| (rva, data, at))).collect();
    let [(rva, data, first)] = lists[..] else {
        return Err(format!("the title's data has {} lists of its display modes, not one", lists.len()));
    };
    let points = |(w, h): (u32, u32)| u64::from(w) * u64::from(h);
    let rows = (0..modes.len()).map(|i| first + i * MODE_ROW);
    let sites: Vec<Site> = rows
        .filter(|&at| points((le32(data, at), le32(data, at + 4))) >= points(size))
        .map(|at| (rva + at as u32, data[at..at + 8].to_vec(), [size.0.to_le_bytes(), size.1.to_le_bytes()].concat()))
        .collect();
    if sites.is_empty() {
        return Err(format!("every display mode of the title is smaller than {}x{}", size.0, size.1));
    }
    Ok(sites)
}

/// The shape that [`patch_shape`] has placed.
static PLACED: std::sync::OnceLock<Shape> = std::sync::OnceLock::new();

/// The shape the title's picture has in this run, if it is not its own.
pub fn shape_placed() -> Option<Shape> {
    PLACED.get().copied()
}

/// Has the title in the image mapped at `base` make its picture in `shape`, as [`patch_with_plane`] does for one of its
/// own sizes. Every site or none, before any title thread runs. Gives how many of its display modes were changed, and
/// the planes' memory in MiB.
#[cfg(windows)]
pub fn patch_shape(base: u64, info: &ImageInfo, shape: Shape, table: &Table) -> Result<(usize, u32), String> {
    let modes = mode_sites(data_of(base, info), &table.modes, shape.output)?;
    let changed = modes.len();
    let mib = place_with_plane(base, info, shape.output, shape.plane, modes, table)?;
    let _ = PLACED.set(shape);
    Ok((changed, mib))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_table_fits() {
        assert_eq!(fits(&built_in()), Ok(()));
    }

    /// A made-up title: the block at 0x1000 with fields 0x30 and 0x34, the
    /// setter at 0x5000, the screen's width and height at 0x9000 and 0x9004,
    /// the height's function at 0x6000.
    fn table() -> Table {
        let rva = 0x1000u32;
        let mut b = vec![0x8b, 0x0d];
        b.extend(rel(0x9000, rva + 6));
        b.extend([0x8b, 0x86, 0x30, 0, 0, 0, 0x39, 0xc1, 0x75, 0x0d, 0x8b, 0x96, 0x34, 0, 0, 0, 0xe8]);
        b.extend(rel(0x5000, rva + 27));
        b.extend([0xeb, 0x20, 0x8b, 0xbe, 0x34, 0, 0, 0, 0x8b, 0x2d]);
        b.extend(rel(0x9004, rva + 41));
        b.extend([0x89, 0xc1, 0x89, 0xfa, 0xe8]);
        b.extend(rel(0x5000, rva + 50));
        b.extend([0x39, 0xfd, 0x74, 0x07, 0xb1, 0x01, 0xe8]);
        b.extend(rel(0x6000, rva + 61));
        Table {
            output: (rva, b),
            pool_check: (0x2000, vec![0x48, 0x3d, 0xff, 0xff, 0x1f, 0x00, 0x76, 0x01, 0xcc]),
            divide: (0x3000, vec![0xf7, 0xb7, 0x0c, 0x01, 0x00, 0x00]),
            padding: (0x4000, vec![0xcc; 16]),
            modes: vec![(1280, 720), (1664, 936), (1920, 1080), (2560, 1440), (3840, 2160)],
        }
    }

    #[test]
    fn the_block_is_read_from_its_bytes() {
        let t = table();
        let b = block(t.output.0, &t.output.1).unwrap();
        let want =
            Block { width_field: 0x30, height_field: 0x34, setter: 0x5000, screen_height: 0x9004, height_changed: 0x6000 };
        assert_eq!(b, want);
        assert_eq!(fits(&t), Ok(()));
    }

    #[test]
    fn other_instructions_are_refused() {
        let mut t = table();
        t.output.1[22] = 0x90;
        assert!(fits(&t).is_err());
        let mut t = table();
        t.output.1[31] = 0x38; // the else path reads another field
        assert!(fits(&t).is_err());
        let mut t = table();
        t.pool_check.1[8] = 0x90;
        assert!(fits(&t).is_err());
        let mut t = table();
        t.divide.1[1] = 0xb6;
        assert!(fits(&t).is_err());
        let mut t = table();
        t.padding.1.truncate(14);
        assert!(fits(&t).is_err());
    }

    #[test]
    fn the_new_block_writes_the_size_and_keeps_the_titles_path() {
        let t = table();
        let rva = t.output.0;
        let s = sites(&t, 1280, 720).unwrap();
        let (_, old, c) = &s[0];
        assert_eq!(c.len(), old.len());
        assert_eq!(c[0], 0xb8);
        assert_eq!(le32(c, 1), 1280);
        assert_eq!(c[5..7], [0x89, 0x86]);
        assert_eq!(le32(c, 7), 0x30);
        assert_eq!(c[11], 0xbf);
        assert_eq!(le32(c, 12), 720);
        assert_eq!(c[16..18], [0x89, 0xbe]);
        assert_eq!(le32(c, 18), 0x34);
        assert_eq!(c[22..24], [0x8b, 0x2d]);
        assert_eq!(target(rva, c, 28), 0x9004);
        assert_eq!(c[32], 0xe8);
        assert_eq!(target(rva, c, 37), 0x5000);
        assert_eq!(c[37..40], [0x39, 0xfd, 0x74]);
        assert_eq!(41 + c[40] as usize, OUTPUT_LEN, "je lands at the end");
        assert_eq!(c[41..44], [0xb1, 0x01, 0xe8]);
        assert_eq!(target(rva, c, 48), 0x6000);
        assert_eq!((c[48], 50 + c[49] as usize), (0xeb, OUTPUT_LEN), "jmp lands at the end");
        assert!(c[50..].iter().all(|&b| b == 0xcc));
    }

    #[test]
    fn the_check_jumps_and_the_divide_calls_its_guard() {
        let t = table();
        let s = sites(&t, 1280, 720).unwrap();
        assert_eq!(s[1].2, [0x48, 0x3d, 0xff, 0xff, 0x1f, 0x00, 0xeb, 0x01, 0xcc]);
        let guard = &s[2].2;
        assert_eq!(guard.len(), 16);
        let want = [0x8b, 0x8f, 0x0c, 0x01, 0, 0, 0x85, 0xc9, 0x75, 0x02, 0xb1, 0x01, 0xf7, 0xf1, 0xc3];
        assert_eq!(guard[..GUARD_LEN], want);
        assert_eq!(guard[GUARD_LEN], 0xcc);
        let call = &s[3].2;
        assert_eq!(call.len(), 6);
        assert_eq!(call[0], 0xe8);
        assert_eq!(target(0x3000, call, 5), 0x4000);
        assert_eq!(call[5], 0x90);
        for (_, old, new) in &s {
            assert_eq!(old.len(), new.len());
        }
    }

    #[test]
    fn the_switch_takes_a_display_mode() {
        let t = table();
        assert_eq!(wanted("1280x720", &t), Ok((1280, 720)));
        assert_eq!(wanted(" 1664X936 ", &t), Ok((1664, 936)));
        assert_eq!(wanted("2560x1440", &t), Ok((2560, 1440)));
        assert!(wanted("1600x900", &t).is_err());
        assert!(wanted("720p", &t).is_err());
    }

    /// The one place that asks for the second plane: a comparison of the byte at `field`, then two addresses.
    fn plane_code(field: u32, base: u8) -> Vec<u8> {
        let mut c = vec![0x80, 0xb8 | base];
        c.extend(field.to_le_bytes());
        c.push(0);
        for (modrm, after) in [(0x80 | base, 4), (0x88 | base, 8)] {
            c.extend([0x48, 0x8d, modrm]);
            c.extend((field + after).to_le_bytes());
        }
        c
    }

    #[test]
    fn the_second_planes_settings_are_found_by_the_code_that_asks_for_them() {
        let around = |c: &[u8]| [&[0x90; 5][..], c, &[0xc3; 9]].concat();
        let good = plane_code(0x120, 3);
        assert_eq!(plane_fields(&around(&good), 0x140), [0x120]);
        assert_eq!(plane_fields(&good, 0x140), [0x120], "nothing around it");
        assert_eq!(plane_fields(&[good.clone(), good.clone()].concat(), 0x140), [0x120, 0x120], "two are not one");
        assert_eq!(plane_fields(&good, 0x12c), [0x120], "right before the output size");
        // Too near for its three numbers, behind the output size, and too far before it.
        for width_field in [0x128, 0x120, 0x100, 0x120 + 65] {
            assert!(plane_fields(&good, width_field).is_empty(), "{width_field:#x}");
        }
        // Another number compared with, another register, another field, a stack address, a load for an address.
        for (at, byte) in [(6, 1), (9, 0x81), (16, 0x89), (10, 0x28), (17, 0x2c), (1, 0xbc), (8, 0x8b), (15, 0x8b)] {
            let mut other = good.clone();
            other[at] = byte;
            assert!(plane_fields(&around(&other), 0x140).is_empty(), "byte {at}");
        }
        assert!(plane_fields(&good[..20], 0x140).is_empty());
        assert!(plane_fields(&[], 0x140).is_empty());
    }

    /// The title's choice between the memory for two planes (`two` MiB) and for one.
    fn choice(two: u32, one: u32) -> Vec<u8> {
        let mut c = vec![0x84, 0xc0, 0xb9];
        c.extend((one << 20).to_le_bytes());
        c.push(0xbe);
        c.extend((two << 20).to_le_bytes());
        c.extend([0x0f, 0x44, 0xf1]);
        c
    }

    #[test]
    fn both_of_the_planes_memories_are_found_with_the_larger_ones_size() {
        assert_eq!(pool_choice(&choice(48, 32)), Some(([3, 8], 48 << 20)));
        assert_eq!(pool_choice(&choice(32, 48)), Some(([3, 8], 48 << 20)));
        assert_eq!(pool_choice(&choice(48, 48)), None, "nothing to choose");
        assert_eq!(pool_choice(&choice(48, 8)), None, "too little for a picture");
        assert_eq!(pool_choice(&[choice(48, 32), choice(48, 32)].concat()), None, "two choices");
        assert_eq!(pool_choice(&choice(48, 32)[..11]), None);
        let mut same_register = choice(48, 32);
        same_register[7] = 0xb9;
        assert_eq!(pool_choice(&same_register), None);
    }

    /// The title's choice between two counts of pages, the first in `eax`.
    fn counts(first: u32, second: u32) -> Vec<u8> {
        let mut c = vec![0x84, 0xc9, 0xb8];
        c.extend(first.to_le_bytes());
        c.push(0xbe);
        c.extend(second.to_le_bytes());
        c.extend([0x0f, 0x44, 0xf0]);
        c
    }

    #[test]
    fn the_smaller_count_of_pages_is_found_beside_the_larger_one() {
        let [few, many] = PAGES;
        assert!(few < many);
        assert_eq!(pages_choice(&counts(few, many)), Some(3));
        assert_eq!(pages_choice(&counts(many, few)), Some(8));
        assert_eq!(pages_choice(&[vec![0xcc; 100], counts(few, many), few.to_le_bytes().to_vec()].concat()), Some(103));
        for other in [counts(few, few), counts(many, many), counts(few, many + 1), counts(few + 1, many), Vec::new()] {
            assert_eq!(pages_choice(&other), None);
        }
        assert_eq!(pages_choice(&[counts(few, many), counts(many, few)].concat()), None, "two choices");
        assert_eq!(pages_choice(&counts(few, many)[..11]), None);
        assert_eq!(pages_choice(&counts(few, many)[3..]), None);
        let mut same_register = counts(few, many);
        same_register[7] = 0xb8;
        assert_eq!(pages_choice(&same_register), None);
    }

    #[test]
    fn only_sections_that_can_be_read_are_searched() {
        assert_eq!(holds(0x6000_0020), Some(true));
        assert_eq!([0x4000_0040, 0xC000_0040].map(holds), [Some(false); 2]);
        // No rights at all, code that cannot be read, and what is thrown away after loading
        assert_eq!([0, 0x2000_0020, 0x4200_0040, 0xC200_0040].map(holds), [None; 4]);
    }

    /// A list of heaps as the title keeps it, with made-up sizes in MiB.
    fn heaps(sizes: [u64; HEAPS - 1]) -> Vec<u8> {
        let sum = sizes.iter().sum::<u64>();
        [sum].iter().chain(&sizes).flat_map(|mib| (mib * MIB).to_le_bytes()).collect()
    }

    #[test]
    fn the_heap_of_the_render_targets_is_found_by_the_shape_of_the_list() {
        let (small, large) = (heaps([70, 0, 30, 0, 5, 6, 7, 8, 9]), heaps([71, 0, 50, 0, 6, 7, 8, 9, 10]));
        let list = [small.clone(), large.clone()].concat();
        assert_eq!(target_heap(&list), Some((8 * TARGETS, 30 * MIB, 50 * MIB)));
        let among = [vec![0; 64], vec![0xff; 24], list.clone(), vec![0x11; 200]].concat();
        assert_eq!(target_heap(&among), Some((88 + 8 * TARGETS, 30 * MIB, 50 * MIB)));
        assert_eq!(target_heap(&[list.clone(), list.clone()].concat()), None, "two lists");
        assert_eq!(target_heap(&[large, small.clone()].concat()), None, "the other way around");
        assert_eq!(target_heap(&small), None, "one row");
        assert_eq!(target_heap(&list[..list.len() - 8]), None, "cut short");
        assert_eq!(target_heap(&[0; 400]), None);
        let mut other_sum = list.clone();
        other_sum[2] ^= 0x10;
        assert_eq!(target_heap(&other_sum), None);
        let one_does_without = [small.clone(), heaps([71, 1, 50, 0, 6, 7, 8, 9, 10])].concat();
        assert_eq!(target_heap(&one_does_without), None);
        let no_more = [small, heaps([90, 0, 30, 0, 6, 7, 8, 9, 10])].concat();
        assert_eq!(target_heap(&no_more), None);
    }

    #[test]
    fn both_planes_have_room_for_a_larger_world() {
        let own = 48 << 20;
        for (w, h, want) in [(1280, 720, 48), (1920, 1080, 48), (2560, 1440, 72), (3840, 2160, 120)] {
            assert_eq!(both_planes(own, (w, h), PLANE_SIZE) >> 20, want, "{w}x{h}");
        }
    }

    #[test]
    fn only_settings_that_can_be_the_planes_are_written() {
        for (shown, size) in [(0, [0, 0]), (1, [3840, 2160]), (1, [1920, 1080]), (0, [640, 480])] {
            assert!(plausible(shown, size), "{shown} {size:?}");
        }
        for (shown, size) in [(2, [0, 0]), (0, [0, 2160]), (1, [3840, 0]), (0, [1, 1]), (1, [70000, 2160])] {
            assert!(!plausible(shown, size), "{shown} {size:?}");
        }
    }

    #[test]
    fn the_calling_block_reads_the_size_back_and_keeps_the_titles_path() {
        let t = table();
        let (rva, old) = &t.output;
        let b = block(*rva, old).unwrap();
        let c = calling_code(*rva, b, 0x1122_3344_5566_7788);
        assert_eq!(c.len(), OUTPUT_LEN);
        assert_eq!(c[..2], [0x48, 0xb8]);
        assert_eq!(c[2..10], 0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(c[10..14], [0xff, 0xd0, 0x8b, 0x86]);
        assert_eq!(le32(&c, 14), 0x30);
        assert_eq!(c[18..20], [0x8b, 0xbe]);
        assert_eq!(le32(&c, 20), 0x34);
        // From here on what `output_code` has after its two writes.
        let plain = sites(&t, 1280, 720).unwrap()[0].2.clone();
        assert_eq!((c[24], plain[22]), (0x8b, 0x8b));
        assert_eq!(target(*rva, &c, 30), target(*rva, &plain, 28));
        assert!(c[52..].iter().all(|&b| b == 0xcc));
    }

    /// The bytes were taken from this file before there was a [`Shape`], for the title made up above.
    #[test]
    fn without_the_trial_every_byte_written_is_as_before_it() {
        #[rustfmt::skip]
        let block_before = [
            0xb8, 0, 0, 0, 0, 0x89, 0x86, 0x30, 0, 0, 0, 0xbf, 0, 0, 0, 0, 0x89, 0xbe, 0x34, 0, 0, 0,
            0x8b, 0x2d, 0xe8, 0x7f, 0, 0, 0x89, 0xc1, 0x89, 0xfa, 0xe8, 0xdb, 0x3f, 0, 0, 0x39, 0xfd, 0x74, 0x14,
            0xb1, 0x01, 0xe8, 0xd0, 0x4f, 0, 0, 0xeb, 0x0b, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc,
        ];
        #[rustfmt::skip]
        let calling_before = [
            0x48, 0xb8, 1, 2, 3, 4, 5, 6, 7, 8, 0xff, 0xd0, 0x8b, 0x86, 0x30, 0, 0, 0, 0x8b, 0xbe, 0x34, 0, 0, 0,
            0x8b, 0x2d, 0xe6, 0x7f, 0, 0, 0x89, 0xc1, 0x89, 0xfa, 0xe8, 0xd9, 0x3f, 0, 0, 0x39, 0xfd, 0x74, 0x12,
            0xb1, 0x01, 0xe8, 0xce, 0x4f, 0, 0, 0xeb, 0x09, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc,
        ];
        let t = table();
        assert_eq!(t.modes, built_in().modes);
        let memory = [((1280, 720), 82), ((1664, 936), 82), ((1920, 1080), 82), ((2560, 1440), 106), ((3840, 2160), 154)];
        assert_eq!(memory.map(|(size, _)| size)[..], t.modes);
        for ((w, h), mib) in memory {
            assert_eq!(wanted(&format!("{w}x{h}"), &t), Ok((w, h)));
            let mut block = block_before;
            block[1..5].copy_from_slice(&w.to_le_bytes());
            block[12..16].copy_from_slice(&h.to_le_bytes());
            let want: [Site; 4] = [
                (t.output.0, t.output.1.clone(), block.to_vec()),
                (t.pool_check.0, t.pool_check.1.clone(), vec![0x48, 0x3d, 0xff, 0xff, 0x1f, 0, 0xeb, 0x01, 0xcc]),
                (
                    t.padding.0,
                    t.padding.1.clone(),
                    vec![0x8b, 0x8f, 0x0c, 0x01, 0, 0, 0x85, 0xc9, 0x75, 0x02, 0xb1, 0x01, 0xf7, 0xf1, 0xc3, 0xcc],
                ),
                (t.divide.0, t.divide.1.clone(), vec![0xe8, 0xfb, 0x0f, 0, 0, 0x90]),
            ];
            assert_eq!(sites(&t, w, h).unwrap(), want, "{w}x{h}");
            assert_eq!(both_planes(82 << 20, (w, h), PLANE_SIZE), mib << 20, "{w}x{h}");
        }
        let b = block(t.output.0, &t.output.1).unwrap();
        assert_eq!(calling_code(t.output.0, b, u64::from_le_bytes([1, 2, 3, 4, 5, 6, 7, 8])), calling_before);
        assert_eq!(PLANE_SIZE, [3840, 2160]);
        // Nothing asks for a shape, whatever else is set, and the shape's size is no display mode of the title's.
        for value in [None, Some(""), Some(" "), Some("16x9")] {
            for output in [None, Some("1920x1080"), Some("1920x1200")] {
                for (series_x, own_plane) in [(true, true), (true, false), (false, true), (false, false)] {
                    assert_eq!(shape_wanted(value, output, series_x, own_plane), Ok(None), "{value:?} {output:?}");
                }
            }
        }
        assert!(wanted("1920x1200", &t).unwrap_err().contains("not one of the title's display modes"));
        assert_eq!(shape_placed(), None);
    }

    #[test]
    fn the_trial_goes_with_one_size_and_says_why_it_does_not_go() {
        let asked = |value, output| shape_wanted(Some(value), output, true, true);
        assert_eq!(asked("16x10", Some("1920x1200")), Ok(Some(TRIAL)));
        assert_eq!(asked(" 16x10 ", Some(" 1920x1200 ")), Ok(Some(TRIAL)));
        for output in [None, Some(""), Some("1920x1080"), Some("2560x1600"), Some("1200x1920"), Some("1200p")] {
            assert!(asked("16x10", output).unwrap_err().contains("WINMAC_OUTPUT=1920x1200"), "{output:?}");
        }
        for value in ["21x9", "16:10", "1", "16x100", "on"] {
            assert!(asked(value, Some("1920x1200")).unwrap_err().contains("only 16x10"), "{value}");
        }
        assert!(shape_wanted(Some("16x10"), Some("1920x1200"), false, true).unwrap_err().contains("Series X"));
        assert!(shape_wanted(Some("16x10"), Some("1920x1200"), true, false).unwrap_err().contains("WINMAC_HUD_1080P=1"));
    }

    #[test]
    fn the_trials_sizes_have_one_shape() {
        let [w, h] = TRIAL.plane;
        for (w, h) in [TRIAL.output, TRIAL.render, (w, h)] {
            assert_eq!(w * 10, h * 16, "{w}x{h}");
        }
        // Two thirds a side, as the title itself has it. The rendered size keeps to its tiles, and is no multiple of 64 high.
        assert_eq!((TRIAL.render.0 * 3, TRIAL.render.1 * 3), (TRIAL.output.0 * 2, TRIAL.output.1 * 2));
        assert!(TRIAL.render.0 % 16 == 0 && TRIAL.render.1 % 16 == 0 && TRIAL.render.1 % 64 != 0);
        // Both planes twice, in blocks of 128 x 128 points, have room in what they get.
        let blocks = |(w, h): (u32, u32)| 2 * w.div_ceil(128) * h.div_ceil(128) * (64 << 10);
        let room = both_planes(82 << 20, TRIAL.output, TRIAL.plane);
        assert_eq!(room >> 20, 98);
        assert!(blocks(TRIAL.output) + blocks((w, h)) <= room);
        assert!(plausible(1, TRIAL.plane), "the title comes there again and finds it");
    }

    /// The title's list of its display modes: each with two more numbers, made up here.
    fn list(modes: &[(u32, u32)]) -> Vec<u8> {
        modes.iter().enumerate().flat_map(|(i, &(w, h))| [w, h, 7 + i as u32, 9]).flat_map(u32::to_le_bytes).collect()
    }

    #[test]
    fn the_list_of_display_modes_is_found_by_what_is_in_it() {
        let modes = built_in().modes;
        let good = list(&modes);
        let around = |list: &[u8]| [&[0x55; 20][..], list, &[0xaa; 36]].concat();
        assert_eq!(mode_lists(&good, &modes), [0]);
        assert_eq!(mode_lists(&around(&good), &modes), [20]);
        assert_eq!(mode_lists(&good[..good.len() - 8], &modes), [0], "what follows the last size may be missing");
        let mut turned = modes.clone();
        turned.reverse();
        assert_eq!(mode_lists(&around(&list(&turned)), &modes), [20], "in another order");
        assert_eq!(mode_lists(&[around(&good), good.clone()].concat(), &modes), [20, 136], "two are not one");
        assert_eq!(mode_lists(&[good.clone(), good.clone()].concat(), &modes), [0, 80], "one right behind the other");
        // One mode short, one twice and so another missing, sizes without the other numbers, off by a byte.
        assert!(mode_lists(&good[..good.len() - 9], &modes).is_empty());
        for i in 0..modes.len() {
            let mut other = modes.clone();
            other[i] = modes[(i + 1) % modes.len()];
            assert!(mode_lists(&around(&list(&other)), &modes).is_empty(), "row {i}");
            other[i] = (modes[i].0, modes[i].1 + 1);
            assert!(mode_lists(&around(&list(&other)), &modes).is_empty(), "row {i}");
        }
        let bare: Vec<u8> = modes.iter().flat_map(|&(w, h)| [w, h]).flat_map(u32::to_le_bytes).collect();
        assert!(mode_lists(&around(&bare), &modes).is_empty());
        assert!(mode_lists(&[&[0; 1][..], &good].concat(), &modes).is_empty());
        assert!(mode_lists(&[], &modes).is_empty());
        // No list by nothing or by a single size.
        assert!(mode_lists(&good, &[]).is_empty() && mode_lists(&good, &modes[..1]).is_empty());
    }

    #[test]
    fn a_size_takes_the_place_of_every_mode_with_as_many_points() {
        let modes = built_in().modes;
        let good = [&[0; 8][..], &list(&modes)].concat();
        let parts = |parts: &[(u32, &[u8])], size| mode_sites(parts.iter().copied(), &modes, size);
        let sites = parts(&[(0x4000, &[1; 64]), (0x7000, &good)], (1920, 1200)).unwrap();
        // 1280x720, 1664x936 and 1920x1080 stay, 2560x1440 and 3840x2160 do not.
        assert_eq!(sites.iter().map(|site| site.0).collect::<Vec<_>>(), [0x7000 + 8 + 3 * 16, 0x7000 + 8 + 4 * 16]);
        let mut now = good.clone();
        for (rva, old, new) in &sites {
            let at = (rva - 0x7000) as usize;
            assert_eq!((old.len(), new.len()), (8, 8), "a width and a height, nothing behind them");
            assert_eq!(now[at..at + 8], old[..]);
            now[at..at + 8].copy_from_slice(new);
        }
        let mut want = modes.clone();
        want[3..].fill((1920, 1200));
        assert_eq!(now[8..], list(&want));
        assert_eq!(parts(&[(0, &good)], (1280, 720)).unwrap().len(), 5);
        assert!(parts(&[(0, &good)], (3840, 2400)).is_err(), "larger than all of them");
    }

    #[test]
    fn no_list_or_two_of_them_change_nothing_and_say_so() {
        let modes = built_in().modes;
        let (one, none) = (list(&modes), vec![0; 400]);
        let twice = [one.clone(), one.clone()].concat();
        let refused = |parts: &[&[u8]]| {
            mode_sites(parts.iter().enumerate().map(|(i, &data)| (0x1000 * i as u32, data)), &modes, TRIAL.output).unwrap_err()
        };
        assert!(refused(&[]).contains("has 0 lists"));
        assert!(refused(&[&none]).contains("has 0 lists"));
        assert!(refused(&[&twice]).contains("has 2 lists"));
        assert!(refused(&[&one, &none, &one]).contains("has 2 lists"), "in two parts of the data");
        assert!(refused(&[&one[..40], &one[40..]]).contains("has 0 lists"), "none reaches from one part into the next");
    }

    /// A made-up image with the block and the code around it, patched and run.
    #[cfg(windows)]
    #[test]
    fn the_patched_block_writes_the_settings_and_goes_on() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
        let t = table();
        // SAFETY: a fresh allocation of ours.
        let base = unsafe { VirtualAlloc(std::ptr::null(), 0xa000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
        assert!(!base.is_null());
        let at = |rva: usize| base.cast::<u8>().wrapping_add(rva);
        // SAFETY: every place below is inside the allocation, which this test alone uses.
        let put = |rva: usize, bytes: &[u8]| unsafe { at(rva).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        // SAFETY: as above.
        let word = |rva: usize| unsafe { at(rva).cast::<u32>().read_unaligned() };
        for (rva, bytes) in [&t.output, &t.pool_check, &t.divide, &t.padding] {
            put(*rva as usize, bytes);
        }
        put(0x100, &plane_code(0x10, 3));
        put(0x1f00, &choice(48, 32));
        // A function around the block: push rsi, rdi, rbp ; sub rsp, 0x20 ; mov rsi, rcx ; jmp block. After it back again.
        let mut enter = vec![0x56, 0x57, 0x55, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0xe9];
        enter.extend(rel(0x1000, 0x200 + 15));
        put(0x200, &enter);
        put(0x1000 + OUTPUT_LEN, &[0x48, 0x83, 0xc4, 0x20, 0x5d, 0x5f, 0x5e, 0xc3]);
        // The setter: mov [0x9000], ecx ; mov [0x9004], edx ; ret. The height's function: mov [0x9008], cl ; ret.
        let mut setter = vec![0x89, 0x0d];
        setter.extend(rel(0x9000, 0x5006));
        setter.extend([0x89, 0x15]);
        setter.extend(rel(0x9004, 0x500c));
        setter.push(0xc3);
        put(0x5000, &setter);
        let mut height_changed = vec![0x88, 0x0d];
        height_changed.extend(rel(0x9008, 0x6006));
        height_changed.push(0xc3);
        put(0x6000, &height_changed);

        let info = crate::masked::tests::exec_info(0, 0x8000);
        assert_eq!(patch_with_plane(base as u64, &info, 2560, 1440, &t), Ok(72));
        assert_eq!((word(0x1f03) >> 20, word(0x1f08) >> 20), (72, 72), "the memory for both, whatever is chosen");

        // SAFETY: the function put together above, which takes the settings in `rcx`.
        let run: extern "system" fn(*mut u32) = unsafe { std::mem::transmute(at(0x200)) };
        let mut settings = [0u32; 16];
        settings[3] = 7; // before the plane's
        settings[12..14].copy_from_slice(&[3840, 2160]);
        run(settings.as_mut_ptr());
        let mut want = [0u32; 16];
        want[3] = 7;
        want[4..7].copy_from_slice(&[1, 3840, 2160]);
        want[12..14].copy_from_slice(&[2560, 1440]);
        assert_eq!(settings, want);
        assert_eq!((word(0x9000), word(0x9004), word(0x9008)), (2560, 1440, 1), "the title's own path");

        // Settings that hold something else there keep it, and the output size is set all the same.
        settings[4..7].copy_from_slice(&[5, 6, 7]);
        settings[12..14].copy_from_slice(&[3840, 2160]);
        run(settings.as_mut_ptr());
        assert_eq!(settings[4..7], [5, 6, 7]);
        assert_eq!(settings[12..14], [2560, 1440]);
    }
}
