// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! mac: what `ClearUnorderedAccessViewUint` leaves in a texture whose channels are parts of one (UNORM, SNORM).
//!
//! D3D12 copies the low bits of each integer into its channel, as many as the channel has, and converts nothing. Metal's
//! programs write floats into such a texture, so the clear has to name the part of the channel's highest number that these
//! bits stand for: 128 in 8 bits is 128 / 255. It was given as 128.0 before, and everything from 1 on came out as 1.
//!
//! Plain std, so its tests run everywhere; `crate::list::metal` clears.

#![cfg_attr(not(windows), allow(dead_code))]

/// The bits of each channel of Metal pixel format `format`, and whether they have a sign: for the normalized formats that
/// a shader can write (`crate::metal::format::shader_writable`), none for every other.
fn channels(format: u64) -> Option<([u32; 4], bool)> {
    Some(match format {
        // R8, RG8, RGBA8, BGRA8 and R16, RG16, RGBA16 as UNORM.
        10 | 30 | 70 | 80 => ([8; 4], false),
        20 | 60 | 110 => ([16; 4], false),
        // RGB10A2 as UNORM.
        90 => ([10, 10, 10, 2], false),
        // R8, RG8, RGBA8 and R16, RG16, RGBA16 as SNORM.
        12 | 32 | 72 => ([8; 4], true),
        22 | 62 | 112 => ([16; 4], true),
        _ => return None,
    })
}

/// The float whose conversion to a channel of `bits` bits gives the low ones of `value`. (With a sign, the lowest number
/// is -1 as well as the one above it: that one is written.)
fn part(value: u32, bits: u32, signed: bool) -> f32 {
    let low = value << (32 - bits);
    if signed {
        ((low as i32 >> (32 - bits)) as f32 / ((1u32 << (bits - 1)) - 1) as f32).max(-1.0)
    } else {
        (low >> (32 - bits)) as f32 / ((1u32 << bits) - 1) as f32
    }
}

/// `values`, the integers of an unordered clear of a view of Metal pixel format `format`, as the bits of the floats to
/// write; `None` for a format that is not normalized.
pub(crate) fn normalized(format: u64, values: [u32; 4]) -> Option<[u32; 4]> {
    let (bits, signed) = channels(format)?;
    Some(std::array::from_fn(|i| part(values[i], bits[i], signed).to_bits()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floats(format: u64, values: [u32; 4]) -> [f32; 4] {
        normalized(format, values).expect("a normalized format").map(f32::from_bits)
    }

    /// What Metal makes of `x` in a channel of `bits` bits.
    fn stored(x: f32, bits: u32, signed: bool) -> i64 {
        let most = if signed { (1i64 << (bits - 1)) - 1 } else { (1i64 << bits) - 1 };
        let least = if signed { -1.0 } else { 0.0 };
        (f64::from(x).clamp(least, 1.0) * most as f64).round_ties_even() as i64
    }

    #[test]
    fn eight_bits() {
        for format in [10, 30, 70, 80] {
            assert_eq!(floats(format, [0, 128, 255, 51]), [0.0, 128.0 / 255.0, 1.0, 0.2]);
            // The low bits alone count.
            assert_eq!(floats(format, [0x100, 0xffff_ff80, u32::MAX, 0x1ff]), [0.0, 128.0 / 255.0, 1.0, 1.0]);
        }
    }

    #[test]
    fn ten_bits_and_two() {
        assert_eq!(floats(90, [0, 512, 1023, 3]), [0.0, 512.0 / 1023.0, 1.0, 1.0]);
        assert_eq!(floats(90, [1024, 1025, u32::MAX, 1]), [0.0, 1.0 / 1023.0, 1.0, 1.0 / 3.0]);
    }

    #[test]
    fn sixteen_bits() {
        for format in [20, 60, 110] {
            assert_eq!(floats(format, [0, 0x8000, 0xffff, 1]), [0.0, 32768.0 / 65535.0, 1.0, 1.0 / 65535.0]);
            assert_eq!(floats(format, [0x1_0000, 0x1_ffff, 0, 0])[..2], [0.0, 1.0]);
        }
    }

    #[test]
    fn with_a_sign() {
        for format in [12, 32, 72] {
            assert_eq!(floats(format, [0, 127, 64, 0xff]), [0.0, 1.0, 64.0 / 127.0, -1.0 / 127.0]);
            // -127 and -128 are both -1, given with 8 bits or with 32.
            assert_eq!(floats(format, [0x81, 0x80, -127i32 as u32, -128i32 as u32]), [-1.0; 4]);
        }
        for format in [22, 62, 112] {
            assert_eq!(floats(format, [0, 0x7fff, 0xffff, 0x8000]), [0.0, 1.0, -1.0 / 32767.0, -1.0]);
        }
    }

    #[test]
    fn every_number_of_a_channel_comes_back() {
        for bits in [2, 8, 10, 16] {
            for k in 0..1u32 << bits {
                assert_eq!(stored(part(k, bits, false), bits, false), i64::from(k), "{k} of {bits} bits");
                let signed = i64::from(k) - if k >> (bits - 1) == 1 { 1 << bits } else { 0 };
                let least = -((1i64 << (bits - 1)) - 1);
                assert_eq!(stored(part(k, bits, true), bits, true), signed.max(least), "{k} of {bits} bits with a sign");
            }
        }
    }

    #[test]
    fn whole_numbers_and_floats_are_not_these() {
        // R8, R16, R32, RG32, RGBA16 and RGBA32 as UINT, SINT and FLOAT, RGB10A2_UINT, RG11B10_FLOAT, RGB9E5_FLOAT, depth.
        for format in [0, 13, 14, 23, 24, 25, 53, 54, 55, 91, 92, 93, 103, 104, 105, 113, 114, 115, 123, 124, 125, 250, 252, 260] {
            assert_eq!(normalized(format, [1; 4]), None, "Metal format {format}");
        }
    }
}
