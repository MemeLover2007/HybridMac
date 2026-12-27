#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# The F10 menu as the bridge draws it (tools/metal/bridge/hybrid-menu.h), without a game, a window or a graphics chip.
#   hybrid-menu.sh [WORDS [PICTURES]]
# WORDS: a folder with the messages of the real menu. The program's own tests write them:
#   WINMAC_MENU_WORDS=WORDS cargo test -p winmac-hle settings
# Then every page, choice and question is drawn too, and no line of any of them may be cut off. PICTURES: a folder for PNG files of them.
set -eu
cd "$(dirname "$0")/../../.."
check=$(mktemp -t hybrid-menu)
lines=$(mktemp -t hybrid-menu)
trap 'rm -f "$check" "$lines"' EXIT
# Everything an option can say about how it stands: those lines depend on the Mac, so the program's tests do not meet them.
{
    sed -n '/^fn ours_status(/,/^}/p' crates/winmac-hle/src/settings.rs
    sed -n '/^pub(super) fn status(/,/^}/p' crates/winmac-hle/src/modules/fidelityfx/spatial.rs
} | grep -v '^ *//' | grep -o '"[A-Z][^"]* [^"]*"' | tr -d '"' > "$lines"
clang -O1 -fobjc-arc -Wall -Wextra -Werror -Itools/metal/bridge -x objective-c -o "$check" \
    -framework AppKit -framework CoreText -framework ImageIO - <<'OBJC'
#undef NDEBUG
#include <assert.h>
#include <time.h>
#import <ImageIO/ImageIO.h>
#import "hybrid-menu.h"

static double light(unsigned value)
{
    double s = (value & 255) / 255.;
    return s <= .04045 ? s / 12.92 : pow((s + .055) / 1.055, 2.4);
}
static double luminance(unsigned colour)
{
    return .2126 * light(colour >> 16) + .7152 * light(colour >> 8) + .0722 * light(colour);
}
static double contrast(unsigned a, unsigned b)
{
    double x = luminance(a), y = luminance(b);
    return (MAX(x, y) + .05) / (MIN(x, y) + .05);
}
// Letters 4.5 to 1 and signs 3 to 1 against what is behind them, with the cursor on the row and without.
static void colours(HMColours p)
{
    for (unsigned i = 0; i < 2; i++) {
        unsigned bg = i ? p.selected : p.card, track = i ? p.on : p.off;
        assert(contrast(p.ink, bg) >= 4.5 && contrast(p.tint, bg) >= 4.5);
        assert(contrast(p.bad, bg) >= 4.5 && contrast(p.focus, bg) >= 4.5);
        assert(contrast(track, p.card) >= 3 && contrast(track, p.selected) >= 3);
        assert(contrast(track, 0xFFFFFF) >= 3);
    }
    assert(contrast(p.soft, p.card) >= 4.5 && contrast(p.soft, p.ground) >= 4.5);
    assert(contrast(p.ink, p.badge) >= 4.5 && contrast(p.tint, p.ground) >= 4.5);
    assert(contrast(p.bad, p.ground) >= 4.5);
    assert(contrast(0x2E1248, 0xFFD36B) >= 4.5 && contrast(0x2E1248, 0xFF8596) >= 4.5 && contrast(0xFFF1E6, 0x180C2E) >= 4.5);
}

// Made up, in the form that crates/winmac-hle/src/settings/menu/hybrid.rs describes.
static NSMutableArray *example(void)
{
    return [@[@"HM2", (@"Picture\x1e" "Controls\x1eGame"), @"0", @"1", @"0", @"3", @"What it does.", @"How it stands.", @"0", @"Keys:",
              @"upscaler", @"Upscaler", @"Default", @"choice", @"frame_counter", @"Counter", @"On", @"on",
              @"quit", @"Quit the game?", @"Cancel\x1eQuit game", @"ask0", @"A", @"Shift"] mutableCopy];
}
static NSData *packed(NSArray *fields)
{
    return [[fields componentsJoinedByString:@"\x1f"] dataUsingEncoding:NSUTF8StringEncoding];
}

static void save(CGContextRef c, NSString *path)
{
    CGImageDestinationRef out = CGImageDestinationCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path], CFSTR("public.png"), 1, NULL);
    CGImageRef pic = CGBitmapContextCreateImage(c);
    assert(out && pic);
    CGImageDestinationAddImage(out, pic, NULL);
    assert(CGImageDestinationFinalize(out));
    CGImageRelease(pic);
    CFRelease(out);
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        colours(hm_day);
        colours(hm_night);
        NSMutableDictionary<NSString *, NSData *> *all = [@{ @"example": packed(example()) } mutableCopy];
        // Nothing of a message is believed.
        assert(!hm_menu(NULL, 12, 1920, 1080, NO) && !hm_menu("abc", 3, 1920, 1080, NO) && !hm_menu("\xff", 1, 1920, 1080, NO));
        for (NSArray *bad in @[@[@0, @"HM1"], @[@1, (@"a\x1e" "b\x1e" "c\x1e" "d\x1e" "e")], @[@2, @"3"], @[@2, @"page"], @[@3, @"3"], @[@3, @"13"],
                               @[@4, @"yes"], @[@4, @"4"], @[@5, @"0"], @[@5, @"99"], @[@5, @"5"], @[@8, @"-1"], @[@13, @"unknown"],
                               @[@21, @"ask2"], @[@21, @"ask/"], @[@21, @"ask"], @[@22, (@"A\x1f" "B")]]) {
            NSMutableArray *fields = example();
            fields[[bad[0] unsignedIntegerValue]] = bad[1];
            NSData *d = packed(fields);
            assert(!hm_menu(d.bytes, d.length, 1920, 1080, NO));
        }
        NSUInteger real = 0;
        if (argc > 1 && argv[1][0]) {
            NSString *folder = @(argv[1]);
            for (NSString *name in [NSFileManager.defaultManager contentsOfDirectoryAtPath:folder error:NULL]) {
                all[name] = [NSData dataWithContentsOfFile:[folder stringByAppendingPathComponent:name]];
                real++;
            }
            assert(real);
        }
        // From a small window to 4K, wide and tall.
        const int sizes[][2] = { {640,360}, {960,540}, {1280,720}, {1920,1080}, {3840,2160}, {1000,1450}, {3440,1440}, {1024,768} };
        double spent[2] = { 0 };
        int times = 0;
        int drawn = 0;
        for (NSString *name in [all.allKeys sortedArrayUsingSelector:@selector(compare:)]) for (int day = 0; day < 2; day++) @autoreleasepool {
            NSData *d = all[name];
            assert(!hm_menu(d.bytes, d.length, 100, 100, day));
            double shape = 0;
            for (int i = 0; i < (int)(sizeof sizes / sizeof sizes[0]); i++) {
                const int w = sizes[i][0], h = sizes[i][1], cut = hm_cut;
                const double began = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) * 1e-6;
                CGContextRef c = hm_menu(d.bytes, d.length, w, h, day);
                const double took = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) * 1e-6 - began;
                assert(c);
                if (h == 1080 || h == 2160) spent[h == 2160] += took, times += h == 1080;
                const size_t width = CGBitmapContextGetWidth(c), height = CGBitmapContextGetHeight(c);
                assert(width <= (size_t)w && height <= (size_t)h);
                // It uses the picture's height or width: the letters are as large as they can be.
                assert(height >= .85 * h || width >= .85 * w);
                const uint8_t *pixels = CGBitmapContextGetData(c);
                assert(pixels[3] == 0 && pixels[4 * (width * height - 1) + 3] == 0);
                assert(pixels[4 * ((height / 2) * width + width / 2) + 3] == 255);
                if (hm_cut != cut) {
                    fprintf(stderr, "%s: %d lines are cut off at %dx%d\n", name.UTF8String, hm_cut - cut, w, h);
                    return 1;
                }
                if (i == 3) shape = (double)width / height;
                if (argc > 2) save(c, [@(argv[2]) stringByAppendingPathComponent:[NSString stringWithFormat:@"%@-%@-%dx%d.png", day ? @"day" : @"night", name, w, h]]);
                CGContextRelease(c);
                drawn++;
            }
            // The menu keeps its size from page to page, and in the question.
            static double before;
            if (![name isEqual:@"example"]) {
                assert(!before || fabs(before - shape) < .002);
                before = shape;
            }
        }
        // The line on how an option stands, as it is while a value is chosen.
        int said = 0;
        for (NSString *line in [[NSString stringWithContentsOfFile:@(getenv("WINMAC_MENU_LINES")) encoding:NSUTF8StringEncoding error:NULL]
                                   componentsSeparatedByString:@"\n"]) if (line.length) @autoreleasepool {
            NSMutableArray *fields = example();
            fields[7] = [@"Now: " stringByAppendingString:line];
            NSData *d = packed(fields);
            const int cut = hm_cut;
            CGContextRef c = hm_menu(d.bytes, d.length, 1280, 720, YES);
            assert(c);
            CGContextRelease(c);
            if (hm_cut != cut) return fprintf(stderr, "too long: %s\n", line.UTF8String), 1;
            said++;
        }
        assert(said >= 10);
        printf("F10 menu: %d drawings, %lu messages of the real menu, %d lines on how an option stands; colours, sizes, edges OK", drawn, (unsigned long)real, said);
        if (real) printf("; the first drawing in a new size takes %.1f ms of one core at 1080p, %.1f ms at 4K", spent[0] / times, spent[1] / times);
        puts("");
    }
}
OBJC
WINMAC_MENU_LINES=$lines "$check" "$@"
