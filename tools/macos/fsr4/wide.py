# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""wide.py: the two faster steps of FSR 4 for a title that leaves the exposure to FSR 4, for a copy of the port straight from its author.

The release of the Metal port has them for titles with an exposure of their own only. Without them the last step of the M5 computes 16 x 16 pixels at
once instead of 64 x 16, and the way in_direct of the chips before it (ways.py) has no first step. Both are changes of a text the release does hold:
  pre_tile_inline   the first step reads the color of the scene itself instead of a prepared copy of it
  post_wide         the last step in 64 x 16 pixels on the M5's matrix unit. The port has the idea too (tools/bench/stage_wide_post.py), for the other form
                    of the step and with shorter weights for the nine pixels around a point, which round in another way. Here the picture stays the same
  python3 wide.py FOLDER    writes both into the port's build folder. Every input and every result has a fixed checksum; if one is another, nothing
                            changes, FSR 4 computes as it came, and the exit code is 1
apply() is for build.sh: the port takes the wide step with the title's exposure and compiled ahead of time only."""
import hashlib
import json
import re
import sys
from pathlib import Path

RUNTIME, SESSION = 'fsr411_runtime.h', 'fsr412_session.inc'
GRAPH = 'fsr412_1080_di1_lm1_jm0_cs0_ae1_o1_up0_pc1_v5'
# name: SHA-256 of what is read and of what is written
READ = {'pre_tile.metal': 'eeea77c4a40678f72757e3d537de8a9c1bde82069491fd39ee82c8327a7ec670',
        'post_tile.metal': '3dadc422fd0cd222b8a0aa88979bb3c9e466807b59625833fbd05ad2d3d6b771',
        'prepare_color.metal': '45662364e14c487e0c8897e4c580719c3d500715434d95d41006b5193e4ed1cf'}
WRITTEN = {'pre_tile_inline.metal': '80f3721b4afc84715c73b0fa02d037d6254c5ca485db3f1ce49803c98bb66233',
           'post_wide.metal': 'e9d179da5befa804bbd78b8a9a6a5a9794a77bc0c2475985ebd37798852ba643',
           'post_wide.bin': 'c5708b0357c55d62404bd5a03694e50a3aedfd471b44325c6745ad13cdb7152b'}
EXPOSURE = 'r_auto_exposure_texture.read(uint2(0u), 0u).x'
PICTURE = 8                                                         # the number of the prepared picture among the textures of a step


def sha(data):
    return hashlib.sha256(data).hexdigest()


def once(text, old, new):
    if text.count(old) != 1:
        raise ValueError('not there exactly once: '+old[:60])
    return text.replace(old, new)


def only(pattern, text):
    """What `pattern` finds in the lines of `text`, which must hold it exactly once"""
    found = re.findall(pattern, text, re.M)
    if len(found) != 1:
        raise ValueError('not there exactly once: '+pattern[:60])
    return found[0]


def inline(text, prepare, step=None):
    """The step prepares the color where it loads it, with the formula of the step that would have made the prepared picture. `text` may be a part of `step`"""
    text = once(text, 'texture2d<float> r_prepared_color [[texture(%d)]], ' % PICTURE, '')
    load = re.findall(r'r_prepared_color\.read\((uint2\(clamp\(.*?\)\)), 0u\)\.xyz', text)
    formula, = re.findall(r'float3 value = (.+);', prepare)
    numbers = set(re.findall(r'(\w+)\.preExposure', step or text))    # the name of the numbers that every step gets
    if len(load) != 1 or len(numbers) != 1:
        raise ValueError('the prepared color is read in another way')
    formula = formula.replace('pixel', load[0]).replace('exposure', '(%s / %s.preExposure)' % (EXPOSURE, *numbers))
    return once(text, 'r_prepared_color.read(%s, 0u).xyz' % load[0], formula)


# The matrix unit of the M5 takes 16 cells of a row (16 values each) and the 32 rows of weights at once
PRODUCT = '''
        using namespace mpp::tensor_ops;
        auto cells = tensor<device int8_t, extents<int, 16, 16>, tensor_inline>((device int8_t *)(CELLS), extents<int, 16, 16>());
        auto weights = tensor<device int8_t, extents<int, 32, 16>, tensor_inline>((device int8_t *)(WEIGHTS), extents<int, 32, 16>());
        constexpr auto shape = matmul2d_descriptor(16, 32, 16, false, false, false, matmul2d_descriptor::mode::multiply);
        matmul2d<shape, execution_simdgroup> product;
        auto sums = product.template get_destination_cooperative_tensor<decltype(cells), decltype(weights), int>();
        product.run(cells, weights, sums);
'''
# Our own frame around the pixels. The words in capitals are filled in from the text of the port on the player's Mac, no line of it stands here
BODY = '''
FACTORS
        // Each of the eight SIMD groups takes a row of 32 cells, in two halves. A cell is 2 x 2 pixels, a pixel gets eight values
        const uint row = gl_WorkGroupID.y * 8u + sg;
        if (row >= LIMIT.y)
            break;
        #pragma clang loop unroll(disable)
        for (uint part = 0u; part < 2u; part++)
        {
        const uint column = gl_WorkGroupID.x * 32u + 16u * part;
PRODUCT
        // A lane holds four of the eight values of four pixels, the lane beside it the other four. Each finishes two pixels and hands over the rest
        #pragma unroll
        for (uint s = 0u; s < 8u; s += 4u)
        {
            const auto place = sums.get_multidimensional_index(s);
            const uint value = uint(place[0]), lower = (value >> 2u) & 1u;
            const uint2 PIXEL = uint2(2u * (column + uint(place[1])) + (value >> 3u), 2u * row + lower);
            const int4 a(sums[s], sums[s + 1u], sums[s + 2u], sums[s + 3u]), b(sums[s + 8u], sums[s + 9u], sums[s + 10u], sums[s + 11u]);
            const int4 kept = lower ? b : a, handed = simd_shuffle_xor(lower ? a : b, 1u);
            const int4 SUMS = (lower ? handed : kept) + KERNEL;
            const float4 memory = 1.0 / (1.0 + exp(-(float4((lower ? kept : handed) + MEMORY) * 0.0009765625)));
REST
WRITES
        }
        }
    } while(false);
}
'''
# The port asks this one first which lane holds which value, and leaves the wide step out if it is not as above
LAYOUT = '''
kernel void wide_post_layout(device int8_t *x [[buffer(0)]], device int8_t *y [[buffer(1)]], device uint *held [[buffer(2)]], uint lane [[thread_index_in_simdgroup]])
{
PRODUCT
        for (ushort i = 0; i < 16; i++)
        {
            const bool there = sums.get_capacity() == 16 && sums.is_valid_element(i);
            const auto place = sums.get_multidimensional_index(there ? i : ushort(0));
            held[lane * 16 + i] = there ? uint(place[1]) * 32u + uint(place[0]) : ~0u;
        }
}
'''


def wide(text, prepare):
    """(text, weights) of the wide last step, from the text of the one with 16 x 16 pixels"""
    row = only(r'^constant spvUnsafeArray<float4, 128> \w+ = (.+);$', text)
    numbers = [int(x) for four in re.findall(r'float4\(([-0-9, ]+)\)', row) for x in four.split(',')]
    if len(numbers) != 512:
        raise ValueError('other weights')
    weights = bytes(numbers[16*o+i] & 255 for i in range(16) for o in range(32))
    start = re.findall(r'^            \w+ = (int4\([-0-9, ]+\));$', text, re.M)      # what the sums start with: of the memory, of the kernel
    if len(start) != 2:
        raise ValueError('other sums')
    factor, sharp = only(r'^        float (\w+ = .+\.preExposure;)\n        bool (\w+ = .+;)$', text)
    limit = only(r'^        uint2 (\w+) = uint2\(int2\(.+ / int2\(2\)\);$', text)
    pixel = only(r'^            uint2 (\w+) = .+ \+ uint2\(\w+\[\w+\]\);$', text)
    begin, sums = only(r'^(            float4 \w+ = float4\((\w+)\) \* .+;)$', text)
    kept, place, history = only(r'^            (\w+)\[(\w+)\] = (\w+);$', text)
    shown, picture = only(r'^            (\w+)\[\w+\] = (fast::clamp\(.+\));$', text)
    remembered = only(r'^            (\w+)\[\w+\] = float4\(1\.0\) / .+;$', text)
    buffer = only(r'^        uint \w+ = (\w+\.\w+)\[\w+ \+ 0u\];$', text)
    down, across = only(r'^        uint \w+ = \(\w+\.y \* (\d+u) \+ \w+\.x \* (\d+u)\) >> 2u;$', text)
    # The step writes its four pixels one after the other. Here each is written as soon as it is done
    writes = []
    for name, value in ((remembered, 'memory'), (kept, history), (shown, picture)):
        before, after = only(r'^        (\w+\.write\(.*)%s\[0\](.*), uint2\(\(.+\)\)\);$' % name, text)
        writes.append('            %s%s%s, %s);' % (before, value, after, pixel))
    rest = text[text.index(begin):text.index('            %s[%s] =' % (shown, place))]
    rest = once(rest, '            %s[%s] = %s;\n' % (kept, place, history), '')
    # The colors around the pixels: 49 x 17 instead of 28 x 28
    for y in (1, 2):
        for x in range(3):
            rest = once(rest, 'fsr412TapBase + %du' % (28*y+x), 'fsr412TapBase + %du' % (49*y+x))
    first, tested = (re.search(p, text, re.M).start() for p in (r'^        uint \w+ = ', r'^        if \(any\('))
    head = text[:first]+text[text.index('        const int2 fsr412TileOrigin'):tested]
    for old, new, n in ((' 28u', ' 49u', 3), ('int2(25))', 'int2(46, 14))', 1), ('int2(28));', 'int2(49, 17));', 1), ('Tile[784]', 'Tile[833]', 1), ('< 784u', '< 833u', 1),
                        ('ID.xy * uint2(32u)', 'ID.xy * uint2(64u, 16u)', 1), ('inv_scale * 32.0', 'inv_scale * float2(64.0, 16.0)', 1),
                        ('#include <metal_stdlib>\n', '#include <metal_stdlib>\n#include <metal_tensor>\n#include <MetalPerformancePrimitives/MetalPerformancePrimitives.h>\n', 1),
                        ('[[thread_position_in_threadgroup]])', '[[thread_position_in_threadgroup]], uint sg [[simdgroup_index_in_threadgroup]], '
                         'const device uchar *Fsr411Tables [[buffer(7)]])', 1)):
        if head.count(old) != n:
            raise ValueError('not there %d times: %s' % (n, old))
        head = head.replace(old, new)
    product = PRODUCT.strip('\n').replace('CELLS', '%s + ((row * %s + column * %s) >> 2u)' % (buffer, down, across)).replace('WEIGHTS', 'Fsr411Tables')
    body = BODY
    for word, new in (('FACTORS', '        const float %s\n        const bool %s' % (once(factor, 'uint2(uint2(0u))', 'uint2(0u)'), sharp)), ('LIMIT', limit), ('PIXEL', pixel),
                      ('SUMS', sums), ('KERNEL', start[1]), ('MEMORY', start[0]), ('PRODUCT', product), ('REST\n', rest), ('WRITES', '\n'.join(writes))):
        body = once(body, word, new)
    return inline(head, prepare, text)+body+LAYOUT.replace('PRODUCT', PRODUCT.strip('\n').replace('CELLS', 'x').replace('WEIGHTS', 'y')), weights


def make(root):
    """Writes the steps into the folder of the port `root`. False: this is not the release this file knows, and nothing has changed."""
    here = Path(root)/'build'/GRAPH
    try:
        text = {n: (here/n).read_bytes() for n in READ}
        book = json.loads((here/'bindings.json').read_text())
        if any(sha(text[n]) != s for n, s in READ.items()):
            return False
        text = {n: b.decode() for n, b in text.items()}
        prepare = text['prepare_color.metal']
        post, weights = wide(text['post_tile.metal'], prepare)
        new = {'pre_tile_inline.metal': inline(text['pre_tile.metal'], prepare).encode(), 'post_wide.metal': post.encode(), 'post_wide.bin': weights}
        if any(sha(b) != WRITTEN[n] for n, b in new.items()):
            return False
        steps = book['kernels']
        for name, old, change in (('pre_tile_inline', 'pre_tile', {}), ('post_wide', 'post_tile', {'tile': [32, 8], 'literal_tables': 'post_wide.bin', 'literal_tables_sha256': sha(weights)})):
            steps[name] = dict(steps[old], stage=name, library=name+'.metal', library_sha256=sha(new[name+'.metal']),
                               textures=[t for t in steps[old]['textures'] if t[0] != PICTURE], **change)
        steps['post_wide']['buffers'] = steps['post_wide']['buffers']+[[7, 'Fsr411Tables']]
        for key in ('tile_side', 'post_pixels_per_group'):
            steps['post_wide'].pop(key, None)
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return False
    for n, b in new.items():
        (here/n).write_bytes(b)
    (here/'bindings.json').write_text(json.dumps(book, indent=2, sort_keys=True)+'\n')
    return True


# (file, what the port has there, what stands there afterwards). Every line must be there exactly once
EDITS = [
    (RUNTIME, 'const bool inlineColor = supportsApple10_ && options.modelLite && !rgGeom.active &&',
     '''// WinMac: both ends of the network without the prepared picture and the wide last step, also where FSR 4 finds the exposure itself
        const bool pairWide = kind == Kernels::Mpp && supportsApple10_ && session->modelLite && options.modelLite && options.profile == Profile::Int8Lite &&
            !options.ultraPerformance && !rgGeom.active && p.autoExposure && session->splitAutoExposure && session->preparedColor &&
            session->key.rfind("%s", 0) == 0 && p.rw == 1280u && p.rh == 720u && p.uw == 1920u && p.uh == 1080u && p.uw == p.alignedUW && p.uh == p.alignedUH &&
            p.depthReversed && p.lowResMV && !p.jitteredMV && std::abs(p.jitter[0]) <= 1.f && std::abs(p.jitter[1]) <= 1.f &&
            session->kernels.count("pre_tile_inline") && session->kernels.count("post_wide") && lite_pre_tile_fits(*session, p) && lite_post_tile_fits(*session, p);
        const bool inlineColor = pairWide || (supportsApple10_ && options.modelLite && !rgGeom.active &&''' % GRAPH),
    (RUNTIME, '            lite_post_tile_fits(*session, p);\n        const bool prepareColor', '            lite_post_tile_fits(*session, p));\n        const bool prepareColor'),
    (RUNTIME, 'if (inlineColor && (name == "pre" || name == "post")) {',
     '''if (pairWide && name == "post") {
                        stage = "post_wide";
                        groups = MTLSizeMake(p.uw / 64u, ceil_div(p.uh, 16), 1);
                        view.widePost = true;
                    } else if (inlineColor && (name == "pre" || name == "post")) {'''),
    (SESSION, '(stage == "post_mpp" || k.preTensorProjection)', '(stage == "post_mpp" || stage == "post_wide" || k.preTensorProjection)'),
    (SESSION, '![entry[@"library"] isEqual:@"post_wide.metallib"] ||', '![@[@"post_wide.metallib", @"post_wide.metal"] containsObject:entry[@"library"] ?: @""] ||'),
    (SESSION, 'auto lib = [device_ newLibraryWithURL:[NSURL fileURLWithPath:ns(dir + "/post_wide.metallib")] error:&error];',
     '''id<MTLLibrary> lib = nil;
    if ([entry[@"library"] isEqual:@"post_wide.metal"]) {
        auto options = [MTLCompileOptions new];
        options.languageVersion = MTLLanguageVersion4_0;
        auto text = [NSString stringWithContentsOfFile:ns(dir + "/post_wide.metal") encoding:NSUTF8StringEncoding error:&error];
        lib = text ? [device_ newLibraryWithSource:text options:options error:&error] : nil;
    } else lib = [device_ newLibraryWithURL:[NSURL fileURLWithPath:ns(dir + "/post_wide.metallib")] error:&error];''')]


def apply(out):
    """Changes the copy in the folder `out` that build.sh has just made. All or nothing; another version of the port stays as it is."""
    out = Path(out)
    files = {n: (out/n).read_text() for n in (RUNTIME, SESSION) if (out/n).is_file()}
    if len(files) != 2 or 'pairWide' in files[RUNTIME]:              # WinMac's own copy of v4.8 has the first part already
        edits = [e for e in EDITS if e[0] == SESSION] if len(files) == 2 else []
    else:
        edits = EDITS
    for name, old, new in edits:
        if files[name].count(old) != 1:
            return False
        files[name] = files[name].replace(old, new)
    for name, text in files.items():
        (out/name).write_text(text)
    return bool(edits)


if __name__ == '__main__':
    sys.exit(not (len(sys.argv) == 2 and make(sys.argv[1])))
