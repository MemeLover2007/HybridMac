// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! What of [`super`] is on the graphics chip: the memory for the copies, and the steps as commands of a list.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::{
    ADDRESS, ADDRESS_AT, COLOUR, COLOUR_BYTES, LOOKED, MEMORY, OWN_AT, PLACE, PLACES, Place, Step, ahead, behind, colour, copied, places, read, said, share, tell,
};
use crate::descriptor::metal::{ENTRY_BYTES, Entry, make_again};
use crate::lent::Lent;
use crate::metal::given::Use;
use crate::metal::memory::pin;
use crate::metal::pages::Ours;
use crate::metal::{Handle, Stream};

const _: () = assert!(std::mem::offset_of!(Entry, gpu) as u64 == ADDRESS_AT && size_of::<u64>() as u64 == ADDRESS);

/// The memory the copies are in.
struct Copies {
    memory: Ours,
    turn: AtomicUsize,
}

impl Copies {
    fn new() -> Option<Copies> {
        let memory = Ours::new(MEMORY)?;
        for place in 0..PLACES as u64 {
            // SAFETY: inside fresh memory of ours, which nothing reads yet; a place begins at a multiple of 8 bytes, and so does its address.
            unsafe { memory.at.add((place * PLACE + OWN_AT) as usize).cast::<u64>().write(memory.gpu + place * PLACE) };
        }
        Some(Copies { memory, turn: AtomicUsize::new(0) })
    }
}

struct State {
    /// None yet, or none to be had.
    copies: Option<Option<Arc<Copies>>>,
    lent: Lent,
}

static STATE: Mutex<State> = Mutex::new(State { copies: None, lent: Lent::new() });

/// The memory for the copies, for a program whose block is named by `slot` of the heap at `heap`; none: it is left as the title does it.
/// `errors`: how many the graphics chip has had.
fn copies(errors: u64, heap: usize, slot: u32) -> Option<Arc<Copies>> {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at_once, slots)) = state.lent.stop(errors) {
        if at_once {
            tracing::warn!("after an error of the graphics chip the vignette is as the game draws it, until the next start");
        }
        make_again(&slots);
    }
    if state.lent.stopped() {
        return None;
    }
    let copies = state.copies.get_or_insert_with(|| Copies::new().map(Arc::new)).clone();
    match copies {
        Some(_) => state.lent.remember(heap, slot),
        None => said("there was no memory for it"),
    }
    copies
}

/// What has to be recorded behind the draw, once its pass has ended.
#[must_use]
pub(crate) struct Back {
    copies: Arc<Copies>,
    heap: Handle,
    slot: u32,
    /// The title's address of the block.
    block: u64,
    /// Bits of the share it was made for.
    share: u32,
    places: (Place, u64),
}

impl Back {
    /// Whether the entry has the copy that a draw with this block would be given: then the draw can go on in the same pass.
    pub(crate) fn serves(&self, heap: Handle, slot: u32, block: u64) -> bool {
        (self.heap, self.slot, self.block, self.share) == (heap, slot, block, share().to_bits())
    }

    pub(crate) fn record(self, s: &mut Stream) {
        steps(s, &self.copies, self.heap, None, &behind(self.places));
    }
}

fn steps(s: &mut Stream, copies: &Copies, heap: Handle, block: Option<(u64, crate::metal::memory::Place)>, steps: &[Step]) {
    let at = |place: Place| match place {
        Place::Table(byte) => (heap, byte),
        Place::Ours(byte) => (copies.memory.handle(), byte),
        Place::Block(byte) => block.map_or((0, 0), |(_, p)| (p.handle, p.offset + byte)),
    };
    for &step in steps {
        match step {
            Step::Barrier => s.barrier(),
            Step::Copy(from, to, bytes) => {
                s.copy(at(from), at(to), bytes);
                if let (Place::Block(byte), Some((address, p))) = (from, block) {
                    s.fix_place_for(0, 1, address + byte, bytes, p.gpu + byte, Use::From);
                }
            }
        }
    }
}

/// A copy with the other colour, for a draw that is about to be recorded.
pub(crate) struct Less {
    copies: Arc<Copies>,
    colour: [f32; 3],
    share: f32,
    /// How much of the block goes into it.
    pub(crate) bytes: u64,
}

/// What a draw needs whose block is the `len` bytes at the title's address `block`, named by `slot` of the heap at `heap`; none: it is
/// drawn as it is. `errors`: how many the graphics chip has had.
pub(crate) fn less(errors: u64, heap: usize, slot: u32, block: u64, len: u64) -> Option<Less> {
    let Some(bytes) = copied(len) else {
        said("its block is shorter than it should be");
        return None;
    };
    let mut there = [0; LOOKED];
    if !crate::host::read_into((block + COLOUR) as *const u8, &mut there) {
        said("its block could not be read");
        return None;
    }
    let ((title, amount), share) = (read(there), share());
    let less = colour(title, amount, share);
    tell(title, amount, less);
    let colour = less?;
    Some(Less { copies: copies(errors, heap, slot)?, colour, share, bytes })
}

impl Less {
    /// Records what comes ahead of the draw, outside a pass. `place`: where the block is for the GPU. For the thread that records the list:
    /// it keeps what it names for as long as it lives.
    pub(crate) fn record(self, s: &mut Stream, heap: Handle, slot: u32, block: u64, place: crate::metal::memory::Place) -> Back {
        let Less { copies, colour, share, bytes } = self;
        for handle in [copies.memory.handle(), heap] {
            pin(handle);
        }
        let places = places(slot, ENTRY_BYTES, copies.turn.fetch_add(1, Ordering::Relaxed));
        const { assert!(size_of::<[f32; 3]>() as u64 == COLOUR_BYTES) };
        // SAFETY: inside our memory, at a multiple of four bytes, in a place whose last draw is many pictures ago (`PLACES`).
        unsafe { copies.memory.at.add((places.1 + COLOUR) as usize).cast::<[f32; 3]>().write(colour) };
        steps(s, &copies, heap, Some((block, place)), &ahead(places, bytes));
        Back { copies, heap, slot, block, share: share.to_bits(), places }
    }
}
