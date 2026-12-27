//! The shader containers a title passed and has not drawn with yet, in one file
//! (`WINMAC_SPILL_SHADERS=1`). The title passes tens of thousands of containers in its first
//! seconds and draws with a few thousand. Whoever starts the title keeps the file for the next
//! run, which then compares instead of writing: only new containers are added at its end.
//!
//! Two files: `programs.bin` holds the containers, `programs.idx` one entry for each. A container
//! is written before its entry, so whatever a run leaves behind when it ends in the middle of a
//! write is not in the index, and the next container goes over it.
//!
//! Nothing here is taken on trust. A container leaves memory only after the file gave back the
//! same bytes or took them without an error, and it comes back only if its BLAKE3 is right. A file
//! that is damaged, full or not there costs memory, never a shader.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Seek};
use std::path::Path;
use std::sync::Mutex;

pub(super) type Hash = [u8; 32];

const DATA: &[u8; 8] = b"WMPROGD1";
const INDEX: &[u8; 8] = b"WMPROGX1";
/// Both files begin with their name, 16 bytes that say they belong together, and in the index how
/// much of the file the last run asked for.
const HEAD: usize = 32;
const USED_AT: u64 = 24;
/// BLAKE3 of the container, where it begins, its length, a check of these three.
const ENTRY: usize = 48;

/// How large the file may get, and from what size on it starts over if most of it is not asked for
/// any more. All containers of the title are about 700 MB: after an update of the title that
/// changes every one of them both sets fit, and the run after that keeps only the new one.
#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub(super) most: u64,
    pub(super) tidy: u64,
}

pub(super) const LIMITS: Limits = Limits {
    most: 3 << 29,
    tidy: 1 << 30,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kept {
    /// It was in the file already, every byte the same.
    There,
    Written,
    /// It has to stay in memory.
    No,
}

pub(super) struct Store {
    data: File,
    index: File,
    limits: Limits,
    state: Mutex<State>,
}

struct State {
    id: [u8; 16],
    at: HashMap<Hash, (u64, u32)>,
    /// Where the next container goes, and the next entry.
    end: u64,
    entries: u64,
    /// Bytes this run asked for or added.
    used: u64,
    /// Nothing more is written after an error, or once the file is full.
    closed: bool,
    /// The kinds of trouble the log has named.
    said: Vec<&'static str>,
}

#[cfg(windows)]
fn read_some(file: &File, into: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, into, at)
}
#[cfg(windows)]
fn write_some(file: &File, bytes: &[u8], at: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_write(file, bytes, at)
}
#[cfg(unix)]
fn read_some(file: &File, into: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, into, at)
}
#[cfg(unix)]
fn write_some(file: &File, bytes: &[u8], at: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::write_at(file, bytes, at)
}

fn read_at(file: &File, mut into: &mut [u8], mut at: u64) -> io::Result<()> {
    while !into.is_empty() {
        match read_some(file, into, at) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                into = &mut into[n..];
                at += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn write_at(file: &File, mut bytes: &[u8], mut at: u64) -> io::Result<()> {
    while !bytes.is_empty() {
        match write_some(file, bytes, at) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                bytes = &bytes[n..];
                at += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn open_file(path: &Path) -> io::Result<File> {
    let mut how = File::options();
    how.read(true).write(true).create(true).truncate(false);
    // Another program may read it meanwhile, but not write.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut how, 1);
    how.open(path)
}

fn head(name: &[u8; 8], id: &[u8; 16], used: u64) -> [u8; HEAD] {
    let mut head = [0; HEAD];
    head[..8].copy_from_slice(name);
    head[8..24].copy_from_slice(id);
    head[24..].copy_from_slice(&used.to_le_bytes());
    head
}

fn check(id: &[u8; 16], entry: &[u8]) -> [u8; 4] {
    let mut h = blake3::Hasher::new();
    h.update(id);
    h.update(&entry[..ENTRY - 4]);
    h.finalize().as_bytes()[..4].try_into().expect("four bytes")
}

fn entry(id: &[u8; 16], full: &Hash, at: u64, len: u32) -> [u8; ENTRY] {
    let mut entry = [0; ENTRY];
    entry[..32].copy_from_slice(full);
    entry[32..40].copy_from_slice(&at.to_le_bytes());
    entry[40..44].copy_from_slice(&len.to_le_bytes());
    let sum = check(id, &entry);
    entry[44..].copy_from_slice(&sum);
    entry
}

impl Store {
    /// The store in the folder `dir`, with what earlier runs left there. What does not fit together
    /// is started over.
    pub(super) fn open(dir: &Path, limits: Limits) -> io::Result<Store> {
        let store = Store {
            data: open_file(&dir.join("programs.bin"))?,
            index: open_file(&dir.join("programs.idx"))?,
            limits,
            state: Mutex::new(State {
                id: [0; 16],
                at: HashMap::new(),
                end: HEAD as u64,
                entries: 0,
                used: 0,
                closed: false,
                said: Vec::new(),
            }),
        };
        if !store.take_over()? {
            store.start_over()?;
        }
        Ok(store)
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reads the index. `false`: there is none, it belongs to another file, or most of a large file
    /// is not asked for any more.
    fn take_over(&self) -> io::Result<bool> {
        // Not from the files' metadata, which Wine asks its mount manager for (`crate::read_file`).
        let long = |mut file: &File| file.seek(io::SeekFrom::End(0));
        let (size, long) = (long(&self.data)?, long(&self.index)?);
        if size < HEAD as u64 || long < HEAD as u64 || long > 1 << 28 {
            return Ok(false);
        }
        let (mut first, mut index) = ([0; HEAD], vec![0; long as usize]);
        read_at(&self.data, &mut first, 0)?;
        read_at(&self.index, &mut index, 0)?;
        if &first[..8] != DATA || &index[..8] != INDEX || first[8..24] != index[8..24] {
            return Ok(false);
        }
        let id: [u8; 16] = first[8..24].try_into().expect("sixteen bytes");
        let mut state = self.state();
        state.id = id;
        // The first entry that does not hold ends it: the run before ended there.
        for row in index[HEAD..].chunks_exact(ENTRY) {
            let at = u64::from_le_bytes(row[32..40].try_into().expect("eight bytes"));
            let len = u32::from_le_bytes(row[40..44].try_into().expect("four bytes"));
            let end = at.checked_add(u64::from(len));
            if row[44..] != check(&id, row) || at < HEAD as u64 || end.is_none_or(|e| e > size) {
                break;
            }
            let full: Hash = row[..32].try_into().expect("a hash");
            state.at.insert(full, (at, len));
            state.end = state.end.max(at + u64::from(len)).next_multiple_of(16);
            state.entries += 1;
        }
        let used = u64::from_le_bytes(index[USED_AT as usize..HEAD].try_into().expect("eight bytes"));
        Ok(state.end <= self.limits.tidy || used >= state.end / 3 * 2)
    }

    fn start_over(&self) -> io::Result<()> {
        let mut state = self.state();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let seed = (now.map_or(0, |t| t.as_nanos()), std::process::id());
        let id = blake3::hash(format!("{seed:?}").as_bytes());
        state.id.copy_from_slice(&id.as_bytes()[..16]);
        (state.at, state.end, state.entries) = (HashMap::new(), HEAD as u64, 0);
        // The index first: at no time does it name what is not there.
        self.index.set_len(0)?;
        self.data.set_len(0)?;
        write_at(&self.data, &head(DATA, &state.id, 0), 0)?;
        write_at(&self.index, &head(INDEX, &state.id, 0), 0)
    }

    /// Makes sure the file holds `bytes`, whose BLAKE3 is `full`.
    pub(super) fn keep(&self, full: &Hash, bytes: &[u8]) -> Kept {
        let Ok(len) = u32::try_from(bytes.len()) else { return Kept::No };
        if len == 0 {
            return Kept::No;
        }
        let there = self.state().at.get(full).copied();
        if let Some((at, long)) = there {
            let mut found = vec![0; bytes.len()];
            if long == len && read_at(&self.data, &mut found, at).is_ok() && found == bytes {
                self.state().used += u64::from(len);
                return Kept::There;
            }
            self.say("a shader container on disk is damaged, it is written again", "");
        }
        let mut state = self.state();
        if state.closed {
            return Kept::No;
        }
        let (at, end) = (state.end, state.end + u64::from(len));
        if end > self.limits.most {
            state.closed = true;
            drop(state);
            self.say("the file for shader containers is full, further ones stay in memory", "");
            return Kept::No;
        }
        let row = entry(&state.id, full, at, len);
        let row_at = HEAD as u64 + state.entries * ENTRY as u64;
        let done = write_at(&self.data, bytes, at).and_then(|()| write_at(&self.index, &row, row_at));
        if let Err(e) = done {
            state.closed = true;
            drop(state);
            self.say("shader containers cannot be written to disk, they stay in memory", &e.to_string());
            return Kept::No;
        }
        state.at.insert(*full, (at, len));
        state.end = end.next_multiple_of(16);
        state.entries += 1;
        state.used += u64::from(len);
        Kept::Written
    }

    /// The container with BLAKE3 `full`, every byte of it as it was. `None`: the file does not give
    /// it back, which the log says once. The next [`Store::keep`] writes it again.
    pub(super) fn load(&self, full: &Hash) -> Option<Vec<u8>> {
        for _ in 0..2 {
            let (at, len) = self.state().at.get(full).copied()?;
            let mut bytes = vec![0; len as usize];
            if read_at(&self.data, &mut bytes, at).is_ok() && blake3::hash(&bytes).as_bytes() == full {
                return Some(bytes);
            }
        }
        self.state().at.remove(full);
        self.say("a shader container cannot be read back from disk; what draws with it waits until the title passes it again", "");
        None
    }

    /// Whether the file still counts as holding the container. After a failed [`Store::load`] it does not.
    pub(super) fn has(&self, full: &Hash) -> bool {
        self.state().at.contains_key(full)
    }

    /// Notes how much of the file this run needed, for the decision to start over.
    pub(super) fn note_used(&self) {
        let used = self.state().used;
        let _ = write_at(&self.index, &used.to_le_bytes(), USED_AT);
    }

    /// Each kind of trouble once a run, so that a harmless one never hides the one that costs a draw.
    fn say(&self, what: &'static str, why: &str) {
        let mut state = self.state();
        if !state.said.contains(&what) {
            state.said.push(what);
            drop(state);
            tracing::warn!(why, "{what}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Limits = Limits { most: 1 << 20, tidy: 1 << 19 };

    fn program(i: u32, len: usize) -> (Hash, Vec<u8>) {
        let bytes: Vec<u8> = (0..len as u32).map(|k| (k * 31 + i * 7) as u8 ^ (i >> 3) as u8).collect();
        (*blake3::hash(&bytes).as_bytes(), bytes)
    }

    fn size(dir: &Path, name: &str) -> u64 {
        std::fs::metadata(dir.join(name)).unwrap().len()
    }

    fn change(dir: &Path, name: &str, how: impl FnOnce(&mut Vec<u8>)) {
        let mut bytes = std::fs::read(dir.join(name)).unwrap();
        how(&mut bytes);
        std::fs::write(dir.join(name), bytes).unwrap();
    }

    /// Ten programs written, then the store closed.
    fn filled(dir: &Path) -> Vec<(Hash, Vec<u8>)> {
        let all: Vec<_> = (0..10).map(|i| program(i, 1000 + i as usize)).collect();
        let store = Store::open(dir, ROOM).unwrap();
        for (full, bytes) in &all {
            assert_eq!(store.keep(full, bytes), Kept::Written);
            assert_eq!(store.load(full).as_ref(), Some(bytes));
        }
        store.note_used();
        all
    }

    #[test]
    fn the_second_run_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let all = filled(dir.path());
        let was = (size(dir.path(), "programs.bin"), size(dir.path(), "programs.idx"));
        for _ in 0..3 {
            let store = Store::open(dir.path(), ROOM).unwrap();
            for (full, bytes) in all.iter().rev() {
                assert_eq!(store.keep(full, bytes), Kept::There);
                assert_eq!(store.load(full).as_ref(), Some(bytes));
            }
            store.note_used();
        }
        assert_eq!(was, (size(dir.path(), "programs.bin"), size(dir.path(), "programs.idx")));
        // Only what is new is added.
        let store = Store::open(dir.path(), ROOM).unwrap();
        let (full, bytes) = program(77, 160);
        assert_eq!((store.keep(&full, &bytes), store.keep(&full, &bytes)), (Kept::Written, Kept::There));
        assert_eq!(size(dir.path(), "programs.idx"), was.1 + ENTRY as u64);
        assert!(size(dir.path(), "programs.bin") <= was.0 + 176);
    }

    /// A run that ends in the middle of a write leaves half a container, or half an entry.
    #[test]
    fn a_run_cut_off_while_writing_costs_only_the_last_one() {
        for cut in 1..ENTRY {
            let dir = tempfile::tempdir().unwrap();
            let all = filled(dir.path());
            change(dir.path(), "programs.idx", |b| b.truncate(b.len() - cut));
            let store = Store::open(dir.path(), ROOM).unwrap();
            for (i, (full, bytes)) in all.iter().enumerate() {
                assert_eq!(store.load(full).is_some(), i < 9);
                assert_eq!(store.keep(full, bytes), if i < 9 { Kept::There } else { Kept::Written });
                assert_eq!(store.load(full).as_ref(), Some(bytes));
            }
            drop(store);
            let store = Store::open(dir.path(), ROOM).unwrap();
            assert!(all.iter().all(|(full, bytes)| store.keep(full, bytes) == Kept::There));
        }
        // The container is there in part and has no entry: the next one goes over it.
        let dir = tempfile::tempdir().unwrap();
        let all = filled(dir.path());
        let whole = size(dir.path(), "programs.bin");
        change(dir.path(), "programs.bin", |b| b.extend([0xee; 700]));
        let store = Store::open(dir.path(), ROOM).unwrap();
        let (full, bytes) = program(50, 100);
        assert_eq!(store.keep(&full, &bytes), Kept::Written);
        assert_eq!(size(dir.path(), "programs.bin"), whole + 700);
        assert_eq!(store.load(&full), Some(bytes));
        assert!(all.iter().all(|(full, bytes)| store.load(full).as_ref() == Some(bytes)));
        // The Mac went off: the entries are on disk, the end of the containers is not.
        drop(store);
        change(dir.path(), "programs.bin", |b| b.truncate(5000));
        let store = Store::open(dir.path(), ROOM).unwrap();
        for (i, (full, bytes)) in all.iter().enumerate() {
            assert_eq!(store.keep(full, bytes), if i < 4 { Kept::There } else { Kept::Written });
            assert_eq!(store.load(full).as_ref(), Some(bytes));
        }
    }

    /// Other bytes than were written: never handed out, and written again while they are in memory.
    #[test]
    fn a_wrong_sum_is_never_handed_out() {
        let dir = tempfile::tempdir().unwrap();
        let all = filled(dir.path());
        change(dir.path(), "programs.bin", |b| [1008, 2016].iter().for_each(|at| b[HEAD + at + 5] ^= 1));
        let store = Store::open(dir.path(), ROOM).unwrap();
        assert_eq!(store.load(&all[0].0).as_ref(), Some(&all[0].1));
        assert!(store.has(&all[1].0));
        assert_eq!(store.load(&all[1].0), None);
        assert_eq!(store.load(&all[1].0), None);
        assert!(!store.has(&all[1].0));
        assert_eq!(store.keep(&all[1].0, &all[1].1), Kept::Written);
        assert_eq!(store.load(&all[1].0).as_ref(), Some(&all[1].1));
        // The log named it once, and names another kind of trouble, too.
        assert_eq!(store.state().said.len(), 1);
        assert_eq!(store.keep(&all[2].0, &all[2].1), Kept::Written);
        assert_eq!(store.state().said.len(), 2);
        drop(store);
        // The later entry counts, also for the next run.
        let store = Store::open(dir.path(), ROOM).unwrap();
        assert!(all.iter().all(|(full, bytes)| store.keep(full, bytes) == Kept::There));
        drop(store);
        // The same found while the container is still in memory.
        change(dir.path(), "programs.bin", |b| b[HEAD + 3] ^= 1);
        let store = Store::open(dir.path(), ROOM).unwrap();
        assert_eq!(store.keep(&all[0].0, &all[0].1), Kept::Written);
        assert_eq!(store.load(&all[0].0).as_ref(), Some(&all[0].1));
    }

    /// One of the two files is gone, empty, damaged, or from another store.
    #[test]
    fn files_that_do_not_belong_together_start_over() {
        let other = tempfile::tempdir().unwrap();
        filled(other.path());
        for name in ["programs.bin", "programs.idx"] {
            for how in 0..4 {
                let dir = tempfile::tempdir().unwrap();
                let all = filled(dir.path());
                match how {
                    0 => std::fs::remove_file(dir.path().join(name)).unwrap(),
                    1 => change(dir.path(), name, Vec::clear),
                    2 => change(dir.path(), name, |b| b[2] ^= 1),
                    _ => drop(std::fs::copy(other.path().join(name), dir.path().join(name)).unwrap()),
                }
                let store = Store::open(dir.path(), ROOM).unwrap();
                assert!(all.iter().all(|(full, _)| store.load(full).is_none()), "{name} {how}");
                for (full, bytes) in &all {
                    assert_eq!(store.keep(full, bytes), Kept::Written);
                    assert_eq!(store.load(full).as_ref(), Some(bytes));
                }
            }
        }
        // A folder that takes no files: the caller goes on without.
        assert!(Store::open(&other.path().join("nowhere"), ROOM).is_err());
    }

    #[test]
    fn it_stays_below_its_limit_and_drops_what_nobody_asks_for() {
        let dir = tempfile::tempdir().unwrap();
        let limits = Limits { most: 12_000, tidy: 8_000 };
        let set = |from: u32| (from..from + 6).map(|i| program(i, 1000)).collect::<Vec<_>>();
        let run = |all: &[(Hash, Vec<u8>)]| {
            let store = Store::open(dir.path(), limits).unwrap();
            let kept: Vec<Kept> = all.iter().map(|(full, bytes)| store.keep(full, bytes)).collect();
            for (kept, (full, bytes)) in kept.iter().zip(all) {
                assert_eq!(store.load(full).as_ref(), (*kept != Kept::No).then_some(bytes));
            }
            store.note_used();
            kept
        };
        let (old, new) = (set(0), set(100));
        assert_eq!(run(&old), [Kept::Written; 6]);
        assert_eq!(run(&old), [Kept::There; 6]);
        // Another version of the title: as many as fit, and the rest stays in memory.
        let mixed = run(&new);
        assert_eq!((mixed[0], mixed[5]), (Kept::Written, Kept::No));
        assert!(size(dir.path(), "programs.bin") <= limits.most);
        // Most of it was not asked for: the file starts over with the new ones.
        assert_eq!(run(&new), [Kept::Written; 6]);
        assert_eq!(run(&new), [Kept::There; 6]);
        assert!(size(dir.path(), "programs.bin") < limits.tidy);
        // A set that is large but in use never starts over.
        let large: Vec<_> = (200..210).map(|i| program(i, 1100)).collect();
        run(&large);
        run(&large);
        assert_eq!(run(&large), run(&large));
        assert_eq!(run(&large)[0], Kept::There);
    }

    #[test]
    fn an_empty_container_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), ROOM).unwrap();
        assert_eq!(store.keep(blake3::hash(b"").as_bytes(), b""), Kept::No);
        assert_eq!(store.load(blake3::hash(b"").as_bytes()), None);
    }

    /// How long one container takes, from the page cache and from the disk. For the second the file
    /// never goes through the page cache (F_NOCACHE), neither when it is written nor when it is read.
    /// `cargo test -p winmac-gpu --lib -- --ignored --nocapture time_of_one_read`
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "a measurement"]
    fn time_of_one_read() {
        use std::os::fd::AsRawFd;
        use std::time::{Duration, Instant};
        unsafe extern "C" {
            fn fcntl(fd: i32, what: i32, ...) -> i32;
        }
        const F_NOCACHE: i32 = 48;
        let say = |what: &str, mut times: Vec<Duration>| {
            times.sort();
            let us = |t: Duration| t.as_secs_f64() * 1e6;
            println!(
                "{what}: middle {:.0} us, 99 of 100 within {:.0} us, longest {:.0} us, all {:.2} s",
                us(times[times.len() / 2]),
                us(times[times.len() * 99 / 100]),
                us(times[times.len() - 1]),
                times.iter().sum::<Duration>().as_secs_f64()
            );
        };
        for cold in [false, true] {
            let place = if cold { "the disk" } else { "the page cache" };
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(dir.path(), LIMITS).unwrap();
            // SAFETY: a flag of an open file of this test.
            assert_eq!(unsafe { fcntl(store.data.as_raw_fd(), F_NOCACHE, i32::from(cold)) }, 0);
            // 6 to 48 KB of bytes that do not repeat, 27 on average.
            let make = |i: u64| {
                let mut bytes = vec![0; 6_000 + (i * 7919 % 42_000) as usize];
                blake3::Hasher::new().update(&i.to_le_bytes()).finalize_xof().fill(&mut bytes);
                (*blake3::hash(&bytes).as_bytes(), bytes)
            };
            let all: Vec<_> = (0..12_000).map(make).collect();
            let time = |what: &str, wanted: Kept| {
                let times = all.iter().map(|(full, bytes)| {
                    let t = Instant::now();
                    assert_eq!(store.keep(full, bytes), wanted);
                    t.elapsed()
                });
                say(&format!("{what}, {place}"), times.collect());
            };
            time("write", Kept::Written);
            store.data.sync_all().unwrap();
            time("compare", Kept::There);
            let times = (0..all.len()).map(|k| {
                let (full, bytes) = &all[k * 7919 % all.len()];
                let t = Instant::now();
                assert_eq!(store.load(full).as_ref(), Some(bytes));
                t.elapsed()
            });
            say(&format!("read, {place}"), times.collect());
        }
    }
}
