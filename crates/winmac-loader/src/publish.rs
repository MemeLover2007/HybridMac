//! Portable publication of derived files into a shared cache directory.
//!
//! Several copies of the runner can prepare the same title at once. Each
//! writer stages into its own file, so two of them cannot truncate each
//! other's bytes or rename a file the other already published. The final
//! rename is atomic within the directory, and the staging file is removed
//! if publication fails.
//!
//! A rename can be refused with nothing wrong: Wine does not replace a file
//! that is open, and when two writers race, the second rename can find the
//! first writer's file still open. A writer whose rename fails therefore
//! looks at the destination again, and has nothing left to do when its
//! bytes are already there.

use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_STAGING: AtomicU64 = AtomicU64::new(0);

/// Writes `bytes` to `path` unless it is already there, using a staging file
/// unique to this process and call.
pub fn write_if_changed(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if holds(path, bytes) {
        return Ok(());
    }
    publish(path, bytes)
}

/// Whether `path` can be read and holds exactly `bytes`.
fn holds(path: &Path, bytes: &[u8]) -> bool {
    std::fs::File::open(path).is_ok_and(|file| gives(file, bytes))
}

/// How much of a file is in memory while it is compared. The caller has the
/// title's whole program there twice already, and a third copy of over
/// 100 MB just to look at it is what a small Mac runs short of.
const PIECE: usize = 256 << 10;

/// Whether `file` gives exactly `bytes` and then ends, read piece by piece
/// and only as far as the two are the same.
fn gives(mut file: impl Read, mut bytes: &[u8]) -> bool {
    let mut piece = vec![0; PIECE];
    loop {
        match file.read(&mut piece) {
            Ok(0) => return bytes.is_empty(),
            Ok(n) if bytes.get(..n) == Some(&piece[..n]) => bytes = &bytes[n..],
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            _ => return false,
        }
    }
}

/// Stages `bytes` next to `path` and renames the staging file over it. A
/// refused rename still counts when `path` holds `bytes` by then, because
/// another writer has published the same bytes.
fn publish(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("image");
    let sequence = NEXT_STAGING.fetch_add(1, Ordering::Relaxed);
    let staging = path.with_file_name(format!(
        ".{name}.{}.{sequence}.tmp",
        std::process::id()
    ));
    std::fs::write(&staging, bytes)?;
    if let Err(error) = std::fs::rename(&staging, path) {
        let _ = std::fs::remove_file(&staging);
        if holds(path, bytes) {
            return Ok(());
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two publishers staging the same destination at once both succeed,
    /// and neither leaves a staging file behind.
    #[test]
    fn concurrent_publishers_do_not_share_a_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.bin");
        let bytes = b"a prepared image".to_vec();
        let (first, second) = (path.clone(), path.clone());
        let (first_bytes, second_bytes) = (bytes.clone(), bytes.clone());
        let (one, two) = (
            std::thread::spawn(move || write_if_changed(&first, &first_bytes)),
            std::thread::spawn(move || write_if_changed(&second, &second_bytes)),
        );
        one.join().unwrap().unwrap();
        two.join().unwrap().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path() != path)
            .collect();
        assert!(leftovers.is_empty(), "staging files were removed: {leftovers:?}");
    }

    /// The publisher that loses that race: the destination already holds
    /// its bytes and is open, which is when Wine refuses the rename. It
    /// still succeeds, and removes its staging file.
    #[test]
    fn a_rename_onto_an_open_file_with_the_same_bytes_is_a_publication() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.bin");
        let bytes = b"a prepared image";
        std::fs::write(&path, bytes).unwrap();
        let open = std::fs::File::open(&path).unwrap();
        publish(&path, bytes).unwrap();
        drop(open);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path() != path)
            .collect();
        assert!(
            leftovers.is_empty(),
            "staging files were removed: {leftovers:?}"
        );
    }

    /// The same as comparing the whole file at once, wherever the two differ
    /// or one ends, and also with a reader that gives a few bytes at a time.
    #[test]
    fn a_file_is_compared_in_pieces() {
        let image: Vec<u8> = (0..2 * PIECE + 77).map(|i| (i * 31 % 251) as u8).collect();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.bin");
        assert!(!holds(&path, &[]), "no file is not an empty file");
        std::fs::write(&path, &image).unwrap();
        for len in [0, 1, PIECE - 1, PIECE, PIECE + 1, 2 * PIECE, image.len() - 1] {
            assert!(!holds(&path, &image[..len]), "the file is longer than {len}");
            assert!(gives(&image[..len], &image[..len]));
            assert!(!gives(&image[..len], &image), "the file ends at {len}");
        }
        assert!(holds(&path, &image));
        for at in [0, PIECE - 1, PIECE, image.len() - 1] {
            let mut other = image.clone();
            other[at] ^= 1;
            assert!(!holds(&path, &other), "byte {at} differs");
        }

        /// Gives 1000 bytes at a time with an interruption before each, and fails after `left`.
        struct Slow<'a>(&'a [u8], usize, bool);
        impl Read for Slow<'_> {
            fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
                self.2 = !self.2;
                if self.2 {
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                if self.1 == 0 {
                    return Err(std::io::ErrorKind::Other.into());
                }
                self.1 -= 1;
                let n = into.len().min(1000);
                self.0.read(&mut into[..n])
            }
        }
        assert!(gives(Slow(&image, usize::MAX, false), &image));
        assert!(!gives(Slow(&image, 5, false), &image), "a file that cannot be read to its end");
    }

    /// Nothing is written over a file that holds the bytes already.
    #[test]
    fn what_is_there_already_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.bin");
        write_if_changed(&path, b"a prepared image").unwrap();
        let link = dir.path().join("the same file");
        std::fs::hard_link(&path, &link).unwrap();
        write_if_changed(&path, b"a prepared image").unwrap();
        std::fs::write(&link, b"seen through both").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"seen through both");
        write_if_changed(&path, b"another image").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"another image");
        assert_eq!(std::fs::read(&link).unwrap(), b"seen through both");
    }

    #[test]
    fn a_failed_publication_removes_its_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing-parent").join("image.bin");
        assert!(write_if_changed(&path, b"bytes").is_err());
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .collect();
        assert!(leftovers.is_empty(), "no staging file survives an error");
    }
}
