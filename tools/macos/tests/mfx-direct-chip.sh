#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Whether MetalFX draws the same inside the picture's own order (WINMAC_METALFX_DIRECT, tools/metal/bridge/mfx-direct.h) as it does as an order of its own, byte for byte.
# Needs a GPU, no game. mfx-direct.sh goes through the same text without one; only this one asks the chip.
#
# Builds the Objective-C source inside metal-bridge.sh with a main of its own, and hands command words to its real submit. For every picture a program draws color, depth and motion, slowly, so that a scaler
# that did not wait would read the picture before; the scaler makes it larger; and a program behind it writes down what came out, which a program that did not wait would find unfinished. Both ways draw the
# same pictures, and all they wrote is compared. Once without what the bridge does around the scaler, and once with it (motion, raindrops). At the end how long a picture takes either way, one behind the other.
#
#   mfx-direct-chip.sh [PICTURES]       so many for each set of switches (default 12)
#   WINMAC_BRIDGE_ARCH=x86_64 mfx-direct-chip.sh        under Rosetta, as the game runs it
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-mfx-direct.XXXXXX")"
trap 'rm -f "$tmp/check" "$tmp/said" "$tmp/old" "$tmp/new"; rmdir "$tmp"' EXIT

"$root/tools/macos/tests/with-bridge.sh" "$tmp/check" <<'TEST'
static NSString *const PROGRAMS = @R"MSL(
#include <metal_stdlib>
using namespace metal;
struct A { texture2d<float, access::write> color, depth, motion; texture2d<float, access::read> made; device half4 *to; float2 jitter; float2 way; uint wide, steps; };
kernel void draw(constant A &a [[buffer(2)]], uint2 p [[thread_position_in_grid]]) {
    if (p.x >= a.color.get_width() || p.y >= a.color.get_height()) return;
    const float2 at = float2(p) + 0.5f + a.jitter;                                  // the wall stands still, the box goes `way` points a picture
    const float2 b = at - a.way * float(a.steps) - float2(40, 60);
    const bool box = all(b > 0) && all(b < float2(90, 70));
    const float2 q = box ? b : at;
    float x = 0;
    for (int k = 0; k < 160; k++) x = sin(x + q.x) * 0.5f;                          // takes a while, and says nothing
    const float s = 0.5f + 0.5f * sin(q.x * (box ? 1.9f : 0.7f)) * sin(q.y * 1.3f);
    const float lamp = fract(q.x / 53) < 0.03f && fract(q.y / 37) < 0.05f ? 60 : 1;
    a.color.write(float4(float3(0.2f, 0.5f, 0.9f) * s * lamp + (box ? float3(0.6f, 0.1f, 0) : float3(0)) + x * 1e-12f, 1), p);
    a.depth.write(float4(box ? 0.01f : 0.001f), p);
    a.motion.write(float4(box ? -a.way : float2(0), 0, 0), p);
}
kernel void note(constant A &a [[buffer(2)]], uint2 p [[thread_position_in_grid]]) {
    if (p.x < a.made.get_width() && p.y < a.made.get_height()) a.to[p.y * a.wide + p.x] = half4(a.made.read(p));
}
)MSL";
enum { W = 640, H = 360, OW = 960, OH = 540, MOST = 64 };
struct args { MTLResourceID color, depth, motion, made; u64 to; float jx, jy, wx, wy; uint32_t wide, steps; };
static u64 words[1 << 12], n_words, p_draw, p_note;
static struct args args[4];
static id<MTLTexture> color, depth, motion, made;
static id<MTLBuffer> out;
static _Atomic u64 completion, errors, gpu_ns;
static u64 handle(id o) { return (u64)(uintptr_t)(__bridge void *)o; }
static void word(u64 kind, int n, const u64 *o) { words[n_words++] = kind | (u64)(n + 1) << 16; for (int i = 0; i < n; i++) words[n_words++] = o[i]; }
static void program(u64 pipeline, const struct args *a, uint32_t w, uint32_t h) { word(K_DISPATCH, 11, (u64[]){ pipeline, 0, 0, (u64)(uintptr_t)a, sizeof *a, (w + 7) / 8, (h + 7) / 8, 1, 8, 8, 1 }); }
static u64 two(float a, float b) { uint32_t x, y; memcpy(&x, &a, 4); memcpy(&y, &b, 4); return x | (u64)y << 32; }
static float halton(int i, int b) { float f = 1, r = 0; for (i++; i; i /= b) { f /= (float)b; r += f * (float)(i % b); } return r; }
// One picture. `fresh`: the scaler begins without what it had gathered. `note`: write down what came out. Returns its number.
static u64 picture(int i, int fresh, int note)
{
    const float jx = halton(i % 8, 2) - 0.5f, jy = halton(i % 8, 3) - 0.5f;
    args[0] = (struct args){ color.gpuResourceID, depth.gpuResourceID, motion.gpuResourceID, made.gpuResourceID, out.gpuAddress, jx, jy, 2.25f, 0.75f, OW, (uint32_t)i };
    atomic_fetch_add(&tm_bild, 1);
    n_words = 0;
    program(p_draw, &args[0], W, H);
    word(K_BARRIER, 0, NULL);
    word(K_TEMPORAL_UPSCALE, 15, (u64[]){ handle(color), handle(depth), handle(motion), 0, 0, handle(made), W | (u64)H << 32, OW | (u64)OH << 32, W | (u64)H << 32, two(jx, jy), two(1, 1), two(1, 0),
                                          0x29 | (fresh ? 1 << 16 : 0), two(0.05f, 10000), two(1, 0.033f) });
    word(K_BARRIER, 0, NULL);
    if (note) program(p_note, &args[0], OW, OH);
    struct submit_args s = { (u64)(uintptr_t)words, n_words, 0, 0, 0 };
    submit(&s);
    if (!s.ok) { printf("a submission was refused at word %llu\n", s.bad); exit(2); }
    return s.serial;
}
static void until(u64 serial)
{
    struct wait_args wait = { serial, 5000, 0 };
    wait_serial(&wait);
    if (wait.done < serial || atomic_load(&errors)) { printf("the GPU did not finish, or reported an error\n"); exit(2); }
}
int main(int argc, char **argv)
{
    const int pictures = atoi(argv[1]);
    struct init_args i = { ABI, 0, (u64)(uintptr_t)&completion, (u64)(uintptr_t)&errors, (u64)(uintptr_t)&gpu_ns };
    init(&i);
    if (!i.ok) { printf("skipped: no Metal here (%s)\n", i.err); return 77; }
    if (![MTLFXTemporalScalerDescriptor supportsDevice:device]) { printf("skipped: this chip has no temporal scaler\n"); return 77; }
    id<MTLTexture> (^picture_of)(MTLPixelFormat, int, int) = ^(MTLPixelFormat f, int w, int h) {
        MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f width:(NSUInteger)w height:(NSUInteger)h mipmapped:NO];
        d.storageMode = MTLStorageModePrivate;
        d.hazardTrackingMode = MTLHazardTrackingModeUntracked;
        d.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite | MTLTextureUsageRenderTarget;
        return [device newTextureWithDescriptor:d];
    };
    color = picture_of(MTLPixelFormatRGBA16Float, W, H); depth = picture_of(MTLPixelFormatR32Float, W, H); motion = picture_of(MTLPixelFormatRG16Float, W, H); made = picture_of(MTLPixelFormatRGBA16Float, OW, OH);
    out = [device newBufferWithLength:OW * OH * 8 options:MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked];
    for (id<MTLAllocation> a in @[ color, depth, motion, made, out ]) make_resident(a);
    NSError *e = nil;
    id<MTLLibrary> l = [device newLibraryWithSource:PROGRAMS options:nil error:&e];
    if (l) { p_draw = hand_out([device newComputePipelineStateWithFunction:[l newFunctionWithName:@"draw"] error:&e]); p_note = hand_out([device newComputePipelineStateWithFunction:[l newFunctionWithName:@"note"] error:&e]); }
    if (!p_draw || !p_note) { printf("cannot start: %s\n", e.localizedDescription.UTF8String); return 2; }
    // What the bridge does around the scaler is made beside the game, on a busy computer it takes seconds: until it is there, pictures that do not count.
    const char *const sharp = getenv("WINMAC_METALFX_MOTION_SHARP"), *const drops = getenv("WINMAC_METALFX_DROPS");
    const u64 from = now_ns();
    for (int k = 0; k < 3 || !(sharp || mfx_motion_ready()) || !(drops || drop_ready()); k++) @autoreleasepool {
        until(picture(k, 1, 0));
        usleep(20000);
        if (now_ns() - from > 60000000000ull) { printf("the passes around the scaler are not there after a minute\n"); return 2; }
    }
    FILE *f = fopen(argv[2], "wb");
    for (int k = 0; k < pictures; k++) @autoreleasepool {
        memset(out.contents, 0x7e, out.length);
        until(picture(k, k == 0, 1));
        if (!f || fwrite(out.contents, 1, out.length, f) != out.length) { printf("cannot write\n"); return 2; }
    }
    fclose(f);
    // Not judged: how long a picture takes if one follows the other, three on the way at a time.
    u64 on[3] = { 0 };
    const u64 begin = now_ns();
    for (int k = 0; k < 240; k++) @autoreleasepool { if (on[k % 3]) until(on[k % 3]); on[k % 3] = picture(k, 0, 0); }
    until(on[2]);
    printf("%s, %.2f ms a picture\n", metal4_active() ? "Metal 4" : "Metal 3", (double)(now_ns() - begin) / 240e6);
    return 0;
}
TEST

look() {                                                # SWITCH=VALUE...: both ways with these, and compare
    for way in 0 1; do
        to=old; [ $way = 1 ] && to=new
        set +e
        env WINMAC_METAL4=1 WINMAC_FIDELITYFX_METALFX=temporal WINMAC_FSR4=0 WINMAC_M4_HANDOFF_GATE=2 "$@" WINMAC_METALFX_DIRECT=$way "$tmp/check" "$pictures" "$tmp/$to" 2> "$tmp/said"
        r=$?
        set -e
        [ $r = 77 ] && exit 77
        [ $r = 0 ] || { tail -5 "$tmp/said"; echo "FAILED with $*"; exit 1; }
        grep -q "MetalFX temporal scaler created" "$tmp/said" || { echo "FAILED: no scaler ($*)"; exit 1; }
        [ $way = 0 ] && word="as an order of its own" || word="inside the picture's own order"
        grep -q "from here on MetalFX's upscaler works $word" "$tmp/said" || { grep DIRECT "$tmp/said"; echo "FAILED: the switch did not take ($*)"; exit 1; }
        # Another kind of scaler than the one that was tried stays on the older queue (mfx-kind.h): then there is nothing to compare. Any other no is a mistake.
        if grep "WINMAC_METALFX_DIRECT: not with" "$tmp/said"; then exit 77; fi
        ! grep "WINMAC_METALFX_DIRECT: refused" "$tmp/said" || { echo "FAILED: the scaler went its older way ($*)"; exit 1; }
    done
    cmp "$tmp/old" "$tmp/new" || { echo "FAILED: not the same picture ($*)"; exit 1; }
    # and the pictures are pictures: not one like the one before it
    [ "$(wc -c < "$tmp/new")" -eq $((pictures * 960 * 540 * 8)) ]
    echo "the same, byte for byte: $pictures pictures ($*)"
}
pictures=${1:-12}
bare="WINMAC_METALFX_MOTION_SHARP=0 WINMAC_METALFX_DROPS=0 WINMAC_CLOUD_MOTION=0"
look $bare WINMAC_M4_VIS_ALIAS=1 WINMAC_METAL4_TBDR_OVERLAP=1                                                       # an M5
look WINMAC_CLOUD_MOTION=0 WINMAC_M4_VIS_ALIAS=1 WINMAC_METAL4_TBDR_OVERLAP=1                                       # and with what the bridge does around the scaler
look WINMAC_CLOUD_MOTION=0 WINMAC_M4_VIS_ALIAS=3 WINMAC_METAL4_TBDR_OVERLAP=0                                       # an M1 or M2
look WINMAC_CLOUD_MOTION=0 WINMAC_M4_VIS_ALIAS=3 WINMAC_METAL4_TBDR_OVERLAP=0 WINMAC_M4_RAY_START=6 WINMAC_M4_TURNS=2   # an M3 or M4
echo "ok: MetalFX draws the same inside the picture's own order"
