#!/bin/sh
# HDR output (WINMAC_HDR) on the graphics chip, with made-up pictures and no window: the programs of tools/metal/bridge/hdr.h, taken from the
# bridge as they stand, against the same arithmetic on the processor. White, a half-clear edge of the interface, every step of a gradient
# into the brightest, the way back to SDR, and that the bridge's own signs stay at the Mac's white. With frame generation (WINMAC_HDR_FG): a still
# picture has the same light, bit by bit, whether it is shown as a real one or as a made one. Each order takes well under a millisecond.
set -eu
cd "$(dirname "$0")/../../.."
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-hdr.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT
bridge=tools/macos/metal-bridge.sh
{
    cat <<'OBJC'
#import <AppKit/AppKit.h>
#import <Metal/Metal.h>
#import <MetalFX/MetalFX.h>
#import <QuartzCore/QuartzCore.h>
#include <assert.h>
#include <pthread.h>
#include <stdatomic.h>
#include <time.h>
typedef unsigned long long u64;
#define WM_X86_ORDER
static id<MTLDevice> device;
static CAMetalLayer *layer;
static void *metal_view;
static pthread_mutex_t submit_lock = PTHREAD_MUTEX_INITIALIZER;
static int mfx_fg_enabled;
static void mfx_fg_init(void) { }
static id<MTLFence> fence;
static void fg_idle(int why, const char *text) { (void)why; fprintf(stderr, "%s\n", text); }
static u64 now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
OBJC
    # The bridge's own programs, as they stand in it.
    sed -n '/^static id<MTLRenderPipelineState> present_pipeline,/,/^    "}\\n";$/p' "$bridge"
    sed -n '/^static id<MTLRenderPipelineState> make_present_pipeline(void)$/,/^}$/p' "$bridge"
    sed -n '/^struct hinweis_werte {/p' "$bridge"
    sed -n '/^static NSString \*const HI_PROGRAMM =$/,/^    @"}\\n";$/p' "$bridge"
    cat <<'OBJC'
#include "hdr.h"

static id<MTLCommandQueue> queue;
static double gpu_ms;
static double light709(double c) { return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4); }
static double code709(double l) { return l <= 0.0031308 ? l * 12.92 : 1.055 * pow(l, 1 / 2.4) - 0.055; }
static void wider(const double in[3], double out[3])        // ITU-R BT.2087: BT.709 light as BT.2020 light
{
    const double m[3][3] = { { 0.6274, 0.3293, 0.0433 }, { 0.0691, 0.9195, 0.0114 }, { 0.0164, 0.0880, 0.8956 } };
    for (int i = 0; i < 3; i++) out[i] = m[i][0] * in[0] + m[i][1] * in[1] + m[i][2] * in[2];
}
static float half_float(uint16_t h)
{
    const int e = h >> 10 & 31, m = h & 1023;
    return (h & 0x8000 ? -1.0f : 1.0f) * (e ? ldexpf(1024 + m, e - 25) : ldexpf(m, -24));
}
static int close_to(double a, double b, double part, double least) { return fabs(a - b) <= fmax(part * fabs(b), least); }
#define CHECK(what, ...) do { if (!(what)) { fprintf(stderr, "hdr picture: %s, line %d: ", #what, __LINE__); fprintf(stderr, __VA_ARGS__); fputc('\n', stderr); exit(1); } } while (0)

static id<MTLTexture> plane(MTLPixelFormat format, NSUInteger w, NSUInteger h, uint32_t (^texel)(NSUInteger x, NSUInteger y))
{
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format width:w height:h mipmapped:NO];
    d.usage = MTLTextureUsageShaderRead | MTLTextureUsageRenderTarget | MTLTextureUsageShaderWrite;
    d.storageMode = MTLStorageModeShared;
    id<MTLTexture> t = [device newTextureWithDescriptor:d];
    if (!texel) return t;
    uint32_t *px = malloc(w * h * 4);
    for (NSUInteger y = 0; y < h; y++) for (NSUInteger x = 0; x < w; x++) px[y * w + x] = texel(x, y);
    [t replaceRegion:MTLRegionMake2D(0, 0, w, h) mipmapLevel:0 withBytes:px bytesPerRow:w * 4];
    free(px);
    return t;
}
static uint32_t ten(uint32_t r, uint32_t g, uint32_t b) { return r | g << 10 | b << 20 | 3u << 30; }          // RGB10A2
static uint32_t eight(uint32_t r, uint32_t g, uint32_t b, uint32_t a) { return b | g << 8 | r << 16 | a << 24; }     // BGRA8

// One present as the bridge makes it: begin, the picture, the interface over it, and whatever `more` draws.
static id<MTLTexture> show(id<MTLTexture> picture, id<MTLTexture> interface, u64 marks, MTLPixelFormat format, NSUInteger w, NSUInteger h, int filter,
                           void (^more)(id<MTLRenderCommandEncoder> e))
{
    id<MTLTexture> target = plane(format, w, h, nil);
    pthread_mutex_lock(&submit_lock);
    hdr_begin(marks, picture, interface, format);
    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
    pass.colorAttachments[0].texture = target;
    pass.colorAttachments[0].loadAction = MTLLoadActionClear;
    pass.colorAttachments[0].storeAction = MTLStoreActionStore;
    id<MTLCommandBuffer> cb = [queue commandBuffer];
    id<MTLRenderCommandEncoder> e = [cb renderCommandEncoderWithDescriptor:pass];
    if (hdr_now.on) [e setFragmentBuffer:hdr_tables offset:hdr_table_at() atIndex:0];
    if (picture) {
        [e setRenderPipelineState:filter == HDR_SHRINK ? hdr_or(present_shrink_pipeline, HDR_SHRINK) : filter == HDR_LINEAR ? hdr_or(present_linear_pipeline, HDR_LINEAR) : hdr_or(present_pipeline, HDR_NEAREST)];
        [e setFragmentTexture:picture atIndex:0];
        [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    }
    if (interface) {
        [e setRenderPipelineState:hdr_or(overlay_pipeline, HDR_OVERLAY)];
        [e setFragmentTexture:interface atIndex:0];
        [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    }
    if (more) more(e);
    [e endEncoding];
    if (hdr_now.on) { const hdr_after over = hdr_flight(nil); [cb addCompletedHandler:^(id<MTLCommandBuffer> done) { over(0, 0, nil); }]; }
    [cb commit];
    pthread_mutex_unlock(&submit_lock);
    [cb waitUntilCompleted];
    CHECK(cb.status == MTLCommandBufferStatusCompleted, "%s", cb.error.localizedDescription.UTF8String ?: "?");
    gpu_ms = fmax(gpu_ms, (cb.GPUEndTime - cb.GPUStartTime) * 1e3);
    usleep(20000);
    return target;
}
static void read_light(id<MTLTexture> t, NSUInteger x, NSUInteger y, double out[3])
{
    uint16_t h[4];
    [t getBytes:h bytesPerRow:t.width * 8 fromRegion:MTLRegionMake2D(x, y, 1, 1) mipmapLevel:0];
    for (int i = 0; i < 3; i++) out[i] = half_float(h[i]);
}
static void read_eight(id<MTLTexture> t, NSUInteger x, NSUInteger y, uint8_t out[4]) { [t getBytes:out bytesPerRow:t.width * 4 fromRegion:MTLRegionMake2D(x, y, 1, 1) mipmapLevel:0]; }
static void screen(double now, double possible) { atomic_store(&hdr_room_now, (u64)(now * 1e6)); atomic_store(&hdr_room_possible, (u64)(possible * 1e6)); }
static void settle(void) { for (int i = 0; i < 40; i++) { usleep(20000); hdr_begin(HDR_SCENE_PQ, nil, nil, MTLPixelFormatRGBA16Float); } }

// A window's layer that notes in which order its format and its colours change.
static NSMutableString *order;
@interface Noting : CAMetalLayer
@end
@implementation Noting
- (void)setPixelFormat:(MTLPixelFormat)format { [order appendString:@" format"]; super.pixelFormat = format; }
- (void)setColorspace:(CGColorSpaceRef)space { [order appendString:@" colours"]; super.colorspace = space; }
@end

int main(void) { @autoreleasepool {
    const MTLPixelFormat LIGHT = MTLPixelFormatRGBA16Float, TEN = MTLPixelFormatRGB10A2Unorm, EIGHT = MTLPixelFormatBGRA8Unorm;
    device = MTLCreateSystemDefaultDevice();
    queue = [device newCommandQueue];
    make_present_pipeline();
    CHECK(present_pipeline && present_shrink_pipeline && overlay_pipeline && fps_hud_pipeline && panel_pipeline, "the usual programs");

    // Nobody asked: every program is the usual one, and there is no table.
    hdr_begin(0, nil, nil, EIGHT);
    CHECK(!hdr_now.on && !hdr_tables && hdr_or(present_pipeline, HDR_NEAREST) == present_pipeline && hdr_or(overlay_pipeline, HDR_OVERLAY) == overlay_pipeline &&
          hdr_or(fps_hud_pipeline, HDR_HUD) == fps_hud_pipeline && hdr_small(present_linear_pipeline) == present_linear_pipeline && hdr_scaled(nil, EIGHT) == EIGHT, "without HDR");

    // The title's question: with frame generation no, on a screen without room no, else yes.
    u64 peak = 7;
    setenv("WINMAC_HDR_SCREEN", "1.2:16", 1);
    mfx_fg_enabled = 1;
    CHECK(!hdr_ask(&peak) && !hdr_tables && !atomic_load(&hdr_told), "no with frame generation");
    setenv("WINMAC_HDR_FG", "1", 1);
    CHECK(hdr_ask(&peak) && peak == 1000 && hdr_fg, "yes with frame generation and its switch");
    mfx_fg_enabled = 0;
    CHECK(hdr_ask(&peak) && peak == 1000 && atomic_load(&hdr_told), "yes on a screen with room, up to %llu nits", peak);
    screen(1, 1.5);
    CHECK(!hdr_ask(&peak), "no on a screen without room");
    screen(1.2, 3);
    CHECK(hdr_ask(&peak) && peak == 609, "%llu nits", peak);
    screen(16, 16);
    CHECK(hdr_ask(&peak) && peak == 1000, "%llu nits", peak);

    // A title that still draws in 8 bits is shown by the usual programs into the usual layer.
    hdr_begin(0, nil, nil, EIGHT);
    CHECK(!hdr_now.on && hdr_or(present_pipeline, HDR_NEAREST) == present_pipeline && hdr_or(present_shrink_pipeline, HDR_SHRINK) == present_shrink_pipeline, "SDR into the usual layer");
    CHECK(!hdr_wants_wide(0) && !hdr_wants_wide(HDR_OVERLAY_PQ) && hdr_wants_wide(HDR_SCENE_PQ), "the first picture in PQ brings the wide layer");
    for (int i = 1; i < 120; i++) CHECK(hdr_wants_wide(0), "%d pictures without PQ", i);
    CHECK(!hdr_wants_wide(0) && !hdr_wants_wide(0) && hdr_wants_wide(HDR_SCENE_PQ), "after 120 the layer is as before");

    // Every step of PQ, on a screen that shows all of it and on one with little room: one row of the target a screen.
    id<MTLTexture> steps = plane(TEN, 1024, 4, ^uint32_t(NSUInteger x, NSUInteger y) { return ten((uint32_t)x, y == 1 ? 0 : (uint32_t)x, y == 2 ? 0 : (uint32_t)x); });
    for (int k = 0; k < 3; k++) {
        const double room = (double[]){ 16, 1.2, 3 }[k], top = 203 * room;
        screen(room, 16); settle();
        id<MTLTexture> t = show(steps, nil, HDR_SCENE_PQ, LIGHT, 1024, 4, HDR_NEAREST, nil);
        double last = -1, worst = 0;
        int same = 0;
        for (int x = 0; x < 1024; x++) for (int y = 0; y < 3; y++) {
            double got[3];
            read_light(t, x, y, got);
            const double nits = hdr_nits(x / 1023.0), want = hdr_fitted(nits, 1000, top) / 203;
            for (int c = 0; c < 3; c++) {
                const double w = (y == 1 && c == 1) || (y == 2 && c == 2) ? 0 : want;
                CHECK(close_to(got[c], w, 0.002, 2e-6), "step %d, row %d, colour %d, room %.1f: %.6f, not %.6f", x, y, c, room, got[c], w);
                if (w > 0.01) worst = fmax(worst, fabs(got[c] / w - 1));
            }
            if (y == 0) { CHECK(got[0] >= last * 0.999, "step %d is darker than the one before", x); if (x > 594 && nits <= 1000 && got[0] <= last) same++; last = got[0]; }
        }
        // Where the highlights are bent, the last steps before the brightest come closer than 16 bits can tell. Without bending none is lost.
        CHECK(top < 1000 || same == 0, "%d steps above white are lost", same);
        printf("  gradient, screen %4.1f times white: every one of 1024 steps right to %.3f %%, never darker, %d of 175 above white like the one before\n", room, worst * 100, same);
    }

    // White: the reference white of BT.2408 in the picture, sRGB white in the interface and in an SDR picture are all the Mac's white.
    screen(16, 16); settle();
    const uint32_t ref = (uint32_t)lround(hdr_code(203) * 1023);
    id<MTLTexture> white10 = plane(TEN, 64, 64, ^uint32_t(NSUInteger x, NSUInteger y) { return ten(ref, ref, ref); });
    id<MTLTexture> black10 = plane(TEN, 64, 64, ^uint32_t(NSUInteger x, NSUInteger y) { return ten(0, 0, 0); });
    id<MTLTexture> white8 = plane(EIGHT, 64, 64, ^uint32_t(NSUInteger x, NSUInteger y) { return eight(255, 255, 255, 255); });
    double a[3], b[3], c[3];
    read_light(show(white10, nil, HDR_SCENE_PQ, LIGHT, 64, 64, HDR_NEAREST, nil), 9, 9, a);
    read_light(show(black10, white8, HDR_SCENE_PQ, LIGHT, 64, 64, HDR_NEAREST, nil), 9, 9, b);
    read_light(show(white8, nil, 0, LIGHT, 64, 64, HDR_NEAREST, nil), 9, 9, c);
    for (int i = 0; i < 3; i++) CHECK(close_to(a[i], 1, 0.004, 0) && close_to(b[i], 1, 0.001, 0) && close_to(c[i], 1, 0.001, 0), "white: %f %f %f", a[i], b[i], c[i]);
    printf("  white: picture %.4f, interface %.4f, SDR picture %.4f of the Mac's white\n", a[0], b[0], c[0]);

    // The interface over black and over a bright picture, half clear: the mean of the two lights, whatever the codes are (as the title means it, without `WINMAC_HDR_LOOK`).
    const uint32_t bright = (uint32_t)lround(hdr_code(812) * 1023);
    id<MTLTexture> bright10 = plane(TEN, 64, 64, ^uint32_t(NSUInteger x, NSUInteger y) { return ten(bright, bright, bright); });
    id<MTLTexture> half = plane(EIGHT, 128, 128, ^uint32_t(NSUInteger x, NSUInteger y) { return x < 64 ? eight(255, 255, 255, 128) : eight(99, 99, 99, 0); });
    const double part = 128 / 255.0, back = hdr_nits(bright / 1023.0) / 203;
    id<MTLTexture> t = show(black10, half, HDR_SCENE_PQ, LIGHT, 64, 64, HDR_NEAREST, nil);
    read_light(t, 9, 9, a); read_light(t, 50, 9, b);
    read_light(show(bright10, half, HDR_SCENE_PQ, LIGHT, 64, 64, HDR_NEAREST, nil), 9, 9, c);
    CHECK(close_to(a[0], part, 0.002, 0) && b[0] == 0 && close_to(c[0], part + back * (1 - part), 0.002, 0), "half: %f, clear: %f, over a bright picture: %f", a[0], b[0], c[0]);
    printf("  half-clear white over black: %.4f of white (blended in PQ codes it were %.4f)\n", a[0], hdr_nits(hdr_code(203) * part) / 203);

    // Colours: an SDR picture and its interface in the wide layer are the same colours, in the wider space, and come back as the same bytes.
    id<MTLTexture> colours = plane(EIGHT, 64, 64, ^uint32_t(NSUInteger x, NSUInteger y) { return eight((uint32_t)x * 4, (uint32_t)y * 4, (uint32_t)(x + y) * 2, 255); });
    id<MTLTexture> sdr = show(colours, nil, 0, LIGHT, 64, 64, HDR_NEAREST, nil), over = show(black10, colours, HDR_SCENE_PQ, LIGHT, 64, 64, HDR_NEAREST, nil);
    for (int y = 0; y < 64; y += 3) for (int x = 0; x < 64; x += 3) {
        const double in[3] = { light709(x * 4 / 255.0), light709(y * 4 / 255.0), light709((x + y) * 2 / 255.0) };
        double want[3];
        wider(in, want);
        read_light(sdr, x, y, a); read_light(over, x, y, b);
        for (int i = 0; i < 3; i++) CHECK(close_to(a[i], want[i], 0.003, 1e-4) && close_to(b[i], want[i], 0.003, 1e-4), "colour %d at %d %d: %f and %f, not %f", i, x, y, a[i], b[i], want[i]);
    }

    // As the usual picture looks (`WINMAC_HDR_LOOK`): dark tones by the curve of sRGB, the colours of a plane as those of Display P3, and the interface
    // laid over the picture in its own codes, over black, over a bright sky, and where it is empty not at all, bit by bit.
    id<MTLTexture> bare = show(steps, nil, HDR_SCENE_PQ, LIGHT, 1024, 4, HDR_NEAREST, nil), through = show(steps, plane(EIGHT, 128, 128, ^uint32_t(NSUInteger x, NSUInteger y) { return eight(99, 99, 99, 0); }), HDR_SCENE_PQ, LIGHT, 1024, 4, HDR_NEAREST, nil);
    hdr_look = 1; settle();
    CHECK(hdr_or(overlay_pipeline, HDR_OVERLAY) == hdr_programs[1][0][HDR_OVERLAY_CODES], "the interface has its own program then");
    id<MTLTexture> lifted = show(steps, nil, HDR_SCENE_PQ, LIGHT, 1024, 4, HDR_NEAREST, nil);
    id<MTLTexture> empty = show(steps, plane(EIGHT, 128, 128, ^uint32_t(NSUInteger x, NSUInteger y) { return eight(99, 99, 99, 0); }), HDR_SCENE_PQ, LIGHT, 1024, 4, HDR_NEAREST, nil);
    for (int x = 0; x < 1024; x++) {
        const double nits = hdr_nits(x / 1023.0), want = hdr_fitted(nits, 1000, 203 * 16) / 203 * hdr_lift(nits);
        read_light(lifted, x, 0, a); read_light(empty, x, 0, b); read_light(bare, x, 0, c);
        for (int i = 0; i < 3; i++) {
            CHECK(close_to(a[i], want, 0.004, 4e-6), "step %d, colour %d, as in the usual picture: %.6f, not %.6f", x, i, a[i], want);
            CHECK(a[i] == b[i] && (nits < 203.5 || close_to(a[i], c[i], 0.002, 0)), "step %d under an empty interface: %.6f, not %.6f; without the look %.6f", x, b[i], a[i], c[i]);
        }
        read_light(through, x, 0, b);
        CHECK(b[0] == c[0], "step %d under an empty interface, without the look: %.6f, not %.6f", x, b[0], c[0]);
    }
    read_light(show(black10, half, HDR_SCENE_PQ, LIGHT, 64, 64, HDR_NEAREST, nil), 9, 9, a);
    read_light(show(bright10, half, HDR_SCENE_PQ, LIGHT, 64, 64, HDR_NEAREST, nil), 9, 9, b);
    const double above = light709(part + code709(back) * (1 - part));
    CHECK(close_to(a[0], light709(part), 0.004, 0) && close_to(b[0], above, 0.004, 0), "half-clear white in its own codes: %f, not %f; over a bright picture %f, not %f", a[0], light709(part), b[0], above);
    id<MTLTexture> dark = plane(EIGHT, 128, 128, ^uint32_t(NSUInteger x, NSUInteger y) { return eight(0, 0, 0, 153); });
    read_light(show(white10, dark, HDR_SCENE_PQ, LIGHT, 64, 64, HDR_NEAREST, nil), 9, 9, a);
    CHECK(close_to(a[0], light709(0.4), 0.01, 0), "a dark panel over white: %f, not %f", a[0], light709(0.4));
    printf("  the usual look: half-clear white over black %.4f of white, a dark panel over white %.4f, as without HDR\n", light709(part), a[0]);
    sdr = show(colours, nil, 0, LIGHT, 64, 64, HDR_NEAREST, nil); over = show(black10, colours, HDR_SCENE_PQ, LIGHT, 64, 64, HDR_NEAREST, nil);
    for (int y = 0; y < 64; y += 3) for (int x = 0; x < 64; x += 3) {
        const double in[3] = { light709(x * 4 / 255.0), light709(y * 4 / 255.0), light709((x + y) * 2 / 255.0) };
        const double p3[3][3] = { { 0.753833, 0.198597, 0.047570 }, { 0.045744, 0.941777, 0.012479 }, { -0.001210, 0.017602, 0.983609 } };
        read_light(sdr, x, y, a); read_light(over, x, y, b);
        for (int i = 0; i < 3; i++) {
            const double want = p3[i][0] * in[0] + p3[i][1] * in[1] + p3[i][2] * in[2];
            CHECK(close_to(a[i], want, 0.004, 1.5e-4) && close_to(b[i], want, 0.004, 1.5e-4), "colour %d at %d %d in the screen's own colours: %f and %f, not %f", i, x, y, a[i], b[i], want);
        }
    }
    hdr_look = 0; settle();

    // The small 8-bit pictures of a picture in PQ: SDR, white where the picture is as bright as the title may draw.
    hdr_begin(HDR_SCENE_PQ, steps, nil, EIGHT);
    CHECK(hdr_now.on && !hdr_now.wide && hdr_small(present_linear_pipeline) == hdr_programs[0][1][HDR_LINEAR] && hdr_or(overlay_pipeline, HDR_OVERLAY) == overlay_pipeline, "PQ into 8 bits");
    t = show(steps, nil, HDR_SCENE_PQ, EIGHT, 1024, 4, HDR_NEAREST, nil);
    for (int x = 0; x < 1024; x++) {
        uint8_t px[4];
        read_eight(t, x, 0, px);
        const double want = 255 * code709(fmin(1, hdr_fitted(hdr_nits(x / 1023.0), 1000, 203) / 203));
        CHECK(fabs(px[0] - want) <= 1.01 && abs(px[1] - px[0]) <= 1 && abs(px[2] - px[0]) <= 1, "step %d in 8 bits: %d, not %.1f", x, px[0], want);
    }

    // A picture larger or smaller than its place goes through the usual ways to scale it: an even one stays even.
    for (int f = HDR_NEAREST; f <= HDR_SHRINK; f++) for (int w = 50; w <= 100; w += 50) {
        read_light(show(bright10, nil, HDR_SCENE_PQ, LIGHT, w, w, f, nil), 20, 20, a);
        CHECK(close_to(a[0], back, 0.002, 0), "filter %d, %d wide: %f, not %f", f, w, a[0], back);
    }

    // The bridge's own signs over the brightest picture: what they draw in sRGB values, as light, and never above white.
    struct fps_hud_uniform u = { .rect = { 0, 0, 64, 64 }, .inv_target = { 1 / 64.0f, 1 / 64.0f, 1, 0 }, .color = { 1, 1, 1, 1 }, .count0 = 8, .fps_chars = 8 };
    memset(u.chars, 8, 8);
    struct hinweis_werte n = { .kapsel = { 4, 10, 60, 50 }, .balken = { 10, 54, 30, 4 }, .allg = { 1, 1, 54, 1 } };
    id<MTLTexture> none = plane(MTLPixelFormatR8Unorm, 4, 4, nil);
    const struct fps_hud_uniform *up = &u; const struct hinweis_werte *np = &n;
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    id<MTLLibrary> hi = [device newLibraryWithSource:HI_PROGRAMM options:nil error:nil];
    d.vertexFunction = [hi newFunctionWithName:@"hinweis_v"]; d.fragmentFunction = [hi newFunctionWithName:@"hinweis_f"];
    d.colorAttachments[0].pixelFormat = EIGHT; d.colorAttachments[0].blendingEnabled = YES;
    d.colorAttachments[0].destinationRGBBlendFactor = MTLBlendFactorOneMinusSourceAlpha;
    id<MTLRenderPipelineState> notice = [device newRenderPipelineStateWithDescriptor:d error:nil];
    for (int k = 0; k < 3; k++) {
        void (^sign)(id<MTLRenderCommandEncoder>) = ^(id<MTLRenderCommandEncoder> e) {
            [e setRenderPipelineState:k == 0 ? hdr_or(fps_hud_pipeline, HDR_HUD) : k == 1 ? hdr_or(panel_pipeline, HDR_PANEL) : hdr_or(notice, HDR_NOTICE)];
            if (k == 2) { [e setFragmentBytes:np length:sizeof *np atIndex:0]; [e setFragmentTexture:none atIndex:0]; [e setFragmentTexture:none atIndex:1]; }
            else { [e setVertexBytes:up length:sizeof *up atIndex:0]; if (k == 0) [e setFragmentBytes:up length:sizeof *up atIndex:0]; else [e setFragmentTexture:colours atIndex:0]; }
            [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:k == 2 ? 3 : 6];
        };
        id<MTLTexture> usual = show(nil, nil, 0, EIGHT, 64, 64, 0, sign), wide = show(nil, nil, HDR_SCENE_PQ, LIGHT, 64, 64, 0, sign), above = show(bright10, nil, HDR_SCENE_PQ, LIGHT, 64, 64, 0, sign);
        double most = 0, least = 99;
        int solid = 0;
        for (int y = 0; y < 64; y++) for (int x = 0; x < 64; x++) {
            uint8_t px[4];
            read_eight(usual, x, y, px); read_light(wide, x, y, a); read_light(above, x, y, b);
            most = fmax(most, a[1]);
            least = fmin(least, b[1]);
            if (k == 1) {
                const double in[3] = { light709(px[2] / 255.0), light709(px[1] / 255.0), light709(px[0] / 255.0) };
                double want[3];
                wider(in, want);
                CHECK(close_to(a[1], want[1], 0.01, 0.002) && close_to(b[1], want[1], 0.01, 0.002), "a panel at %d %d: %f, not %f", x, y, a[1], want[1]);
            } else if (px[0] > 235 && px[1] > 235 && px[2] > 235) { solid++; CHECK(a[1] > 0.8 && a[1] <= 1.001 && b[1] < 1.2, "sign %d at %d %d: %f, over a bright picture %f", k, x, y, a[1], b[1]); }
        }
        CHECK(most <= 1.001 && least < back * 0.6 && (k == 1 || solid > 10), "sign %d: up to %f, %d bright pixels, darkest %f", k, most, solid, least);
        printf("  %s: %.3f of white at most, over a picture of %.1f times white\n", (const char *[]){ "counter", "panel", "notice" }[k], most, back);
    }

    // MetalFX takes PQ codes in 10 bits and gives them back, so the program that shows its picture can turn them into light.
    MTLFXSpatialScalerDescriptor *fx = [MTLFXSpatialScalerDescriptor new];
    fx.inputWidth = 64; fx.inputHeight = 64; fx.outputWidth = 100; fx.outputHeight = 100;
    fx.colorTextureFormat = fx.outputTextureFormat = TEN;
    fx.colorProcessingMode = MTLFXSpatialScalerColorProcessingModePerceptual;
    id<MTLFXSpatialScaler> scaler = [MTLFXSpatialScalerDescriptor supportsDevice:device] ? [fx newSpatialScalerWithDevice:device] : nil;
    if (scaler) {
        MTLTextureDescriptor *od = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:TEN width:100 height:100 mipmapped:NO];
        od.usage = scaler.outputTextureUsage | MTLTextureUsageShaderRead; od.storageMode = MTLStorageModePrivate;
        id<MTLTexture> out = [device newTextureWithDescriptor:od];
        id<MTLCommandBuffer> cb = [queue commandBuffer];
        scaler.colorTexture = bright10; scaler.outputTexture = out;
        [scaler encodeToCommandBuffer:cb];
        [cb commit]; [cb waitUntilCompleted];
        gpu_ms = fmax(gpu_ms, (cb.GPUEndTime - cb.GPUStartTime) * 1e3);
        read_light(show(out, nil, HDR_SCENE_PQ, LIGHT, 100, 100, HDR_NEAREST, nil), 50, 50, a);
        CHECK(cb.status == MTLCommandBufferStatusCompleted && close_to(a[0], back, 0.01, 0), "MetalFX: %f, not %f", a[0], back);
    }
    printf("  MetalFX in 10-bit PQ codes: %s\n", scaler ? "right" : "not to be had here, linear scaling instead");

    // Frame generation with it (`WINMAC_HDR_FG`). The codes in 16 bits are off by a quarter of a step at most, and what is shown from them has the light of the
    // picture itself. A still picture and one made of it: the same light to the last bit, with the interface in one piece on the one and in two parts on the other.
    mfx_fg_enabled = 1;
    fence = [device newFence];
    CHECK(hdr_kept(steps) == LIGHT && hdr_kept(white8) == EIGHT, "10 bits are kept in 16, 8 bits as they are");
    id<MTLTexture> kept[2] = { plane(LIGHT, 1024, 4, nil), plane(LIGHT, 1024, 4, nil) };
    id<MTLCommandBuffer> keep = [queue commandBuffer];
    hdr_keep_picture(keep, steps, kept[0]);
    id<MTLBlitCommandEncoder> twice = [keep blitCommandEncoder];
    [twice waitForFence:fence];
    [twice copyFromTexture:kept[0] toTexture:kept[1]];
    [twice endEncoding];
    [keep commit]; [keep waitUntilCompleted];
    CHECK(keep.status == MTLCommandBufferStatusCompleted, "%s", keep.error.localizedDescription.UTF8String ?: "?");
    double step = 0, off = 0;
    int unlike = 0;     // one program draws the interface over a real picture, two over a made one: a point may come out one step of 16 bits apart
    for (int x = 0; x < 1024; x++) for (int y = 0; y < 3; y++) {
        read_light(kept[0], x, y, a);
        for (int i = 0; i < 3; i++) step = fmax(step, fabs(a[i] * 1023 - ((y == 1 && i == 1) || (y == 2 && i == 2) ? 0 : x)));
    }
    CHECK(step < 0.26, "%f of a step", step);
    id<MTLTexture> signs = plane(EIGHT, 2048, 8, ^uint32_t(NSUInteger x, NSUInteger y) { return x % 7 < 3 ? eight(99, 99, 99, 0) : eight((uint32_t)(x * 5) & 255, (uint32_t)(x * 3) & 255, (uint32_t)x & 255, (uint32_t)(x * 11) & 255); });
    id<MTLBuffer> goes = [device newBufferWithLength:120 * 68 options:MTLResourceStorageModeShared];
    memset(goes.contents, 0, goes.length);
    const struct { float size[2], motion[2], view[2], side, part; uint32_t anew, bare; int32_t down, spare; } ask = { .size = { 2048, 8 }, .view = { 1024, 4 }, .side = 2048 / 120.0f, .part = 0.5f, .down = 1 };
    const typeof(ask) *asked = &ask;
    for (int look = 0; look < 2; look++) for (int f = HDR_NEAREST; f <= HDR_SHRINK; f++) for (int w = 1024; w <= 1536; w += 512) {
        hdr_look = look; settle();
        const int h = w / 256;
        id<MTLTexture> real = show(kept[0], signs, HDR_SCENE_PQ, LIGHT, w, h, f, nil), before = show(steps, signs, HDR_SCENE_PQ, LIGHT, w, h, f, nil);
        id<MTLTexture> made = show(kept[1], nil, HDR_SCENE_PQ, LIGHT, w, h, f, ^(id<MTLRenderCommandEncoder> e) {
            CHECK(hdr_mark(HDR_REST), "no program for the interface of a made picture");
            [e setRenderPipelineState:hdr_mark(HDR_REST)];
            [e setFragmentTexture:signs atIndex:0];
            [e setFragmentBuffer:goes offset:0 atIndex:0];
            [e setFragmentBytes:asked length:sizeof *asked atIndex:1];
            [e setFragmentBuffer:hdr_tables offset:hdr_table_at() atIndex:2];
            [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        });
        for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
            read_light(real, x, y, a); read_light(made, x, y, b); read_light(before, x, y, c);
            const double most = fmax(fabs(c[0]), fmax(fabs(c[1]), fabs(c[2])));
            for (int i = 0; i < 3; i++) {
                CHECK(close_to(a[i], b[i], 0.001, 1e-7), "look %d, filter %d, %d wide, at %d %d: real %.7f, made %.7f", look, f, w, x, y, a[i], b[i]);
                if (a[i] != b[i]) unlike++;
                CHECK(close_to(a[i], c[i], 0, fmax(0.008 * most, 2e-4)), "look %d, filter %d, %d wide, at %d %d: from 16 bits %.7f, from 10 %.7f", look, f, w, x, y, a[i], c[i]);
                if (most > 0.01) off = fmax(off, fabs(a[i] - c[i]) / most);
            }
        }
    }
    hdr_look = 0; mfx_fg_enabled = 0; settle();
    printf("  with frame generation: codes right to %.2f of a step, real and made alike but for the last bit of %d values, %.2f %% at most off the picture without it\n", step, unlike, off * 100);

    // The layer, with no window around it: wide from the first picture in PQ, and after 120 without as it was, down to a colour space of its own.
    void (^turn)(void) = ^{ [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]]; };
    layer = [Noting layer];
    layer.device = device; layer.pixelFormat = EIGHT; layer.drawableSize = CGSizeMake(64, 64); layer.maximumDrawableCount = 3;
    CGColorSpaceRef own = CGColorSpaceCreateWithName(kCGColorSpaceDisplayP3);
    for (int k = 0; k < 2; k++) {
        layer.colorspace = k ? own : NULL;
        for (int i = 0; i < 130; i++) hdr_layer_for(0);
        turn();
        CHECK(layer.pixelFormat == EIGHT && !layer.wantsExtendedDynamicRangeContent && layer.colorspace == (k ? own : NULL), "a title without PQ leaves the layer alone");
        order = [NSMutableString new];
        hdr_layer_for(HDR_SCENE_PQ); turn();
        CFStringRef name = layer.colorspace ? CGColorSpaceCopyName(layer.colorspace) : NULL;
        CHECK(layer.pixelFormat == LIGHT && layer.wantsExtendedDynamicRangeContent && !layer.EDRMetadata && name && CFEqual(name, kCGColorSpaceExtendedLinearITUR_2020), "the wide layer");
        if (@available(macOS 15.0, *)) CHECK([layer.toneMapMode isEqual:CAToneMapModeNever], "macOS fits nothing");
        id<CAMetalDrawable> d0 = [layer nextDrawable];
        CHECK(d0 && d0.texture.pixelFormat == LIGHT, "its pictures have 16 bits");
        d0 = nil;
        // A picture that a thread waits for meanwhile has the old format. If the colours came first, it would have the new ones already.
        CHECK([order isEqual:@" format colours"], "the order:%s", order.UTF8String);
        [order setString:@""];
        for (int i = 0; i < 119; i++) hdr_layer_for(0);
        turn();
        CHECK(layer.pixelFormat == LIGHT, "a short film in SDR does not change it");
        hdr_layer_for(0); turn();
        CHECK(layer.pixelFormat == EIGHT && !layer.wantsExtendedDynamicRangeContent && layer.colorspace == (k ? own : NULL) && [layer nextDrawable].texture.pixelFormat == EIGHT, "and back");
        if (@available(macOS 15.0, *)) CHECK([layer.toneMapMode isEqual:CAToneMapModeAutomatic], "and back");
        CHECK([order isEqual:@" format colours"], "the order on the way back:%s", order.UTF8String);
    }
    printf("  the layer changes for a picture in PQ, and back\n");
    hdr_screen_main();          // the real screen of this Mac, only to say what it is
    printf("  this Mac's screen: %.2f times white now, %.2f at most\n", atomic_load(&hdr_room_now) * 1e-6, atomic_load(&hdr_room_possible) * 1e-6);
    for (int i = 0; i < HDR_TABLES; i++) CHECK(!atomic_load(&hdr_flying[i]), "table %d is still said to be read", i);
    printf("hdr picture: ok (%s, longest order %.2f ms)\n", device.name.UTF8String, gpu_ms);
} return 0; }
OBJC
} > "$tmp/check.m"
clang -fobjc-arc -Wall -Wno-unused-function -Itools/metal/bridge -o "$tmp/check" "$tmp/check.m" -framework AppKit -framework Metal -framework MetalFX -framework QuartzCore
"$tmp/check"
