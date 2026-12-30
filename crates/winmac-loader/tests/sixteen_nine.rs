//! What the loader writes into a title for its own sizes, all of them 16:9, for both consoles: byte for byte what it wrote
//! before a picture could have another shape. The sums below were made then, by this file, from the same made-up title.
#![cfg(all(windows, target_arch = "x86_64"))]

mod made_up;

use made_up::*;
use winmac_loader::resolution::{patch, patch_beside_plane, patch_with_plane};

/// How the title gets its output: as a Series X with its interface's plane and without, as a Series S at a render size of the
/// title's own and at a larger one. Then for every display mode the first eight digits of the BLAKE3 of all that is changed in
/// the title, and of its settings behind the block.
const BEFORE: [(&str, [&str; 5]); 4] = [
    ("x-plane", ["abe8bf97", "f44c8bf3", "2e587b31", "489c316d", "55888434"]),
    ("x", ["d6e720ca", "47655345", "771d4dfe", "43be6073", "affca983"]),
    ("s", ["71968e00", "53ffbf2e", "ff96703c", "050c390f", "71c2e9d5"]),
    ("s-larger", ["85a43002", "b28bc7ee", "d6a0cbb6", "050c390f", "71c2e9d5"]),
];

#[test]
fn the_titles_own_sizes_are_written_as_before() {
    let cases: Vec<String> = BEFORE.iter().flat_map(|(way, _)| (0..5).map(move |mode| format!("{way} {mode}"))).collect();
    each_alone("the_titles_own_sizes_are_written_as_before", &cases, |case| {
        let (way, mode) = case.split_once(' ').unwrap();
        let mode: usize = mode.parse().unwrap();
        let (w, h) = MODES[mode];
        let (title, table, info) = (Title::new(), table(), info());
        title.put(LISTS[0], &list(&MODES));
        let base = title.base as u64;
        let said = match way {
            "x-plane" => format!("{:?}", patch_with_plane(base, &info, w, h, &table)),
            "x" => format!("{:?}", patch(base, w, h, &table)),
            _ => format!("{:?}", patch_beside_plane(base, &info, (w, h), way == "s-larger", &table)),
        };
        assert!(said.starts_with("Ok("), "{said}");
        let mut after = title.whole();
        if way == "x-plane" {
            // The address of the loader's own function, which is another one in every program: `mov rax, imm64`.
            assert_eq!(after[0x1000..0x1002], [0x48, 0xb8]);
            after[0x1002..0x100a].fill(0);
        }
        let mut settings = [0u32; 16];
        settings[OUTPUT..OUTPUT + 2].copy_from_slice(&[3840, 2160]);
        title.run(&mut settings);
        let mut sum = blake3::Hasher::new();
        sum.update(said.as_bytes());
        sum.update(&after);
        settings.iter().for_each(|word| {
            sum.update(&word.to_le_bytes());
        });
        let sum = sum.finalize().to_hex()[..8].to_owned();
        println!("SUM {way} {mode} {sum}");
        let before = BEFORE.iter().find(|(name, _)| *name == way).unwrap().1[mode];
        assert_eq!(sum, before, "{way} {w}x{h}");
    });
}
