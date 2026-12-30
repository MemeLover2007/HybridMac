// SPDX-License-Identifier: GPL-3.0-or-later
// Private, opt-in guide for the eight most common button prompts. No game resources.
// The input side reports the layout, not key presses. Only the macOS side knows the pad's profile.
#pragma once
#import <Foundation/Foundation.h>
#import <CoreText/CoreText.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Metal/Metal.h>
#include <stdatomic.h>
#include <math.h>
#include <string.h>

enum { IG_PAD = 1, IG_KEYS, IG_DRIVE, IG_CLASSIC, IG_CLASSIC_DRIVE, IG_COUNT };
enum { IG_W = 760, IG_H = 46, IG_SCALE = 2, IG_COLS = IG_W * IG_SCALE, IG_ROWS = IG_H * IG_SCALE };

static int ig_layout(unsigned requested, int dualSense)
{
    if (requested >= IG_COUNT || (requested == IG_PAD && !dualSense)) return 0;
    return (int)requested;
}

static MTLViewport ig_place(MTLViewport view)
{
    double s = fmin(view.width * 0.94 / IG_W, fmin(2.0, fmax(0.82, view.height / 1080.0)));
    double w = floor(IG_W * s), h = floor(IG_H * s);
    return (MTLViewport){view.originX + floor((view.width - w) / 2),
        view.originY + floor(view.height * 0.965 - h), w, h, 0, 1};
}

static void ig_box(CGContextRef c, CGRect r, double radius, double red, double green, double blue, double a)
{
    CGPathRef path = CGPathCreateWithRoundedRect(r, radius, radius, NULL);
    CGContextSetRGBFillColor(c, red, green, blue, a);
    CGContextAddPath(c, path);
    CGContextFillPath(c);
    CGPathRelease(path);
}

static void ig_word(CGContextRef c, CTFontRef font, NSString *word, double x, double y, unsigned rgb)
{
    NSAttributedString *text = [[NSAttributedString alloc] initWithString:word attributes:@{
        (__bridge NSString *)kCTFontAttributeName: (__bridge id)font,
        (__bridge NSString *)kCTForegroundColorFromContextAttributeName: @YES
    }];
    CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)text);
    CGRect b = CTLineGetBoundsWithOptions(line, kCTLineBoundsUseGlyphPathBounds);
    CGContextSetRGBFillColor(c, (rgb >> 16) / 255., ((rgb >> 8) & 255) / 255., (rgb & 255) / 255., 1);
    CGContextSetTextPosition(c, x - CGRectGetMidX(b), y - CGRectGetMidY(b));
    CTLineDraw(line, c);
    CFRelease(line);
}

static void ig_shape(CGContextRef c, int i, double x, double y)
{
    double d = 6.3;
    CGContextSetRGBStrokeColor(c, 0.97, 0.99, 1, 1);
    CGContextSetLineWidth(c, 2.0);
    CGContextSetLineJoin(c, kCGLineJoinRound);
    CGContextSetLineCap(c, kCGLineCapRound);
    switch (i) {
        case 0:
            CGContextMoveToPoint(c, x - d, y - d); CGContextAddLineToPoint(c, x + d, y + d);
            CGContextMoveToPoint(c, x - d, y + d); CGContextAddLineToPoint(c, x + d, y - d);
            break;
        case 1:
            CGContextAddEllipseInRect(c, CGRectMake(x - 7, y - 7, 14, 14));
            break;
        case 2:
            CGContextAddRect(c, CGRectMake(x - d, y - d, 2 * d, 2 * d));
            break;
        case 3:
            CGContextMoveToPoint(c, x, y + 7);
            CGContextAddLineToPoint(c, x + 7.7, y - 6);
            CGContextAddLineToPoint(c, x - 7.7, y - 6);
            CGContextClosePath(c);
            break;
    }
    CGContextStrokePath(c);
}

// Keys of the player's own (WINMAC_KEY_BINDINGS): what stands on the eight keys of a keyboard's layout.
enum { IG_KEYS_SHOWN = 8, IG_NAMES_MAX = 256 };

static NSArray<NSString *> *ig_words(const char *names, size_t length)
{
    if (!names || !length || length >= IG_NAMES_MAX) return nil;
    NSString *all = [[NSString alloc] initWithBytes:names length:length encoding:NSUTF8StringEncoding];
    NSArray<NSString *> *words = [all componentsSeparatedByString:@"\t"];
    return words.count == IG_KEYS_SHOWN ? words : nil;
}

// `size` or as much less as `word` needs to fit into `room`.
static CTFontRef ig_fitting(NSString *word, double size, double room)
{
    CTFontRef font = CTFontCreateUIFontForLanguage(kCTFontUIFontEmphasizedSystem, size, NULL);
    if (!font) return NULL;
    NSAttributedString *text = [[NSAttributedString alloc] initWithString:word attributes:@{(__bridge NSString *)kCTFontAttributeName: (__bridge id)font}];
    CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)text);
    double wide = CTLineGetTypographicBounds(line, NULL, NULL, NULL);
    CFRelease(line);
    if (wide <= room) return font;
    CFRelease(font);
    return CTFontCreateUIFontForLanguage(kCTFontUIFontEmphasizedSystem, size * room / wide, NULL);
}

// RGBA with straight alpha, as the bridge's existing overlay sampler expects. `own`: what stands on the keys, or nil.
static NSData *ig_drawn(int layout, NSArray<NSString *> *own)
{
    if (layout <= 0 || layout >= IG_COUNT) return nil;
    const BOOL pad = layout == IG_PAD;
    const BOOL drive = layout == IG_DRIVE || layout == IG_CLASSIC_DRIVE;
    const BOOL classic = layout == IG_CLASSIC || layout == IG_CLASSIC_DRIVE;
    NSString *source[] = {@"A", @"B", @"X", @"Y", @"LB", @"RB", @"LT", @"RT"};
    NSString *keys[] = { @"Space", @"C", @"R", @"F", @"Tab", @"Q", drive ? @"S" : @"U", drive ? @"W" : @"O" };
    NSString *shoulder[] = {@"L1", @"R1", @"L2", @"R2"};
    if (classic) {
        keys[0] = drive ? @"Space" : @"Shift";
        keys[1] = @"R";
        keys[2] = drive ? @"C" : @"Space";
    }
    for (int i = 0; own && i < IG_KEYS_SHOWN; ++i) keys[i] = own[i];
    NSMutableData *img = [NSMutableData dataWithLength:IG_COLS * IG_ROWS * 4];
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef c = CGBitmapContextCreate(img.mutableBytes, IG_COLS, IG_ROWS, 8, IG_COLS * 4, space,
        (CGBitmapInfo)kCGImageAlphaPremultipliedLast | (CGBitmapInfo)kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    if (!c) return nil;
    CGContextScaleCTM(c, IG_SCALE, IG_SCALE);
    CTFontRef font = CTFontCreateUIFontForLanguage(kCTFontUIFontEmphasizedSystem, 14.0, NULL);
    CTFontRef small = CTFontCreateUIFontForLanguage(kCTFontUIFontEmphasizedSystem, 12.5, NULL);
    if (!font || !small) {
        if (font) CFRelease(font);
        if (small) CFRelease(small);
        CGContextRelease(c);
        return nil;
    }
    ig_box(c, CGRectMake(0, 0, IG_W, IG_H), 14, 0.045, 0.066, 0.103, 0.94);
    ig_box(c, CGRectMake(15, 20, 6, 6), 3, 0.34, 0.83, 0.94, 1);
    NSString *title = pad ? @"DualSense" : drive ? @"Driving" : @"Keyboard";
    ig_word(c, font, title, 66, classic ? 30 : 23, 0xeff4fc);
    if (classic) ig_word(c, small, @"Classic", 66, 14, 0x9dceea);
    for (int n = 0; n < 2; n++) ig_box(c, CGRectMake(116 + 319 * n, 11, 1, 24), 0.5, 1, 1, 1, 0.22);
    const unsigned color[] = {0x7ce5ad, 0xff918e, 0x85c5ff, 0xffd073};
    for (int i = 0; i < 8; ++i) {
        double x = 132 + i * 78 + (i >= 4 ? 8 : 0);
        ig_word(c, i < 4 ? font : small, source[i], x, 23, i < 4 ? color[i] : 0xb9c9de);
        double mid = x + 36;
        if (pad) {
            ig_box(c, CGRectMake(mid - 17, 8, 34, 30), i < 4 ? 15 : 8, 0.17, 0.23, 0.31, 1);
            if (i < 4) ig_shape(c, i, mid, 23);
            else ig_word(c, font, shoulder[i - 4], mid, 23, 0xf6faff);
        } else {
            double w = keys[i].length > 3 ? 50 : keys[i].length > 1 ? 36 : 28;
            ig_box(c, CGRectMake(mid - w / 2, 8, w, 29), 6, 0.51, 0.60, 0.72, 1);
            ig_box(c, CGRectMake(mid - w / 2, 10.5, w, 26.5), 6, 0.94, 0.96, 0.99, 1);
            CTFontRef fitting = own ? ig_fitting(keys[i], keys[i].length > 1 ? 12.5 : 14.0, w - 5) : NULL;
            ig_word(c, fitting ? fitting : keys[i].length > 1 ? small : font, keys[i], mid, 24, 0x0b1626);
            if (fitting) CFRelease(fitting);
        }
    }
    CFRelease(small); CFRelease(font); CGContextRelease(c);
    unsigned char *p = img.mutableBytes;
    for (size_t n = 0; n < IG_COLS * IG_ROWS; n++, p += 4) {
        if (p[3] && p[3] != 255) for (int i = 0; i < 3; i++)
            p[i] = (unsigned char)((255u * p[i] + p[3] / 2u) / p[3]);
    }
    return img;
}

static NSData *ig_pixels(int layout)
{
    return ig_drawn(layout, nil);
}

static id<MTLTexture> ig_made(id<MTLDevice> gpu, NSData *pixels)
{
    MTLTextureDescriptor *desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm
        width:IG_COLS height:IG_ROWS mipmapped:NO];
    desc.storageMode = MTLStorageModeShared;
    desc.usage = MTLTextureUsageShaderRead;
    id<MTLTexture> t = pixels ? [gpu newTextureWithDescriptor:desc] : nil;
    [t replaceRegion:MTLRegionMake2D(0, 0, IG_COLS, IG_ROWS) mipmapLevel:0 withBytes:pixels.bytes bytesPerRow:IG_COLS * 4];
    return t;
}

// The names of now, and the pictures of the last few: getting in and out of a car goes back and forth between two. Only the
// serialized presenter writes here; the worker has the picture and its phase alone.
enum { IG_OWN = 8 };
static char ig_names[IG_NAMES_MAX];
static struct { char names[IG_NAMES_MAX]; int layout; } ig_own[IG_OWN];
static _Atomic int ig_own_phase[IG_OWN];  // as in ig_texture
static id<MTLTexture> ig_own_image[IG_OWN];

// Eight words with a tab between them, or none for the keys that are drawn here anyway.
static int ig_name(const char *names, size_t length)
{
    ig_names[0] = 0;
    if (!length) return 1;
    if (!ig_words(names, length) || memchr(names, 0, length)) return 0;
    memcpy(ig_names, names, length);
    ig_names[length] = 0;
    return 1;
}

static NSData *ig_pixels_named(int layout, const char *names)
{
    return ig_drawn(layout, ig_words(names, strlen(names)));
}

// The picture of a keyboard's layout with the names of now. A place is only used again when seven others have come after it, and
// that takes seconds: no frame on its way still reads its texture.
static id<MTLTexture> ig_texture_named(id<MTLDevice> gpu, int layout)
{
    static unsigned next;
    int at = 0;
    while (at < IG_OWN && (ig_own[at].layout != layout || strcmp(ig_own[at].names, ig_names))) at++;
    if (at < IG_OWN) return atomic_load_explicit(&ig_own_phase[at], memory_order_acquire) == 2 ? ig_own_image[at] : nil;
    at = (int)(next % IG_OWN);
    if (atomic_load_explicit(&ig_own_phase[at], memory_order_acquire) == 1) return nil;
    next++;
    ig_own[at].layout = layout;
    memcpy(ig_own[at].names, ig_names, sizeof ig_names);
    atomic_store_explicit(&ig_own_phase[at], 1, memory_order_relaxed);
    NSString *names = @(ig_names);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        @autoreleasepool {
            id<MTLTexture> t = ig_made(gpu, ig_pixels_named(layout, names.UTF8String));
            ig_own_image[at] = t;
            atomic_store_explicit(&ig_own_phase[at], t ? 2 : 3, memory_order_release);
        }
    });
    return nil;
}

// Only the serialized presenter asks. A worker prepares a layout once. Never modify a texture
// the GPU may still be reading. At most five small textures for the one device of this bridge.
static id<MTLTexture> ig_texture(id<MTLDevice> gpu, int layout)
{
    if (!gpu || layout <= 0 || layout >= IG_COUNT) return nil;
    if (ig_names[0] && layout != IG_PAD) return ig_texture_named(gpu, layout);
    static _Atomic int phase[IG_COUNT];  // 0 cold, 1 preparing, 2 available, 3 failed
    static id<MTLTexture> images[IG_COUNT];
    int status = atomic_load_explicit(&phase[layout], memory_order_acquire);
    if (status == 2) return images[layout];
    if (status != 0) return nil;
    atomic_store_explicit(&phase[layout], 1, memory_order_relaxed);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        @autoreleasepool {
            id<MTLTexture> t = ig_made(gpu, ig_pixels(layout));
            if (t) images[layout] = t;
            atomic_store_explicit(&phase[layout], t ? 2 : 3, memory_order_release);
        }
    });
    return nil;
}
