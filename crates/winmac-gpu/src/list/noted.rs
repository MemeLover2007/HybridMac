// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// Part of `bind`'s tests, with the title's calls of `bank.rs`: `WINMAC_M4_VIS_ALIAS=3` (`crate::metal::given`).

/// The bank's memory, each byte of which has a second address. Nobody was given that one.
struct Twice {
    /// Of each wrap: where the title sees it, its bytes, its second address.
    all: Vec<(u64, u64, u64)>,
}

/// Title memory a command was given: by which call, where, how many bytes, and whether it writes them. `pair`: through a pair of the
/// heap, which may show it at an address of its own.
struct Named {
    call: &'static str,
    at: u64,
    len: u64,
    writes: bool,
    pair: bool,
}

impl Twice {
    /// The first of the numbers the second addresses go by.
    const FIRST: u64 = 0x7000_0000_0000;

    fn of(bank: &Bank) -> Twice {
        let (records, len) = crate::resource::buffer_bytes(bank.records).expect("a buffer");
        let mut next = 0xa10_0000_0000u64;
        let wraps = (0..BLOCKS).filter(|b| b % 4 != 3).map(|b| (bank.world.title + b * BLOCK, BLOCK)).chain([(records as u64, len)]);
        let all = wraps
            .map(|(va, len)| {
                let second = next;
                next += len;
                (va, len, second)
            })
            .collect();
        let twice = Twice { all };
        twice.anew();
        twice
    }

    /// From here on nobody was given any of it.
    fn anew(&self) {
        for (id, &(va, len, second)) in (Self::FIRST..).zip(&self.all) {
            let own = crate::metal::memory::translate(va, len).expect("wrapped").gpu;
            crate::metal::given::shown_once(id);
            crate::metal::given::fresh(own, len);
            crate::metal::given::fresh(second, len);
            crate::metal::given::shown_twice(id, second, std::iter::once((own, len as usize)));
        }
    }

    /// The other address of the byte at `va`.
    fn second(&self, va: u64) -> u64 {
        self.all.iter().find(|w| (w.0..w.0 + w.1).contains(&va)).map(|w| w.2 + va - w.0).expect("the bank's")
    }

    /// Each of `named` has marks from its first byte to its last and not beside them, for reading or for writing.
    fn look(&self, when: &str, named: &[Named]) {
        use crate::metal::given::{Use, clash, mark, marked};
        for n in named {
            let (call, last) = (n.call, n.at + n.len - 1);
            let place = if n.pair { crate::metal::memory::translate_root_view(n.at) } else { crate::metal::memory::translate(n.at, n.len) };
            let gpu = place.expect("wrapped").gpu;
            let marks = [(n.at & !15) - 1, n.at, n.at + n.len / 2, last, last / 16 * 16 + 16].map(|va| marked(gpu + va - n.at));
            assert_eq!(marks, [false, true, true, true, false], "{when}, {call}: {:#x} bytes", n.len);
            // Reading through the other address matters where the command writes, writing in any case.
            mark(self.second(last), 1, Use::View);
            assert_eq!(clash(gpu + last - n.at, 1), n.writes, "{when}, {call}: its last byte is written");
            mark(self.second(n.at), 1, Use::To);
            assert!(clash(gpu, 1), "{when}, {call}: its first byte is given");
        }
    }
}

/// A program that reads nothing, for a stage of a pipeline.
fn plain(kind: &'static str) -> Arc<Shader> {
    Shader::for_test(kind, Translated { host: bare(), packed: None, used: Vec::new(), format: false })
}

/// A pipeline that draws with input slots 0 and 2, or a mesh one, or one of the converter's geometry emulation.
fn drawing(handle: u64, mesh: bool, geometry: bool, finds_memory: bool) -> This {
    let first = if mesh { (plain("mesh"), Visibility::Mesh) } else { (plain("vertex"), Visibility::Vertex) };
    let mut p = MetalPipeline::for_test(false, vec![first, (plain("pixel"), Visibility::Pixel)], vec![0; 2]);
    (p.handle, p.depth, p.threads, p.mesh, p.finds_memory) = (handle, 0x9000, [32, 1, 1], mesh, finds_memory);
    (p.vertex_slots, p.geometry) = (if mesh { 0 } else { 0b101 }, geometry.then_some([1, 2, 3]));
    let four = std::array::from_fn(|i| if i < 4 { crate::metal::format::pixel(28) } else { 0 });
    p.targets = crate::pipeline::targets::Made::new(&four, &[crate::metal::blend_word(false, [1, 0, 0], [1, 0, 0], 15); 8]);
    crate::pipeline::for_test(p)
}

/// The commands of a list, by their words.
fn commands(list: This) -> Vec<Vec<u64>> {
    let mut all = Vec::new();
    for s in segments(list) {
        let words = s.stream.words();
        let mut at = 0;
        while at < words.len() {
            let len = (words[at] >> 16 & 0xffff) as usize;
            all.push(words[at..at + len].to_vec());
            at += len;
        }
    }
    all
}

/// Every address of the title's memory that one of its calls puts into a list is noted, from the first byte the command reaches to the
/// last, and with whether it writes there: as the call is recorded, and again as the list is submitted. Bytes with two addresses that
/// are written through one not noted would need no more than any others at a barrier.
#[test]
fn every_address_a_call_puts_into_a_list_is_noted() {
    use crate::draw::{IndexView, VertexView};
    use crate::list::CopyLocation;
    use crate::metal::given;
    let name = "every_address_a_call_puts_into_a_list_is_noted";
    if crate::metal::metal().is_none() {
        println!("SKIPPED {name}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
        return;
    }
    let bank = Bank::new();
    let _one = given::alone();
    let twice = Twice::of(&bank);
    let c = Calls::new();
    let at = |block: u64, offset: u64| bank.world.title + block * BLOCK + offset;
    let base = crate::resource::buffer_bytes(bank.records).expect("a buffer").0 as u64;
    let named = std::cell::RefCell::new(Vec::new());
    let gives = |call, at, len, writes| named.borrow_mut().push(Named { call, at, len, writes, pair: false });
    // The title's buffers, and root views into them: each reaches to the end of its buffer.
    let buffers = [
        (at(0, 0x1_0000), 0x340u64),
        (at(1, 0x2_0000), 0x5000),
        (at(4, 0x1f_0000), 0x100),
        (at(1, 0x3_0000), 0x2000),
        (at(1, 0x4_0000), 0x1800),
        (at(1, 0x5_0000), 0x1800),
    ];
    for (id, &(start, len)) in (0x7ac0_0000_0000..).zip(&buffers) {
        crate::shadow::register(id, start, len);
    }
    let mut host = bare();
    (host.root_cbvs, host.root_srvs, host.root_uavs) = (vec![0, 1], vec![2, 3], vec![4]);
    let word = |index, slot, dword| UserData { index, slot, root: RootType::Descriptor, dword };
    host.user_data = vec![word(0, 5, ROOT_VIEW_OFFSET), word(1, 5, ROOT_SRV_VIEW), word(2, 6, ROOT_VIEW_OFFSET), word(3, 6, ROOT_UAV_VIEW)];
    let shader = Shader::for_test("compute", Translated { host, packed: None, used: Vec::new(), format: false });
    let mut p = MetalPipeline::for_test(true, vec![(shader, Visibility::All)], vec![0]);
    (p.handle, p.threads) = (0xf100, [8, 8, 1]);
    bank.begin(&c);
    c.pipeline(crate::pipeline::for_test(p));
    c.view(true, 0, at(0, 0x1_0040));
    gives("root constants", at(0, 0x1_0040), 0x300, false);
    // No buffer is known: 64 KiB of constants, and of a view all up to where the next one begins.
    c.view(true, 1, at(0, 0x10_0000));
    gives("root constants in no buffer", at(0, 0x10_0000), 0x1_0000, false);
    c.view(true, 2, at(1, 0x2_0100));
    gives("a root view", at(1, 0x2_0100), 0x4f00, false);
    c.view(true, 3, at(4, 0x1000));
    gives("a root view in no buffer", at(4, 0x1000), 0x1e_f000, false);
    c.view(true, 4, at(1, 0x3_0010));
    gives("a root view that writes", at(1, 0x3_0010), 0x1ff0, true);
    c.view(true, 5, at(1, 0x4_0800));
    c.view(true, 6, at(1, 0x5_0800));
    for (call, at, writes) in [("a root view through the heap", at(1, 0x4_0800), false), ("one that writes", at(1, 0x5_0800), true)] {
        named.borrow_mut().push(Named { call, at, len: 0x1000, writes, pair: true });
    }
    c.dispatch(1);
    c.indirect(bank.dispatch, 3, (bank.records, 0x100), (bank.records, 0x9000));
    gives("the records of a dispatch", base + 0x100, 36, false);
    gives("their number", base + 0x9000, 4, false);
    // Draws: their vertices, indices and records.
    let vertices = [VertexView { address: at(5, 0x1000), size: 0x210, stride: 16 }, VertexView { address: at(5, 0x2000), size: 0x100, stride: 16 }, VertexView { address: at(5, 0x3000), size: 0x40, stride: 4 }];
    c.pipeline(drawing(0xf200, false, false, false));
    vertex_buffers(c.list, 0, 3, vertices.as_ptr());
    draw(c.list, 3, 1, 0, 0);
    gives("vertices", at(5, 0x1000), 0x210, false);
    gives("vertices of the last slot", at(5, 0x3000), 0x40, false);
    let indices = |offset, size, format| index_buffer(c.list, &IndexView { address: at(5, offset), size, format });
    indices(0x5000, 0x200, 57);
    draw_indexed(c.list, 6, 1, 8, 0, 0);
    gives("indices from the eighth on", at(5, 0x5010), 0x1f0, false);
    indices(0x7000, 0x80, 42);
    c.indirect(crate::signature::for_test(1, 20), 2, (bank.records, 0x1_1000), (std::ptr::null(), 0));
    gives("indices of an indirect draw", at(5, 0x7000), 0x80, false);
    gives("the records of an indirect draw", base + 0x1_1000, 40, false);
    c.pipeline(drawing(0xf300, false, true, false));
    indices(0x6000, 0x120, 42);
    draw_indexed(c.list, 6, 1, 8, 0, 0);
    gives("all indices for a geometry program", at(5, 0x6000), 0x120, false);
    indices(0x7800, 0x80, 57);
    c.indirect(crate::signature::for_test(1, 20), 1, (bank.records, 0x1_2000), (std::ptr::null(), 0));
    gives("the same of an indirect draw", at(5, 0x7800), 0x80, false);
    c.pipeline(drawing(0xf400, true, false, false));
    c.indirect(bank.mesh, 2, (bank.records, 0x1_3000), (std::ptr::null(), 0));
    gives("the records of mesh draws", base + 0x1_3000, 24, false);
    // Rectangles of an input layout get their fourth corners before the pass.
    let mut p = MetalPipeline::for_test(false, vec![(plain("vertex"), Visibility::Vertex), (plain("pixel"), Visibility::Pixel)], vec![0; 2]);
    (p.handle, p.vertex_slots, p.rect_inputs) = (0xf480, 0b10, vec![(1, 0, 16)]);
    c.pipeline(crate::pipeline::for_test(p));
    c.topology(RECTANGLE_LIST);
    let corners = VertexView { address: at(6, 0x1000), size: 0x180, stride: 8 };
    vertex_buffers(c.list, 1, 1, &corners);
    gives("the corners of rectangles", at(6, 0x1000), 0x180, false);
    index_buffer(c.list, &IndexView { address: at(6, 0x4000), size: 0x60, format: 57 });
    c.indirect(crate::signature::for_test(1, 20), 1, (bank.records, 0x1_4000), (std::ptr::null(), 0));
    gives("their indices", at(6, 0x4000), 0x60, false);
    gives("their record", base + 0x1_4000, 20, false);
    c.topology(4);
    // Copies between buffers, and a buffer's rows into a texture and out of one: the last row is not a whole one.
    copy_memory(c.list, at(2, 0x1000), at(2, 0x3008), 0x123, 0);
    gives("a copy's source", at(2, 0x3008), 0x123, false);
    gives("its destination", at(2, 0x1000), 0x123, true);
    let rows = |offset| CopyLocation::placed(bank.records, crate::resource::PlacedFootprint { offset, format: 28, width: 32, height: 64, depth: 1, row_pitch: 256 });
    let texture = CopyLocation::whole(bank.textures[7]);
    copy_texture_region(c.list, &texture, 0, 0, 0, &rows(0x2_0000), std::ptr::null());
    gives("rows into a texture", base + 0x2_0000, 63 * 256 + 128, false);
    copy_texture_region(c.list, &rows(0x4_0000), 0, 0, 0, &texture, std::ptr::null());
    gives("rows out of a texture", base + 0x4_0000, 63 * 256 + 128, true);
    // Clears of 0x300 bytes at the start of a view that says how many: of one byte everywhere, and of a pattern.
    for (slot, offset, value) in [(8000u64, 0x8000u64, 0), (8001, 0x9000, 0x1234_5678)] {
        let (handle, mut desc) = (bank.world.heap + slot * 32, [0u32; 16]);
        (desc[0], desc[1], desc[4], desc[8]) = (39, 1, 0x300 / 4, 1);
        (desc[10], desc[11]) = (at(2, offset) as u32, (at(2, offset) >> 32) as u32);
        crate::descriptor::create_placed_uav(std::ptr::null(), &[1, 0, 0, 0, 0x1_0000, 0, 1, 1 | 1 << 16, 0, 1, 0, 1, 0, 0], &desc, handle);
        clear_unordered_uint(c.list, 0, handle, std::ptr::null(), &[value; 4], 0, std::ptr::null());
        gives(if value == 0 { "a clear" } else { "a clear with a pattern" }, at(2, offset), 0x300, true);
    }
    c.close();
    let named = named.into_inner();
    let all = segments(c.list);
    for (words, bytes, ..) in held(c.list) {
        assert_eq!(crate::metal::memory::not_noted(&words, &bytes), []);
    }
    assert!(given::none());
    twice.look("recorded", &named);
    assert!(!given::marked(crate::metal::memory::translate(at(5, 0x2000), 0x100).expect("wrapped").gpu), "a slot no program reads");
    // As the queue submits it.
    twice.anew();
    for s in &all {
        _ = s.stream.resolved(|va, len, root| if root { crate::metal::memory::resolve_root_view(va) } else { crate::metal::memory::resolve(va, len) });
    }
    twice.look("submitted", &named);
    for (id, &(start, _)) in (0x7ac0_0000_0000..).zip(&buffers) {
        crate::shadow::unregister(id, start);
    }
}

/// Lists of whatever the title may do, in memory that is wrapped in parts, some of it in no buffer and over the wraps' edges: no word
/// and no argument names title memory that was not noted, by a buffer of ours or by a GPU address.
#[test]
fn no_word_of_a_list_names_memory_that_was_not_noted() {
    use crate::metal::given;
    let name = "no_word_of_a_list_names_memory_that_was_not_noted";
    if crate::metal::metal().is_none() {
        println!("SKIPPED {name}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
        return;
    }
    let bank = Bank::new();
    let _one = given::alone();
    let rng = &mut Rng(36);
    let mut pipelines = [bank.draws.clone(), bank.computes.clone()];
    for k in 0..48u64 {
        let compute = k % 3 == 0;
        let stages = vec![(Shader::for_test(if compute { "compute" } else { "mesh" }, stage(rng)), if compute { Visibility::All } else { Visibility::Mesh })];
        let mut p = MetalPipeline::for_test(compute, stages, vec![0x55_0000_3100 + k]);
        (p.mesh, p.handle, p.depth, p.threads) = (!compute, 0x1_0000 + k * 16, 0xc000, [32, 1, 1]);
        pipelines[usize::from(compute)].push(crate::pipeline::for_test(p));
    }
    let c = Calls::new();
    let (mut commands, mut fixups) = (0, 0);
    way(true, || {
        for round in 0..200 {
            lean::FORCED.set(Some(if round % 2 == 0 { Lean::Off } else { Lean::On }));
            crate::metal::memory::forget_marks();
            c.close();
            c.reset();
            bank.begin(&c);
            for _ in 0..80 {
                if rng.below(12) == 0 {
                    let (to, from) = (bank.world.address(rng), bank.near(rng));
                    copy_memory(c.list, to, from, 1 + rng.below(0x3000), 0);
                    continue;
                }
                let step = bank.step(rng, &pipelines);
                if matches!(step, Step::Indirect(..) | Step::Dispatch(_)) {
                    bank.world.twin.forget_slots_for_test();
                }
                bank.does(&c, &step);
            }
            c.close();
            for (words, bytes, _, n, fixes, ..) in held(c.list) {
                assert_eq!(crate::metal::memory::not_noted(&words, &bytes), [], "round {round}");
                (commands, fixups) = (commands + n, fixups + fixes.len());
            }
        }
    });
    lean::FORCED.set(None);
    println!("{name}: {commands} commands, {fixups} addresses");
    assert!(commands > 5_000 && fixups > 4_000);
}

/// A call whose program finds title memory through the page table says so in its word, and one more reason than its views, which are
/// noted. A draw has no such word: from the first one on every barrier has the option.
#[test]
fn a_program_that_finds_memory_says_so_in_its_word() {
    use crate::metal::Stream;
    use crate::metal::given;
    use crate::metal::stream::Kind;
    let name = "a_program_that_finds_memory_says_so_in_its_word";
    if crate::metal::metal().is_none() {
        println!("SKIPPED {name}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
        return;
    }
    let bank = Bank::new();
    let _one = given::alone();
    let c = Calls::new();
    bank.begin(&c);
    for finds in [false, true] {
        let mut p = MetalPipeline::for_test(true, vec![(plain("compute"), Visibility::All)], vec![0]);
        (p.handle, p.threads, p.finds_memory) = (0xf500 + u64::from(finds), [8, 8, 1], finds);
        c.pipeline(crate::pipeline::for_test(p));
        c.dispatch(1);
        c.indirect(bank.dispatch, 1, (bank.records, 0x100), (std::ptr::null(), 0));
    }
    c.close();
    let says = |kind: Kind, last: usize| -> Vec<(u64, bool)> {
        let of = |w: &Vec<u64>| (w[0] & 0xffff == kind as u64).then(|| (w[last] as u32 as u64, w[last] & Stream::ANY_MEMORY != 0));
        commands(c.list).iter().filter_map(of).collect()
    };
    // The last of the threads of a group, and the bit above it.
    assert_eq!((says(Kind::Dispatch, 11), says(Kind::Indirect, 16)), (vec![(1, false), (1, true)], vec![(1, false), (1, true)]));
    c.reset();
    bank.begin(&c);
    c.pipeline(drawing(0xf600, false, false, false));
    draw(c.list, 3, 1, 0, 0);
    assert!(given::none());
    c.pipeline(drawing(0xf700, false, false, true));
    draw(c.list, 3, 1, 0, 0);
    assert!(!given::none() && given::clash(0x1000, 1));
    c.close();
}

/// What a group of the title's barriers names decides whether it needs the option: a buffer whose bytes clash, one nobody knows, or
/// everything, as soon as any bytes clash; a texture never does.
#[test]
fn a_barrier_needs_the_option_for_what_it_names() {
    use crate::metal::given::{self, Use, why};
    let name = "a_barrier_needs_the_option_for_what_it_names";
    if crate::metal::metal().is_none() {
        println!("SKIPPED {name}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
        return;
    }
    let bank = Bank::new();
    let _one = given::alone();
    let [used, other, unknown] = [(); 3].map(|()| crate::resource::test_buffer(1 << 16));
    let own = [used, other].map(|b| {
        let (at, len) = crate::resource::buffer_bytes(b).expect("a buffer");
        crate::metal::memory::wrap(at as usize, len as usize);
        crate::metal::memory::translate(at as u64, len).expect("wrapped").gpu
    });
    let second = 0xa20_0000_0000u64;
    given::fresh(second, 1 << 16);
    given::shown_twice(Twice::FIRST - 1, second, std::iter::once((own[0], 1 << 16)));
    // Records of a kind, each with the resource it is about where that has it.
    let needs = |groups: &[(u32, &[This])]| {
        let records: Vec<Vec<u8>> = groups
            .iter()
            .map(|&(kind, about)| {
                let (len, at) = if kind == GROUP_TEXTURE { TEXTURE_RECORD } else { BUFFER_RECORD };
                let mut all = vec![0u8; len * about.len()];
                for (record, &r) in all.chunks_exact_mut(len).zip(about) {
                    record[at..at + 8].copy_from_slice(&(r as usize).to_le_bytes());
                }
                all
            })
            .collect();
        let group = |(&(kind, about), records): (&(u32, &[This]), &Vec<u8>)| BarrierGroup { kind, count: about.len() as u32, records: records.as_ptr() };
        let groups: Vec<BarrierGroup> = groups.iter().zip(&records).map(group).collect();
        // SAFETY: each group's records are of its kind.
        unsafe { clashes(&groups) }
    };
    let texture = bank.textures[0];
    let asked = || {
        [
            needs(&[(GROUP_BUFFER, &[used])]),
            needs(&[(GROUP_BUFFER, &[other])]),
            needs(&[(GROUP_BUFFER, &[other, other, used])]),
            needs(&[(GROUP_BUFFER, &[unknown])]),
            needs(&[(GROUP_GLOBAL, &[other])]),
            needs(&[(GROUP_TEXTURE, &[texture]), (GROUP_BUFFER, &[other])]),
            needs(&[(GROUP_TEXTURE, &[texture]), (GROUP_GLOBAL, &[other]), (GROUP_BUFFER, &[used])]),
        ]
    };
    assert_eq!(asked(), [0; 7]);
    given::mark(own[0] + 0x8000, 0x100, Use::View);
    given::mark(second + 0x8000, 0x100, Use::ViewWrites);
    assert_eq!(asked(), [why::CLASH, 0, why::CLASH, why::UNKNOWN, why::GLOBAL, 0, why::GLOBAL | why::CLASH]);
    // Nothing clashes any more. (An answer about a buffer is kept until something new does.)
    given::shown_once(Twice::FIRST - 1);
    assert_eq!(needs(&[(GROUP_GLOBAL, &[other])]), 0);
}

/// What a list says of its barriers was said as it was recorded. If other bytes clash by the time it is handed over, nothing of it says
/// that any more, and the batch begins with the option.
#[test]
fn what_a_list_says_goes_if_something_clashes_before_it_is_handed_over() {
    use crate::list::CopyLocation;
    use crate::metal::given::{self, Use};
    use crate::metal::{Stream, queue};
    let name = "what_a_list_says_goes_if_something_clashes_before_it_is_handed_over";
    let Some(m) = crate::metal::metal() else {
        println!("SKIPPED {name}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
        return;
    };
    let bank = Bank::new();
    let _one = given::alone();
    let twice = Twice::of(&bank);
    let c = Calls::new();
    let rows = CopyLocation::placed(bank.records, crate::resource::PlacedFootprint { offset: 0x2_0000, format: 28, width: 32, height: 64, depth: 1, row_pitch: 256 });
    let mine = 0x7a11_0000usize as This;
    queue::put_together();
    for clashes in [false, true] {
        c.reset();
        // Rows into a texture, between two barriers of this library's.
        copy_texture_region(c.list, &CopyLocation::whole(bank.textures[7]), 0, 0, 0, &rows, std::ptr::null());
        c.close();
        assert!(commands(c.list).iter().all(|w| w[0] & Stream::NEAR != 0));
        if clashes {
            let at = bank.world.title + 0x1000;
            given::mark(crate::metal::memory::translate(at, 0x100).expect("wrapped").gpu, 0x100, Use::ViewWrites);
            given::mark(twice.second(at), 0x100, Use::View);
        }
        queue::execute(mine, &[c.list]);
        let batches: Vec<Vec<u64>> = queue::put_together().into_iter().filter(|words| !words.is_empty()).collect();
        assert_eq!(batches.len(), 1);
        let (words, mut at) = (&batches[0], 0);
        assert_eq!(words[0] & Stream::START_WIDE != 0, clashes);
        while at < words.len() {
            assert_eq!(words[at] & Stream::NEAR == 0, clashes, "word {at}");
            at += (words[at] >> 16 & 0xffff) as usize;
        }
    }
    let token = queue::pending_token();
    queue::flush_submits();
    // (Nothing if it is done already.)
    if let Some(last) = queue::serial_for_token(token) {
        assert!(m.wait(last, std::time::Duration::from_secs(5)) >= last);
    }
    assert_eq!(m.errors(), 0);
}
