//! `WINMAC_TRIAL_SHAPE` (`winmac_loader::resolution::patch_shape`) in a made-up image: refused, nothing in it changes, and placed,
//! nothing but its places does. The title's block then runs. A program of its own, for the loader asks a title once.
#![cfg(all(windows, target_arch = "x86_64"))]

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_READONLY, VirtualAlloc, VirtualProtect,
};
use winmac_loader::resolution::{Table, patch_shape, shape_placed, shape_wanted};
use winmac_pe::layout::section_flags::{MEM_EXECUTE, MEM_READ};
use winmac_pe::{ImageInfo, SectionInfo};

const SIZE: usize = 0xc000;
const DATA: usize = 0xb000;
/// Where the lists of display modes are, in the data.
const LISTS: [usize; 2] = [DATA + 0x20, DATA + 0x200];
const MODES: [(u32, u32); 5] = [(1280, 720), (1664, 936), (1920, 1080), (2560, 1440), (3840, 2160)];

fn rel(to: u32, next: u32) -> [u8; 4] {
    to.wrapping_sub(next).to_le_bytes()
}

/// The output block at 0x1000: the settings' size at 0x30 and 0x34, the setter at 0x5000, the screen's size at 0x9000, the
/// function for a change of height at 0x6000.
fn table() -> Table {
    let mut b = vec![0x8b, 0x0d];
    b.extend(rel(0x9000, 0x1006));
    b.extend([0x8b, 0x86, 0x30, 0, 0, 0, 0x39, 0xc1, 0x75, 0x0d, 0x8b, 0x96, 0x34, 0, 0, 0, 0xe8]);
    b.extend(rel(0x5000, 0x101b));
    b.extend([0xeb, 0x20, 0x8b, 0xbe, 0x34, 0, 0, 0, 0x8b, 0x2d]);
    b.extend(rel(0x9004, 0x1029));
    b.extend([0x89, 0xc1, 0x89, 0xfa, 0xe8]);
    b.extend(rel(0x5000, 0x1032));
    b.extend([0x39, 0xfd, 0x74, 0x07, 0xb1, 0x01, 0xe8]);
    b.extend(rel(0x6000, 0x103d));
    Table {
        output: (0x1000, b),
        pool_check: (0x2000, vec![0x48, 0x3d, 0xff, 0xff, 0x1f, 0x00, 0x76, 0x01, 0xcc]),
        divide: (0x3000, vec![0xf7, 0xb7, 0x0c, 0x01, 0x00, 0x00]),
        padding: (0x4000, vec![0xcc; 16]),
        modes: MODES.to_vec(),
    }
}

/// Code up to 0x8000, and the data.
fn info() -> ImageInfo {
    let section = |name: &str, rva: usize, size: usize, characteristics| SectionInfo {
        name: name.into(),
        rva: rva as u32,
        virtual_size: size as u32,
        file_offset: rva as u32,
        file_size: size as u32,
        characteristics,
    };
    ImageInfo {
        machine: winmac_pe::MACHINE_AMD64,
        characteristics: 0,
        timestamp: 0,
        subsystem: 0,
        dll_characteristics: 0,
        image_base: 0,
        size_of_image: SIZE as u32,
        entry_rva: 0,
        stack_reserve: 0,
        stack_commit: 0,
        sections: vec![section(".text", 0, 0x8000, MEM_EXECUTE | MEM_READ), section(".rdata", DATA, 0x1000, MEM_READ)],
        imports: Vec::new(),
        delay_imports: Vec::new(),
        exports: Vec::new(),
        tls: None,
        has_relocations: false,
        has_exception_table: false,
        has_load_config: false,
        codeview: None,
    }
}

#[test]
fn a_trial_shape_is_placed_whole_or_not_at_all() {
    let (table, info) = (table(), info());
    // SAFETY: a fresh allocation of ours.
    let base = unsafe { VirtualAlloc(std::ptr::null(), SIZE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
    assert!(!base.is_null());
    let at = |rva: usize| base.cast::<u8>().wrapping_add(rva);
    // SAFETY: every place below is inside the allocation, which this test alone uses.
    let put = |rva: usize, bytes: &[u8]| unsafe { at(rva).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
    // SAFETY: as above.
    let whole = || unsafe { std::slice::from_raw_parts(at(0), SIZE) }.to_vec();
    let protect = |to: u32| {
        let mut was = 0;
        // SAFETY: the data's page, whose protection alone changes.
        assert_ne!(unsafe { VirtualProtect(at(DATA).cast(), 0x1000, to, &mut was) }, 0);
        was
    };
    for (rva, bytes) in [&table.output, &table.pool_check, &table.divide, &table.padding] {
        put(*rva as usize, bytes);
    }
    // cmp byte [rbx+0x10], 0 ; lea rax, [rbx+0x14] ; lea rcx, [rbx+0x18]: the settings' own plane.
    put(0x100, &[0x80, 0xbb, 0x10, 0, 0, 0, 0, 0x48, 0x8d, 0x83, 0x14, 0, 0, 0, 0x48, 0x8d, 0x8b, 0x18, 0, 0, 0]);
    // mov ecx, 64 MiB ; mov esi, 82 MiB: the planes' memory.
    put(0x1f00, &[0xb9, 0, 0, 0, 4, 0xbe, 0, 0, 0x20, 5]);
    // push rsi, rdi, rbp ; sub rsp, 0x20 ; mov rsi, rcx ; jmp to the block. After it back again.
    put(0x200, &[&[0x56, 0x57, 0x55, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0xe9][..], &rel(0x1000, 0x20f)].concat());
    put(0x1000 + table.output.1.len(), &[0x48, 0x83, 0xc4, 0x20, 0x5d, 0x5f, 0x5e, 0xc3]);
    // mov [0x9000], ecx ; mov [0x9004], edx ; ret, and mov [0x9008], cl ; ret
    put(0x5000, &[&[0x89, 0x0d][..], &rel(0x9000, 0x5006), &[0x89, 0x15], &rel(0x9004, 0x500c), &[0xc3]].concat());
    put(0x6000, &[&[0x88, 0x0d][..], &rel(0x9008, 0x6006), &[0xc3]].concat());

    let shape = shape_wanted(Some("16x10"), Some("1920x1200"), true, true).unwrap().unwrap();
    let patch = || patch_shape(base as u64, &info, shape, &table);
    let list: Vec<u8> = MODES.iter().flat_map(|&(w, h)| [w, h, 5, 6]).flat_map(u32::to_le_bytes).collect();

    // No list, then two of them.
    let before = whole();
    assert!(patch().unwrap_err().contains("has 0 lists"));
    assert_eq!(whole(), before);
    for rva in LISTS {
        put(rva, &list);
    }
    let before = whole();
    assert!(patch().unwrap_err().contains("has 2 lists"));
    assert_eq!(whole(), before);
    put(LISTS[1], &[0; 80]);
    assert_eq!(shape_placed(), None);

    // One list, in a page that may only be read, as the title's is.
    let before = whole();
    protect(PAGE_READONLY);
    assert_eq!(patch(), Ok((2, 98)));
    assert_eq!(protect(PAGE_EXECUTE_READWRITE), PAGE_READONLY, "the page is as it was");
    assert_eq!(shape_placed(), Some(shape));
    let after = whole();
    let mut want = list.clone();
    for row in [3, 4] {
        want[row * 16..row * 16 + 8].copy_from_slice(&[1920u32.to_le_bytes(), 1200u32.to_le_bytes()].concat());
    }
    assert_eq!(after[LISTS[0]..LISTS[0] + 80], want);
    // Apart from that only the four places in the code and the two sizes of the planes' memory.
    let mib = |rva: usize| u32::from_le_bytes(after[rva..rva + 4].try_into().unwrap()) >> 20;
    assert_eq!((mib(0x1f01), mib(0x1f06)), (98, 98));
    let places = [(0x1000, 61), (0x1f01, 4), (0x1f06, 4), (0x2000, 9), (0x3000, 6), (0x4000, 16), (LISTS[0], 80)];
    for (rva, (was, now)) in before.iter().zip(&after).enumerate() {
        assert!(was == now || places.iter().any(|&(first, len)| (first..first + len).contains(&rva)), "{rva:#x}");
    }

    // SAFETY: the function put together above, which takes the settings in `rcx`.
    let run: extern "system" fn(*mut u32) = unsafe { std::mem::transmute(at(0x200)) };
    let mut settings = [0u32; 16];
    settings[12..14].copy_from_slice(&[3840, 2160]);
    // The title comes there more than once while it starts.
    for _ in 0..2 {
        run(settings.as_mut_ptr());
        let mut want = [0u32; 16];
        want[4..7].copy_from_slice(&[1, 3840, 2400]);
        want[12..14].copy_from_slice(&[1920, 1200]);
        assert_eq!(settings, want);
    }
    let screen: Vec<u8> = [1920u32, 1200, 1].into_iter().flat_map(u32::to_le_bytes).collect();
    assert_eq!(whole()[0x9000..0x900c], screen, "the title's own path for a changed size");
}
