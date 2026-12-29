#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# The marks of a made picture (tools/metal/bridge/fg-marks.h) are found all over the interface's plane, in 16:9 and in every other shape the picture can have.
# The steps that look for them run here on the processor, and what sets them up runs against stand-ins: nothing is done on the graphics chip.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="${1:-$root/tools/metal/bridge}"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-marks.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

# The program as the bridge puts it together.
{
    printf '%s\n' '#import <Foundation/Foundation.h>' '#include <stdio.h>' 'int main(void) { fputs((' '#define FG_MARKS_LINES' '#include "fg-marks.h"' ').UTF8String, stdout); }'
} > "$tmp/lines.m"
/usr/bin/clang -fobjc-arc -I"$bridge" -framework Foundation "$tmp/lines.m" -o "$tmp/lines"
"$tmp/lines" > "$tmp/marks.metal"

# Metal takes it, with what the bridge has in front of it.
if xcrun --find metal > /dev/null 2>&1; then
    {
        printf '%s\n' '#include <metal_stdlib>' 'using namespace metal;' 'struct V { float4 position [[position]]; float2 uv; };' 'float4 overlay_sum(texture2d<float> plane, float2 uv);' \
            'float4 overlay_sum(texture2d<float> plane, float2 uv) { constexpr sampler s(filter::linear); return plane.sample(s, uv); }'
        cat "$tmp/marks.metal"
    } > "$tmp/whole.metal"
    xcrun metal -Wno-unused-variable -c "$tmp/whole.metal" -o "$tmp/whole.air" 2> "$tmp/said" || { cat "$tmp/said" >&2; exit 1; }
fi

# Its first three steps and where a pixel's mark is looked up, as C++.
{
    cat <<'CPP'
#include <algorithm>
#include <cassert>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <vector>
#define kernel
#define device
#define constant const
typedef uint32_t uint;
typedef uint8_t uchar;
typedef float half;
typedef unsigned long long ulong64;
#define ulong ulong64
typedef uint32_t atomic_uint;
enum { memory_order_relaxed };
struct float2 { float x, y; float2() {} float2(float a, float b) : x(a), y(b) {} template <class T> explicit float2(T v) : x(float(v.x)), y(float(v.y)) {} };
static float2 operator+(float2 a, float2 b) { return float2(a.x + b.x, a.y + b.y); }
static float2 operator*(float2 a, float2 b) { return float2(a.x * b.x, a.y * b.y); }
static float2 operator*(float2 a, float b) { return float2(a.x * b, a.y * b); }
static float2 operator/(float2 a, float b) { return float2(a.x / b, a.y / b); }
static float2 ceil(float2 a) { return float2(std::ceil(a.x), std::ceil(a.y)); }
struct uint2 { uint x, y; };
struct int2 { int x, y; int2(int v) : x(v), y(v) {} int2(int a, int b) : x(a), y(b) {} explicit int2(float2 v) : x(int(v.x)), y(int(v.y)) {} };
static int2 clamp(int2 v, int2 a, int2 b) { return int2(std::min(std::max(v.x, a.x), b.x), std::min(std::max(v.y, a.y), b.y)); }
static int max(int a, int b) { return std::max(a, b); }
static int min(int a, int b) { return std::min(a, b); }
static float max(float a, float b) { return std::max(a, b); }
static int ctz(ulong v) { return v ? __builtin_ctzll(v) : 64; }
static int clz(ulong v) { return v ? __builtin_clzll(v) : 64; }
static uint atomic_fetch_add_explicit(atomic_uint *p, uint v, int) { uint was = *p; *p += v; return was; }
static uint atomic_fetch_or_explicit(atomic_uint *p, uint v, int) { uint was = *p; *p |= v; return was; }
namespace coord { enum { pixel }; }
namespace filter { enum { linear }; }
namespace address { enum { clamp_to_zero }; }
struct sampler { constexpr sampler(int, int, int) {} };
// A plane that has something in these rectangles, whole pixels, and nothing outside of itself.
struct Rect { int x0, y0, x1, y1; };
static std::vector<Rect> drawn;
static int wide, high;
static float at_pixel(int x, int y)
{
    if (x < 0 || y < 0 || x >= wide || y >= high) return 0;
    for (const Rect &r : drawn) if (x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1) return 1;
    return 0;
}
struct Alpha { float a; };
template <class T> struct texture2d {
    Alpha sample(sampler, float2 p) const
    {
        const float x = p.x - 0.5f, y = p.y - 0.5f;
        const int l = int(std::floor(x)), o = int(std::floor(y));
        const float h = x - l, v = y - o;
        return { (at_pixel(l, o) * (1 - h) + at_pixel(l + 1, o) * h) * (1 - v) + (at_pixel(l, o + 1) * (1 - h) + at_pixel(l + 1, o + 1) * h) * v };
    }
};
CPP
    sed -E 's/\[\[[^]]*\]\]//g; s/([0-9])h/\1f/g' "$tmp/marks.metal" | sed '/^kernel void mk_sums(/,/^}/d; /^static bool mk_same(/,/^}/d; /^static bool mk_whole(/,/^}/d; /^static float mk_odd(/,/^}/d; /^static bool mk_finite(/d
        /^kernel void mk_match(/,/^}/d; /^static float4 mk_shown(/,$d'
    cat <<'CPP'
static std::vector<uchar> hint, goes;
static std::vector<uint> bits;
static MkMarks now;
static MkGoing going;
// The three steps over a plane of this size, whose rows of tiles are `down`. What was in the buffers before is never what they should hold.
static void look(int w, int h, int down)
{
    wide = w; high = h;
    MkAsk a;
    memset(&a, 0, sizeof a);
    a.size = float2(w, h);
    a.side = float(w) / 120;
    a.down = down;
    hint.assign(120 * 80, 1); goes.assign(120 * 80, 9); bits.assign(4 * 80, ~0u);
    const texture2d<half> coarse; const texture2d<float> plane;
    for (uint y = 0; y < uint(down); y++) for (uint x = 0; x < 120; x++) mk_glance(coarse, a, hint.data(), goes.data(), now, going, bits.data(), uint2{x, y});
    for (uint y = 0; y < uint(down); y++) for (uint x = 0; x < 120; x++) mk_tiles(plane, a, hint.data(), bits.data(), uint2{x, y});
    for (uint y = 0; y < uint(down); y++) for (uint x = 0; x < 120; x++) mk_marks(a, now, bits.data(), uint2{x, y});
    for (size_t i = 120 * down; i < goes.size(); i++) assert(goes[i] == 9 && hint[i] == 1);     // nothing beyond its rows
    // Every pixel's tile is one of those, also the last row's.
    goes.assign(goes.size(), 0);
    goes[120 * down - 1] = 7;
    assert(mk_goes(goes.data(), a, float2(0.99999f, 0.99999f)) == 7u && mk_goes(goes.data(), a, float2(1.0f, 1.0f)) == 7u && mk_goes(goes.data(), a, float2(0.0f, 0.0f)) == 0u);
}
// The mark that has all of a rectangle, but for the outermost pixels: there is one look for each 4 x 4.
static const MkMark *mark_of(const Rect &r)
{
    const float side = float(wide) / 120;
    for (uint i = 0; i < now.count && i < 64; i++) {
        const MkMark &m = now.at[i];
        if (m.left <= int((r.x0 + 4) / side) && m.top <= int((r.y0 + 4) / side) && m.left + m.wide > int((r.x1 - 5) / side) && m.top + m.high > int((r.y1 - 5) / side)) return &m;
    }
    return nullptr;
}
int main(int argc, char **argv)
{
    int w, h, down;
    assert(argc == 4 && sscanf(argv[1], "%d", &w) == 1 && sscanf(argv[2], "%d", &h) == 1 && sscanf(argv[3], "%d", &down) == 1);
    // A mark of 40 x 40 pixels at the top, in the middle and at the very bottom, in the corners too; then one of them in every place of a column in turn.
    drawn = { { 0, 0, 40, 40 }, { w - 40, 0, w, 40 }, { w / 2, h / 2, w / 2 + 40, h / 2 + 40 }, { 0, h - 40, 40, h }, { w - 40, h - 40, w, h } };
    look(w, h, down);
    assert(now.count == drawn.size());
    for (const Rect &r : drawn) assert(mark_of(r));
    for (int y = 0; y + 40 <= h; y += 37) {
        drawn = { { 700, y, 740, y + 40 } };
        look(w, h, down);
        assert(now.count == 1 && mark_of(drawn[0]));
    }
    // What reaches from the top to the bottom is none.
    drawn = { { 500, 0, 540, h } };
    look(w, h, down);
    assert(now.count == 0);
    drawn.clear();
    look(w, h, down);
    assert(now.count == 0);
}
CPP
} > "$tmp/marks.cpp"
/usr/bin/clang++ -std=c++17 -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -Wall -Wno-unused-function -Wno-unused-variable "$tmp/marks.cpp" -o "$tmp/marks"

# What asks for it: how many rows it has each step look at for a plane, and whether its buffers are long enough.
{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef uint64_t u64;
static id<MTLDevice> device;
static id<MTLFence> fence;
static id<MTLFunction> fg_guard_fn[3];
static struct { int on; } hdr_now;
static id<MTLRenderPipelineState> hdr_mark(int which) { (void)which; return nil; }
static int fg_clean(void) { return 1; }
static void make_resident(id<MTLBuffer> b) { (void)b; }
#include "fg-marks.h"
static NSMutableArray *grids;
static struct mk_ask asked;
@interface Fake : NSObject
@property NSUInteger width, height, usage, length, maxTotalThreadsPerThreadgroup;
@end
@implementation Fake { NSMutableData *own; }
- (id)newBufferWithLength:(NSUInteger)n options:(MTLResourceOptions)o { (void)o; Fake *b = [Fake new]; b.length = n; b->own = [NSMutableData dataWithLength:n]; return b; }
- (void *)contents { return own.mutableBytes; }
- (id)computeCommandEncoder { return self; }
- (void)waitForFence:(id)f { (void)f; }
- (void)updateFence:(id)f { (void)f; }
- (void)setBytes:(const void *)b length:(NSUInteger)n atIndex:(NSUInteger)i { assert(n == sizeof asked && i == 0); memcpy(&asked, b, n); }
- (void)setBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i { (void)b; (void)o; (void)i; }
- (void)setTexture:(id)t atIndex:(NSUInteger)i { (void)t; (void)i; }
- (void)setComputePipelineState:(id)p { (void)p; }
- (void)memoryBarrierWithScope:(MTLBarrierScope)s { (void)s; }
- (void)dispatchThreads:(MTLSize)n threadsPerThreadgroup:(MTLSize)g { (void)g; [grids addObject:[NSString stringWithFormat:@"%lux%lu", (unsigned long)n.width, (unsigned long)n.height]]; }
- (void)dispatchThreadgroups:(MTLSize)n threadsPerThreadgroup:(MTLSize)g { (void)g; [grids addObject:[NSString stringWithFormat:@"%lu groups", (unsigned long)n.width]]; }
- (void)endEncoding { }
@end
static id sized(NSUInteger w, NSUInteger h) { Fake *t = [Fake new]; t.width = w; t.height = h; t.usage = MTLTextureUsageShaderRead; return t; }
int main(int argc, char **argv)
{
    @autoreleasepool {
        unsigned long w, h, want;
        assert(argc == 4 && sscanf(argv[1], "%lu", &w) == 1 && sscanf(argv[2], "%lu", &h) == 1 && sscanf(argv[3], "%lu", &want) == 1);
        Fake *all = [Fake new];
        all.maxTotalThreadsPerThreadgroup = 1024;
        device = (id)all;
        for (int i = 0; i < MK_STEPS; i++) mk_run[i] = (id)all;
        grids = [NSMutableArray new];
        const int found = marks_find((id)all, sized(w, h), sized(1280, 800), 1, 1, 1280, 800, 1, 0);
        assert(found == (want != 0));
        if (!want) return 0;
        NSString *grid = [NSString stringWithFormat:@"120x%lu", want];
        assert(([grids isEqual:@[ grid, grid, grid, @"64 groups", @"64x1" ]]));
        assert(asked.down == (int)want && asked.size[0] == w && asked.size[1] == h && asked.side == (float)w / 120);
        assert(mk.hint.length >= 120 * want && mk.goes.length >= 120 * want && mk.bits.length >= 16 * want);
        assert(asked.side * want >= h && asked.side * (want - 1) < h);
    }
}
OBJC
} > "$tmp/ask.m"
/usr/bin/clang -fobjc-arc -Wall -Wno-unused-function -Wno-objc-method-access -I"$bridge" -framework Foundation -framework Metal "$tmp/ask.m" -o "$tmp/ask"

# The interface's planes: the title's own, as it always was looked at, then those of 16:10 and 21:9 (crates/winmac-loader/src/shape.rs). The last is too high.
for plane in "3840 2160 68" "1920 1080 68" "3840 2400 75" "5120 2160 51" "5160 2160 51" "5184 2160 50"; do
    # shellcheck disable=SC2086
    "$tmp/ask" $plane
    # shellcheck disable=SC2086
    "$tmp/marks" $plane
done
"$tmp/ask" 3840 2440 0
echo "The marks of made pictures: tests passed"
