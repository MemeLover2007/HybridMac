#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# What moves in MetalFX's picture is sharpened, what stands is not (WINMAC_METALFX_MOTION_SHARP, tools/metal/bridge/mfx-motion.h). First the lines that
# decide, then the whole kernels, run as C++ on made-up pictures: a read outside a picture stops the test. The bridge's own mfx_finish runs beside them. No
# graphics chip is asked for anything.
set -eu
cd "$(dirname "$0")/../../.."
bridge=tools/macos/metal-bridge.sh
check=$(mktemp "${TMPDIR:-/tmp}/winmac-mfx-motion.XXXXXX")
text=$(mktemp "${TMPDIR:-/tmp}/winmac-mfx-motion.XXXXXX")
trap 'rm -f "$check" "$text"' EXIT
{
cat <<'C'
#include <assert.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "tools/metal/bridge/mfx-motion.h"
MFX_MOTION_MATH

static int near(double a, double b, double by) { return fabs(a - b) <= by; }
typedef uint64_t u64;
struct picture { int textureType; unsigned usage; unsigned long width, height, pixelFormat; };
enum { MTLTextureType2D = 2, MTLTextureUsageShaderRead = 1 };
static int mfx_motion_ready(void) { return 1; }
static int mfx_motion_now(void) { return 1; }
C
# from the header: whether a picture is sharpened, with the name of a class in place of the scaler
sed -n '/^static int mfx_motion_on(/,/^}/p' tools/metal/bridge/mfx-motion.h | sed -e 's/id<MTLTexture>/const struct picture/g' -e 's/id<MTLFXTemporalScaler>/const char */' -e 's/object_getClassName(scaler)/scaler/'
cat <<'C'

int main(int argc, char **argv)
{
    // KIND...: what a point gets at most that moves, behind one scaler of each kind after the other
    if (argc > 2) {
        for (int k = 2; k < argc; k++) {
            struct mfx_motion_args a = { 0 };
            const struct picture motion = { MTLTextureType2D, MTLTextureUsageShaderRead, 1280, 720, 65 }, target = { MTLTextureType2D, 3, 1920, 1080, 115 };
            const int on = mfx_motion_on(&a, argv[k], motion, target, -1, 0, 0x29, 0, 0.05f, 1280, 720, 1920, 1080, 1280, -720, 1);
            printf("%s%g", k > 2 ? " " : "", on ? (double)a.most : 0.0);
        }
        puts("");
        return 0;
    }
    // How much a point gets that goes the same way as the three around it: nothing at rest, and nothing for the crumbs that are left over when a title reckons
    // its motion; all of it from a slow walk on, and no step between.
    #define TOGETHER(went) mfx_share(4 * (went) * (went), 0, 1920)
    assert(TOGETHER(0.0f) == 0 && TOGETHER(0.03f) == 0 && TOGETHER(0.3f) > 0.9999f && TOGETHER(900.0f) == 1 && near(TOGETHER(0.165f), 0.5, 1e-5));
    float last = 0;
    for (float went = 0; went < 1; went += 0.001f) {
        const float share = TOGETHER(went);
        assert(share >= last && share <= 1 && share - last < 0.007f);
        last = share;
    }
    // One that is no number, endless, or farther than the picture is wide is a title's way to say that it does not know.
    const float none[] = { NAN, INFINITY, 1920.0f * 1920, 1e8f };
    for (int i = 0; i < 4; i++) assert(mfx_share(none[i], 0, 1920) == 0);
    // Where the four go different ways: less and less from a twentieth of their way on, nothing from a quarter of it on, and no step between.
    last = 1;
    for (float apart = 0; apart < 1; apart += 0.0005f) {
        const float share = mfx_share(4, apart, 1920);
        assert(share <= last && last - share < 0.004f && (apart > 0.0649f || share > 0.9999f) && (apart < 0.3251f || share == 0));
        last = share;
    }
    // The light of one point between four others: nothing without strength or beside its like, more with more; the lightest and the darkest stay.
    assert(near(mfx_gain(1, 0.8f, 0.8f, 0.8f, 0.8f, 0), 1, 1e-6) && near(mfx_gain(1, 1, 1, 1, 1, 1), 1, 1e-6));
    assert(mfx_gain(1, 1.2f, 0.8f, 1.04f, 0.8f, 1) > mfx_gain(1, 1.2f, 0.8f, 1.04f, 0.8f, 0.5f) && mfx_gain(1, 1.2f, 0.8f, 1.04f, 0.8f, 0.5f) > 1.001f);
    assert(near(mfx_gain(1, 0.8f, 0.8f, 0.8f, 0.8f, 1), 1, 1e-6) && near(mfx_gain(0.8f, 1, 1, 1, 1, 1), 1, 1e-6));
    // Black, a light without an end, one that is no number: nothing changes, neither there nor beside it. Below black counts as black.
    assert(mfx_gain(0, 1, 1, 1, 1, 1) == 1 && mfx_gain(-1, 1, 1, 1, 1, 1) == 1 && mfx_gain(1, -5, 0.5f, 2, 1, 1) == mfx_gain(1, 0, 0.5f, 2, 1, 1));
    const float ends[] = { INFINITY, -INFINITY, NAN };
    for (int i = 0; i < 3; i++) assert(mfx_gain(ends[i], 1, 1, 1, 1, 1) == 1 && mfx_gain(1, ends[i], 0.5f, 2, 1, 1) == 1 && mfx_gain(1, 0.5f, 2, 1, ends[i], 1) == 1);
    // The switch: 0 is off, a number the most, and what is no number counts as not set.
    assert(mfx_motion_asked(NULL) == -1 && mfx_motion_asked("") == -1 && mfx_motion_asked("1") == 1 && mfx_motion_asked("0") == 0 && mfx_motion_asked("0.0") == 0);
    assert(near(mfx_motion_asked("0.6"), 0.6, 1e-6) && mfx_motion_asked("7") == 1 && mfx_motion_asked("-1") == 0 && mfx_motion_asked("on") == -1 && mfx_motion_asked("0.5x") == -1 && mfx_motion_asked("nan") == -1);
    // What the pass is told. The title counts in points of its own picture, the kernel in points of the screen.
    struct mfx_motion_args a;
    #define FIT(most, own, base, flags, anew, exposure, iw, ih, mw, mh, sx, sy) mfx_motion_fit(&a, most, own, base, flags, anew, exposure, iw, ih, 1920, 1080, mw, mh, sx, sy)
    assert(FIT(1, -1, 0, 0x29, 0, 0.05f, 1280, 720, 1280, 720, 1280, -720));
    assert(a.w == 1920 && a.h == 1080 && near(a.step_x * 1920, 1280, 1e-3) && near(a.step_y * 1080, 720, 1e-3) && a.scale_x == 1920 && a.scale_y == -1080);
    assert(a.base == 0 && a.most == 1 && a.exposure == 0.05f);
    assert(sizeof a == 40);
    // Motion in a picture of the output's size, and a picture with room to spare.
    assert(FIT(1, -1, 0, 0x2, 0, 1, 1280, 720, 1920, 1080, 1, 1) && a.step_x == 1 && a.step_y == 1 && a.scale_x == 1.5f);
    assert(FIT(1, -1, 0, 0, 0, 1, 960, 544, 1280, 720, 1, 1) && a.step_x == 0.5f && near(a.step_y * 1080, 544, 1e-3));
    assert(!FIT(1, -1, 0, 0, 0, 1, 1280, 720, 1279, 720, 1, 1) && !FIT(1, -1, 0, 0x2, 0, 1, 1280, 720, 1280, 720, 1, 1) && !FIT(1, -1, 0, 0, 0, 1, 0, 720, 1280, 720, 1, 1));
    // Where the motion tells nothing there is only the sharpening that is everywhere, and mostly that is none: with the shift of the camera in it nothing would
    // ever stand still, with a factor that is no number everything would, and behind a cut it tells of the picture before.
    assert(!FIT(1, -1, 0, 0x4, 0, 1, 1280, 720, 1280, 720, 1, 1) && !FIT(1, -1, 0, 0, 0, 1, 1280, 720, 1280, 720, NAN, 1) && !FIT(1, -1, 0, 0, 1, 1, 1280, 720, 1280, 720, 1, 1));
    assert(FIT(1, 0.4f, 0.4f, 0x4, 0, 1, 1280, 720, 1280, 720, 1, 1) && a.most == 0.4f && FIT(1, 0.4f, 0.4f, 0, 1, 1, 1280, 720, 1280, 720, 1, 1) && a.most == 0.4f && a.base == 0.4f);
    // The player's own sharpness: 0 is none at all, less than what moves gets is the least there is, and as much or more is there everywhere.
    assert(!FIT(1, 0, 0, 0, 0, 1, 1280, 720, 1280, 720, 1, 1));
    assert(FIT(1, 0.4f, 0.4f, 0, 0, 1, 1280, 720, 1280, 720, 1, 1) && a.base == 0.4f && a.most == 1);
    assert(FIT(1, 1, 1, 0, 0, 1, 1280, 720, 1280, 720, 1, 1) && a.base == 1 && a.most == 1 && FIT(0.5f, 0.6f, 0.6f, 0, 0, 1, 1280, 720, 1280, 720, 1, 1) && a.base == 0.6f && a.most == 0.6f);
    // The title's own sharpness is no word of the player's.
    assert(FIT(1, -1, 0.2f, 0, 0, 1, 1280, 720, 1280, 720, 1, 1) && a.base == 0.2f);
    // An exposure that is none.
    assert(!FIT(1, -1, 0, 0, 0, 0, 1280, 720, 1280, 720, 1, 1) && !FIT(1, -1, 0, 0, 0, INFINITY, 1280, 720, 1280, 720, 1, 1) && !FIT(1, -1, 0, 0, 0, NAN, 1280, 720, 1280, 720, 1, 1));
    FILE *to = fopen(argv[argc - 1], "w");
    assert(argc == 2 && to && fputs(MFX_MOTION_SOURCE, to) >= 0 && !fclose(to));
}
C
} | clang -std=c11 -Wall -Werror -I. -x c -o "$check" -
"$check" "$text"
# By itself only behind the kind of scaler it was fitted to (mfx-kind.h): macOS has another one for an M5 with 20 GPU cores or more, and with 20 of them the kind changes with the size of
# the picture. A number holds behind every kind. The log says once what is off, and names the kind.
v4=_M4FXTemporalScalingEffectV4 bbr=_MFXTemporalScalingEffectBBR
is() { # value of the switch ("-": not set), the most behind V4, BBR, V4 again and one nobody knows, how often the log says that it is off
    [ "$1" = - ] && unset WINMAC_METALFX_MOTION_SHARP || export WINMAC_METALFX_MOTION_SHARP="$1"
    said=$("$check" kinds $v4 $bbr $v4 _MFXTemporalScalingEffectV5 2>&1)
    [ "$(printf '%s\n' "$said" | tail -1)" = "$2" ] && [ "$(printf '%s\n' "$said" | grep -c "MOTION_SHARP: off.*($bbr)")" = "$3" ] || { printf 'wrong with "%s": %s\n' "$1" "$said"; exit 1; }
}
is - '1 0 1 0' 1
is '' '1 0 1 0' 1
is on '1 0 1 0' 1
is 0.6 '0.6 0.6 0.6 0.6' 0
is 1 '1 1 1 1' 0
is 0 '0 0 0 0' 0
unset WINMAC_METALFX_MOTION_SHARP
if xcrun -sdk macosx -f metal > /dev/null 2>&1; then
    # By the rules the bridge asks for. No question for a number that is none may get lost: the fast rules mark every comparison as one that has none.
    xcrun -sdk macosx metal -Wall -Werror -fmetal-math-mode=relaxed -fmetal-math-fp32-functions=fast -x metal -S -emit-llvm -o "$check" "$text"
    [ "$(grep -c ' fcmp ' "$check")" -ge 4 ]
    [ "$(grep ' fcmp ' "$check" | grep -c -e fast -e nnan -e ninf)" = 0 ]
fi

# As much of Metal's language as the kernels use, for the processor; then the kernels, and mfx_finish out of the C strings in the bridge.
theirs() {
    sed -n '/^static id<MTLComputePipelineState> mfx_finish_pipeline(int idx)$/,/NSError \*error = nil;/p' "$bridge" | sed -n 's/^ *"\([^"].*\)\\n";*$/\1/p' |
        sed -n '/^struct Args {/p; /^static inline uint pack_rgb9e5(/,/^}/p; /^static inline float luma(/p; /^static inline float3 finite(/p; /^static inline float3 to_perceptual(/p; /^static inline float3 from_perceptual(/p
            /^static inline float3 cas_sample(/,/^}/p; /^kernel void mfx_finish(/,/^}/p; /^kernel void mfx_finish_rgb9e5(/,/^}/p'
}
theirs | grep -q 'dst.write(float4(cas_sample(src, p, a), c.a), p);'
{
    cat <<'CXX'
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <algorithm>
#include <type_traits>
#include <vector>
typedef uint32_t uint;
#define constant const
#define kernel static
template <class T> struct V2 {
    T x, y;
    V2() = default;
    V2(T a) : x(a), y(a) {}
    V2(T a, T b) : x(a), y(b) {}
    template <class U> explicit V2(V2<U> o) : x((T)o.x), y((T)o.y) {}
};
template <class T> struct V3 {
    union { T x, r; }; union { T y, g; }; union { T z, b; };
    V3() = default;
    V3(T a) : x(a), y(a), z(a) {}
    V3(T a, T c, T d) : x(a), y(c), z(d) {}
    template <class U> explicit V3(V3<U> o) : x((T)o.x), y((T)o.y), z((T)o.z) {}
};
template <class T> struct V4 {
    union { struct { T x, y, z, w; }; struct { T r, g, b, a; }; V2<T> xy; V3<T> rgb; };
    V4() = default;
    V4(T p, T q, T s, T t) : x(p), y(q), z(s), w(t) {}
    V4(V3<T> v, T t) : x(v.x), y(v.y), z(v.z), w(t) {}
};
typedef V2<float> float2; typedef V3<float> float3; typedef V4<float> float4;
typedef V2<uint> uint2; typedef V3<uint> uint3; typedef V4<uint> uint4; typedef V2<int> int2;
typedef V2<bool> bool2; typedef V3<bool> bool3;
template <class T> using Same = std::type_identity_t<T>;
#define EACH(op) \
    template <class T> V2<T> operator op(V2<T> a, V2<T> b) { return { (T)(a.x op b.x), (T)(a.y op b.y) }; } \
    template <class T> V2<T> operator op(V2<T> a, Same<T> b) { return a op V2<T>(b); } \
    template <class T> V3<T> operator op(V3<T> a, V3<T> b) { return { (T)(a.x op b.x), (T)(a.y op b.y), (T)(a.z op b.z) }; } \
    template <class T> V3<T> operator op(V3<T> a, Same<T> b) { return a op V3<T>(b); } \
    template <class T> V3<T> operator op(Same<T> a, V3<T> b) { return V3<T>(a) op b; }
EACH(+) EACH(-) EACH(*) EACH(/)
static float4 operator*(float4 a, float4 b) { return { a.x * b.x, a.y * b.y, a.z * b.z, a.w * b.w }; }
static float4 operator*(float4 a, float b) { return { a.x * b, a.y * b, a.z * b, a.w * b }; }
static float4 operator+(float4 a, float4 b) { return { a.x + b.x, a.y + b.y, a.z + b.z, a.w + b.w }; }
static bool2 operator>=(uint2 a, uint2 b) { return { a.x >= b.x, a.y >= b.y }; }
static bool any(bool2 v) { return v.x || v.y; }
static bool all(bool3 v) { return v.x && v.y && v.z; }
static bool3 isfinite(float3 v) { return { (bool)std::isfinite(v.x), (bool)std::isfinite(v.y), (bool)std::isfinite(v.z) }; }
static float3 select(float3 no, float3 yes, bool3 which) { return { which.x ? yes.x : no.x, which.y ? yes.y : no.y, which.z ? yes.z : no.z }; }
static float dot(float3 a, float3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
static float min(float a, float b) { return fminf(a, b); }
static float max(float a, float b) { return fmaxf(a, b); }
static int min(int a, int b) { return a < b ? a : b; }
static int max(int a, int b) { return a > b ? a : b; }
static uint min(uint a, uint b) { return a < b ? a : b; }
static uint2 min(uint2 a, uint2 b) { return { min(a.x, b.x), min(a.y, b.y) }; }
static uint3 min(uint3 a, uint3 b) { return { min(a.x, b.x), min(a.y, b.y), min(a.z, b.z) }; }
static float3 min(float3 a, float3 b) { return { min(a.x, b.x), min(a.y, b.y), min(a.z, b.z) }; }
static float3 max(float3 a, float3 b) { return { max(a.x, b.x), max(a.y, b.y), max(a.z, b.z) }; }
static float3 max(float3 a, float b) { return max(a, float3(b)); }
static float2 floor(float2 v) { return { floorf(v.x), floorf(v.y) }; }
static float3 floor(float3 v) { return { floorf(v.x), floorf(v.y), floorf(v.z) }; }
static float3 sqrt(float3 v) { return { sqrtf(v.x), sqrtf(v.y), sqrtf(v.z) }; }
template <class T, class F> static T as_type(F v) { T t; memcpy(&t, &v, sizeof t); return t; }
static int clamp(int v, int a, int b) { return min(max(v, a), b); }
static float clamp(float v, float a, float b) { return min(max(v, a), b); }
static float2 clamp(float2 v, float2 a, float2 b) { return { clamp(v.x, a.x, b.x), clamp(v.y, a.y, b.y) }; }
static float3 clamp(float3 v, float3 a, float3 b) { return min(max(v, a), b); }
static float3 clamp(float3 v, float a, float b) { return clamp(v, float3(a), float3(b)); }
enum class access { sample, read, write };
enum class coord { pixel }; enum class address { clamp_to_edge }; enum class filter { nearest }; enum class component { x, y };
struct sampler { constexpr sampler(coord, address, filter) {} };
struct Points { uint w, h; std::vector<float4> at; Points(uint w, uint h, float4 v = { 0, 0, 0, 0 }) : w(w), h(h), at(w * h, v) {} float4 &operator()(uint x, uint y) { return at[y * w + x]; } };
struct Words { uint w, h; std::vector<uint> at; Words(uint w, uint h) : w(w), h(h), at(w * h, 0u) {} };
template <class P> static size_t place(const P *of, uint2 p) { if (p.x < of->w && p.y < of->h) return p.y * of->w + p.x; printf("a point outside the picture: %u, %u of %u by %u\n", p.x, p.y, of->w, of->h); exit(1); }
template <class T, access A> struct texture2d;
template <> struct texture2d<float, access::read> { Points *of; float4 read(uint2 p) const { return of->at[place(of, p)]; } };
template <> struct texture2d<float, access::sample> {
    Points *of;
    // One number each of the four points that a reading at `at` lies between, in Metal's order.
    float4 gather(sampler, float2 at, int2, component c) const
    {
        const uint x = (uint)(int)floorf(at.x - 0.5f), y = (uint)(int)floorf(at.y - 0.5f);
        const float4 q[4] = { of->at[place(of, { x, y + 1 })], of->at[place(of, { x + 1, y + 1 })], of->at[place(of, { x + 1, y })], of->at[place(of, { x, y })] };
        return c == component::x ? float4(q[0].x, q[1].x, q[2].x, q[3].x) : float4(q[0].y, q[1].y, q[2].y, q[3].y);
    }
};
template <> struct texture2d<float, access::write> { Points *of; void write(float4 v, uint2 p) const { of->at[place(of, p)] = v; } };
template <> struct texture2d<uint, access::write> { Words *of; void write(uint4 v, uint2 p) const { of->at[place(of, p)] = v.x; } };
CXX
    echo 'namespace ours {'
    sed '/^#include/d; /^using/d' "$text"
    echo '}'
    echo 'namespace theirs {'
    theirs
    echo '}'
    cat <<'CXX'
static int bad;
static void is(bool right, const char *what) { if (!right && bad++ < 20) printf("wrong: %s\n", what); }
static bool same(const Points &a, const Points &b) { return a.w == b.w && a.h == b.h && !memcmp(a.at.data(), b.at.data(), a.at.size() * sizeof(float4)); }
static float chance(void) { return (float)rand() / (float)RAND_MAX; }
static Points noise(uint w, uint h, float most) { Points p(w, h); for (auto &v : p.at) v = { chance() * most, chance() * most, chance() * most, chance() }; return p; }
static float light(const float4 &v) { return 0.2126f * v.x + 0.7152f * v.y + 0.0722f * v.z; }
static Points gray(Points p) { for (auto &v : p.at) { const float l = light(v); v = { l, l, l, v.w }; } return p; }
static ours::Args args(const Points &out, uint mw, uint mh, float base, float most, float exposure = 1) { return { { out.w, out.h }, { (float)mw / (float)out.w, (float)mh / (float)out.h }, { 1, -1 }, base, most, exposure }; }
// As the graphics chip runs them: in groups of 8 by 8, so also for points beside the picture.
static Points ran(Points &from, Points &motion, ours::Args a)
{
    Points to(a.size.x, a.size.y, { -7, -7, -7, -7 });
    for (uint y = 0; y < (a.size.y + 7) / 8 * 8; y++) for (uint x = 0; x < (a.size.x + 7) / 8 * 8; x++) ours::mfx_motion({ &from }, { &to }, { &motion }, a, { x, y });
    return to;
}
static Points before(Points &from, float sharpness)
{
    Points to(from.w, from.h);
    const theirs::Args a = { from.w, from.h, sharpness, 0 };
    for (uint y = 0; y < from.h; y++) for (uint x = 0; x < from.w; x++) theirs::mfx_finish({ &from }, { &to }, a, { x, y });
    return to;
}
static double apart(const Points &a, const Points &b)
{
    double most = 0;
    for (size_t i = 0; i < a.at.size(); i++) {
        const float p[4] = { a.at[i].x, a.at[i].y, a.at[i].z, a.at[i].w }, q[4] = { b.at[i].x, b.at[i].y, b.at[i].z, b.at[i].w };
        for (int c = 0; c < 4; c++) most = std::max(most, fabs((double)p[c] - q[c]) / std::max(1e-2, fabs((double)q[c])));
    }
    return most;
}

int main(void)
{
    const uint sizes[][4] = { { 64, 36, 96, 54 }, { 48, 27, 144, 81 }, { 40, 23, 80, 45 }, { 96, 54, 96, 54 }, { 52, 30, 91, 53 } };       // inner and outer, also three times as large and as large
    for (auto &z : sizes) {
        const uint iw = z[0], ih = z[1], ow = z[2], oh = z[3];
        Points from = noise(ow, oh, 2);
        const auto a = args(from, iw, ih, 0, 1);
        // The scaler's camera shakes with every picture, and the picture with it: nothing of that is in the motion. What stands is not touched, to the last bit.
        for (int turn = 0; turn < 8; turn++) {
            Points shaken = noise(ow, oh, 2), rest(iw, ih);
            for (auto &m : rest.at) m = { (chance() - 0.5f) * 0.04f, (chance() - 0.5f) * 0.04f, 0, 0 };                  // crumbs up to 0.028 points
            is(same(ran(shaken, rest, a), shaken), "what stands still stays as it is, to the last bit");
        }
        // Everything moves the same way: without color just what the bridge's sharpening does at that strength, at every point and at the rim.
        Points bare = gray(from);
        for (float most : { 0.3f, 1.0f }) for (float base : { 0.0f, 0.2f }) {
            Points moving(iw, ih, { 3, -2, 0, 0 });
            is(apart(ran(bare, moving, args(bare, iw, ih, base, most)), before(bare, most)) < 1e-4, "a picture that moves as a whole is sharpened as a whole, as WINMAC_METALFX_SHARPNESS does it");
        }
        is(apart(before(bare, 1), bare) > 0.05, "that sharpening does something");
        // The player's own sharpness holds where nothing moves, and as much of it as what moves gets is there everywhere, whatever the motion says.
        Points still(iw, ih);
        is(apart(ran(bare, still, args(bare, iw, ih, 0.4f, 1)), before(bare, 0.4f)) < 1e-4, "where nothing moves the player's own sharpness stays");
        Points any(iw, ih);
        for (auto &m : any.at) m = { chance() < 0.2f ? NAN : chance() * 9, chance() * 9, 0, 0 };
        is(same(ran(bare, any, args(bare, iw, ih, 0.4f, 0.4f)), ran(bare, still, args(bare, iw, ih, 0.4f, 1))), "a sharpness that is the same everywhere does not ask for the motion");
        // What the title does not know, in a picture that stands: no number, endless, or its sign for it.
        for (float none : { NAN, INFINITY, -INFINITY, -10000.0f }) {
            Points holes(iw, ih);
            for (auto &m : holes.at) if (chance() < 0.3f) m = { none, chance() < 0.5f ? 0 : none, 0, 0 };
            is(same(ran(from, holes, a), from), "a point without a motion counts as standing still");
        }
        // Only the part in use is read: beside it lies what an earlier picture left.
        Points roomy(iw + 9, ih + 5, { 50, 50, 0, 0 });
        for (uint y = 0; y < ih; y++) for (uint x = 0; x < iw; x++) roomy(x, y) = { 0, 0, 0, 0 };
        is(same(ran(from, roomy, a), from), "what lies beside the part of the motion picture in use does not count");
        // The left half stands and the right one moves: nothing left of the edge nor at it, all right of it. A picture later the edge may lie one point farther,
        // as the camera shakes: only the points beside it change. And between two things that go apart nothing is sharpened, but each of them is.
        Points half(iw, ih), later(iw, ih), away(iw, ih);
        for (uint y = 0; y < ih; y++) for (uint x = 0; x < iw; x++) {
            half(x, y) = { x < iw / 2 ? 0 : 8.0f, 0, 0, 0 };
            later(x, y) = { x < iw / 2 + 1 ? 0 : 8.0f, 0, 0, 0 };
            away(x, y) = { x < iw / 2 ? -8.0f : 8.0f, 0, 0, 0 };
        }
        for (uint x = 0; x < ow; x++) {
            const float at = (x + 0.5f) * iw / ow - iw / 2, s = ours::wanted({ &half }, { x, oh / 2 }, a), t = ours::wanted({ &later }, { x, oh / 2 }, a);
            is(at > 0.499f || s == 0, "nothing up to the edge of what moves, nor at the edge");
            is(at < 0.501f || s > 0.999f, "all of it behind the edge");
            is((at > -0.501f && at < 1.501f) || s == t, "an edge that shakes by a point changes only what lies beside it");
            const float u = ours::wanted({ &away }, { x, oh / 2 }, a);
            is(fabsf(at) > 0.501f ? u > 0.999f : fabsf(at) > 0.499f || u == 0, "two things that go apart are both sharpened, and nothing between them");
        }
        // Hair, or leaves, before a ground that glides by faster, or to another side: nothing where it shows between them, and all of it where it lies open.
        for (int other = 0; other < 2; other++) {
            Points hair(iw, ih);
            for (uint y = 0; y < ih; y++) for (uint x = 0; x < iw; x++) { hair(x, y) = { 4, 1, 0, 0 }; if (x < iw / 2 && (x + y) % 2) hair(x, y) = other ? float4(4, -1, 0, 0) : float4(2, 1, 0, 0); }
            for (uint x = 0; x < ow; x++) {
                const float at = (x + 0.5f) * iw / ow - iw / 2, s = ours::wanted({ &hair }, { x, oh / 2 }, a);
                is(at > -0.501f ? at < 1.501f || s > 0.999f : s == 0, "hair before a ground that glides by is left alone");
            }
        }
        // Someone walks: the ground comes nearer, and every point of it goes a little farther than the one above. Someone turns while walking. Both get all of it.
        Points ground(iw, ih), turning(iw, ih);
        for (uint y = 0; y < ih; y++) for (uint x = 0; x < iw; x++) {
            const float down = ih + y + 0.5f, by = down * down * 0.05f / ih;          // from half a picture below the horizon on
            ground(x, y) = { (x + 0.5f - iw * 0.5f) / down * by, by, 0, 0 };
            turning(x, y) = { ground(x, y).x + 12, by, 0, 0 };
        }
        for (uint y = 0; y < oh; y++) for (uint x = 0; x < ow; x++)
            is(ours::wanted({ &ground }, { x, y }, a) > 0.97f && ours::wanted({ &turning }, { x, y }, a) > 0.999f, "the ground gets all of it while one walks and turns");
        // The rim of the picture goes by the rim of the motion picture, at every side.
        Points rim(iw, ih);
        for (uint y = 0; y < ih; y++) for (uint x = 0; x < iw; x++) if (x < 2 || y < 2 || x > iw - 3 || y > ih - 3) rim(x, y) = { 5, 5, 0, 0 };
        for (uint x : { 0u, ow / 2, ow - 1 }) for (uint y : { 0u, oh / 2, oh - 1 })
            is(ours::wanted({ &rim }, { x, y }, a) > 0.999f == (x != ow / 2 || y != oh / 2), "the rim of the picture goes by the rim of the motion picture");
    }
    // The same scene by night and in the sun, with the exposure of a title that has it found: what moves gets as much sharper in the one as in the other.
    // Told 1, as if its light lay around one, a wall in the sun would get a third of it and a lit one next to nothing.
    {
        Points scene = gray(noise(96, 54, 1)), moving(64, 36, { 5, 5, 0, 0 });
        for (auto &v : scene.at) v = { 0.8f + 0.4f * v.x, 0.8f + 0.4f * v.x, 0.8f + 0.4f * v.x, 1 };
        const auto done = [&](float bright, float exposure) {
            Points lit = scene;
            for (auto &v : lit.at) v = { v.x * bright, v.y * bright, v.z * bright, 1 };
            const Points to = ran(lit, moving, args(lit, 64, 36, 0, 1, exposure));
            double sum = 0;
            for (size_t i = 0; i < to.at.size(); i++) sum += fabs((double)to.at[i].x - lit.at[i].x) / bright;
            return sum / (double)to.at.size();
        };
        const double usual = done(1.5f, 0.05f);
        is(usual > 0.01, "the scene is sharpened");
        for (float bright : { 0.001f, 0.02f, 0.3f, 5.0f, 12.0f }) is(fabs(done(bright, 0.05f) / usual - 1) < 0.1, "by night and in the sun as much");
        is(done(40, 0.05f) > 0.6 * usual && done(40, 0.05f) < usual, "a lamp gets less, so that it does not glare");
        is(done(12, 1) < 0.4 * usual, "that is the exposure's doing");
    }
    // Light far above white, as with HDR, up to the brightest a half can hold, of every color: walls, and lamps of one strong color each beside them. No
    // point gets lighter or darker than the five it is made of, none gets more than a half can hold, and each keeps its color. The sharpening of the
    // player's own (Sharpness, FSR 4 as well) takes each color for itself, and none gets past what the five have of it.
    for (float exposure : { 1.0f, 0.05f }) for (int lamps = 0; lamps < 2; lamps++) for (float top : { 0.01f, 1.0f, 40.0f, 3000.0f, 65504.0f }) {
        Points lit(96, 54), moving(64, 36, { 5, 5, 0, 0 });
        for (auto &v : lit.at) {
            const float l = chance() < 0.2f ? top : chance() * top * 0.1f, dim = lamps ? 0.002f : 1.0f;
            const int which = rand() % 3;
            v = { which == 0 ? l : l * dim, which == 1 ? l : l * dim, which == 2 ? l : l * dim, 0.5f };
        }
        const Points to = ran(lit, moving, args(lit, 64, 36, 0, 1, exposure)), chosen = before(lit, 1);
        for (int y = 0; y < 54; y++) for (int x = 0; x < 96; x++) {
            const float4 was = lit(x, y), v = to.at[y * 96 + x], own = chosen.at[y * 96 + x];
            float low = light(was), high = low;
            float3 least = was.rgb, most = was.rgb;
            const int beside[4][2] = { { 0, -1 }, { 0, 1 }, { -1, 0 }, { 1, 0 } };
            for (auto &b : beside) {
                const float4 next = lit(std::clamp(x + b[0], 0, 95), std::clamp(y + b[1], 0, 53));
                low = std::min(low, light(next)); high = std::max(high, light(next)); least = min(least, next.rgb); most = max(most, next.rgb);
            }
            is(own.x >= least.x && own.y >= least.y && own.z >= least.z && own.x <= most.x && own.y <= most.y && own.z <= most.z, "Sharpness: no color past what the five points have of it");
            is(std::isfinite(v.x) && std::isfinite(v.y) && std::isfinite(v.z) && std::max(v.x, std::max(v.y, v.z)) <= 65504.0f, "no light beyond what a half can hold");
            is(light(v) >= low * 0.99f - 1e-6f && light(v) <= high * 1.01f + 1e-6f, "never darker or lighter than the points next to it");
            const float by = v.y / was.y, bound = std::max(was.x, std::max(was.y, was.z)) * by > 65000.0f;
            is(bound || (fabsf(v.x - was.x * by) <= 0.001f * v.x && fabsf(v.z - was.z * by) <= 0.001f * v.z), "the color stays what it is");
            is(v.w == 0.5f, "and so does the fourth number");
        }
    }
    // A light that is endless, or no number: it and the four beside it stay as they are, and nothing spreads.
    for (float none : { INFINITY, NAN }) {
        Points spot = noise(96, 54, 2), moving(64, 36, { 5, 5, 0, 0 }), plain = spot;
        spot(40, 20) = { none, none, none, 1 };
        const Points to = ran(spot, moving, args(spot, 64, 36, 0, 1)), without = ran(plain, moving, args(plain, 64, 36, 0, 1));
        const size_t spots[] = { 20 * 96 + 40, 19 * 96 + 40, 21 * 96 + 40, 20 * 96 + 39, 20 * 96 + 41 };
        for (size_t i : spots) is(!memcmp(&to.at[i], &spot.at[i], sizeof(float4)), "a light without an end stays what it is, and so do the points beside it");
        for (size_t i = 0; i < to.at.size(); i++) is(std::count(spots, spots + 5, i) || !memcmp(&to.at[i], &without.at[i], sizeof(float4)), "and nothing farther away changes");
    }
    // Packed into the title's RGB9E5: the same words as the bridge's.
    Points colors = noise(96, 54, 1), moving(64, 36, { 5, 5, 0, 0 }), still(64, 36);
    for (auto &v : colors.at) { const float by = exp2f((chance() - 0.5f) * 24); v = { v.x * by, v.y * by, v.z * by, 1 }; }
    colors(3, 3) = { 0, 0, 0, 1 }; colors(9, 9) = { 65504, 1, 0, 1 }; colors(11, 9) = { INFINITY, 1, 0, 1 }; colors(13, 9) = { -1, 1, 0, 1 };
    const auto a = args(colors, 64, 36, 0, 1);
    Points sharp = ran(colors, moving, a);
    is(!same(sharp, colors), "the colors are sharpened, too");
    for (int moves = 0; moves < 2; moves++) {
        Words one(96, 54), two(96, 54);
        const theirs::Args b = { 96, 54, 0, 0 };
        for (uint y = 0; y < 54; y++) for (uint x = 0; x < 96; x++) {
            ours::mfx_motion_rgb9e5({ &colors }, { &one }, { moves ? &moving : &still }, a, { x, y });
            theirs::mfx_finish_rgb9e5({ moves ? &sharp : &colors }, { &two }, b, { x, y });
        }
        is(one.at == two.at, moves ? "RGB9E5: in motion the words of the sharpened picture" : "RGB9E5: at rest the same words as without it");
    }
    if (bad) printf("%d wrong\n", bad);
    return bad != 0;
}
CXX
} | clang++ -std=c++20 -O2 -ffp-contract=off -Wall -Werror -Wno-unknown-attributes -Wno-unused-function -Wno-gnu-anonymous-struct -Wno-nested-anon-types -x c++ -o "$check" -
"$check"
# The longer way to reckon, to the last bit, has no use here and makes the program two and a half times as long.
[ "$(grep -c 'options.mathMode = MTLMathModeRelaxed;' tools/metal/bridge/mfx-motion.h)" = 1 ]
# Both ways through the bridge ask, only for what MetalFX made, and with the motion the scaler got. The spatial scaler never does.
[ "$(grep -c '= !encoded_fsr4 && mfx_motion_on(&mm, mfx_temporal, motion_tex, dst_tex, env_sharp, use_sharp, uflags, mfx_temporal.reset,' "$bridge")" = 2 ]
# With the exposure the scaler got: for a title that brings its own as for one that has it found.
[ "$(grep -c '^ *mfx_exposure((uflags & 0x20ull) != 0 || exp_tex) / mfx_temporal.preExposure, in_w, in_h, out_w, out_h,$' "$bridge")" = 2 ]
[ "$(grep -c 'mfx_motion_on(' "$bridge")" = 2 ]
[ "$(grep -c 'moves ? mfx_motion_pso\[dst_rgb9e5 ? 1 : 0\] : mfx_finish_pipeline(' "$bridge")" = 2 ]
echo 'MetalFX motion checks passed'
