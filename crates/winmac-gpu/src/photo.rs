//! mac: the photos of the title's photo mode.
//!
//! The title asks for one with `XAppCaptureTakeScreenshot`
//! (`winmac_hle::modules::display`). The bridge makes it out of the next
//! picture the title shows and writes it as a PNG into Pictures/HybridMac,
//! behind the title's back (tools/metal/bridge/photo.h and photo-file.h). The
//! title hears that all is well once the picture is read; what became of the
//! file is told on the screen when it is written ([`news`]).
//!
//! Nothing here runs unless the title asks for a photo.

use std::sync::atomic::{AtomicU64, Ordering};

/// Why there is no photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// Not on this backend, or the bridge is from before there were photos.
    Here,
    /// The title showed no picture.
    Picture,
    /// The folder cannot be written to.
    Allowed,
    /// The disk is full.
    Room,
    /// The graphics chip did not come to it, or the picture could not be packed.
    Broken,
}

/// What the bridge's answer to a photo says (the numbers are photo-file.h's).
/// A bridge that does not know the question leaves both at 0.
fn answer(ok: u64, value: u64) -> Result<(), No> {
    match (ok, value) {
        (1.., _) => Ok(()),
        (_, 0) => Err(No::Here),
        (_, 1) => Err(No::Picture),
        (_, 2) => Err(No::Allowed),
        (_, 3) => Err(No::Room),
        _ => Err(No::Broken),
    }
}

/// What there is to say about the last photo: 0 nothing, 1 it is saved, else 2
/// and the bridge's reason.
static NEWS: AtomicU64 = AtomicU64::new(0);

fn tell(ok: u64, value: u64) {
    NEWS.store(if ok != 0 { 1 } else { 2 + value }, Ordering::Relaxed);
}

/// Once for each photo: that its file is written, or why there is none.
pub fn news() -> Option<Result<(), No>> {
    if NEWS.load(Ordering::Relaxed) == 0 {
        return None;
    }
    match NEWS.swap(0, Ordering::Relaxed) {
        0 => None,
        1 => Some(Ok(())),
        n => Some(answer(0, n - 2)),
    }
}

/// Takes a photo and gives the name of its file. The title waits here for its
/// next picture, a second and a half at most.
#[cfg(windows)]
pub fn take() -> Result<String, No> {
    /// So long nobody needs for a file, and then the thread below ends.
    const WRITTEN_BY_THEN_MS: u64 = 30_000;
    let metal = crate::metal::on().then(crate::metal::metal).flatten().ok_or(No::Here)?;
    let mut name = [0u8; 250];
    let (ok, value) = metal.photo(0, 0, &mut name);
    if let Err(no) = answer(ok, value) {
        if no != No::Here {
            tell(ok, value);
        }
        return Err(no);
    }
    // Without this thread nothing is lost but the line on the screen.
    let _ = std::thread::Builder::new().name("winmac photo".into()).spawn(move || {
        let (ok, value) = metal.photo(1, WRITTEN_BY_THEN_MS, &mut []);
        tell(ok, value);
    });
    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    Ok(String::from_utf8_lossy(&name[..end]).into_owned())
}

#[cfg(not(windows))]
pub fn take() -> Result<String, No> {
    let _ = tell;
    Err(No::Here)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_of_the_bridge_are_told_once() {
        assert_eq!(answer(1, 0), Ok(()));
        let all = [(0, No::Here), (1, No::Picture), (2, No::Allowed), (3, No::Room), (4, No::Broken), (99, No::Broken)];
        for (value, no) in all {
            assert_eq!(answer(0, value), Err(no));
            tell(0, value);
            assert_eq!((news(), news()), (Some(Err(no)), None));
        }
        tell(1, 0);
        assert_eq!((news(), news()), (Some(Ok(())), None));
    }
}
