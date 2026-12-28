// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// Part of `bind`'s tests, with the title's calls of `bank.rs`: `WINMAC_M4_MESH_PASSES`.

/// What the GPU has been told in a pass when a draw comes: the last words of each state, and the arguments (as their
/// bytes) of each stage of its own, which every draw sends.
type Told = std::collections::BTreeMap<(u64, u64), Vec<u128>>;

/// A list taken apart: its passes, its draws with the pass each is in, and all else with the number of draws ahead of it.
#[derive(Default)]
struct Apart {
    passes: Vec<Vec<u64>>,
    draws: Vec<(usize, Told, Vec<u64>)>,
    rest: Vec<(usize, Vec<u64>)>,
}

fn taken_apart(list: This) -> Apart {
    use crate::metal::stream::Kind;
    let mut all = Apart::default();
    for (words, bytes, ..) in held(list) {
        let (mut told, mut at) = (Told::new(), 0);
        while at < words.len() {
            let (kind, len) = (words[at] & 0xffff, (words[at] >> 16 & 0xffff) as usize);
            assert!(len > 0 && at + len <= words.len(), "a word that is no command");
            let own = &words[at..at + len];
            let is = |k: Kind| kind == k as u64;
            if is(Kind::Pass) {
                told.clear();
                all.passes.push(own[1..].to_vec());
            } else if is(Kind::EndPass) {
                assert_eq!(len, 1);
            } else if is(Kind::Args) {
                let mut what: Vec<u128> = own[3..].iter().map(|&w| w.into()).collect();
                what.extend(&bytes[own[2] as usize..][..(own[3] as usize).div_ceil(16)]);
                told.insert((kind, own[1]), what);
            } else if (Kind::RenderPipeline as u64..=Kind::StencilRef as u64).contains(&kind) || is(Kind::VertexBuffers) {
                told.insert((kind, 0), own[1..].iter().map(|&w| w.into()).collect());
            } else if [Kind::Draw, Kind::DrawIndexed, Kind::DrawMesh, Kind::DrawGeometry].into_iter().any(is) || is(Kind::Indirect) && own[1] != 2 {
                all.draws.push((all.passes.len() - 1, told.clone(), own.to_vec()));
                told.retain(|k, _| k.0 != Kind::Args as u64);
            } else {
                all.rest.push((all.draws.len(), own.to_vec()));
            }
            at += len;
        }
    }
    all
}

/// With `WINMAC_M4_MESH_PASSES=1` no pass holds draws of both kinds, and that is all that changes: the same draws come with
/// the same states and arguments, between the same barriers. Where a pass is parted the targets stay, the first part
/// loads as the whole one did, each later one loads what is there, and only the last stores as the whole one did.
#[test]
fn mesh_draws_and_others_get_passes_of_their_own() {
    let name = "mesh_draws_and_others_get_passes_of_their_own";
    if crate::metal::metal().is_none() {
        println!("SKIPPED {name}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
        return;
    }
    let bank = Bank::new();
    let rng = &mut Rng(1008);
    // Beside the bank's mesh pipelines: plain ones, and ones of the converter's geometry emulation.
    let vertex = |first: u64, geometry| -> Vec<This> {
        (0..8u64)
            .map(|k| {
                let stages = vec![(typical("vertex", 6, 6), Visibility::Vertex), (typical("pixel", 3, 6), Visibility::Pixel)];
                let mut p = MetalPipeline::for_test(false, stages, vec![0x55_0000_2100 + k, 0x66_0000_2200 + k]);
                (p.handle, p.depth, p.geometry) = (first + k * 16, 0x9000 + k % 4 * 16, geometry);
                let four = std::array::from_fn(|i| if i < 4 { crate::metal::format::pixel(28) } else { 0 });
                p.targets = crate::pipeline::targets::Made::new(&four, &[crate::metal::blend_word(false, [1, 0, 0], [1, 0, 0], 15); 8]);
                crate::pipeline::for_test(p)
            })
            .collect()
    };
    let (plain, geometry) = (vertex(0xd000, None), vertex(0xe000, Some([1, 2, 3])));
    let pipelines = [bank.draws.clone(), bank.computes.clone()];
    let is_mesh = |told: &Told| !(0xd000..0xe000).contains(&told[&(crate::metal::stream::Kind::RenderPipeline as u64, 0)][0]);
    let lists = [false, true].map(|on| (Calls::new(), on));
    let (mut parted, mut whole, mut draws_n) = (0, 0, 0);
    // Targets of parted passes that the whole one cleared, did not load, and did not store.
    let mut kept_out = [0; 3];
    way(true, || {
        for round in 0..300 {
            lean::FORCED.set(Some(if round % 2 == 0 { Lean::Off } else { Lean::On }));
            for (c, _) in &lists {
                c.close();
                c.reset();
                bank.begin(c);
                c.targets(&bank.colors[..4], Some(bank.depths[0]));
            }
            for _ in 0..80 {
                let choice = rng.below(16);
                let step = (choice >= 11)
                    .then(|| bank.step(rng, &pipelines))
                    .filter(|s| !matches!(s, Step::Pipeline(_) | Step::Cut | Step::Indirect(false, ..)));
                let (pipeline, target) = (rng.below(8) as usize, rng.below(8) as usize);
                let at = (bank.records, rng.below(1 << 14) * 16);
                for (c, on) in &lists {
                    MESH_PASSES.set(Some(*on));
                    if !matches!(step, Some(Step::Eight(..))) {
                        // Each list makes the slots its command names.
                        bank.world.twin.forget_slots_for_test();
                    }
                    match (choice, &step) {
                        (0..=3, _) => {
                            c.pipeline(bank.draws[pipeline]);
                            c.indirect(bank.mesh, 1, at, (std::ptr::null(), 0));
                        }
                        (4..=8, _) => {
                            c.pipeline(if choice == 8 { geometry[pipeline] } else { plain[pipeline] });
                            draw(c.list, 3, 1 + target as u32, 0, 0);
                        }
                        (9, _) => clear_rtv(c.list, bank.colors[target], &[0.5; 4], 0, std::ptr::null()),
                        (10, _) if target < 4 => clear_dsv(c.list, bank.depths[target], 1, 0.0, 0, 0, std::ptr::null()),
                        (10, _) => discard_resource(c.list, bank.textures[target], std::ptr::null()),
                        // Memory both lists share.
                        (_, Some(Step::Eight(..))) if *on => {}
                        (_, Some(step)) => {
                            if matches!(step, Step::Indirect(..) | Step::Dispatch(_)) {
                                c.pipeline(bank.computes[pipeline]);
                            }
                            bank.does(c, step);
                        }
                        _ => {}
                    }
                }
            }
            for (c, _) in &lists {
                c.close();
            }
            MESH_PASSES.set(None);
            let [one, own] = [0, 1].map(|k| taken_apart(lists[k].0.list));
            assert_eq!(one.rest, own.rest, "round {round}: other barriers, or other work between the draws");
            assert_eq!(one.draws.len(), own.draws.len(), "round {round}: other draws");
            for (d, (a, b)) in one.draws.iter().zip(&own.draws).enumerate() {
                assert_eq!((&a.1, &a.2), (&b.1, &b.2), "round {round}, draw {d}: other states, arguments or counts");
            }
            // The parts of each whole pass, by their draws.
            let mut parts: Vec<Vec<(usize, bool)>> = vec![Vec::new(); one.passes.len()];
            for (a, b) in one.draws.iter().zip(&own.draws) {
                let part = (b.0, is_mesh(&b.1));
                if parts[a.0].last() != Some(&part) {
                    assert!(parts[a.0].iter().all(|p| p.0 != part.0), "round {round}: a pass with draws of both kinds");
                    parts[a.0].push(part);
                }
            }
            let mut next = 0;
            for (a, parts) in one.passes.iter().zip(&parts) {
                // One without draws (a clear's) is there as it was.
                let n = parts.len().max(1);
                for part in 0..n {
                    let b = &own.passes[next + part];
                    assert!(parts.is_empty() || parts[part].0 == next + part, "round {round}: parts in another order");
                    assert!(part == 0 || parts[part].1 != parts[part - 1].1, "round {round}: parted between draws of one kind");
                    for (i, (x, y)) in a.iter().zip(b).enumerate() {
                        // Texture, place, actions, and what a clear leaves: 5 words a colour, 4 for depth and for stencil.
                        let (first, word) = if i < 40 { (i - i % 5, i % 5) } else if i < 48 { (i - i % 4, i % 4) } else { (0, 0) };
                        if word == 2 && a[first] != 0 {
                            let (load, store) = (if part == 0 { x & 0xff } else { 0 }, if part == n - 1 { x >> 8 } else { 0 });
                            assert_eq!(*y, load | store << 8, "round {round}: part {part} of {n} loads or stores another way");
                            for (count, is) in kept_out.iter_mut().zip([x & 0xff == 1, x & 0xff == 2, x >> 8 == 1]) {
                                *count += u32::from(part > 0 && is);
                            }
                        } else if word < 2 || part == 0 {
                            assert_eq!(x, y, "round {round}: part {part} of {n} has other targets, or another size");
                        }
                    }
                }
                next += n;
                (parted, whole) = (parted + n - 1, whole + usize::from(n == 1));
            }
            assert_eq!(next, own.passes.len(), "round {round}: passes nobody asked for");
            draws_n += own.draws.len();
        }
        lean::FORCED.set(None);
    });
    println!("{name}: {draws_n} draws, {whole} passes left whole, {parted} more passes");
    println!("  of the targets of these the whole pass cleared, did not load, did not store: {kept_out:?}");
    assert!(parted > 1000 && whole > 1000 && kept_out[0] > 100 && (!tbdr_discard_opt() || kept_out[1] > 10 && kept_out[2] > 10));
}

/// On the GPU a parted pass leaves the picture a whole one leaves. The draws come with mesh and with vertex programs, directly
/// and by records. They blend with the colours of the ones before and are tested against the depth and the stencil those left,
/// also with a view that only reads the depth, and with clears between them.
#[cfg(winmac_dxc_metal)]
#[test]
fn a_parted_pass_leaves_the_same_picture() {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
    let name = "a_parted_pass_leaves_the_same_picture";
    let Some(m) = crate::metal::metal() else {
        println!("SKIPPED {name}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
        return;
    };
    const RGBA8: u32 = 28;
    const D32_S8: u32 = 20;
    /// Rows of 64 texels fill their pitch.
    const SIDE: u32 = 64;
    const PITCH: u32 = 256;
    /// Where the records lie, 16 bytes each: a mesh draw, a mesh draw of nothing, and the same for vertices.
    const RECORDS: u64 = 0x8000;
    let records: [[u32; 4]; 4] = [[1, 1, 1, 0], [0, 1, 1, 0], [3, 1, 0, 0], [0, 1, 0, 0]];
    enum Step {
        /// With a mesh program or not, one of the ways below, directly or by the first or second record, where, and the colour.
        Draw(bool, usize, u64, [f32; 6], [f32; 4]),
        /// The colours (0), or these planes of the depth texture.
        Clear(u32),
        /// Goes on with the view of the depth that writes, or with the one that only reads.
        View(bool),
    }
    // Four ways to draw: over what is behind it (writes depth), over what is before it (counts the stencil up), added where
    // the stencil is odd, and over what is behind it (writes no depth).
    let pipeline = |mesh: bool, way: usize| {
        let mut state = crate::pipeline::host::GraphicsState::default();
        state.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        state.rasterizer.CullMode = D3D12_CULL_MODE_NONE;
        state.targets.NumRenderTargets = 1;
        state.targets.RTFormats[0] = DXGI_FORMAT(RGBA8 as i32);
        state.depth_format = DXGI_FORMAT(D32_S8 as i32);
        let blend = &mut state.blend.RenderTarget[0];
        blend.BlendEnable = true.into();
        (blend.SrcBlend, blend.DestBlend) = (D3D12_BLEND_SRC_ALPHA, if way == 2 { D3D12_BLEND_ONE } else { D3D12_BLEND_INV_SRC_ALPHA });
        let depth = &mut state.depth;
        depth.DepthEnable = (way != 2).into();
        depth.DepthFunc = if way == 1 { D3D12_COMPARISON_FUNC_GREATER } else { D3D12_COMPARISON_FUNC_LESS };
        depth.DepthWriteMask = if way == 0 { D3D12_DEPTH_WRITE_MASK_ALL } else { D3D12_DEPTH_WRITE_MASK_ZERO };
        depth.StencilEnable = (way == 1 || way == 2).into();
        depth.StencilReadMask = 1;
        for face in [&mut depth.FrontFace, &mut depth.BackFace] {
            face.StencilFunc = if way == 2 { D3D12_COMPARISON_FUNC_EQUAL } else { D3D12_COMPARISON_FUNC_ALWAYS };
            face.StencilPassOp = if way == 1 { D3D12_STENCIL_OP_INCR } else { D3D12_STENCIL_OP_KEEP };
        }
        let made = crate::pipeline::drawn_for_test(whole_triangle(mesh), state);
        let begin = std::time::Instant::now();
        while crate::pipeline::metal_pipeline(made).is_none() {
            assert!(begin.elapsed().as_secs() < 20, "no pipeline");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(crate::pipeline::metal_pipeline(made).unwrap().mesh, mesh);
        made
    };
    let pipelines = [false, true].map(|mesh| [0, 1, 2, 3].map(|way| pipeline(mesh, way)));
    let signatures = [crate::signature::for_test(10, 16), crate::signature::for_test(0, 16)];
    let buffer = crate::resource::test_buffer(1 << 16);
    let (at, len) = crate::resource::buffer_bytes(buffer).expect("a buffer");
    crate::metal::memory::wrap(at as usize, len as usize);
    // SAFETY: the buffer's own memory, which the GPU has not seen yet.
    unsafe { at.add(RECORDS as usize).cast::<[[u32; 4]; 4]>().write_unaligned(records) };
    let views = memory(3 * 128);
    let (color, depth, only_read) = (views, views + 128, views + 256);
    let c = Calls::new();
    // The colours after `steps`, and how many passes they took.
    let picture = |steps: &[Step], parted: bool| -> (Vec<u8>, usize) {
        MESH_PASSES.set(Some(parted));
        let texture = |format, flags| crate::resource::test_texture_for(SIDE.into(), SIDE, format, 0, flags);
        let (colors, depths) = (texture(RGBA8, 1), texture(D32_S8, 2));
        crate::descriptor::create_rtv(std::ptr::null(), colors, std::ptr::null(), color);
        crate::descriptor::create_dsv(std::ptr::null(), depths, std::ptr::null(), depth);
        crate::descriptor::create_dsv(std::ptr::null(), depths, &[D32_S8, 3, 3, 0, 0, 0], only_read);
        let clear = |planes: u32| match planes {
            0 => clear_rtv(c.list, color, &[0.25, 0.5, 0.75, 1.0], 0, std::ptr::null()),
            _ => clear_dsv(c.list, depth, planes, 0.75, 0, 0, std::ptr::null()),
        };
        clear(0);
        clear(3);
        c.topology(4);
        c.scissors(&[[0, 0, SIDE as i32, SIDE as i32]]);
        c.stencil(1);
        c.targets(&[color], Some(depth));
        for step in steps {
            match *step {
                Step::Draw(mesh, way, by, viewport, colour) => {
                    c.pipeline(pipelines[usize::from(mesh)][way]);
                    c.viewports(&[viewport]);
                    c.constants(false, 0, &colour.map(f32::to_bits), 0);
                    match (by, mesh) {
                        (0, true) => dispatch_mesh(c.list, 1, 1, 1),
                        (0, false) => draw(c.list, 3, 1, 0, 0),
                        _ => {
                            let record = RECORDS + (u64::from(!mesh) * 2 + by - 1) * 16;
                            c.indirect(signatures[usize::from(!mesh)], 1, (buffer, record), (std::ptr::null(), 0));
                        }
                    }
                }
                Step::Clear(planes) => clear(planes),
                Step::View(writes) => c.targets(&[color], Some(if writes { depth } else { only_read })),
            }
        }
        let rows = crate::resource::PlacedFootprint { offset: 0, format: RGBA8, width: SIDE, height: SIDE, depth: 1, row_pitch: PITCH };
        let (to, from) = (crate::list::CopyLocation::placed(buffer, rows), crate::list::CopyLocation::whole(colors));
        copy_texture_region(c.list, &to, 0, 0, 0, &from, std::ptr::null());
        c.close();
        let passes = taken_apart(c.list).passes.len();
        for segment in segments(c.list) {
            let serial = m.submit_words(segment.stream.words(), 0).expect("the stream decodes");
            assert!(m.wait(serial, std::time::Duration::from_secs(5)) >= serial, "the GPU did not finish");
        }
        c.reset();
        MESH_PASSES.set(None);
        assert_eq!(m.errors(), 0, "a command buffer ended in an error");
        // SAFETY: the rows just copied into the buffer; the GPU is done.
        (unsafe { std::slice::from_raw_parts(at, (PITCH * SIDE) as usize) }.to_vec(), passes)
    };
    let rng = &mut Rng(1007);
    let (mut more, mut shades) = (0, std::collections::BTreeSet::new());
    for round in 0..60 {
        let mut writes = true;
        let part = |rng: &mut Rng| rng.below(1025) as f32 / 1024.0;
        let whole = |near: f32| [0.0, 0.0, SIDE as f32, SIDE as f32, near, near];
        let mut steps: Vec<Step> = (0..40)
            .map(|_| match rng.below(16) {
                0 => {
                    writes = !writes;
                    Step::View(writes)
                }
                1 if writes => Step::Clear(rng.below(4) as u32),
                _ => {
                    let size = [(); 2].map(|()| 8.0 + part(rng) * SIDE as f32);
                    let [x, y] = size.map(|s| part(rng) * (SIDE as f32 - s).max(0.0));
                    let near = part(rng);
                    let way = if writes { rng.below(4) } else { 2 + rng.below(2) };
                    Step::Draw(rng.below(2) == 0, way as usize, rng.below(3), [x, y, size[0], size[1], near, near], [(); 4].map(|()| part(rng)))
                }
            })
            .collect();
        // Last, what the depth and the stencil hold is brought into the colours.
        steps.extend([0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75].map(|near| Step::Draw(false, 3, 0, whole(near), [near, 1.0, 0.0, 0.25])));
        steps.push(Step::Draw(false, 2, 0, whole(0.0), [0.0, 0.0, 1.0, 0.25]));
        let ((whole, passes), (parted, own)) = (picture(&steps, false), picture(&steps, true));
        let wrong = whole.chunks(4).zip(parted.chunks(4)).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "round {round}: {wrong} of {} texels are others in {own} passes than in {passes}", SIDE * SIDE);
        more += own - passes;
        shades.extend(whole.chunks(4).map(|t| u32::from_le_bytes(t.try_into().unwrap())));
    }
    println!("{name}: 60 pictures with {more} more passes the same, {} shades", shades.len());
    assert!(more > 300 && shades.len() > 1000);
}
