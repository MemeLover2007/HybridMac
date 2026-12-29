#!/bin/sh
# Check the Metal bridge's presentation rectangle without launching a game.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-viewport.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check" "$tmp/said"; rmdir "$tmp"' EXIT

{
    printf '%s\n' '#import <Metal/Metal.h>' '#import <QuartzCore/QuartzCore.h>' '#include <assert.h>' '#include <math.h>' '#include <stdatomic.h>' \
        'static CAMetalLayer *layer;' 'static int fits;' 'static CGSize fit_layer(void) { fits++; return CGSizeZero; }'
    # The Objective-C source is embedded in the bridge's build script.
    sed -n '/^static _Atomic int picture_is_16_10;$/p; /^static int picture_down(void)/p
        /^static int m4_present_direct_16_9_on(void)$/,/^}/p; /^static BOOL picture_fit_enabled(void)$/,/^}/p
        /^static MTLViewport picture_viewport(/,/^}/p; /^static int trial_shape_on(void)$/,/^}/p; /^static void picture_follow(/,/^}/p' "$root/tools/macos/metal-bridge.sh"
    # What fit_layer_main() does to the size of a window's picture, without the window.
    printf '%s\n' 'static CGSize drawable(CGSize pixels)' '{' '    const int forced_w = 0;'
    sed -n '/^    if (forced_w == 0 && m4_present_direct_16_9_on()/,/^    }$/p' "$root/tools/macos/metal-bridge.sh"
    printf '%s\n' '    return pixels;' '}'
    cat <<'OBJC'
static void check(NSUInteger width, NSUInteger height, BOOL fit, MTLViewport expected)
{
    MTLViewport actual = picture_viewport(width, height, fit);
    assert(actual.originX == expected.originX);
    assert(actual.originY == expected.originY);
    assert(actual.width == expected.width);
    assert(actual.height == expected.height);
}

// The two as they were before there was another shape than 16:9.
static MTLViewport viewport_before(NSUInteger width, NSUInteger height, BOOL fit, int direct)
{
    if (fit && direct && llabs((long long)width * 9LL - (long long)height * 16LL) < 32LL)
        return (MTLViewport){ 0, 0, (double)width, (double)height, 0, 1 };
    double w = width, h = height;
    if (fit && width * 9 > height * 16) w = fmax(1, floor(h * 16 / 9));
    if (fit && width * 9 < height * 16) h = fmax(1, floor(w * 9 / 16));
    return (MTLViewport){ floor((width - w) / 2), floor((height - h) / 2), w, h, 0, 1 };
}
static CGSize drawable_before(CGSize pixels)
{
    double orig_w = floor(pixels.width + 0.5), orig_h = floor(pixels.height + 0.5);
    if (pixels.width * 9.0 > pixels.height * 16.0 + 0.5) {
        pixels.width = fmax(1.0, floor(pixels.height * 16.0 / 9.0));
        if ((((long long)orig_w - (long long)pixels.width) & 1LL) && pixels.width >= 2.0) pixels.width -= 1.0;
    } else if (pixels.width * 9.0 + 0.5 < pixels.height * 16.0) {
        pixels.height = fmax(1.0, floor(pixels.width * 9.0 / 16.0));
        if ((((long long)orig_h - (long long)pixels.height) & 1LL) && pixels.height >= 2.0) pixels.height -= 1.0;
    }
    return pixels;
}
static void all_as_before(void)
{
    const int direct = m4_present_direct_16_9_on();
    for (NSUInteger w = 1; w < 5200; w += w < 40 ? 1 : 37)
        for (NSUInteger h = 1; h < 3000; h += h < 40 ? 1 : 29) {
            for (int fit = 0; fit < 2; fit++) {
                const MTLViewport now = picture_viewport(w, h, fit), before = viewport_before(w, h, fit, direct);
                assert(memcmp(&now, &before, sizeof now) == 0);
            }
            const CGSize size = { w + (w % 3) * 0.5, h + (h % 5) * 0.25 }, now = drawable(size), before = direct ? drawable_before(size) : size;
            assert(memcmp(&now, &before, sizeof now) == 0);
        }
}
static void check_drawable(double w, double h, double want_w, double want_h)
{
    const CGSize is = drawable((CGSize){ w, h });
    assert(is.width == want_w && is.height == want_h);
}

// A picture that only has a size: no Metal device is needed for it.
@interface Sized : NSObject
@property NSUInteger width, height;
@end
@implementation Sized
@end
static id<MTLTexture> sized(NSUInteger w, NSUInteger h)
{
    Sized *s = [Sized new];
    s.width = w;
    s.height = h;
    return (id<MTLTexture>)s;
}

int main(int argc, char **argv)
{
    // "direct": with a window's picture in the size it is shown in, as the app has it. "trial": in a shape of its own.
    for (int i = 1; i < argc; i++) setenv(strcmp(argv[i], "direct") == 0 ? "WINMAC_M4_PRESENT_DIRECT_16_9" : "WINMAC_TRIAL_SHAPE", argv[i][0] == 'd' ? "1" : argv[i], 1);
    const int trial = trial_shape_on(), direct = m4_present_direct_16_9_on();
    assert(trial == (getenv("WINMAC_TRIAL_SHAPE") && strcmp(getenv("WINMAC_TRIAL_SHAPE"), "16x10") == 0));
    all_as_before();
    if (trial) {
        // The switch alone changes nothing: a picture of the title's own shape comes first, and none at all.
        picture_follow(nil, nil);
        picture_follow(sized(3840, 2160), nil);
        all_as_before();
        assert(picture_down() == 9 && fits == 0);
        id<MTLTexture> const plane = sized(1920, 1200), interface = sized(3840, 2400);
        for (int i = 0; i < 3; i++) picture_follow(plane, interface);
        assert(picture_down() == 10 && fits == 1);
        check(1920, 1200, YES, (MTLViewport){0, 0, 1920, 1200, 0, 1});
        check(3840, 2400, YES, (MTLViewport){0, 0, 3840, 2400, 0, 1});
        check(3024, 1898, YES, (MTLViewport){0, 4, 3024, 1890, 0, 1});     // the screen of a MacBook Pro below its camera
        check(1920, 1080, YES, (MTLViewport){96, 0, 1728, 1080, 0, 1});
        check(3440, 1440, YES, (MTLViewport){568, 0, 2304, 1440, 0, 1});
        check(3024, 1898, NO, (MTLViewport){0, 0, 3024, 1898, 0, 1});
        if (direct) {
            check_drawable(3024, 1898, 3024, 1890);
            check_drawable(3024, 1890, 3024, 1890);
            check_drawable(3840, 2160, 3456, 2160);
        }
        // Should the title go back to a shape of its own, so does what is shown.
        picture_follow(sized(1920, 1080), interface);
        assert(picture_down() == 9 && fits == 2);
        all_as_before();
    }
    if (direct || trial) return 0;
    const char *key = "WINMAC_METAL_ASPECT_16_9";
    unsetenv(key);
    check(3024, 1898, picture_fit_enabled(), (MTLViewport){0, 98, 3024, 1701, 0, 1});
    setenv(key, "0", 1);
    check(3024, 1898, picture_fit_enabled(), (MTLViewport){0, 0, 3024, 1898, 0, 1});
    setenv(key, "1", 1);
    check(3024, 1898, picture_fit_enabled(), (MTLViewport){0, 98, 3024, 1701, 0, 1});
    check(2560, 1600, YES, (MTLViewport){0, 80, 2560, 1440, 0, 1});
    check(2560, 1080, YES, (MTLViewport){320, 0, 1920, 1080, 0, 1});
    check(1920, 1080, YES, (MTLViewport){0, 0, 1920, 1080, 0, 1});
    check(1512, 983, YES, (MTLViewport){0, 66, 1512, 850, 0, 1});
    check(2560, 1600, NO,  (MTLViewport){0, 0, 2560, 1600, 0, 1});
    check(1, 1, YES, (MTLViewport){0, 0, 1, 1, 0, 1});
}
OBJC
} > "$tmp/check.m"

/usr/bin/clang -fobjc-arc -Wall -Wextra -Werror -framework Foundation -framework QuartzCore -framework CoreGraphics "$tmp/check.m" -o "$tmp/check"
"$tmp/check"
"$tmp/check" direct
for shape in 16x9 21x9; do "$tmp/check" "$shape"; done
for how in "16x10" "direct 16x10"; do
    # shellcheck disable=SC2086
    "$tmp/check" $how 2> "$tmp/said" || { cat "$tmp/said" >&2; exit 1; }
    printf '%s\n' 'winmac_metal: trial shape: picture 3840x2160, interface 0x0, shown in 16:9' \
        'winmac_metal: trial shape: picture 1920x1200, interface 3840x2400, shown in 16:10' \
        'winmac_metal: trial shape: picture 1920x1080, interface 3840x2400, shown in 16:9' | cmp - "$tmp/said"
done
echo "Metal picture viewport tests passed"
