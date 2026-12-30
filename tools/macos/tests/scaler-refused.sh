#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# A size the graphics chip does not take with MetalFX's temporal scaler (mfx_refuse in tools/macos/metal-bridge.sh): the log says it once, and it is asked for again every ten seconds
# and not for every picture. The bridge's own text with a made-up chip and a made-up clock. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-scaler-refused.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT
{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>
typedef unsigned long long u64;
typedef NSUInteger MTLPixelFormat;
@interface Chip : NSObject
+ (float)supportedInputContentMaxScaleForDevice:(id)device;
@end
@implementation Chip
+ (float)supportedInputContentMaxScaleForDevice:(id)device { return 2; }
@end
#define MTLFXTemporalScalerDescriptor Chip
static id device;
static u64 T = 5000000000ull;
static u64 now_ns(void) { return T; }
OBJC
    sed -n '/^struct mfx_temporal_key {/,/^};/p; /^static struct mfx_temporal_key mfx_refused_k;/,/^}/p' "$bridge"
    cat <<'OBJC'
static int bad;
static void is(int right, const char *what) { if (!right) { bad++; printf("wrong: %s\n", what); } }
int main(void)
{
    const struct mfx_temporal_key small = { 115, 260, 65, 0, 960, 544, 2560, 1440, 0 }, other = { 115, 260, 65, 0, 1280, 720, 2560, 1440, 0 };
    char said[1000] = "";
    setvbuf(stderr, said, _IOFBF, sizeof said);        // what the log gets, read before it goes there
    is(!mfx_refused(&small), "every size is asked for at first");
    mfx_refuse(&small);
    is(!strncmp(said, "winmac_metal: MetalFX temporal scaler refused 960x544 -> 2560x1440 (", 67) && strstr(said, "up to 2.00 times a side"), "the log says which size, and how far the chip goes");
    const size_t once = strcspn(said, "\n");
    is(mfx_refused(&small) && !mfx_refused(&other), "that size is not asked for again, any other is");
    int asked = 0;
    for (int i = 0; i < 30 * 61; i++) { T += 33333333; asked += !mfx_refused(&small); mfx_refuse(&small); }       // 61 seconds, as the bridge does it for every picture
    is(asked == 6, "asked for every ten seconds");
    is(!strchr(said + once + 1, '\n'), "told once");
    T += 10000000001ull;
    is(!mfx_refused(&small), "after ten seconds it is asked for once more");
    mfx_refuse(&other);
    is(mfx_refused(&other) && !mfx_refused(&small) && strstr(said + once + 1, "refused 1280x720 -> 2560x1440"), "another size is told, too");
    memset(said, 0, sizeof said);
    fclose(stderr);
    return bad != 0;
}
OBJC
} > "$tmp/check.m"
clang -fobjc-arc -Wall -Werror -framework Foundation -o "$tmp/check" "$tmp/check.m"
"$tmp/check" 2>/dev/null
# Both ways through the bridge ask first. On the Metal 4 way two kinds are asked for, and both only where the size was not refused.
[ "$(grep -c 'mfx_refused(&want) ? nil : \[md newTemporalScalerWithDevice:device\]' "$bridge")" = 1 ]
[ "$(sed -n '/^ *if (!mfx_refused(&want)) {$/,/^                        }$/p' "$bridge" | grep -c 'mfx_direct_make(md);\|\[md newTemporalScalerWithDevice:device\];')" = 2 ]
[ "$(grep -c 'mfx_direct_make(md);\|newTemporalScalerWithDevice:device\]' "$bridge")" = 3 ]
[ "$(grep -c 'else mfx_refuse(&want);' "$bridge")" = 2 ]
echo 'Refused scaler checks passed'
