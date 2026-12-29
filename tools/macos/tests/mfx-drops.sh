#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Raindrops do not take what is around them along in MetalFX's picture (WINMAC_METALFX_DROPS, tools/metal/bridge/mfx-drops.h). First the lines that decide,
# then both kernels, run as C++ on made-up pictures: a read outside a picture stops the test. No graphics chip is asked for anything.
set -eu
cd "$(dirname "$0")/../../.."
check=$(mktemp "${TMPDIR:-/tmp}/winmac-mfx-drops.XXXXXX")
text=$(mktemp "${TMPDIR:-/tmp}/winmac-mfx-drops.XXXXXX")
trap 'rm -f "$check" "$text"' EXIT
clang -std=c11 -Wall -Werror -x c -o "$check" - <<'C'
#include <assert.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include "tools/metal/bridge/mfx-drops.h"
DROP_MATH

int main(int argc, char **argv)
{
    // It goes past what is beside it, by the least or more, and rather along itself than across.
    assert(drop_past(0, -88, 8) && drop_past(16, -88, 8) && drop_past(0, 8, 8) && drop_past(-40, 40, 8) && !drop_past(0, -7.9f, 8) && !drop_past(0, 0, 8));
    assert(!drop_past(88, 0, 8) && !drop_past(-60, 40, 8) && !drop_past(9, 1, 8) && drop_past(5, 7, 8) && !drop_past(5, 6, 8));
    // What is no number, and what a title writes where it does not know.
    const float none[] = { NAN, INFINITY, -INFINITY, 65504, -65504 };
    for (int i = 0; i < 5; i++) assert(!drop_past(none[i], 0, 8) && !drop_past(0, none[i], 8) && !drop_past(none[i], none[i], 8));
    // As far away as the farther side, and only if it is nearer than both.
    assert(drop_depth(0.03f, 0.007f, 0.006f) == 0.006f && drop_depth(0.03f, 0.04f, 0.006f) == 0.03f && drop_depth(0.001f, 0.007f, 0.006f) == 0.001f && drop_depth(0.03f, 0, 0) == 0);
    assert(drop_reach(544) == 2 && drop_reach(720) == 2 && drop_reach(1080) == 3 && drop_reach(1440) == 4 && drop_reach(2160) == 6);
    // What the pass is told. Only where near is 1, and with a motion as large as the picture.
    struct drop_args a;
    assert(sizeof a == 32 && drop_fit(&a, 0x29, 1280, 720, 1280, 720, 1280, 720, 1, -1, 0.05f));
    assert(a.w == 1280 && a.h == 720 && a.scale_x == 1 && a.scale_y == -1 && a.least == 8 && fabsf(a.far_z - 0.0025f) < 1e-7f);
    assert(drop_fit(&a, 0x29, 1920, 1080, 1920, 1080, 1920, 1088, 1, 1, 0.05f) && a.least == 12);
    assert(drop_fit(&a, 0x29, 1280, 720, 1280, 720, 1280, 720, 1, 1, 0) && a.far_z == 0 && drop_fit(&a, 0x29, 1280, 720, 1280, 720, 1280, 720, 1, 1, NAN) && a.far_z == 0);
    assert(drop_fit(&a, 0x29, 1280, 720, 1280, 720, 1280, 720, 1, 1, INFINITY) && a.far_z == 0);
    assert(!drop_fit(&a, 0x21, 1280, 720, 1280, 720, 1280, 720, 1, 1, 0.05f) && !drop_fit(&a, 0x2b, 1280, 720, 1280, 720, 1920, 1080, 1, 1, 0.05f));
    assert(!drop_fit(&a, 0x29, 1280, 720, 1279, 720, 1280, 720, 1, 1, 0.05f) && !drop_fit(&a, 0x29, 1280, 720, 1280, 720, 1280, 719, 1, 1, 0.05f));
    assert(!drop_fit(&a, 0x29, 0, 720, 1280, 720, 1280, 720, 1, 1, 0.05f) && !drop_fit(&a, 0x29, 1280, 720, 1280, 720, 1280, 720, NAN, 1, 0.05f));
    FILE *to = fopen(argv[argc - 1], "w");
    assert(argc == 2 && to && fputs(DROP_SOURCE, to) >= 0 && !fclose(to));
}
C
"$check" "$text"
if xcrun -sdk macosx -f metal > /dev/null 2>&1; then
    xcrun -sdk macosx metal -Wall -Werror -fno-fast-math -x metal -c -o "$check" "$text"
fi

# As much of Metal's language as the two kernels use, for the processor.
{
    cat <<'CXX'
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <algorithm>
#include <vector>
typedef uint32_t uint;
#define constant const
#define kernel static
#define must(x) do { if (!(x)) { fprintf(stderr, "mfx-drops.sh: line %d: %s\n", __LINE__, #x); exit(1); } } while (0)
template <class T> struct V2 { T x, y; V2(T a) : x(a), y(a) {} V2(T a, T b) : x(a), y(b) {} template <class U> explicit V2(V2<U> o) : x((T)o.x), y((T)o.y) {} V2() = default; };
typedef V2<float> float2; typedef V2<uint> uint2; typedef V2<int> int2; typedef V2<bool> bool2;
struct float4 { union { struct { float x, y, z, w; }; struct { float r, g, b, a; }; float2 xy; }; float4() = default; float4(float a, float c, float d, float e) : x(a), y(c), z(d), w(e) {} };
static float2 operator*(float2 a, float2 b) { return { a.x * b.x, a.y * b.y }; }
static float2 operator-(float2 a, float2 b) { return { a.x - b.x, a.y - b.y }; }
static int2 operator*(int2 a, int b) { return { a.x * b, a.y * b }; }
static int2 operator-(int2 a, int2 b) { return { a.x - b.x, a.y - b.y }; }
static int2 operator+(int2 a, int2 b) { return { a.x + b.x, a.y + b.y }; }
static int2 max(int2 a, int2 b) { return { std::max(a.x, b.x), std::max(a.y, b.y) }; }
static int2 min(int2 a, int2 b) { return { std::min(a.x, b.x), std::min(a.y, b.y) }; }
static bool2 operator>=(uint2 a, uint2 b) { return { a.x >= b.x, a.y >= b.y }; }
static bool any(bool2 a) { return a.x || a.y; }
namespace access { enum { read, write }; }
struct Store { uint w, h; std::vector<float4> p; Store(uint a, uint b) : w(a), h(b), p(a * b, float4(0, 0, 0, 0)) {} float4 &at(uint x, uint y) { must(x < w && y < h); return p[y * w + x]; } };
template <class T, int A> struct texture2d { Store *s; float4 read(uint2 p) const { return s->at(p.x, p.y); } void write(float4 v, uint2 p) { s->at(p.x, p.y) = v; } };
template <class T, int A> struct depth2d { Store *s; float read(uint2 p) const { return s->at(p.x, p.y).x; } };
CXX
    sed -e '/^#include <metal_stdlib>$/d' -e '/^using namespace metal;$/d' -e 's/\[\[[a-z_]*([0-9])\]\]//g; s/\[\[[a-z_]*\]\]//g' "$text"
    cat <<'CXX'
static uint W = 96, H = 54;
struct Scene { Store deep, motion, laid; Scene() : deep(W, H), motion(W, H), laid(W, H) {}
    void run(float least, float far_z, float sx = 1, float sy = 1) { Args a = { { W, H }, { sx, sy }, least, far_z, { 0, 0 } };
        for (int which = 0; which < 2; which++) { laid = Store(W, H); for (uint y = 0; y < (H + 7) / 8 * 8; y++) for (uint x = 0; x < (W + 7) / 8 * 8; x++) { if (which) mfx_drops_r32f(Picture{&deep}, Picture{&motion}, {&laid}, a, uint2(x, y)); else mfx_drops(Deep{&deep}, Picture{&motion}, {&laid}, a, uint2(x, y)); }
            check(); } }
    void (*rule)(Scene &, uint, uint); void check() { for (uint y = 0; y < H; y++) for (uint x = 0; x < W; x++) rule(*this, x, y); }
    void fill(float z, float mx, float my) { for (uint y = 0; y < H; y++) for (uint x = 0; x < W; x++) { deep.at(x, y).x = z; motion.at(x, y) = float4(mx, my, 0, 0); } }
    void put(uint x, uint y, float z, float mx, float my) { deep.at(x, y).x = z; motion.at(x, y) = float4(mx, my, 0, 0); } };
int main()
{
    Scene s;
    // A street that stands still and drops in front of it: one point wide, two points wide, at the rims, and one that falls sideways. Only they are put back.
    s.fill(0.006f, 0, 0);
    for (uint y = 10; y < 24; y++) s.put(30, y, 0.035f, 16, -88);
    for (uint y = 30; y < 40; y++) { s.put(50, y, 0.05f, 0, -60); s.put(51, y, 0.05f, 0, -60); }
    for (uint y = 0; y < 5; y++) { s.put(0, y, 0.03f, 0, -40); s.put(W - 1, H - 1 - y, 0.03f, 0, -40); }
    for (uint x = 60; x < 75; x++) s.put(x, 45, 0.04f, 50, 3);
    s.rule = [](Scene &s, uint x, uint y) { const bool rim = x == 0 && y < 5; if (rim || (x == W - 1 && y >= H - 5)) return; must(s.laid.at(x, y).x == 0.006f); };
    s.run(8, 0.0025f);
    // The same with the title's numbers in parts of the picture.
    for (auto &m : s.motion.p) { m.x /= 1280; m.y /= -720; }
    s.run(8, 0.0025f, 1280, -720);
    // Switched off for a while, the depth is what it was to the last bit; and so it is where nothing falls: a car that passes, its edge, a fence one walks
    // past whose wires are as thin as a drop but slow, and a drop farther away than anything is looked at.
    s.rule = [](Scene &s, uint x, uint y) { must(s.laid.at(x, y).x == s.deep.at(x, y).x); };
    s.run(8, 2, 1280, -720);
    s.fill(0.004f, -3, 0.2f);
    for (uint y = 20; y < 40; y++) for (uint x = 20; x < 60; x++) s.put(x, y, 0.01f, -40, 1);
    for (uint x = 0; x < W; x += 9) for (uint y = 0; y < 18; y++) s.put(x, y, 0.02f, -9, 0.6f);
    // A post beside the road and a wire above it, thin, near and faster than any drop: they go across themselves.
    for (uint y = 0; y < H; y++) s.put(80, y, 0.05f, 120, 30);
    for (uint x = 0; x < W; x++) if (x < 78 || x > 82) s.put(x, 51, 0.05f, 20, -90);
    for (uint y = 42; y < 49; y++) for (uint x = 66; x < 75; x++) s.put(x, y, 0.001f, -3, 0.2f);
    s.put(70, 45, 0.0024f, 0, -80);
    s.run(8, 0.0025f);
    // What a title writes where it knows no motion moves nothing.
    s.fill(0.006f, 0, 0);
    s.put(20, 20, 0.03f, NAN, NAN); s.put(40, 20, 0.03f, 65504, 65504); s.put(60, 20, 0.03f, -INFINITY, 0);
    s.run(8, 0.0025f);
    // A wire along the road one drives on goes along itself, and that is taken for a drop: it gets the depth of what is behind it, and nothing beside it gets another one.
    s.fill(0.006f, -20, 1);
    for (uint x = 0; x < W; x++) s.put(x, 25, 0.04f, -90, 3);
    s.rule = [](Scene &s, uint x, uint y) { must(s.laid.at(x, y).x == 0.006f); };
    s.run(8, 0.0025f);
    // Rain while the world runs past: the drops move against the street, not against the screen.
    s.fill(0.006f, -60, 4);
    for (uint y = 10; y < 24; y++) s.put(30, y, 0.035f, -52, -70);
    s.rule = [](Scene &s, uint x, uint y) { must(s.laid.at(x, y).x == 0.006f); };
    s.run(8, 0.0025f);
    // Something wider falls as well. Its rim is the nearest of it and has the street on one side, but its own inside on the other: it is no drop.
    for (uint y = 10; y < 24; y++) for (uint x = 0; x < 4; x++) { s.put(60 + x, y, x ? 0.015f : 0.02f, -20, -50); s.put(43 - x, y, x ? 0.015f : 0.02f, -20, -50); }
    s.rule = [](Scene &s, uint x, uint y) { const bool own = y >= 10 && y < 24 && ((x >= 60 && x < 64) || (x >= 40 && x < 44)); must(s.laid.at(x, y).x == (own ? s.deep.at(x, y).x : 0.006f)); };
    s.run(8, 0.0025f);
    for (auto &m : s.motion.p) { m.x /= 1280; m.y /= -720; }
    s.run(8, 0.0025f, 1280, -720);
    puts("Raindrop checks passed");
}
CXX
} | clang++ -std=c++20 -O1 -fsanitize=undefined -fno-sanitize-recover=undefined -Wall -Wno-unused-function -Wno-nested-anon-types -Wno-gnu-anonymous-struct -include cmath -x c++ -o "$check" -
"$check"
