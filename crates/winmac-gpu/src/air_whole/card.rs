// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! What of [`super`] is on the graphics chip: the copy, and its steps as commands of a list.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::{MEMORY, NAME, NAME_AT, Of, Place, Shown, State, Step, ahead, behind, names};
use crate::descriptor::metal::{ENTRY_BYTES, Entry, make_again};
use crate::metal::bridge::TextureArgs;
use crate::metal::memory::{bury, pin};
use crate::metal::pages::Ours;
use crate::metal::{Handle, Stream};

const _: () = assert!(std::mem::offset_of!(Entry, view) as u64 == NAME_AT && size_of::<u64>() as u64 == NAME);

/// The copy, and the memory with its name and the names kept meanwhile.
pub(crate) struct Whole {
    size: [u32; 2],
    texture: Handle,
    memory: Ours,
    turn: AtomicUsize,
}

impl Whole {
    fn new((format, size): Of) -> Option<Whole> {
        let m = crate::metal::metal()?;
        let memory = Ours::new(MEMORY)?;
        let made = m.texture(TextureArgs {
            kind: crate::metal::texture::kind::TWO,
            format,
            width: u64::from(size[0]),
            height: u64::from(size[1]),
            depth: 1,
            layers: 1,
            levels: 1,
            samples: 1,
            // Read by programs, in memory of the graphics chip's own.
            usage: 1,
            storage: 2,
            ..Default::default()
        })?;
        // SAFETY: the first bytes of fresh memory of ours, which nothing reads yet.
        unsafe { memory.at.cast::<u64>().write(made.resource_id) };
        Some(Whole { size, texture: made.handle, memory, turn: AtomicUsize::new(0) })
    }

    /// Records what comes ahead of a program whose table is in `heap` and names the filtered picture in `slot`. For the thread that records
    /// the list: it keeps what it names for as long as it lives.
    pub(crate) fn record(self: Arc<Self>, s: &mut Stream, picture: Handle, heap: Handle, slot: u32) -> Back {
        for handle in [self.texture, self.memory.handle(), heap] {
            pin(handle);
        }
        let names = names(slot, ENTRY_BYTES, self.turn.fetch_add(1, Ordering::Relaxed));
        self.steps(s, picture, heap, &ahead(names));
        Back { whole: self, picture, heap, names }
    }

    fn steps(&self, s: &mut Stream, picture: Handle, heap: Handle, steps: &[Step]) {
        let at = |place: Place| match place {
            Place::Table(byte) => (heap, byte),
            Place::Ours(byte) => (self.memory.handle(), byte),
        };
        for &step in steps {
            match step {
                Step::Barrier => s.barrier(),
                Step::Picture => s.copy_texture((picture, 0, 0), [0; 3], [self.size[0], self.size[1], 1], (self.texture, 0, 0), [0; 3]),
                Step::Name(from, to) => s.copy(at(from), at(to), NAME),
            }
        }
    }
}

impl Drop for Whole {
    /// Released once no list names it, as [`Ours`] is.
    fn drop(&mut self) {
        bury(self.texture);
    }
}

/// What has to be recorded right behind the program.
#[must_use]
pub(crate) struct Back {
    whole: Arc<Whole>,
    picture: Handle,
    heap: Handle,
    names: (Place, Place),
}

impl Back {
    pub(crate) fn record(self, s: &mut Stream) {
        self.whole.steps(s, self.picture, self.heap, &behind(self.names));
    }
}

static STATE: Mutex<State<Whole>> = Mutex::new(State::new());

/// The copy for a program that finds `picture` and `halves` in its table, the filtered one in slot `slot` of the heap at `heap`; none: it
/// runs as the title has it. `errors`: how many the graphics chip has had.
pub(crate) fn whole(errors: u64, picture: Shown, halves: [Shown; 2], heap: usize, slot: u32) -> Option<Arc<Whole>> {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let first = state.stopped.is_none();
    if let Some(slots) = state.stop(errors) {
        if first {
            tracing::warn!("after an error of the graphics chip haze is drawn as the game draws it, until the next start");
        }
        make_again(&slots);
    }
    if state.stopped.is_some() {
        return None;
    }
    let whole = state.whole(picture, halves, Whole::new)?;
    state.remember(heap, slot);
    Some(whole)
}
