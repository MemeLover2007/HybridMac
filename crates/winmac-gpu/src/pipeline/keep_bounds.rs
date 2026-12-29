// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: programs that keep the converter's bounds checks where the rest does without them.
//!
//! The console gives 0 for a read past the end of a view, and drops a write there. So does D3D12. Metal does neither: from Apple family 10
//! on (M5 and later) our conversion leaves the checks out, for some 4 % of the chip's time, and then such a read takes whatever lies behind
//! the view, and such a write changes it. On M1 to M4 every program has the checks, unless "M3/M4 Experimental Shader Speedup" is on.
//!
//! Nearly no program of the title goes past an end and uses what it finds there. These do, or can ([`KNOWN`]). Players of the original WinMac
//! found most of them, one by one:
//!
//! - thirteen that draw particle effects: in one mission passes of 19 ms took 107 to 159, and then the title ended with an access violation on
//!   an address made of numbers with a point, each time (sahib453/WinMac#842);
//! - two that spread the light of the irradiance cache and read the record of "no probe", which lies behind the last one: green flashes
//!   (sahib453/WinMac#494);
//! - two next to these two, which nobody has caught at it yet: the other copy takes over the light of a record without asking whether there is
//!   one, and the other filter of that cache reads such a record and writes it. Known from reading them, after dark rooms turned bright red
//!   with the two above protected;
//! - three that choose the probes on the screen and the rays for them. Where a pixel has no material they take the record with the number for
//!   "none", which lies behind the last one, and what they find there says how the pixel counts. Two of them did so again and again on an
//!   M5 Pro in an ordinary shop, and each time a 0 lay there, by luck. The third did not run in that shop. It is nearly the same program;
//! - two that blur a makeup and take more steps than they have weights for: the whole face near black (sahib453/WinMac#419).
//!
//! Others read past an end and throw away what they find. They are not here. In that shop six programs that sort, hand on and shade what the
//! rays for this light hit took foreign numbers at 69 places. Those that sort or hand on ask for "none" after they have read. Those that shade
//! are translated without branches: every thread reads, and one whose branch it is not drops what it got. So the checks would change no
//! picture there. Nor does the chip mind: it reported no error in eight minutes with millions of such reads. The checks would cost up to 0.3 ms
//! of each frame on an M5 Pro, calculated from how much longer the programs get. Nobody has measured that, and a read so far off may take time
//! itself.
//!
//! `WINMAC_METAL_BOUNDS_FOR` changes the list: `0` or `off` for none, or 16-digit hashes, separated by commas, in the place of ours. Only these
//! programs are converted once more; the translation before that and its key stay as they are. Read once.

use std::collections::HashSet;
use std::sync::OnceLock;

const NAME: &str = "WINMAC_METAL_BOUNDS_FOR";

/// Which programs these are, by the [`mark`] of their hash. The hash itself names a file of the title, and such names stay out of this source.
const KNOWN: [u32; 22] = [
    // Particle effects: two vertex programs and eleven pixel programs.
    0xe82e_ddc3, 0x237f_3703, 0x99ff_82eb, 0x84fa_d243, 0xcc5f_0cd3, 0x8fa5_bdf4, 0xdf1d_bb5c,
    0x2906_3524, 0x9972_082b, 0x0e6f_e4a1, 0xcf8b_d98a, 0x0c50_9277, 0x4289_c8d5,
    // The irradiance cache: the spatial filter and the copy of what was shaded.
    0x42fa_1c4e, 0x093e_d945,
    // Its other filter and the other copy.
    0x60da_3bd8, 0x5200_2b94,
    // The probes on the screen: what chooses them, in two forms, and what chooses their rays.
    0xd568_ebb0, 0x01a0_ff23, 0x7e7b_3e7a,
    // A makeup's blur, across and down.
    0x9d01_7d05, 0x78ae_01d8,
];

/// 32 bits for a program: FNV-1a over the first 16 hex digits of its container's hash, in small letters.
pub(crate) fn mark(hash: &str) -> u32 {
    hash.bytes().fold(0x811c_9dc5, |sum, b| (sum ^ u32::from(b.to_ascii_lowercase())).wrapping_mul(0x0100_0193))
}

/// The marks of the programs `value` of the switch asks for.
fn parse(value: Option<&str>) -> HashSet<u32> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return KNOWN.into();
    };
    let mut set = HashSet::new();
    for hash in value.split(',').map(str::trim).filter(|h| !h.is_empty() && *h != "0" && !h.eq_ignore_ascii_case("off")) {
        if hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            set.insert(mark(hash));
        } else {
            tracing::warn!(hash, "{NAME} expects 16-digit shader hashes, 0 or off");
        }
    }
    set
}

fn any_of<'a>(set: &HashSet<u32>, hashes: impl IntoIterator<Item = &'a str>) -> bool {
    !set.is_empty() && hashes.into_iter().any(|h| set.contains(&mark(h)))
}

/// Whether a pipeline with the programs `hashes` keeps the checks: all its stages do as soon as one of them needs it.
pub(super) fn keeps<'a>(hashes: impl IntoIterator<Item = &'a str>) -> bool {
    static SET: OnceLock<HashSet<u32>> = OnceLock::new();
    let set = SET.get_or_init(|| {
        let set = parse(std::env::var(NAME).ok().as_deref());
        tracing::info!(programs = set.len(), "{NAME}: these programs keep their bounds checks, also where the others have none");
        set
    });
    any_of(set, hashes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_ones_unless_asked_otherwise() {
        for unset in [None, Some(""), Some("  ")] {
            assert_eq!(parse(unset).len(), KNOWN.len());
        }
        assert!(parse(Some("0")).is_empty() && parse(Some(" OFF ")).is_empty());
        assert_eq!(parse(Some("0123456789ABCDEF, xyz,, 8899aabbccddeeff")), HashSet::from(["0123456789abcdef", "8899aabbccddeeff"].map(mark)));
    }

    #[test]
    fn a_mark_is_fnv_1a_and_none_is_there_twice() {
        // The published test values of that function.
        assert_eq!([mark(""), mark("a"), mark("foobar")], [0x811c_9dc5, 0xe40c_292c, 0xbf9c_f968]);
        assert_eq!(mark("0123456789ABCDEF"), mark("0123456789abcdef"));
        assert_eq!(HashSet::from(KNOWN).len(), KNOWN.len());
        // Nobody sees a slip in a mark: that program would only lose its checks. Nor would anybody see that one is back which throws away what it
        // finds (see the top) and only gets slower. So whoever changes the list changes this sum, too.
        assert_eq!(KNOWN.iter().fold(0u32, |sum, m| sum.rotate_left(5) ^ m), 0xc741_508d);
    }

    #[test]
    fn one_program_is_enough_for_the_pipeline() {
        let set = parse(Some("8899aabbccddeeff"));
        assert!(any_of(&set, ["0123456789abcdef", "8899aabbccddeeff"]));
        assert!(!any_of(&set, ["0123456789abcdef"]) && !any_of(&set, []) && !any_of(&HashSet::new(), ["8899aabbccddeeff"]));
    }
}
