#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Where AMD Redstone cannot make the title's picture, MetalFX makes the pictures in between (tools/metal/bridge/fg-instead.h): from which picture on, what the log says, what the settings menu gets
# to know, and when Redstone gets them back. The bridge's own text with a made-up Redstone. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-redstone-instead.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT
{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#include <os/lock.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
typedef unsigned long long u64;
typedef NSUInteger MTLPixelFormat;
// The bridge's, as far as a change of hands touches them.
static int mfx_fg_enabled, mfx_fg_ok, fg_need_reset;
static _Atomic int fg_snap_valid, fg_prev_ready;
static u64 fg_world_of;
static os_unfair_lock spacing_lock = OS_UNFAIR_LOCK_INIT;
static struct { double since; } fg_told;
// Redstone as a list of what it answers for a size: 1920 wide it makes, 2560 it is making, 2880 it does not have.
static int asked, made;
static int redstone_ready(MTLPixelFormat format, uint64_t w, uint64_t h, uint64_t in_w, uint64_t in_h, char *why, size_t room)
{
    asked++;
    if (w == 1920 && 3 * in_w >= w) return 1;
    if (w == 2560) return made;
    snprintf(why, room, "no picture of %llux%llu out of %llux%llu", w, h, in_w, in_h);
    return -1;
}
static char told[4000];
#define fprintf(where, ...) snprintf(told + strlen(told), sizeof told - strlen(told), __VA_ARGS__)
OBJC
    sed -n '/^static void fg_turn(/,/^}/p; /^static void fg_idle(/,/^}/p' "$bridge"
    cat "$root/tools/metal/bridge/fg-instead.h"
    cat <<'OBJC'
#undef fprintf
static int bad;
static void is(int right, const char *what) { if (!right) { bad++; printf("wrong: %s\n", what); } }
static void heard(const char *line, const char *what) { if (strcmp(told, line)) { bad++; printf("wrong: %s, the log has \"%s\"\n", what, told); } told[0] = 0; }
// One picture as present() goes by it: who is on makes it or not.
static int picture(uint64_t w, uint64_t h, uint64_t in_w, uint64_t in_h)
{
    atomic_store(&fg_snap_valid, mfx_fg_enabled); atomic_store(&fg_prev_ready, 1); fg_need_reset = 0; fg_world_of = 7;
    return fg_makes(mfx_fg_enabled, (struct rs_size){ 80, w, h, in_w, in_h });
}
static void start(int ok) { mfx_fg_ok = ok; mfx_fg_enabled = 0; rs_no = rs_back = 0; told[0] = 0; fg_choose(2); heard("winmac_metal: frame generation by AMD Redstone (the settings)\n", "chosen"); }
int main(void)
{
    // A Mac with both.
    start(3);
    is(picture(1920, 1080, 1280, 720) == 1 && mfx_fg_enabled == 2 && !rs_no, "a size it makes is Redstone's");
    is(picture(2560, 1440, 1280, 720) == 0 && mfx_fg_enabled == 2 && !rs_no, "still being made: no picture yet, and nothing changes hands");
    for (int i = 0; i < 100; i++) picture(2560, 1440, 1280, 720);
    is(mfx_fg_enabled == 2 && !rs_no, "however long it takes");
    made = 1;
    is(picture(2560, 1440, 1280, 720) == 1, "and then it makes them");
    heard("", "nothing to say so far");
    is(picture(2880, 1800, 1440, 900) == 0 && mfx_fg_enabled == 1 && rs_no == RS_INSTEAD, "a size it does not have goes to MetalFX");
    is(!atomic_load(&fg_snap_valid) && !atomic_load(&fg_prev_ready) && fg_need_reset && !fg_world_of, "with a history of its own");
    heard("winmac_metal: frame generation by MetalFX in place of AMD Redstone: no picture of 2880x1800 out of 1440x900\n", "the log says who makes them and why");
    asked = 0;
    for (int i = 0; i < 1000; i++) is(picture(2880, 1800, 1440, 900) == 1 && mfx_fg_enabled == 1, "MetalFX makes every one from here on");
    is(asked == 0, "Redstone is not asked for the same picture again");
    fg_choose(2);
    is(mfx_fg_enabled == 1 && rs_no == RS_INSTEAD, "chosen once more at that size, it stays MetalFX");
    is(picture(2880, 1800, 1200, 750) == 1 && picture(2880, 1800, 1200, 750) == 1 && asked == 1, "another render size is asked for once");
    heard("", "and that is no news");
    made = 0;
    is(picture(2560, 1440, 1280, 720) == 1 && mfx_fg_enabled == 1, "MetalFX goes on while Redstone is made for another size");
    made = 1;
    is(picture(2560, 1440, 1280, 720) == 0 && mfx_fg_enabled == 2 && !rs_no, "then Redstone gets the pictures back");
    is(picture(2560, 1440, 1280, 720) == 1, "and makes them");
    heard("winmac_metal: frame generation by AMD Redstone again, which makes pictures of this size\n", "that is said too");
    is(picture(1920, 1080, 600, 338) == 0 && mfx_fg_enabled == 1, "too far to scale up is a size it does not have");
    told[0] = 0;
    // What the settings say goes first.
    fg_choose(1);
    is(mfx_fg_enabled == 1 && !rs_no && picture(1920, 1080, 1280, 720) == 1 && mfx_fg_enabled == 1, "MetalFX chosen stays MetalFX");
    fg_choose(0);
    is(!mfx_fg_enabled && !rs_no, "off is off");
    // A title that goes to and fro.
    start(3);
    int hands = 0;
    for (int i = 0, was = 2; i < 1000; i++) { picture(i % 2 ? 1920 : 2880, 1080, 1280, 720); hands += mfx_fg_enabled != was; was = mfx_fg_enabled; }
    is(hands == 2 * RS_BACK + 1 && mfx_fg_enabled == 1, "it ends with MetalFX and not with a new history at every picture");
    // A Mac where MetalFX makes none.
    start(2);
    is(picture(2880, 1800, 1440, 900) == 0 && mfx_fg_enabled == 2 && rs_no == RS_CANNOT, "nobody makes them");
    heard("winmac_metal: frame generation makes no frame: no picture of 2880x1800 out of 1440x900\n", "and the log says so");
    asked = 0;
    is(!picture(2880, 1800, 1440, 900) && !asked, "once is enough");
    is(picture(1920, 1080, 1280, 720) == 1 && !rs_no, "until there is a size it makes");
    return bad != 0;
}
OBJC
} > "$tmp/check.m"
clang -fobjc-arc -Wall -Wno-unused-parameter -Werror -framework Foundation -o "$tmp/check" "$tmp/check.m"
"$tmp/check"
# Where the bridge goes by it: at every picture shown, at the settings, and in what the program is told.
[ "$(grep -c 'int ready = fg_makes(kind, (struct rs_size){ fmt, out_w, out_h, in_w, in_h });' "$bridge")" = 1 ]
[ "$(grep -c 'fg_choose(atomic_load(&hdr_told) && !hdr_fg ? 0 : want & mfx_fg_ok);' "$bridge")" = 1 ]
[ "$(grep -c 'a->ok = 1 | (u64)rs_no << 8;' "$bridge")" = 1 ]
echo 'MetalFX in place of AMD Redstone: ok'
