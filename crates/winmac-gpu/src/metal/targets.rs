//! mac: once a minute, what the textures the GPU writes take outside the alias pool, and which of them grow. They are
//! what fills the render-target heaps, and one the title has done with goes only when its memory does and no entry of a
//! heap names it any more (`super::ended`): the line says how many wait for which, so that a player's report tells whether
//! something is left that never goes. With `WINMAC_METAL_TARGET_EVICT=count` none goes at all, and the line says that too:
//! what lies in memory that ended and is shown no more is what would have gone.
//!
//! Bytes are the title's for each texture, which is about what Metal takes for it too.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::resource::Stands;

const EVERY: Duration = Duration::from_secs(60);
/// The look the growth is counted from: a world is loaded by then.
const FIRST: u32 = 3;

/// How many and their bytes.
type Many = [u64; 2];
/// Width, height, layers or depth, console format.
type Shape = [u32; 4];

fn add(many: &mut Many, bytes: u64) {
    many[0] += 1;
    many[1] += bytes;
}

/// Let go since the start.
static GONE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn let_go(n: u64, bytes: u64) {
    GONE[0].fetch_add(n, Relaxed);
    GONE[1].fetch_add(bytes, Relaxed);
}

/// The targets at one look.
#[derive(Debug, Default, Clone, PartialEq)]
struct Look {
    all: Many,
    /// No resource of the title's of its size stands there any more; of those, how many have another texture begin in
    /// their memory, and how many a heap slot still shows.
    left: Many,
    under: Many,
    shown: Many,
    /// They lie in memory that ended; of those, how many a heap slot still shows, which alone keeps them.
    ended: Many,
    kept: Many,
    /// Placed by the title and viewed without a resource.
    placed: Many,
    shapes: BTreeMap<Shape, Many>,
}

impl Look {
    /// `under`: another texture begins in its memory. `shown`: a heap slot shows it.
    fn count(&mut self, t: &Target, stands: Stands, under: bool, shown: bool) {
        let left = stands == Stands::Nothing;
        add(&mut self.all, t.bytes);
        add(self.shapes.entry(t.shape).or_default(), t.bytes);
        for (many, is) in [
            (&mut self.left, left),
            (&mut self.under, left && under),
            (&mut self.shown, left && shown),
            (&mut self.ended, t.ended),
            (&mut self.kept, t.ended && shown),
            (&mut self.placed, stands == Stands::Placed),
        ] {
            if is {
                add(many, t.bytes);
            }
        }
    }

    /// The shapes that take more than at `first`, the most first.
    fn grown(&self, first: &Look) -> Vec<(Shape, u64, u64)> {
        let mut grown: Vec<_> = self
            .shapes
            .iter()
            .filter_map(|(&shape, &[n, bytes])| {
                let [n0, bytes0] = first.shapes.get(&shape).copied().unwrap_or_default();
                (bytes > bytes0).then(|| (shape, n.saturating_sub(n0), bytes - bytes0))
            })
            .collect();
        grown.sort_by_key(|&(shape, _, bytes)| (std::cmp::Reverse(bytes), shape));
        grown
    }

    /// `gone`: let go since the start, `None` if this run lets nothing go.
    fn line(&self, first: &Look, gone: Option<Many>) -> String {
        let say = |[n, bytes]: Many| format!("{n} ({} MiB)", bytes >> 20);
        let grown: Vec<String> = self
            .grown(first)
            .into_iter()
            .take(4)
            .map(|([w, h, d, format], n, bytes)| format!("{w}x{h}x{d} f{format} +{n} (+{} MiB)", bytes >> 20))
            .collect();
        format!(
            "metal targets: {} outside the alias pool; the title has done with {}, of these {} under another texture and {} still \
             shown by a heap slot; {} lie in memory that ended, of these {} still shown; {} were placed without a resource; {}; \
             grown since minute {FIRST}: {}",
            say(self.all),
            say(self.left),
            say(self.under),
            say(self.shown),
            say(self.ended),
            say(self.kept),
            say(self.placed),
            gone.map_or("only counted, all of them stay".to_string(), |gone| format!("let go since the start {}", say(gone))),
            if grown.is_empty() { "none".to_string() } else { grown.join(", ") },
        )
    }
}

struct Said {
    at: Instant,
    looks: u32,
    first: Look,
}
static SAID: Mutex<Option<Said>> = Mutex::new(None);

/// Every so many frames, from the pass that lets textures go: the line, if a minute is over. `goes`: this run lets some go.
#[cfg(windows)]
pub(super) fn look(frame: u64, goes: bool) {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let said = said.get_or_insert_with(|| Said { at: now, looks: 0, first: Look::default() });
    if now.duration_since(said.at) < EVERY {
        return;
    }
    said.at = now;
    said.looks += 1;
    let mut look = Look::default();
    // A list first: the table's lock is not held while the title's resources and the heaps are asked.
    let targets: Vec<(Target, Stands)> = super::texture::targets()
        .into_iter()
        .map(|t| {
            let stands = crate::resource::texture_stands_at(t.at as u64, t.shape[0], t.shape[1]);
            (t, stands)
        })
        .collect();
    let asked = targets.iter().filter(|(t, stands)| t.ended || *stands == Stands::Nothing);
    let named = crate::descriptor::metal::named_views(&asked.flat_map(|(t, _)| t.ids.iter().copied()).collect::<Vec<u64>>());
    for (t, stands) in &targets {
        let under = crate::resource::texture_begins_in(t.at, t.bytes as usize);
        look.count(t, *stands, under, t.ids.iter().any(|id| named.contains(id)));
    }
    if said.looks <= FIRST {
        said.first = look.clone();
    }
    let gone = goes.then(|| [GONE[0].load(Relaxed), GONE[1].load(Relaxed)]);
    tracing::info!(frame, "{}", look.line(&said.first, gone));
}

/// A target of the title's outside the alias pool.
pub(super) struct Target {
    pub(super) at: usize,
    pub(super) bytes: u64,
    pub(super) shape: [u32; 4],
    pub(super) ended: bool,
    /// What an entry of a heap may name it by.
    pub(super) ids: Vec<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    fn target(side: u32, layers: u32, bytes: u64, ended: bool) -> Target {
        Target { at: 0, bytes, shape: [side, side, layers, 28], ended, ids: Vec::new() }
    }

    #[test]
    fn the_line_names_the_shape_that_grew_the_most() {
        let mut first = Look::default();
        first.count(&target(1024, 1, 4 * MIB, false), Stands::Resource, true, true);
        first.count(&target(64, 6, MIB, false), Stands::Placed, true, true);
        let mut later = first.clone();
        for i in 0..3 {
            later.count(&target(1024, 1, 4 * MIB, false), Stands::Nothing, true, i == 0);
        }
        later.count(&target(256, 1, MIB, true), Stands::Nothing, false, false);
        later.count(&target(256, 1, MIB, true), Stands::Placed, false, true);
        assert_eq!(later.grown(&first), vec![([1024, 1024, 1, 28], 3, 12 * MIB), ([256, 256, 1, 28], 2, 2 * MIB)]);
        let line = later.line(&first, Some([2, 8 * MIB]));
        assert!(line.starts_with("metal targets: 7 (19 MiB) outside the alias pool; the title has done with 4 (13 MiB)"), "{line}");
        assert!(line.contains("of these 3 (12 MiB) under another texture and 1 (4 MiB) still shown by a heap slot;"), "{line}");
        assert!(line.contains("; 2 (2 MiB) lie in memory that ended, of these 1 (1 MiB) still shown; 2 (2 MiB) were placed"), "{line}");
        assert!(line.contains("without a resource; let go since the start 2 (8 MiB); grown since"), "{line}");
        assert!(line.ends_with("grown since minute 3: 1024x1024x1 f28 +3 (+12 MiB), 256x256x1 f28 +2 (+2 MiB)"), "{line}");
        let line = first.line(&first, Some([0, 0]));
        assert!(line.contains("; let go since the start 0 (0 MiB); ") && line.ends_with("grown since minute 3: none"), "{line}");
        let line = later.line(&first, None);
        assert!(line.contains("without a resource; only counted, all of them stay; grown since") && !line.contains("let go"), "{line}");
    }

    #[test]
    fn what_shrank_did_not_grow() {
        let mut first = Look::default();
        first.count(&target(512, 1, MIB, false), Stands::Resource, false, false);
        assert!(Look::default().grown(&first).is_empty());
    }
}
