// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE

//! The console's order for group memory, in the few programs that have an
//! exact one.
//!
//! A compute group that is one wave of 64 lanes on the console runs in
//! lockstep there. Its code has no barrier even where a lane reads what
//! another one wrote. A Mac runs the group as two halves of 32 lanes that
//! know nothing of each other, so such a read can come too early: the grid
//! of brightness and the minima and maxima of the depth had random wrong
//! values in them.
//!
//! `winmac_shader::emit::Options::lds_order` puts group barriers where every
//! lane runs and where that gives the console's order exactly. Asked for all
//! programs (`WINMAC_HALVES_LDS_ORDER=1`) it is a part of the key of every
//! translation, and all of them are made again, though hardly any comes out
//! different. Here each compute program that shares memory in such a group
//! is made both ways, once: one that comes out different is used with the
//! order and has a key of its own, all others keep the translation they
//! have. `WINMAC_HALVES_LDS_ORDER=0` turns it off.

use std::sync::OnceLock;

use winmac_shader::emit::{HostShader, Options};
use winmac_shader::native::StageIo;
use winmac_shader::{Container, FourCC, HwStage};

type Made = (Result<HostShader, String>, bool);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| wanted(std::env::var("WINMAC_HALVES_LDS_ORDER").ok().as_deref()))
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| !v.trim().is_empty() && crate::shader_replace::off_value(v))
}

/// Whether a group of the compute program in `container` is one wave of 64
/// lanes on the console, two of 32 here, and shares memory.
fn shares(container: &[u8]) -> bool {
    let io = (|| {
        let c = Container::parse(container).ok()?;
        let part = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC))?;
        let all = winmac_shader::native_programs(part.data).ok()?;
        all.into_iter().find(|p| p.stage == HwStage::Cs).filter(|p| p.wave64).map(|p| p.io)
    })();
    matches!(io, Some(StageIo::Cs(cs)) if cs.lds_bytes() > 0 && (33..=64).contains(&cs.threads.iter().product::<u32>()))
}

/// The translation of a compute program: `plain`, made with `options` or with this run's, or the one with the order.
#[cfg(windows)]
pub(crate) fn translation(container: &[u8], options: Option<Options>, plain: Made) -> Made {
    let options = options.unwrap_or_else(crate::shader_cache::runtime_options);
    ordered(container, options, plain, |options| crate::shader_cache::host_shader_with(container, options))
}

/// The same; `make` translates it with other options, or finds that in the cache.
fn ordered(container: &[u8], options: Options, plain: Made, make: impl Fn(Options) -> Made) -> Made {
    let asked = on() && options.halves_shared_lds && !options.lds_order;
    let Ok(old) = &plain.0 else { return plain };
    if !asked || old.stage != HwStage::Cs || !shares(container) {
        return plain;
    }
    let (new, cached) = make(Options { lds_order: true, ..options });
    let cached = cached && plain.1;
    match new {
        Ok(new) if new.dxil != old.dxil => {
            tracing::debug!(program = &blake3::hash(container).to_hex()[..16], "group memory in the console's order");
            (Ok(new), cached)
        }
        _ => (plain.0, cached),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXEC: u32 = 126;

    /// `s_mov_b64 s[dst:dst+1], s[src:src+1]`.
    const fn s_mov_b64(dst: u32, src: u32) -> u32 {
        0xBE80_0400 | dst << 16 | src
    }

    /// `v_mov_b32 v<dst>, <k>`.
    const fn v_mov(dst: u32, k: u32) -> u32 {
        0x7E00_0200 | dst << 17 | (128 + k)
    }

    /// `op` on the dword of group memory at `v<addr> + offset`.
    const fn ds(op: u32, offset: u32, addr: u32, data: u32, dst: u32) -> [u32; 2] {
        [0xD800_0000 | op << 18 | offset, dst << 24 | data << 8 | addr]
    }
    const DS_WRITE: u32 = 13;
    const DS_READ: u32 = 54;

    /// Thread 0 clears a dword. Under a branch all threads but one store 1 in the next one and read the first. Then every thread
    /// reads what was stored and adds it to texel `(thread, 0)` of the 2D UAV at entry 0 of the table at user data 4. The two
    /// halves race: nothing says that the first dword is cleared, or the second one stored, when a thread of the other half reads.
    fn racing() -> Vec<u32> {
        let mut w = vec![
            0xBE86_0304, // s_mov_b32 s6, s4: the table's address
            0xBE87_0380, // s_mov_b32 s7, 0
            0xF40C_0203,
            0xFA00_0000, // s_load_dwordx8 s[8:15], s[6:7], 0
            s_mov_b64(16, EXEC),
            0x7DA4_0080, // v_cmpx_eq_u32 exec, 0, v0
            v_mov(2, 0),
        ];
        w.extend(ds(DS_WRITE, 0, 2, 2, 0)); // ds_write_b32 v2, v2
        w.extend([
            s_mov_b64(EXEC, 16),
            0x7DAA_0085, // v_cmpx_ne_u32 exec, 5, v0
            0xBF88_0006, // s_cbranch_execz over the next six words
            v_mov(6, 0),
            v_mov(7, 1),
        ]);
        w.extend(ds(DS_WRITE, 4, 6, 7, 0)); // ds_write_b32 v6, v7 offset:4
        w.extend(ds(DS_READ, 0, 6, 0, 5)); // ds_read_b32 v5, v6
        w.extend([s_mov_b64(EXEC, 16), v_mov(4, 0)]);
        w.extend(ds(DS_READ, 4, 4, 0, 1)); // ds_read_b32 v1, v4 offset:4
        w.extend([
            0xBF8C_0000, // s_waitcnt for all
            0x7E06_0300, // v_mov_b32 v3, v0
            0xF000_0000 | 0x11 << 18 | 1 << 12 | 1 << 8 | 1 << 3,
            3 | 1 << 8 | (8 >> 2) << 16, // image_atomic_add v1, v[3:4], s[8:15]
            0xBF81_0000,                 // s_endpgm
        ]);
        w
    }

    /// A console container (an `ACCC` part) of a compute program with groups of `threads` in a row, waves of 64 lanes (`wave32`: of
    /// 32) and `memory` times 512 bytes of group memory; five user SGPRs, then the group's number.
    fn container(words: &[u32], threads: u32, wave32: bool, memory: u32) -> Vec<u8> {
        let le = |w: &[u32]| w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let code = le(words);
        let packet = le(&[0, 0, 0, threads | 1 << 16, 1 | u32::from(wave32) << 20, 3, 5 << 1 | 1 << 7 | memory << 15]);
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
        out.extend(FourCC::ACCC.0);
        out.extend((part.len() as u32).to_le_bytes());
        out.extend(part);
        out
    }

    fn halves() -> Options {
        Options { narrow_waves: true, halves_shared_lds: true, ..Options::default() }
    }

    fn made(container: &[u8], options: Options) -> Made {
        (winmac_shader::emit::translate_with(container, options).map_err(|e| e.to_string()), true)
    }

    /// The one to use, and how often it was made again for that.
    fn chosen(container: &[u8], options: Options) -> (Made, usize) {
        let times = std::cell::Cell::new(0);
        let used = ordered(container, options, made(container, options), |o| {
            assert!(o.lds_order && Options { lds_order: options.lds_order, ..o } == options, "something else was changed too");
            times.set(times.get() + 1);
            made(container, o)
        });
        (used, times.get())
    }

    #[test]
    fn a_program_whose_halves_race_gets_the_order_and_no_other_does() {
        if !on() {
            println!("SKIPPED: WINMAC_HALVES_LDS_ORDER=0");
            return;
        }
        let race = container(&racing(), 64, false, 1);
        let plain = made(&race, halves()).0.expect("a translation").dxil;
        let ordered = made(&race, Options { lds_order: true, ..halves() }).0.expect("an ordered one").dxil;
        assert!(plain != ordered, "the order changes nothing in it");
        let ((used, cached), times) = chosen(&race, halves());
        assert_eq!((used.unwrap().dxil == ordered, cached, times), (true, true, 1));

        // Where all programs have the order nothing is made again, and where a race is refused there is nothing to replace.
        for other in [Options { lds_order: true, ..halves() }, Options { halves_shared_lds: false, ..halves() }] {
            assert_eq!(chosen(&race, other).1, 0);
        }
        // No group memory, a group of one half, waves of 32 lanes on the console too, a group of two waves.
        for (threads, wave32, memory) in [(64, false, 0), (32, false, 1), (64, true, 1), (128, false, 1)] {
            assert!(!shares(&container(&racing(), threads, wave32, memory)), "{threads} {wave32} {memory}");
        }
        assert!(shares(&race) && !shares(b"no container"));
    }

    #[test]
    fn one_the_order_leaves_alone_keeps_its_translation() {
        let words = [0xBF81_0000];
        let still = container(&words, 64, false, 1);
        let plain = made(&still, halves()).0.expect("a translation").dxil;
        let ((used, _), times) = chosen(&still, halves());
        assert_eq!((used.unwrap().dxil == plain, times), (true, usize::from(on())));
    }

    #[test]
    fn a_translation_that_fails_with_the_order_is_not_used() {
        let race = container(&racing(), 64, false, 1);
        let plain = made(&race, halves());
        let dxil = plain.0.as_ref().unwrap().dxil.clone();
        let (used, cached) = ordered(&race, halves(), plain, |_| (Err("no".to_owned()), false));
        assert_eq!((used.unwrap().dxil == dxil, cached), (true, !on()));
        let refused = ordered(&race, halves(), (Err("refused".to_owned()), true), |_| unreachable!());
        assert_eq!(refused.0.err().as_deref(), Some("refused"));
    }

    #[test]
    fn only_the_switch_turns_it_off() {
        for value in [None, Some("1"), Some("")] {
            assert!(wanted(value), "{value:?}");
        }
        assert!(!wanted(Some("0")) && !wanted(Some("off")));
    }
}
