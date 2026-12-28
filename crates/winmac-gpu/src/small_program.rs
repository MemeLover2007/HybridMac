// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! Small console programs of our own, translated and made into a pipeline the way the title's are. What becomes of one says
//! what the GPU, its compiler and macOS can do, with nothing of the title's at stake (`crate::hair_atomic`,
//! `crate::atomic_layers`).

#![cfg_attr(not(windows), allow(dead_code))]

/// `s_endpgm`.
pub(crate) const END: u32 = 0xBF81_0000;

/// Loads the UAV at entry 0 of the table ([`container`]) into `s[8:15]`.
pub(crate) const LOAD_UAV: [u32; 4] = [
    0xBE86_0304, // s_mov_b32 s6, s4: the table's address
    0xBE87_0380, // s_mov_b32 s7, 0
    0xF40C_0203,
    0xFA00_0000, // s_load_dwordx8 s[8:15], s[6:7], 0
];

/// The console's numbers for `image_atomic_umax` and `image_atomic_or`.
pub(crate) const UMAX: u32 = 0x17;
pub(crate) const OR: u32 = 0x19;

/// `image_atomic_<op> v[1..], v[3:4], s[8:15]` on a 2D texture; `glc`: what was there goes back to `v[1..]`.
pub(crate) fn image_atomic(op: u32, dmask: u32, glc: bool) -> [u32; 2] {
    [0xF000_0000 | op << 18 | u32::from(glc) << 13 | 1 << 12 | dmask << 8 | 1 << 3, 3 | 1 << 8 | (8 >> 2) << 16]
}

/// `image_atomic_<op> v[1..], v[2:4], s[8:15]` on a volume.
pub(crate) fn volume_atomic(op: u32, dmask: u32) -> [u32; 2] {
    [0xF000_0000 | op << 18 | 1 << 12 | dmask << 8 | 2 << 3, 2 | 1 << 8 | (8 >> 2) << 16]
}

/// A console container (an `ACCC` part) of `words`, a wave32 compute program: 32 threads a group, their number in v0, and a UAV
/// at entry 0 of the table at user data 4 (root parameter 0), whose address is in s4.
pub(crate) fn container(words: &[u32]) -> Vec<u8> {
    let le = |w: &[u32]| w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let code = le(words);
    // Wave32, 32 x 1 x 1 threads, 16 VGPRs; five user SGPRs, then the group id in x (RSRC2 bit 7).
    let packet = le(&[0, 0, 0, 32 | 1 << 16, 1 | (1 << 4) << 16, 1, 5 << 1 | 1 << 7]);
    let mut uav = [0u8; 32];
    uav[0] = 0x41;
    uav[4..6].copy_from_slice(&[3, 3]);
    uav[16] = 4;
    uav[20..23].copy_from_slice(&[8, 4, 0]);
    uav[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut hash = [0u8; 32];
    hash[0] = 0x43;
    let mut meta = le(&[0x403, 0, words.len() as u32, 0, 0]);
    meta.extend_from_slice(&[0x40, 4, 1, 0]);
    meta.extend_from_slice(&uav);
    meta.extend_from_slice(&hash);
    let len = meta.len() as u32 - 0x14;
    meta[4..8].copy_from_slice(&len.to_le_bytes());
    let blobs: [(u32, &[u8]); 4] = [(0, &packet), (1, &[0; 0x14]), (6, &code), (7, &meta)];
    let mut part = vec![0u8; 0x10 + 16 * blobs.len()];
    for (i, (kind, blob)) in blobs.iter().enumerate() {
        let at = part.len().next_multiple_of(16);
        part.resize(at, 0);
        part[0x10 + 16 * i..][..16].copy_from_slice(&le(&[*kind, at as u32, blob.len() as u32, 0]));
        part.extend_from_slice(blob);
    }
    let header = le(&[u32::from_le_bytes(*b"FSPX"), 1, 4, part.len() as u32]);
    part[..16].copy_from_slice(&header);
    let mut out = b"DXBC".to_vec();
    out.extend([0; 16]);
    out.extend(le(&[1, 0x20 + 4 + 8 + part.len() as u32, 1, 0x24]));
    out.extend(winmac_shader::FourCC::ACCC.0);
    out.extend((part.len() as u32).to_le_bytes());
    out.extend(part);
    out
}

/// The pipeline of `container`'s program translated by `options`, or why there is none: a GPU or a macOS that lacks one of its
/// instructions says so here. Its root arguments are [`arguments`].
#[cfg(windows)]
pub(crate) fn pipeline(container: &[u8], options: winmac_shader::emit::Options) -> Result<crate::metal::ComputePipeline, String> {
    use winmac_shader::emit::root::{Visibility, with_root_signature};
    let m = crate::metal::metal().ok_or("no Metal backend")?;
    let host = winmac_shader::emit::translate_with(container, options).map_err(|e| format!("no translation of a small program: {e}"))?;
    if host.view_marks {
        return Err("a small program has locks all the same".into());
    }
    let root = crate::pipeline::layout::layout(&[(&host, Visibility::All)], true, true).root;
    if !table_alone(&host) || root.params.len() != 1 {
        return Err(format!("a small program takes more than its table: {:?}, {:?}", host.user_data, root.params));
    }
    let program = with_root_signature(&host.dxil, &root.for_stage(Visibility::All).serialize())
        .map_err(|e| format!("a small program takes no root signature: {e}"))?;
    m.compute_pipeline(&program).map_err(|e| format!("no pipeline of a small program: {e}"))
}

/// The user data word of the table's address ([`container`]), which a list gives as the way from the heap's start in the
/// title's bytes (`crate::list::metal`): 32 a slot.
const TABLE: u32 = 4;
const SLOT: u32 = 32;

/// Whether the program takes its table and nothing else.
pub(crate) fn table_alone(host: &winmac_shader::emit::HostShader) -> bool {
    host.user_data.iter().map(|u| u.index).eq([TABLE])
}

/// The root arguments of a small program whose table starts at slot `slot` of the heap of views: its user data, in whole fours.
pub(crate) fn arguments(slot: u32) -> Vec<u8> {
    let mut words = [0; (TABLE as usize + 1).next_multiple_of(4)];
    words[TABLE as usize] = slot * SLOT;
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}
