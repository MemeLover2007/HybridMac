// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! What of [`super`] is on the graphics chip: the memory for the copies, and the steps as commands of a list.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::chip::{ENTRY_BYTES, Entry, Handle, Held, Ours, Stream, Use, make_again, pin, read_into};
use super::{
    ADDRESS, ADDRESS_AT, COLOUR, COLOUR_BYTES, ENDED, LOOKED, MEMORY, OWN_AT, PLACE, PLACES, Place, READ_AT, SEEN_AT, Step, WATCHED, ahead, behind, compare,
    copied, made, places, said, share, tell,
};
use crate::lent::{Lent, REMEMBERED};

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

    /// The next draw's turn. Half the places before it a draw is long done: was the title's block then what it was when its list was handed
    /// over? (One whose list never was has both from before.)
    fn next(&self) -> usize {
        let turn = self.turn.fetch_add(1, Ordering::Relaxed);
        if let Some(done) = turn.checked_sub(PLACES / 2) {
            let place = (done % PLACES) as u64 * PLACE;
            // SAFETY: inside our memory, which the processor and the graphics chip write and nobody frees.
            let at = |byte: u64| unsafe { self.memory.at.add((place + byte) as usize).cast::<[u8; LOOKED]>().read_volatile() };
            compare(at(READ_AT), at(SEEN_AT));
        }
        turn
    }
}

struct State {
    /// None yet, or none to be had.
    copies: Option<Option<Arc<Copies>>>,
    lent: Lent,
}

impl State {
    const fn new() -> State {
        State { copies: None, lent: Lent::new() }
    }

    /// After an error of the graphics chip the entries that may have been left with an address of ours are made again ([`Lent::stop`]).
    /// Whether it has ended. `errors`: how many the graphics chip has had.
    fn mended(&mut self, errors: u64) -> bool {
        if let Some((at_once, slots)) = self.lent.stop(errors) {
            if at_once {
                ENDED.store(true, Ordering::Relaxed);
                WATCHED.store(REMEMBERED as u32, Ordering::Relaxed);
                tracing::warn!("after an error of the graphics chip the vignette is as the game draws it, until the next start");
            }
            make_again(&slots);
        }
        self.lent.stopped()
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

/// A draw of theirs that gets no copy, because all of the vignette is wanted again: one of the lists that had one may still be on its way.
pub(crate) fn look_after(errors: u64) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    WATCHED.store(WATCHED.load(Ordering::Relaxed).saturating_sub(1), Ordering::Relaxed);
    state.mended(errors);
}

/// The memory for the copies, for a program whose block is named by `slot` of the heap at `heap`; none: it is left as the title does it.
fn copies(errors: u64, heap: usize, slot: u32) -> Option<Arc<Copies>> {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if state.mended(errors) {
        return None;
    }
    let copies = state.copies.get_or_insert_with(|| Copies::new().map(Arc::new)).clone();
    if copies.is_some() {
        state.lent.remember(heap, slot);
        WATCHED.store(REMEMBERED as u32, Ordering::Relaxed);
    } else {
        said("there was no memory for it");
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
    places: (Place, u64),
}

impl Back {
    /// Whether the entry has the copy that a draw with this block would be given: then the draw can go on in the same pass.
    pub(crate) fn serves(&self, heap: Handle, slot: u32, block: u64) -> bool {
        (self.heap, self.slot, self.block) == (heap, slot, block)
    }

    pub(crate) fn record(self, s: &mut Stream) {
        steps(s, &self.copies, self.heap, None, &behind(self.places));
    }
}

fn steps(s: &mut Stream, copies: &Copies, heap: Handle, block: Option<(u64, Held)>, steps: &[Step]) {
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

/// The colour of a copy, which a list has to put in right before it is submitted.
#[must_use]
pub(crate) struct Colour {
    copies: Arc<Copies>,
    /// Where the copy is in our memory.
    place: u64,
    /// The title's address of the block, and what it had for the colour when the draw was recorded.
    block: u64,
    there: [u8; LOOKED],
}

impl Colour {
    pub(crate) fn fill(&self) {
        let mut there = self.there;
        // (Of memory that has gone since then: what it had.)
        if !read_into((self.block + COLOUR) as *const u8, &mut there) {
            there = self.there;
        }
        tell(there, there != self.there);
        let at = |byte: u64| self.copies.memory.at.wrapping_add((self.place + byte) as usize);
        // SAFETY: inside our memory, in a place no submission that is still running has: as many draws as there are places came since its last.
        unsafe {
            at(COLOUR).cast::<[u8; COLOUR_BYTES as usize]>().write(made(there, share()));
            at(READ_AT).cast::<[u8; LOOKED]>().write(there);
        }
    }
}

/// A copy with the other colour, for a draw that is about to be recorded.
pub(crate) struct Less {
    copies: Arc<Copies>,
    there: [u8; LOOKED],
    /// How much of the block goes into it.
    pub(crate) bytes: u64,
}

/// What a draw needs whose block is the `len` bytes at the title's address `block`, named by `slot` of the heap at `heap`; none: it is
/// drawn as it is. `errors`: how many the graphics chip has had.
pub(crate) fn less(errors: u64, heap: usize, slot: u32, block: u64, len: u64) -> Option<Less> {
    let copies = copies(errors, heap, slot)?;
    let Some(bytes) = copied(len) else {
        said("its block is shorter than it should be");
        return None;
    };
    let mut there = [0; LOOKED];
    if !read_into((block + COLOUR) as *const u8, &mut there) {
        said("its block could not be read");
        return None;
    }
    Some(Less { copies, there, bytes })
}

impl Less {
    /// Records what comes ahead of the draw, outside a pass. `place`: where the block is for the GPU. For the thread that records the list:
    /// it keeps what it names for as long as it lives.
    pub(crate) fn record(self, s: &mut Stream, heap: Handle, slot: u32, block: u64, place: Held) -> (Back, Colour) {
        let Less { copies, there, bytes } = self;
        for handle in [copies.memory.handle(), heap] {
            pin(handle);
        }
        let places = places(slot, ENTRY_BYTES, copies.next());
        steps(s, &copies, heap, Some((block, place)), &ahead(places, bytes));
        let colour = Colour { copies: copies.clone(), place: places.1, block, there };
        (Back { copies, heap, slot, block, places }, colour)
    }
}

/// As at the start, for a test.
#[cfg(all(test, not(windows)))]
pub(super) fn begin_again() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = State::new();
    for flag in [&ENDED, &super::LATER] {
        flag.store(false, Ordering::Relaxed);
    }
    super::ASKS.store(super::NOBODY_LOOKED, Ordering::Relaxed);
    WATCHED.store(0, Ordering::Relaxed);
}
