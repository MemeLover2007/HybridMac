//! A made-up title for the tests of `winmac_loader::resolution`: everything that is looked for in one, and a block that hands
//! its saved output size on. The numbers are not any title's.
#![allow(dead_code)]

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_READONLY, VirtualAlloc, VirtualProtect,
};
use winmac_loader::resolution::Table;
use winmac_pe::layout::section_flags::{MEM_EXECUTE, MEM_READ};
use winmac_pe::{ImageInfo, SectionInfo};

pub const SIZE: usize = 0xc000;
pub const DATA: usize = 0xb000;
/// Where the title has its list of display modes, and room for another one.
pub const LISTS: [usize; 2] = [DATA + 0x20, DATA + 0x200];
/// And where the list of its fixed heaps: the size for the render targets as a Series S is the fourth number in it.
pub const HEAPS: usize = DATA + 0x100;
pub const MODES: [(u32, u32); 5] = [(1280, 720), (1664, 936), (1920, 1080), (2560, 1440), (3840, 2160)];
/// The settings' yes or no and size of the interface's plane, and their output size, in numbers of four bytes.
pub const PLANE: usize = 4;
pub const OUTPUT: usize = 12;

fn rel(to: u32, next: u32) -> [u8; 4] {
    to.wrapping_sub(next).to_le_bytes()
}

/// The output block at 0x1000: the settings' size at 0x30 and 0x34, the setter at 0x5000, the screen's size at 0x9000, the
/// function for a change of height at 0x6000.
pub fn table() -> Table {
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
pub fn info() -> ImageInfo {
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

/// The title's list of display modes: two more numbers behind each.
pub fn list(modes: &[(u32, u32)]) -> Vec<u8> {
    modes.iter().flat_map(|&(w, h)| [w, h, 5, 6]).flat_map(u32::to_le_bytes).collect()
}

/// The title in memory. Its data may only be read, as a title's is.
#[derive(Clone, Copy)]
pub struct Title {
    pub base: *mut u8,
}

impl Title {
    /// Without a list of display modes yet.
    pub fn new() -> Title {
        // SAFETY: a fresh allocation of ours.
        let base = unsafe { VirtualAlloc(std::ptr::null(), SIZE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
        assert!(!base.is_null());
        let title = Title { base: base.cast() };
        let table = table();
        for (rva, bytes) in [&table.output, &table.pool_check, &table.divide, &table.padding] {
            title.put(*rva as usize, bytes);
        }
        // cmp byte [rbx+0x10], 0 ; lea rax, [rbx+0x14] ; lea rcx, [rbx+0x18]: the settings' own plane.
        title.put(0x100, &[0x80, 0xbb, 0x10, 0, 0, 0, 0, 0x48, 0x8d, 0x83, 0x14, 0, 0, 0, 0x48, 0x8d, 0x8b, 0x18, 0, 0, 0]);
        // mov ecx, 64 MiB ; mov esi, 82 MiB: the planes' memory.
        title.put(0x1f00, &[0xb9, 0, 0, 0, 4, 0xbe, 0, 0, 0x20, 5]);
        // mov eax, 0x1290 ; mov esi, 0x2c60: the pages the render targets share, for each console.
        title.put(0x7000, &[0xb8, 0x90, 0x12, 0, 0, 0xbe, 0x60, 0x2c, 0, 0]);
        // push rsi, rdi, rbp ; sub rsp, 0x20 ; mov rsi, rcx ; jmp to the block. After it back again.
        title.put(0x200, &[&[0x56, 0x57, 0x55, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0xe9][..], &rel(0x1000, 0x20f)].concat());
        title.put(0x1000 + table.output.1.len(), &[0x48, 0x83, 0xc4, 0x20, 0x5d, 0x5f, 0x5e, 0xc3]);
        // mov [0x9000], ecx ; mov [0x9004], edx ; ret, and mov [0x9008], cl ; ret
        title.put(0x5000, &[&[0x89, 0x0d][..], &rel(0x9000, 0x5006), &[0x89, 0x15], &rel(0x9004, 0x500c), &[0xc3]].concat());
        title.put(0x6000, &[&[0x88, 0x0d][..], &rel(0x9008, 0x6006), &[0xc3]].concat());
        // The heaps of a Series S, then those of a Series X: the sum, and nine sizes in MiB.
        let heaps = [[70u64, 0, 30, 0, 5, 6, 7, 8, 9], [71, 0, 50, 0, 6, 7, 8, 9, 10]];
        let numbers = heaps.iter().flat_map(|sizes| std::iter::once(sizes.iter().sum()).chain(*sizes));
        title.put(HEAPS, &numbers.flat_map(|mib: u64| (mib << 20).to_le_bytes()).collect::<Vec<u8>>());
        title.protect(PAGE_READONLY);
        title
    }

    fn protect(&self, to: u32) -> u32 {
        let mut was = 0;
        // SAFETY: the data's page of our allocation, whose protection alone changes.
        assert_ne!(unsafe { VirtualProtect(self.base.wrapping_add(DATA).cast(), 0x1000, to, &mut was) }, 0);
        was
    }

    pub fn put(&self, rva: usize, bytes: &[u8]) {
        assert!(rva + bytes.len() <= SIZE);
        let was = self.protect(PAGE_EXECUTE_READWRITE);
        // SAFETY: inside the allocation, which the test alone uses.
        unsafe { self.base.wrapping_add(rva).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        self.protect(if was == PAGE_READONLY || rva >= DATA { PAGE_READONLY } else { was });
    }

    pub fn whole(&self) -> Vec<u8> {
        // SAFETY: the allocation, which the test alone uses.
        unsafe { std::slice::from_raw_parts(self.base, SIZE) }.to_vec()
    }

    pub fn data_is_read_only(&self) -> bool {
        self.protect(PAGE_READONLY) == PAGE_READONLY
    }

    /// Runs the title's block with its settings.
    pub fn run(&self, settings: &mut [u32; 16]) {
        // SAFETY: the function put together in `new`, which takes the settings in `rcx`.
        let run: extern "system" fn(*mut u32) = unsafe { std::mem::transmute(self.base.wrapping_add(0x200)) };
        run(settings.as_mut_ptr());
    }
}

/// The four bytes at `rva`.
pub fn word(image: &[u8], rva: usize) -> u32 {
    u32::from_le_bytes(image[rva..rva + 4].try_into().unwrap())
}

/// What tells a program of its own which of a test's cases it is.
const CASE: &str = "WINMAC_TEST_CASE";

/// Runs `test` for every case in a program of its own, because the loader takes one title a run: the test named `name` starts
/// this program again for each.
pub fn each_alone(name: &str, cases: &[String], test: impl Fn(&str)) {
    if let Ok(case) = std::env::var(CASE) {
        return test(&case);
    }
    assert!(!cases.is_empty());
    for case in cases {
        let program = std::env::current_exe().unwrap();
        let out = std::process::Command::new(program).args(["--exact", name, "--nocapture"]).env(CASE, case).output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        assert!(out.status.success(), "{case}:\n{}{}", text(&out.stdout), text(&out.stderr));
        assert!(text(&out.stdout).contains("1 passed"), "{case}: it did not run\n{}", text(&out.stdout));
    }
}
