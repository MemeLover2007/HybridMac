#!/bin/sh
# A photo of the photo mode on the graphics chip, with made-up pictures and no window: tools/metal/bridge/photo.h as it stands, with the bridge's own programs, in an
# order of its own that draws nothing else. The PNG has every texel of the title's picture in its place and its colours, in each format the title shows, and a picture
# in HDR comes out as the arithmetic of hdr-math.h says. Each order takes well under a millisecond. The files are photo.sh's part.
set -eu
cd "$(dirname "$0")/../../.."
tmp="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/winmac-photo.XXXXXX")" && pwd -P)"
trap 'rm -r "$tmp"' EXIT
bridge=tools/macos/metal-bridge.sh
{
    cat <<'OBJC'
#undef NDEBUG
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
#include "photo.h"

enum { W = 61, H = 35 };
static id<MTLCommandQueue> queue;
static uint32_t texel(int x, int y, int red_first)          // no two are alike, and none is the same with its colours or its sides changed
{
    const uint32_t r = (uint32_t)(x * 4 + 3), g = (uint32_t)(y * 7 + 1), b = (uint32_t)(255 - x - y);
    return red_first ? r | g << 8 | b << 16 | 0x40000000u : b | g << 8 | r << 16 | 0x40000000u;
}
static uint32_t code(int x, int y) { return (uint32_t)((y * W + x) * 769 / (W * H - 1)); }      // PQ up to 1000 nits

static NSString *photo_of(MTLPixelFormat format, uint32_t (^at)(int x, int y), u64 marks, MTLPixelFormat target)
{
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format width:W height:H mipmapped:NO];
    d.usage = MTLTextureUsageShaderRead;
    d.storageMode = MTLStorageModeShared;
    d.hazardTrackingMode = MTLHazardTrackingModeUntracked;
    id<MTLTexture> plane = [device newTextureWithDescriptor:d];
    uint32_t px[W * H];
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) px[y * W + x] = at(x, y);
    [plane replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:px bytesPerRow:W * 4];
    __block int why = -1;
    char name[250] = "", *into = name;
    dispatch_group_t title = dispatch_group_create();
    dispatch_group_async(title, dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{ why = ph_take(into, 250); });
    while (!atomic_load(&ph_wanted)) usleep(500);
    id<MTLCommandBuffer> commands = [queue commandBuffer];
    pthread_mutex_lock(&submit_lock);
    hdr_begin(marks, plane, nil, target);
    ph_picture(commands, plane);
    if (hdr_now.on) { const hdr_after over = hdr_flight(nil); [commands addCompletedHandler:^(id<MTLCommandBuffer> done) { (void)done; over(0, 0, nil); }]; }
    [commands commit];
    pthread_mutex_unlock(&submit_lock);
    dispatch_group_wait(title, DISPATCH_TIME_FOREVER);
    assert(why == PH_GOOD && ph_ended(10000) == PH_GOOD);
    return [NSString stringWithFormat:@"%s/%s", getenv("WINMAC_PHOTOS"), name];
}
static void compare(NSString *file, int tolerance, uint32_t (^want)(int x, int y))         // `want` as blue, green, red
{
    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:file], NULL);
    CGImageRef image = CGImageSourceCreateImageAtIndex(source, 0, NULL);
    assert(image && CGImageGetWidth(image) == W && CGImageGetHeight(image) == H);
    uint32_t px[W * H];
    CGContextRef into = CGBitmapContextCreate(px, W, H, 8, W * 4, CGImageGetColorSpace(image), (CGBitmapInfo)kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little);
    CGContextDrawImage(into, CGRectMake(0, 0, W, H), image);
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) for (int c = 0; c < 3; c++) {
        const int is = px[y * W + x] >> 8 * c & 255, was = want(x, y) >> 8 * c & 255;
        if (abs(is - was) > tolerance) { fprintf(stderr, "photo picture: %d, %d, colour %d: %d and not %d\n", x, y, c, is, was); exit(1); }
    }
    CGContextRelease(into);
    CGImageRelease(image);
    CFRelease(source);
}

int main(void) { @autoreleasepool {
    device = MTLCreateSystemDefaultDevice();
    queue = [device newCommandQueue];
    fence = [device newFence];
    assert(make_present_pipeline());
    uint32_t (^usual)(int, int) = ^(int x, int y) { return texel(x, y, 0); };
    compare(photo_of(MTLPixelFormatBGRA8Unorm, usual, 0, MTLPixelFormatBGRA8Unorm), 0, usual);
    compare(photo_of(MTLPixelFormatRGBA8Unorm, ^(int x, int y) { return texel(x, y, 1); }, 0, MTLPixelFormatBGRA8Unorm), 0, usual);
    compare(photo_of(MTLPixelFormatRGB10A2Unorm, ^(int x, int y) { const uint32_t v = texel(x, y, 1); return (v & 255) * 1023 / 255 | (v >> 8 & 255) * 1023 / 255 << 10 | (v >> 16 & 255) * 1023 / 255 << 20; },
                     0, MTLPixelFormatBGRA8Unorm), 1, usual);

    // HDR: a title that was told up to 1000 nits, on a screen with room, into the window's layer of 16 bits. The photo is grey where the picture is.
    assert(hdr_make_programs());
    hdr_peak = 1000;
    hdr_look = 1;
    atomic_store(&hdr_room_now, 4000000);
    static struct hdr_row rows[HDR_ROWS];
    hdr_fill(rows, hdr_white, hdr_peak, 4, 1, 1);
    compare(photo_of(MTLPixelFormatRGB10A2Unorm, ^(int x, int y) { const uint32_t v = code(x, y); return v | v << 10 | v << 20; }, HDR_SCENE_PQ, MTLPixelFormatRGBA16Float), 1, ^(int x, int y) {
        const struct hdr_row r = rows[code(x, y)];
        const double l = fmin(r.light * r.sdr, 1.0);
        const uint32_t v = (uint32_t)lround(255 * (l <= 0.0031308 ? l * 12.92 : 1.055 * pow(l, 1 / 2.4) - 0.055));
        return v | v << 8 | v << 16;
    });
    // A film in SDR in the same layer is what it is.
    compare(photo_of(MTLPixelFormatBGRA8Unorm, usual, 0, MTLPixelFormatRGBA16Float), 0, usual);
    puts("photo picture: ok");
} }
OBJC
} > "$tmp/check.m"
xcrun clang -fobjc-arc -mmacosx-version-min=15.0 -Wall -Wno-unused-function -Wno-unused-variable -Itools/metal/bridge ${WINMAC_ONLY_COMPILE:+-fsyntax-only} "$tmp/check.m" -o "$tmp/check" \
    -framework AppKit -framework Metal -framework MetalFX -framework QuartzCore -framework ImageIO 2> "$tmp/said" || { cat "$tmp/said"; exit 1; }
[ -z "${WINMAC_ONLY_COMPILE:-}" ] || { grep 'check.m.*warning:' "$tmp/said" || true; exit 0; }
WINMAC_PHOTOS="$tmp/photos" "$tmp/check"
