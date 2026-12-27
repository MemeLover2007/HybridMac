#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# A short test of AMD Redstone's folder on this Mac's graphics chip, without a window and without a title:
#   tools/macos/redstone/smoke.sh FOLDER [--json] [--way NAME]
# Six made-up pictures go through the same steps as in a title (tools/metal/bridge/redstone-net.h). Where the picture between two of them has to be is
# known, so every made one is held against it: a wrong number anywhere in the network shows. Takes a few seconds, the graphics chip works for about
# 20 ms of them on an M5. 0: the folder works here. 1: it does not, and the line says why.
set -e
folder="$1"
[ -n "$folder" ] || { echo "usage: $0 FOLDER [--json] [--way NAME]" >&2; exit 2; }
shift
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT
no() { if [ "$json" = 1 ]; then printf '{"ok":false,"way":"","ms":0,"build_s":0,"why":"%s"}\n' "$1"; else echo "AMD Redstone does not work here: $1"; fi; exit 1; }
json=0; case " $* " in *" --json "*) json=1 ;; esac
cat > "$work/smoke.mm" <<'MM'
#include "redstone-net.h"
#include <ctime>
enum { W = 1920, H = 1080, SW = 1280, SH = 720, PICTURES = 6 };
static const double LONGEST = 100;               // of one command buffer, in ms: a chip that needs longer is not asked again
static double now() { return double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW)) / 1e9; }
static std::string way_name;
static double open_s = 0;
static bool as_json = false;
[[noreturn]] static void end(bool ok, double ms, double ours, double net, bool same, const std::string &why)
{
    std::string clean;
    for (char c : why) clean += c == '"' || c == '\\' || (unsigned char)c < 32 ? ' ' : c;
    if (as_json) printf("{\"ok\":%s,\"way\":\"%s\",\"ms\":%.2f,\"build_s\":%.2f,\"off\":%.3f,\"off_net\":%.3f,\"exact\":%s,\"why\":\"%s\"}\n", ok ? "true" : "false", way_name.c_str(), ms, open_s, ours, net, same ? "true" : "false", clean.c_str());
    else if (ok) printf("AMD Redstone works here: the way %s, %.2f ms for a picture, made ready in %.1f s, %.2f and %.2f of 255 off%s\n", way_name.c_str(), ms, open_s, ours, net, same ? ", every byte as expected" : "");
    else printf("AMD Redstone does not work here: %s\n", clean.c_str());
    fflush(stdout);
    _exit(ok ? 0 : 1);
}
// A wall with a pattern goes by, a box before it goes its own way, and in a window something moves that no motion vector tells of, like a mirror: there
// only the network can find the way. t: in half pictures. Whole numbers only: the same picture on every Mac.
static bool in_box(int x, int y, int t) { return x >= 1400 - 12 * t && x < 1730 - 12 * t && y >= 420 + 6 * t && y < 680 + 6 * t; }
static bool in_window(int x, int y) { return x >= 240 && x < 880 && y >= 560 && y < 960; }
static uint32_t dot(int x, int y) { uint32_t h = uint32_t(x) * 73856093u ^ uint32_t(y) * 19349663u; h ^= h >> 13; h *= 0x5bd1e995u; return (h ^ (h >> 15)) & 63; }
static int soft(int x, int y, int cell)
{
    const int a = x / cell, b = y / cell, fx = x % cell, fy = y % cell;
    return int((dot(a, b) * uint32_t((cell - fx) * (cell - fy)) + dot(a + 1, b) * uint32_t(fx * (cell - fy)) + dot(a, b + 1) * uint32_t((cell - fx) * fy) + dot(a + 1, b + 1) * uint32_t(fx * fy)) / uint32_t(cell * cell));
}
static std::vector<uint8_t> color(int t)
{
    std::vector<uint8_t> p(W * H * 4);
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
        const bool box = in_box(x, y, t);
        const bool window = !box && in_window(x, y);
        const int u = box ? x + 12 * t : window ? x - 3 * t + 640 : x + 6 * t + 64, v = box ? y - 6 * t : window ? y + 2 * t : y;
        const int n = soft(u, v, 7), m = soft(u, v, 40);
        uint8_t *c = &p[size_t(y * W + x) * 4];
        c[0] = uint8_t(box ? 20 + n : window ? 110 + 2 * m : 60 + n + m);
        c[1] = uint8_t(box ? 40 + 80 * ((u / 18 + v / 18) & 1) + n : 40 + n + 2 * m);
        c[2] = uint8_t(box ? 170 + n : 60 + 70 * ((u / 24 + v / 24) & 1) + n);
        c[3] = 255;
    }
    return p;
}
// How far off a picture is on average, of 255, without its edge: what comes in there nobody can know.
static double off(const std::vector<uint8_t> &a, const std::vector<uint8_t> &b)
{
    uint64_t sum = 0, n = 0;
    for (int y = 48; y < H - 48; y++) for (int x = 48; x < W - 48; x++) for (int i = 0; i < 3; i++) { const size_t at = size_t(y * W + x) * 4 + size_t(i); sum += uint64_t(abs(a[at] - b[at])); n++; }
    return double(sum) / double(n);
}
int main(int argc, char **argv)
{
    @autoreleasepool {
        const char *way = nullptr;
        for (int i = 2; i < argc; i++) { if (!strcmp(argv[i], "--json")) as_json = true; else if (!strcmp(argv[i], "--way") && i + 1 < argc) way = argv[++i]; }
        unsetenv("WINMAC_REDSTONE_LINEAR");
        unsetenv("WINMAC_REDSTONE_FIT");
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        id<MTLCommandQueue> queue = [device newCommandQueue];
        if (!queue) end(false, 0, 0, 0, false, "no graphics chip");
        char why[400] = "";
        const double began = now();
        RSNet *net = rs_open(device, @(argv[1]), MTLPixelFormatBGRA8Unorm, way, why, sizeof why);
        open_s = now() - began;
        if (!net) end(false, 0, 0, 0, false, why);
        way_name = rs_way(net);
        const auto texture = [&](MTLPixelFormat format, NSUInteger w, NSUInteger h) {
            MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format width:w height:h mipmapped:NO];
            d.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite;
            d.storageMode = MTLStorageModeShared;
            id<MTLTexture> t = [device newTextureWithDescriptor:d];
            if (!t) end(false, 0, 0, 0, false, "no memory");
            return t;
        };
        id<MTLTexture> colors[2], depths[2], motion = texture(MTLPixelFormatRG16Float, SW, SH), out = texture(MTLPixelFormatBGRA8Unorm, W, H);
        for (int i = 0; i < 2; i++) { colors[i] = texture(MTLPixelFormatBGRA8Unorm, W, H); depths[i] = texture(MTLPixelFormatR32Float, SW, SH); }
        // The camera goes sideways: a point at near / distance 1/64 moves by 8 render pixels, as the wall does.
        id<MTLBuffer> camera = [device newBufferWithLength:208 options:MTLResourceStorageModeShared];
        id<MTLFence> fence = [device newFence];
        if (!camera || !fence) end(false, 0, 0, 0, false, "no memory");
        float *m = static_cast<float *>(camera.contents);
        memset(m, 0, 208);
        for (int k : { 0, 16, 36 }) for (int i = 0; i < 4; i++) m[k + 5 * i] = 1;
        m[8] = -0.8f; m[16 + 8] = 0.8f; m[36 + 8] = 0.8f;
        const uint32_t shown[2] = { W, H };
        memcpy(m + 32, shown, 8);

        std::vector<double> times;
        double ours = 0, plain = 0;
        CC_SHA256_CTX sum;
        CC_SHA256_Init(&sum);
        for (int k = 0; k < PICTURES; k++) @autoreleasepool {
            std::vector<float> z(SW * SH);
            std::vector<uint16_t> v(SW * SH * 2);  // 16-bit floats: 8 = 0x4800, 16 = 0x4c00, -8 = 0xc800
            for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) {
                const bool box = in_box((3 * x + 1) / 2, (3 * y + 1) / 2, 2 * k);
                const size_t at = size_t(y * SW + x);
                z[at] = box ? 0.0625f : 0.015625f;
                v[2 * at] = box ? 0x4c00 : 0x4800;
                v[2 * at + 1] = box ? 0xc800 : 0;
            }
            [colors[k & 1] replaceRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0 withBytes:color(2 * k).data() bytesPerRow:W * 4];
            [depths[k & 1] replaceRegion:MTLRegionMake2D(0, 0, SW, SH) mipmapLevel:0 withBytes:z.data() bytesPerRow:SW * 4];
            [motion replaceRegion:MTLRegionMake2D(0, 0, SW, SH) mipmapLevel:0 withBytes:v.data() bytesPerRow:SW * 4];
            const bool own = k < 4;              // the last two with AMD's own last step, which takes the network's picture everywhere
            RSInput in = {};
            in.color = colors[k & 1];
            in.color_before = k ? colors[!(k & 1)] : nil;
            in.depth = depths[k & 1];
            in.depth_before = k && own ? depths[!(k & 1)] : nil;
            in.motion = motion;
            in.output = out;
            in.camera = camera;
            in.fence = fence;
            RSFrame frame = rs_frame();
            frame.reset = k == 0;
            id<MTLCommandBuffer> commands = [queue commandBuffer];
            const int got = rs_encode(net, commands, &in, &frame, why, sizeof why);
            if (got < 0) end(false, 0, 0, 0, false, why);
            [commands commit];
            [commands waitUntilCompleted];
            if (commands.status != MTLCommandBufferStatusCompleted) end(false, 0, 0, 0, false, "the graphics chip gave up: " + rsnet::string_of(commands.error));
            const double ms = (commands.GPUEndTime - commands.GPUStartTime) * 1e3;
            if (ms > LONGEST) end(false, ms, 0, 0, false, rsnet::text("a picture took %.0f ms", ms));
            if (got != (k > 0)) end(false, ms, 0, 0, false, "the history does not begin with the second picture");
            if (!k) continue;
            times.push_back(ms);
            std::vector<uint8_t> made(W * H * 4);
            [out getBytes:made.data() bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
            CC_SHA256_Update(&sum, made.data(), CC_LONG(made.size()));
            double &worst = own ? ours : plain;
            worst = std::max(worst, off(made, color(2 * k - 1)));
        }
        if (getenv("SMOKE_SUM")) {              // for whoever changes the pictures: how far off is it without a network, the mean of the two?
            const std::vector<uint8_t> a = color(2 * PICTURES - 4), b = color(2 * PICTURES - 2);
            std::vector<uint8_t> mean(a.size());
            for (size_t i = 0; i < a.size(); i++) mean[i] = uint8_t((a[i] + b[i]) / 2);
            fprintf(stderr, "the mean of two pictures: %.2f\n", off(mean, color(2 * PICTURES - 3)));
        }
        rs_close(net);
        unsigned char digest[CC_SHA256_DIGEST_LENGTH];
        CC_SHA256_Final(digest, &sum);
        char hex[2 * sizeof digest + 1] = "";
        for (size_t i = 0; i < sizeof digest; i++) snprintf(hex + 2 * i, 3, "%02x", digest[i]);
        std::sort(times.begin(), times.end());
        const double ms = times[times.size() / 2];
        // The pictures of each way, byte for byte, as an M5 Pro made them. Another chip may round differently: there the distance decides.
        static const struct { const char *way, *sum; } known[] = { { "m5", "8ff81242458603329b3f536a253e74baec43e195b8ef0b0c36c92abd02ac5e4e" }, { "simd", "b25b25da9d9f4a3096e8828f30a212de67c255023d8929fd9cf0b07fbad63e6e" }, { "simd32", "b25b25da9d9f4a3096e8828f30a212de67c255023d8929fd9cf0b07fbad63e6e" } };
        bool same = false;
        for (const auto &one : known) same = same || (way_name == one.way && !strcmp(one.sum, hex));
        if (getenv("SMOKE_SUM")) fprintf(stderr, "%s %s\n", way_name.c_str(), hex);
        const double most_ours = 1.4, most_net = 1.3;       // all three ways are 1.19 to 1.20 and 1.07 off on an M5 Pro, the mean of two pictures 12.8
        const bool good = ours <= most_ours && plain <= most_net;
        end(good, ms, ours, plain, same, good ? "" : rsnet::text("the pictures are %.2f and %.2f of 255 off, at most %.2f and %.2f are expected", ours, plain, most_ours, most_net));
    }
}
MM
/usr/bin/clang++ -arch arm64 -std=c++20 -mmacosx-version-min=15.0 -O2 -fobjc-arc -Wall -Wextra -I"$here/../../metal/bridge" "$work/smoke.mm" -framework Metal -framework Foundation -o "$work/smoke" 2> "$work/said" ||
    { head -20 "$work/said" >&2; no "the test program was not built (are the Xcode command line tools there?)"; }
[ ! -s "$work/said" ] || cat "$work/said" >&2
"$work/smoke" "$folder" "$@"
