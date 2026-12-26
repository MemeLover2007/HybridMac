#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Exercise the exact artwork and Metal cache without a game, Wine, a window or a controller.
set -eu
inc="$(cd "$(dirname "$0")/../../metal/bridge" && pwd)"
run="$(mktemp -d "${TMPDIR:-/tmp}/button-guide.XXXXXX")"
trap 'rm -rf "$run"' EXIT
/usr/bin/clang -O1 -fobjc-arc -Wall -Wextra -I"$inc" -x objective-c - -o "$run/guide" \
    -framework Foundation -framework CoreGraphics -framework CoreText -framework Metal -framework ImageIO <<'SOURCE'
#include "input-guide.h"
#import <ImageIO/ImageIO.h>
#include <assert.h>
#include <unistd.h>

static void preview(NSString *file, NSData *bytes)
{
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGDataProviderRef data = CGDataProviderCreateWithCFData((__bridge CFDataRef)bytes);
    CGImageRef image = CGImageCreate(IG_COLS, IG_ROWS * 5, 8, 32, IG_COLS * 4, space,
        (CGBitmapInfo)kCGImageAlphaLast | (CGBitmapInfo)kCGBitmapByteOrder32Big, data, NULL, false,
        kCGRenderingIntentDefault);
    CGImageDestinationRef out = CGImageDestinationCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:file],
                                                               CFSTR("public.png"), 1, NULL);
    assert(out && image);
    CGImageDestinationAddImage(out, image, NULL);
    assert(CGImageDestinationFinalize(out));
    CFRelease(out); CGImageRelease(image); CGDataProviderRelease(data); CGColorSpaceRelease(space);
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        assert(!ig_layout(0, 1) && !ig_layout(1, 0) && !ig_layout(6, 1));
        assert(ig_layout(1, 1) == 1 && ig_layout(2, 1) == 2);
        for (int w = 600; w <= 7680; w += 8) {
            MTLViewport v = {113, 72, w, floor(w * 9 / 16.0), 0, 1}, span = ig_place(v);
            assert(span.originX >= v.originX && span.originY >= v.originY);
            assert(span.originX + span.width <= v.originX + v.width);
            assert(span.originY + span.height <= v.originY + v.height);
        }
        id<MTLDevice> gpu = MTLCreateSystemDefaultDevice();
        NSMutableData *strip = [NSMutableData new];
        NSMutableSet *images = [NSMutableSet new];
        for (int i = 1; i < IG_COUNT; ++i) {
            NSData *pixels = ig_pixels(i);
            assert(pixels.length == IG_COLS * IG_ROWS * 4);
            const uint8_t *p = pixels.bytes;
            assert(p[3] == 0 && p[(IG_COLS / 2 + IG_COLS * (IG_ROWS / 2)) * 4 + 3] > 200);
            [images addObject:pixels];
            [strip appendData:pixels];
            if (!gpu) continue;
            id<MTLTexture> tex = nil;
            for (int retry = 0; retry < 500 && !tex; retry++) {
                tex = ig_texture(gpu, i);
                if (!tex) usleep(10000);
            }
            assert(tex && tex.width == IG_COLS && tex.height == IG_ROWS);
            for (int j = 0; j < 1000; j++) assert(ig_texture(gpu, i) == tex);
            NSMutableData *read = [NSMutableData dataWithLength:pixels.length];
            [tex getBytes:read.mutableBytes bytesPerRow:IG_COLS * 4 fromRegion:MTLRegionMake2D(0,0,IG_COLS,IG_ROWS) mipmapLevel:0];
            assert([pixels isEqual:read]);
        }
        assert(images.count == 5);
        if (argc == 2) preview([NSString stringWithUTF8String:argv[1]], strip);
        printf("Five layouts, device selection and 886 viewports passed. %s\n",
               gpu ? "Metal cache, 5000 reuses and texture readback passed." : "No Metal device, skipped GPU tests.");
    }
    return 0;
}
SOURCE
"$run/guide" "$@"
