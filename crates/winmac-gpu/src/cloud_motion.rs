//! mac: `WINMAC_CLOUD_MOTION=<program>:<root parameter>:<byte offset>:<byte offset>` (off unless set): clouds near the
//! camera tell the upscaler where they were.
//!
//! A title's motion picture takes the sky for endlessly far away, clouds included, so an upscaler that gathers pictures
//! over time cannot follow a cloud the camera flies past, and the noise of the cloud comes through. A title that marches
//! rays through its clouds at half the size may keep, for its own use, where each point of them was in the picture before.
//!
//! `<program>` is the program that lays such clouds over the picture: its hash as `shader translated` lines print it, or
//! how that begins. The two offsets are the places in the table of `<root parameter>` where it reads that motion (a float
//! texture: across and down in parts of the picture, then the distance) and the light the cloud lets through (at the same
//! size). Behind each dispatch of the program both are handed to the library, which keeps what the upscaler needs
//! (tools/metal/bridge/cloud-motion.h). None of the title's textures is written, and a program that is not found, or one
//! that reads something else there, changes nothing (said once).

// The callers are the Windows build's; the native build runs the tests.
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::OnceLock;

pub(crate) const NAME: &str = "WINMAC_CLOUD_MOTION";

/// The program and where its table holds the two textures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    /// How the program's logged hash begins.
    pub program: String,
    /// The root parameter of the table.
    pub slot: u8,
    /// Dwords into the table: the clouds' motion, and the light they let through.
    pub motion: u32,
    pub light: u32,
}

/// The place asked for, read once; `None` is off.
pub(crate) fn place() -> Option<&'static Place> {
    static PLACE: OnceLock<Option<Place>> = OnceLock::new();
    PLACE
        .get_or_init(|| {
            let value = std::env::var(NAME).ok().filter(|v| !v.trim().is_empty())?;
            let place = rule(&value);
            match &place {
                Some(p) => tracing::info!("{NAME}: behind program {} the clouds' motion is kept for the upscaler", p.program),
                None => tracing::warn!(value, "{NAME} takes <program's hash>:<root parameter>:<byte offset>:<byte offset>: off"),
            }
            place
        })
        .as_ref()
}

/// Four parts; at least eight digits of the hash, so that no other program begins alike; offsets on a dword.
fn rule(value: &str) -> Option<Place> {
    let mut parts = value.trim().split(':');
    let program = parts.next()?.to_ascii_lowercase();
    if !(8..=16).contains(&program.len()) || !program.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let slot = parts.next()?.parse().ok()?;
    let mut offset = || -> Option<u32> {
        let text = parts.next()?;
        let bytes = match text.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => text.parse().ok()?,
        };
        (bytes % 4 == 0).then_some(bytes / 4)
    };
    let (motion, light) = (offset()?, offset()?);
    (parts.next().is_none() && motion != light).then_some(Place { program, slot, motion, light })
}

/// Whether a texture seen in `format` can hold the clouds' motion: four numbers, and more than eight bits of each.
#[cfg(windows)]
pub(crate) fn holds_motion(format: u64) -> bool {
    use crate::metal::format::mtl::*;
    matches!(format, RGBA16_FLOAT | RGBA32_FLOAT)
}

/// The same of the light they let through: anything a shader reads as numbers from 0 to 1.
#[cfg(windows)]
pub(crate) fn holds_light(format: u64) -> bool {
    use crate::metal::format::mtl::*;
    matches!(
        format,
        R8_UNORM | R16_UNORM | R16_FLOAT | R32_FLOAT | RGBA8_UNORM | BGRA8_UNORM | RGB10A2_UNORM | RG11B10_FLOAT | RGB9E5_FLOAT | RGBA16_UNORM | RGBA16_FLOAT | RGBA32_FLOAT
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_a_hash_a_parameter_and_two_offsets() {
        let place = |program: &str, slot, motion, light| Some(Place { program: program.to_owned(), slot, motion, light });
        assert_eq!(rule("0011223344556677:1:64:0x20"), place("0011223344556677", 1, 16, 8));
        assert_eq!(rule(" 00112233:0:0:4 "), place("00112233", 0, 0, 1));
        // Too short to mean one program, not a hash, a part missing or too many, off a dword, twice the same place.
        for wrong in ["", "1", "0011223:1:64:32", "001122334455667788:1:64:32", "00112233445566zz:1:64:32", "00112233:1:64", "00112233:1:64:32:0", "00112233:1:62:32", "00112233:1:64:64", "00112233:300:64:32", "00112233:1:-4:32"] {
            assert_eq!(rule(wrong), None, "{wrong}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn only_textures_that_can_hold_them_are_taken() {
        use crate::metal::format::mtl;
        assert!(holds_motion(mtl::RGBA16_FLOAT) && holds_motion(mtl::RGBA32_FLOAT));
        assert!([mtl::INVALID, mtl::RG16_FLOAT, mtl::RGBA8_UNORM, mtl::RGBA16_UINT, mtl::DEPTH32_FLOAT].iter().all(|f| !holds_motion(*f)));
        assert!([mtl::RG11B10_FLOAT, mtl::RGB9E5_FLOAT, mtl::RGBA16_FLOAT, mtl::R8_UNORM].iter().all(|f| holds_light(*f)));
        assert!([mtl::INVALID, mtl::R32_UINT, mtl::RGBA8_UINT, mtl::DEPTH32_FLOAT].iter().all(|f| !holds_light(*f)));
    }
}
