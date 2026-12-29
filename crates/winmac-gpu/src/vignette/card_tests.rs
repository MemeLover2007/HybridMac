// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
//! What [`super::card`] has of the layer, for its tests on a Mac: a graphics chip that does the commands of a list on this process's memory,
//! where a buffer is the address it begins at. And the tests.

use std::cell::RefCell;

pub(super) type Handle = u64;
pub(super) const ENTRY_BYTES: u64 = size_of::<Entry>() as u64;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) gpu: u64,
    view: u64,
    metadata: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Use {
    From,
}

/// Where the title's bytes are for the GPU.
#[derive(Clone, Copy)]
pub(super) struct Held {
    pub(super) handle: Handle,
    pub(super) offset: u64,
    pub(super) gpu: u64,
}

pub(super) struct Ours {
    pub(super) at: *mut u8,
    pub(super) gpu: u64,
}

// SAFETY: memory that is never freed, written by one test at a time.
unsafe impl Send for Ours {}
// SAFETY: as above.
unsafe impl Sync for Ours {}

impl Ours {
    pub(super) fn new(bytes: usize) -> Option<Ours> {
        let at = Vec::leak(vec![0u64; bytes / 8]).as_mut_ptr().cast::<u8>();
        Some(Ours { at, gpu: at as u64 })
    }

    pub(super) fn handle(&self) -> Handle {
        self.gpu
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Barrier,
    /// From, to, bytes; and what a submission is told of the title's memory it reads: its address, the bytes, and the GPU's address.
    Copy((Handle, u64), (Handle, u64), u64, Option<(u64, u64, u64)>),
}

#[derive(Default)]
pub(super) struct Stream {
    commands: Vec<Command>,
}

impl Stream {
    pub(super) fn barrier(&mut self) {
        self.commands.push(Command::Barrier);
    }

    pub(super) fn copy(&mut self, from: (Handle, u64), to: (Handle, u64), bytes: u64) {
        self.commands.push(Command::Copy(from, to, bytes, None));
    }

    pub(super) fn fix_place_for(&mut self, handle: usize, offset: usize, va: u64, len: u64, gpu: u64, what: Use) {
        assert_eq!((handle, offset, what), (0, 1, Use::From), "it is where the copy comes from");
        match self.commands.last_mut() {
            Some(Command::Copy(.., said)) => *said = Some((va, len, gpu)),
            other => panic!("{other:?} is no copy"),
        }
    }
}

/// Below this there is no memory.
const NOTHING: u64 = 1 << 16;

pub(super) fn read_into(src: *const u8, dst: &mut [u8]) -> bool {
    let there = src as u64 >= NOTHING;
    if there {
        // SAFETY: the tests give no other address than those of their memory.
        unsafe { src.copy_to_nonoverlapping(dst.as_mut_ptr(), dst.len()) };
    }
    there
}

thread_local! {
    static PINNED: RefCell<Vec<Handle>> = const { RefCell::new(Vec::new()) };
    static MADE_AGAIN: RefCell<Vec<Vec<(usize, u32)>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn pin(handle: Handle) {
    PINNED.with_borrow_mut(|p| p.push(handle));
}

pub(super) fn make_again(slots: &[(usize, u32)]) {
    MADE_AGAIN.with_borrow_mut(|m| m.push(slots.to_vec()));
}

mod tests {
    use super::super::card::{Back, Colour, begin_again, less, look_after};
    use super::super::*;
    use super::*;
    use crate::lent::REMEMBERED;

    const SLOT: u32 = 5;
    const HEAP: usize = 0x4000;
    /// The title's blocks are longer than what is copied.
    const LONG: u64 = COPIED + 256;

    /// The title: a block of constants, and a table whose entry [`SLOT`] names it.
    struct Title {
        /// (The block begins one page into its buffer.)
        memory: Vec<u32>,
        table: Vec<Entry>,
    }

    const INTO: u64 = 4096;

    impl Title {
        fn new() -> Title {
            let memory = vec![0; ((INTO + LONG) / 4) as usize];
            let block = memory.as_ptr() as u64 + INTO;
            let mut table = vec![Entry { gpu: 1, view: 2, metadata: 3 }; 9];
            table[SLOT as usize] = Entry { gpu: block, view: 7, metadata: LONG };
            Title { memory, table }
        }

        fn block(&self) -> u64 {
            self.memory.as_ptr() as u64 + INTO
        }

        fn held(&self) -> Held {
            Held { handle: self.memory.as_ptr() as u64, offset: INTO, gpu: 0x7000_0000 }
        }

        fn heap(&self) -> Handle {
            self.table.as_ptr() as u64
        }

        /// Writes the whole block: a number everywhere, but this colour and amount.
        fn write(&mut self, number: u32, colour: [f32; 3], amount: f32) {
            self.memory.fill(number);
            for (i, x) in [colour[0], colour[1], colour[2], amount].into_iter().enumerate() {
                self.memory[((INTO + COLOUR) / 4) as usize + i] = x.to_bits();
            }
        }

        fn draws(&self) -> (Stream, Back, Colour) {
            let mut s = Stream::default();
            let less = less(0, HEAP, SLOT, self.block(), LONG).expect("a copy");
            let (back, colour) = less.record(&mut s, self.heap(), SLOT, self.block(), self.held());
            (s, back, colour)
        }

        /// What the title's program finds behind the entry of its table.
        fn found(&self) -> (Vec<u32>, [f32; 3], f32) {
            let at = self.table[SLOT as usize].gpu as *const u32;
            let words: Vec<u32> = (0..NEEDED as usize / 4).map(|i| unsafe { at.add(i).read() }).collect();
            let (colour, amount) = read(std::array::from_fn(|b| words[COLOUR as usize / 4 + b / 4].to_le_bytes()[b % 4]));
            (words, colour, amount)
        }
    }

    /// The GPU does what was recorded.
    fn runs(s: &Stream) {
        for &command in &s.commands {
            if let Command::Copy(from, to, bytes, said) = command {
                if let Some((va, len, gpu)) = said {
                    assert_eq!((va, len, gpu - 0x7000_0000), (from.0 + from.1, bytes, from.1 - INTO), "a submission finds the title's bytes by this");
                }
                // SAFETY: the memory of the test's title, or ours.
                unsafe { ((from.0 + from.1) as *const u8).copy_to_nonoverlapping((to.0 + to.1) as *mut u8, bytes as usize) };
            }
        }
    }

    fn back_again(back: Back) -> Stream {
        let mut s = Stream::default();
        back.record(&mut s);
        s
    }

    /// The title may write its constants until the list is handed over. What the draw finds is what was there then.
    #[test]
    fn a_draw_finds_the_block_as_it_is_when_the_list_is_handed_over_and_only_the_colour_is_another() {
        let _alone = alone();
        begin_again();
        ask(Some(0.5));
        let mut title = Title::new();
        title.write(1, [1.0, 0.0, 0.0], 0.0);
        let table = title.table.clone();
        let (s, back, colour) = title.draws();
        assert_eq!(PINNED.with_borrow_mut(std::mem::take).len(), 2, "our memory and the title's table stay as long as the list");
        assert_eq!(s.commands.iter().filter(|c| matches!(c, Command::Copy(.., Some(_)))).count(), 3, "each part of the title's block is named");
        title.write(9, [0.2; 3], 0.6);
        colour.fill();
        runs(&s);
        let (words, seen, amount) = title.found();
        assert_eq!((seen, amount), ([0.6; 3], 0.6));
        let colour_at = COLOUR as usize / 4;
        assert!(words.iter().enumerate().all(|(i, &w)| w == 9 || (colour_at..colour_at + 4).contains(&i)), "the rest is the title's");
        assert!(title.table.iter().zip(&table).enumerate().all(|(i, (a, b))| a == b || i == SLOT as usize), "no other entry is another");
        assert_eq!((title.table[SLOT as usize].view, title.table[SLOT as usize].metadata), (7, LONG), "and of this one only the address");
        runs(&back_again(back));
        assert_eq!(title.table, table, "whatever looks next finds the title's");
        ask(None);
    }

    /// Between recording and handing over, the slider may go back to all of it, or the title may take a colour of its own.
    #[test]
    fn a_copy_has_the_titles_colour_where_nothing_is_to_change() {
        let _alone = alone();
        begin_again();
        let mut title = Title::new();
        for (share, colour_now, amount) in [(1.0, [0.0; 3], 1.0), (0.0, [1.0, 0.0, 0.0], 1.0), (0.0, [0.1, f32::NAN, 0.3], 1.0), (0.0, [0.1, 0.2, 0.3], 0.0)] {
            ask(Some(0.0));
            title.write(3, [0.0; 3], 1.0);
            let (s, back, colour) = title.draws();
            ask(Some(share));
            title.write(4, colour_now, amount);
            colour.fill();
            runs(&s);
            let bits = |c: [f32; 3]| c.map(f32::to_bits);
            assert_eq!(bits(title.found().1), bits(colour_now), "{share} {colour_now:?} {amount}");
            runs(&back_again(back));
        }
        ask(None);
    }

    /// As many lists may be on their way as there are places, less one, and each draw finds its own colour.
    #[test]
    fn no_draw_finds_the_colour_of_another_that_is_still_on_its_way() {
        let _alone = alone();
        begin_again();
        ask(Some(0.0));
        let mut on_their_way = std::collections::VecDeque::new();
        for turn in 0..3 * PLACES as u32 {
            // (Each has a share of its own, so that its colour shows whose it is.)
            let share = f64::from(turn % 1000) / 1000.0;
            let mut title = Box::new(Title::new());
            title.write(turn, [0.0; 3], 1.0);
            ask(Some(share));
            let (s, back, colour) = title.draws();
            colour.fill();
            on_their_way.push_back((title, s, back, share as f32, turn));
            if on_their_way.len() == PLACES {
                let (title, s, back, share, turn) = on_their_way.pop_front().unwrap();
                runs(&s);
                let (words, colour, _) = title.found();
                assert_eq!((words[0], colour), (turn, [1.0 - share; 3]));
                runs(&back_again(back));
                assert_eq!(title.table[SLOT as usize].gpu, title.block());
            }
        }
        ask(None);
    }

    /// What was read ahead of the list is only right if the title does not write any more. Whether it does shows once the draw is done.
    #[test]
    fn what_the_title_writes_after_its_list_was_handed_over_is_noticed() {
        let _alone = alone();
        for writes_later in [false, true] {
            begin_again();
            ask(Some(0.5));
            let mut title = Title::new();
            for turn in 0..PLACES + 5 {
                let now = turn as f32 / 1000.0;
                title.write(1, [now; 3], 1.0);
                let (s, back, colour) = title.draws();
                assert!(!LATER.load(Ordering::Relaxed) || writes_later && turn >= PLACES / 2, "{turn}: at the earliest when the first is long done");
                colour.fill();
                if writes_later {
                    title.write(1, [now; 3], 0.5);
                }
                runs(&s);
                runs(&back_again(back));
            }
            assert_eq!(LATER.load(Ordering::Relaxed), writes_later);
        }
        begin_again();
        ask(None);
    }

    /// A list may be recorded and never handed over. The draw of its place before that one says nothing about it.
    #[test]
    fn a_list_that_is_never_handed_over_is_no_later_write() {
        let _alone = alone();
        begin_again();
        ask(Some(0.5));
        let mut title = Title::new();
        for turn in 0..4 * PLACES {
            title.write(1, [turn as f32 / 1000.0; 3], 1.0);
            let (s, back, colour) = title.draws();
            if turn % 3 != 0 {
                colour.fill();
                runs(&s);
                runs(&back_again(back));
            }
        }
        assert!(!LATER.load(Ordering::Relaxed));
        ask(None);
    }

    /// Else nobody could tell a slider that does nothing from a place where the title has no vignette.
    #[test]
    fn whether_the_title_has_one_here_is_known_from_what_was_handed_over() {
        let _alone = alone();
        begin_again();
        ask(Some(0.0));
        let mut title = Title::new();
        assert!(!none_here(), "nobody has looked yet");
        for (amount, none) in [(0.0, true), (0.4, false), (-0.0, true), (f32::NAN, false)] {
            title.write(1, [0.0; 3], 1.0 - amount);
            let (_, _, colour) = title.draws();
            title.write(1, [0.0; 3], amount);
            colour.fill();
            assert_eq!(none_here(), none, "{amount}");
        }
        begin_again();
        ask(None);
    }

    #[test]
    fn a_draw_goes_on_in_the_pass_only_with_the_same_block() {
        let _alone = alone();
        begin_again();
        ask(Some(0.3));
        let title = Title::new();
        let (_, back, _) = title.draws();
        let (heap, block) = (title.heap(), title.block());
        assert!(back.serves(heap, SLOT, block));
        for (heap, slot, block) in [(heap + 1, SLOT, block), (heap, SLOT + 1, block), (heap, SLOT, block + 256)] {
            assert!(!back.serves(heap, slot, block));
        }
        ask(None);
    }

    #[test]
    fn what_is_no_block_of_theirs_is_drawn_as_it_is() {
        let _alone = alone();
        begin_again();
        ask(Some(0.0));
        let title = Title::new();
        assert!(less(0, HEAP, SLOT, title.block(), NEEDED - 1).is_none(), "too short");
        assert!(less(0, HEAP, SLOT, 4096, LONG).is_none(), "no memory there");
        assert_eq!(less(0, HEAP, SLOT, title.block(), NEEDED).map(|l| l.bytes), Some(NEEDED));
        ask(None);
    }

    /// The entries that may have been left with our address are made again at once, and once more when the lists that were on their way are
    /// through. Also if the slider has gone back to all of it since.
    #[test]
    fn after_an_error_the_entries_are_made_again_twice_whatever_the_slider_does() {
        let _alone = alone();
        for back_to_all in [false, true] {
            begin_again();
            MADE_AGAIN.take();
            ask(Some(0.4));
            let title = Title::new();
            assert!(!ended() && less(3, HEAP, SLOT, title.block(), LONG).is_some(), "errors from before do not count");
            assert!(less(3, HEAP, SLOT + 1, title.block(), LONG).is_some());
            if back_to_all {
                ask(Some(1.0));
            }
            let mut asks = 0;
            let mut draw = |errors: u64| {
                asks += 1;
                if !whole() {
                    assert!(less(errors, HEAP, SLOT + 2, title.block(), LONG).is_none(), "none gets a copy any more");
                } else if wanted() {
                    look_after(errors);
                }
            };
            draw(4);
            let slots = vec![(HEAP, SLOT), (HEAP, SLOT + 1)];
            assert_eq!(MADE_AGAIN.with_borrow(Vec::clone), [slots.clone()], "at once");
            assert!(ended());
            (1..REMEMBERED).for_each(|_| draw(4));
            assert_eq!(MADE_AGAIN.with_borrow(Vec::len), 1);
            draw(4);
            assert_eq!(MADE_AGAIN.with_borrow(Vec::clone), [slots.clone(), slots], "once more");
            (0..1000).for_each(|_| draw(9));
            assert_eq!((MADE_AGAIN.with_borrow(Vec::len), asks), (2, 1001 + REMEMBERED), "and that was it");
            assert_eq!(wanted(), !back_to_all);
        }
        begin_again();
        ask(None);
    }

    /// With all of the vignette no draw is looked at, but for a while after one that had less of it.
    #[test]
    fn with_all_of_it_a_draw_is_only_looked_at_while_lists_from_before_are_on_their_way() {
        let _alone = alone();
        begin_again();
        ask(Some(1.0));
        assert!(!wanted());
        ask(Some(0.4));
        assert!(wanted());
        let title = Title::new();
        drop(title.draws());
        ask(Some(1.0));
        for draw in 0..REMEMBERED {
            assert!(wanted(), "{draw}");
            look_after(0);
        }
        assert!(!wanted());
        look_after(0);
        assert!(!wanted());
        ask(None);
    }
}
