#!/bin/sh
# wide.py: the faster steps of FSR 4 for a port straight from its author, all of them or nothing. Checked with made-up files, without the port and without a GPU.
set -eu
here="$(cd "$(dirname "$0")/../fsr4" && pwd)"
exec python3 -B - "$here" <<'PY'
import json, sys, tempfile
from pathlib import Path
from unittest import mock
sys.path.insert(0, sys.argv[1])
import wide

with tempfile.TemporaryDirectory() as d:
    d = Path(d)
    texts = {n: '\n'.join(old for f, old, _ in wide.EDITS if f == n) for n in (wide.RUNTIME, wide.SESSION)}

    def lay(t):
        for n, x in t.items():
            (d/n).write_text(x)

    def lies():
        return {n: (d/n).read_text() for n in texts}
    assert not wide.apply(d), 'no file, no change'
    for name, old, _ in wide.EDITS:
        for other in (texts[name].replace(old, 'something else', 1), texts[name]+'\n'+old):
            wrong = dict(texts, **{name: other})
            lay(wrong)
            assert not wide.apply(d) and lies() == wrong, 'another version stays as it is: '+old[:40]
    lay(texts)
    assert wide.apply(d) and all(new in lies()[n] for n, _, new in wide.EDITS)
    # What ways.py looks for afterwards, for the chips before the M5
    assert 'const bool inlineColor = pairWide || (' in lies()[wide.RUNTIME]
    # WinMac's own copy of the port has the first part already: only the last step as a text is new
    own = {wide.RUNTIME: 'const bool pairWide = 1;', wide.SESSION: texts[wide.SESSION]}
    lay(own)
    assert wide.apply(d) and lies()[wide.RUNTIME] == own[wide.RUNTIME] and '@"post_wide.metal"' in lies()[wide.SESSION]

    # The first step prepares the color where it loads it
    prepare = 'float exposure = 1;\n    float3 value = sqrt(r_input_color.read(pixel, 0u).xyz * exposure);\n'
    step = 'f(texture2d<float> r_prepared_color [[texture(8)]], x) { a = r_prepared_color.read(uint2(clamp(o + c, int2(0), m)), 0u).xyz; b = given.preExposure; }'
    assert wide.inline(step, prepare) == ('f(x) { a = sqrt(r_input_color.read(uint2(clamp(o + c, int2(0), m)), 0u).xyz * '
                                          '(r_auto_exposure_texture.read(uint2(0u), 0u).x / given.preExposure)); b = given.preExposure; }')

    # The wide step from a made-up one: the numbers of the network come from the text itself, none stands in wide.py
    weights = [(7*i) % 255 - 127 for i in range(512)]
    table = 'constant spvUnsafeArray<float4, 128> table = spvUnsafeArray<float4, 128>({ %s });' % ', '.join('float4(%d, %d, %d, %d)' % tuple(weights[i:i+4]) for i in range(0, 512, 4))
    around = ' '.join('fsr412TapBase + %du' % (28*y+x) for y in range(3) for x in range(3))
    post = """#include <metal_stdlib>
%s
uint base() { return clamp(c, int2(0), int2(25)) * 28u; }
kernel void step(texture2d<float> r_prepared_color [[texture(8)]], uint3 l [[thread_position_in_threadgroup]])
{
    threadgroup packed_float3 fsr412PostTile[784];
        uint2 all = uint2(int2(int(given.width), int(given.height)) / int2(2));
        uint narrow = l.x;
        const int2 fsr412TileOrigin = floor(gl_WorkGroupID.xy * uint2(32u) * inv_scale * 32.0 + int2(28));
        for (; i < 784u; ) tile[i %% 28u][i / 28u] = r_prepared_color.read(uint2(clamp(o + c, int2(0), m)), 0u).xyz;
        if (any(cell >= all))
            break;
        uint word = (cell.y * 640u + cell.x * 16u) >> 2u;
        uint first = Cells.held[word + 0u];
        float factor = exposure.read(uint2(uint2(0u)), 0u).x / given.preExposure;
        bool soft = given.sharp == 0u;
            uint2 pixel = (cell * uint2(2u)) + uint2(corner[i]);
            start = int4(-1, -2, -3, -4);
            memories[i] = float4(1.0) / (float4(1.0) + exp(-start));
            other = int4(5, 6, 7, 8);
            float4 weight = float4(added) * k;
            sum = %s;
            colors[i] = color;
            pictures[i] = fast::clamp(done, float3(0.0), float3(9.0));
        a_memory.write(half4(memories[0]), uint2((at + uint2(corner[0]))));
        a_color.write(colors[0].xyzx, uint2((at + uint2(corner[0]))));
        a_picture.write(pictures[0].xyzx, uint2((at + uint2(corner[0]))));
""" % (table, around)
    text, bytes_ = wide.wide(post, prepare)
    assert len(bytes_) == 512 and bytes_[32*3+5] == weights[16*5+3] & 255, 'the table of the weights is turned'
    for part in ('int4(-1, -2, -3, -4)', 'int4(5, 6, 7, 8)', 'fsr412PostTile[833]', '* 49u', 'int2(46, 14))', 'uint2(64u, 16u)', 'fsr412TapBase + 49u', 'fsr412TapBase + 100u', 'kernel void wide_post_layout(',
                 'const float factor = exposure.read(uint2(0u), 0u).x / given.preExposure;', 'const bool soft = given.sharp == 0u;', 'if (row >= all.y)', 'const int4 added = (',
                 'Cells.held + ((row * 640u + column * 16u) >> 2u)', 'a_memory.write(half4(memory), pixel);', 'a_color.write(color.xyzx, pixel);',
                 'a_picture.write(fast::clamp(done, float3(0.0), float3(9.0)).xyzx, pixel);'):
        assert text.count(part) >= 1, part
    assert not any(x in text for x in ('narrow', '28u', '784', 'colors[', 'pictures[', 'memories[', 'r_prepared_color', 'FACTORS', 'LIMIT', 'PIXEL', 'SUMS', 'WRITES', 'PRODUCT', 'KERNEL', 'MEMORY', 'REST', 'EXPOSURE', 'CELLS', 'WEIGHTS'))
    for old in ('fsr412PostTile[784]', 'other = int4(5, 6, 7, 8);', 'fsr412TapBase + 58u', 'colors[i] = color;', 'a_picture.write(pictures[0]', 'bool soft'):
        try:
            wide.wide(post.replace(old, 'other'), prepare)
        except ValueError:
            continue
        raise AssertionError('another step is not taken: '+old)

    # make(): a folder with other checksums stays as it is, down to the last byte
    root, here = d/'port', d/'port/build'/wide.GRAPH
    here.mkdir(parents=True)
    book = {'kernels': {n: {'library': n+'.metal', 'stage': n, 'tile': [16, 16], 'tile_side': 28, 'buffers': [[0, 'a']], 'textures': [[0, 'color'], [8, 'prepared']]} for n in ('pre_tile', 'post_tile')}}
    files = {'pre_tile.metal': step, 'post_tile.metal': post, 'prepare_color.metal': prepare, 'bindings.json': json.dumps(book)}
    for n, t in files.items():
        (here/n).write_text(t)
    assert not wide.make(root) and {f.name: f.read_text() for f in here.iterdir()} == files
    assert not wide.make(d/'nothing')
    # With the checksums of these made-up files it writes both steps and says so in the list of the steps
    with mock.patch.object(wide, 'READ', {n: wide.sha(files[n].encode()) for n in wide.READ}):
        assert not wide.make(root) and len(list(here.iterdir())) == 4, 'a result nobody has checked is not written'
        done = {'pre_tile_inline.metal': wide.sha(wide.inline(step, prepare).encode()), 'post_wide.metal': wide.sha(text.encode()), 'post_wide.bin': wide.sha(bytes_)}
        with mock.patch.object(wide, 'WRITTEN', done):
            assert wide.make(root)
    steps = json.loads((here/'bindings.json').read_text())['kernels']
    assert set(steps) == {'pre_tile', 'post_tile', 'pre_tile_inline', 'post_wide'} and steps['pre_tile'] == book['kernels']['pre_tile']
    for n in ('pre_tile_inline', 'post_wide'):
        assert steps[n]['stage'] == n and steps[n]['library'] == n+'.metal' and steps[n]['textures'] == [[0, 'color']] and wide.sha((here/(n+'.metal')).read_bytes()) == steps[n]['library_sha256']
    assert steps['post_wide']['buffers'] == [[0, 'a'], [7, 'Fsr411Tables']] and steps['post_wide']['literal_tables'] == 'post_wide.bin' and steps['pre_tile_inline']['tile_side'] == 28
print('wide-post: ok')
PY
