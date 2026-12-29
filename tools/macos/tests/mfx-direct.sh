#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# MetalFX inside the picture's own order (WINMAC_METALFX_DIRECT, tools/metal/bridge/mfx-direct.h): when, which kind of scaler is made, and that the bridge closes its encoders, holds everything
# the scaler touches and hands it the fence. The bridge's own lines run here with names in place of Metal. No graphics chip is asked for anything; mfx-direct-chip.sh does that.
set -eu
cd "$(dirname "$0")/../../.."
check=$(mktemp "${TMPDIR:-/tmp}/winmac-mfx-direct.XXXXXX")
lines=$(mktemp "${TMPDIR:-/tmp}/winmac-mfx-direct.XXXXXX")
trap 'rm -f "$check" "$lines"' EXIT
{
    cat <<'C'
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "tools/metal/bridge/mfx-direct.h"
typedef uint64_t u64;
static char said[4096];
static void say(const char *what) { strcat(strcat(said, what), " "); }
struct fm_mark { uint16_t behind; uint8_t rays, scaled; };
struct mfx_temporal_key { uint64_t cfg_flags; };
static struct mfx_temporal_key mfx_temporal_k;
static struct { uint32_t all; } pl_open = { 7 };
#define M4_COMPUTE say("encoder")
#define M4_END_COMPUTE say("no-compute")
#define M4_END_RENDER say("no-render")
#define M4_TBDR_RESET() say("reset")
#define FM(way, ...) mark(__VA_ARGS__)
static void mark(struct fm_mark m) { char s[32]; assert(m.behind == 7); snprintf(s, sizeof s, "mark%u", m.scaled); say(s); }
static void m4_ensure_resident(const char *what) { char s[64]; snprintf(s, sizeof s, "hold:%s", what); say(s); }
static int m4_prof_stamp(int slot, int cb) { (void)slot; (void)cb; say("time"); return 0; }
static void m4_prof_record(int slot, int kind, int from, int to, u64 w, u64 h, int n, u64 name) { assert(kind == 4 && n == 1 && name == MFX_DIRECT_PASS && w == 1920 && h == 1080); (void)slot; (void)from; (void)to; say("noted"); }
static void mfx_direct_encode(const char *scaler, int cb, const char *fence) { assert(cb == 5); say(scaler); say(fence); }
static int mfx_in;                               // the command buffer the scaler is in, by its number
static const char *behind(int encoded_fsr4, u64 flags, int so_offen, int auto_exp, const char *exp_r16, int use_reactive, int tbdr_ov)
{
    const char *const color_view = "color", *const deep = "deep", *const motion_tex = "motion", *const out_tex = "out", *const reactive_tex = "reactive", *const mfx_temporal = "scaler", *const m4_fence = "fence";
    const int prof_slot = 0, m4_cb = 5, out_w = 1920, out_h = 1080;
    int m4_r_comp_synced = 1;
    mfx_temporal_k.cfg_flags = flags;
    said[0] = 0;
C
    # from the bridge: the branch that encodes the scaler, up to the one that hands it to the older queue
    sed -n '/^ *if (!encoded_fsr4 && (mfx_temporal_k.cfg_flags & MFX_DIRECT_KEY)) {$/,/^ *} else if (!encoded_fsr4) {$/p' tools/macos/metal-bridge.sh
    cat <<'C'
        say("older");
    }
    if (tbdr_ov && strstr(said, "scaler")) assert(!m4_r_comp_synced);
    return said;
}
// The next command builds ray tracing structures, on a queue of their own: is the main queue cut ahead of it? If not, what the open command buffer `m4_cb` holds goes to that other queue with it.
#define NQ_ENDE(block) say("cut")
C
    sed -n '/^#define NQ_TEILEN() do {/,/^        } while (0)$/p' tools/macos/metal-bridge.sh
    cat <<'C'
static const char *cut(int m4_cb, uint32_t passes, int cb_had_fsr4)
{
    struct { uint32_t n_render, n_comp_enc; } bb = { 0, passes };
    int m4_r_comp_synced = 1, nq_z_teil = 0;
    said[0] = 0;
    NQ_TEILEN();
    assert(!said[0] || (nq_z_teil == 1 && !m4_r_comp_synced));
    return said;
}
// Which kind is made: `new` and `old` say whether macOS would give one.
static int gives_new, gives_old, refused_before, told;
static const char *mfx_direct_make(int md) { (void)md; return gives_new ? "new" : 0; }
static const char *older(void) { return gives_old ? "old" : 0; }
static int mfx_refused(const struct mfx_temporal_key *k) { (void)k; return refused_before; }
static void mfx_direct_refuse(void) { told++; }
static const char *made(int direct, int n, int o, int refused, struct mfx_temporal_key *k)
{
    const char *mfx_temporal = 0;
    const int md = 0;
    struct mfx_temporal_key want = { 9u | (direct ? MFX_DIRECT_KEY : 0u) };
    gives_new = n; gives_old = o; refused_before = refused; told = 0;
C
    awk '/^ *if \(!mfx_refused\(&want\)\) \{$/ { on = 1 } on { print } on && /^                        \}$/ { exit }' tools/macos/metal-bridge.sh | sed 's/\[md newTemporalScalerWithDevice:device\]/older()/'
    cat <<'C'
    *k = want;
    return mfx_temporal ? mfx_temporal : "none";
}
int main(void)
{
    const u64 s = 1000000000ull;
    struct mfx_direct d = mfx_direct_read(0, 0, 5 * s);
    assert(d.asked && !d.beat && mfx_direct_now(&d, 1, 5 * s) && mfx_direct_now(&d, 1, 500 * s) && !mfx_direct_now(&d, 0, 5 * s));
    d = mfx_direct_read("0", 0, 0);
    assert(!d.asked && !mfx_direct_now(&d, 1, s));
    d = mfx_direct_read("1", "10", 5 * s);
    assert(d.beat == 10 && mfx_direct_now(&d, 1, 14 * s) && !mfx_direct_now(&d, 1, 15 * s) && !mfx_direct_now(&d, 1, 24 * s) && mfx_direct_now(&d, 1, 25 * s) && !mfx_direct_now(&d, 0, 25 * s));
    d = mfx_direct_read("", "-3", 0);
    assert(d.asked && !d.beat);
#define SAME(a, b) do { const char *x = (a); if (strcmp(x, b)) { fprintf(stderr, "mfx-direct.sh: line %d:\n  %s\nnot\n  %s\n", __LINE__, x, b); return 1; } } while (0)
    const u64 key = MFX_DIRECT_KEY | 8;
    SAME(behind(0, key, 0, 0, "light", 0, 0), "no-compute no-render hold:color hold:deep hold:motion hold:out hold:light time mark0 scaler fence time noted mark2 ");
    SAME(behind(0, key, 1, 1, "light", 1, 1), "encoder no-compute no-render hold:color hold:deep hold:motion hold:out hold:reactive time mark0 scaler fence time noted mark2 reset ");
    SAME(behind(0, key, 0, 0, 0, 0, 0), "no-compute no-render hold:color hold:deep hold:motion hold:out time mark0 scaler fence time noted mark2 ");
    SAME(behind(0, 8, 0, 0, "light", 0, 0), "older ");
    SAME(behind(1, key, 0, 0, "light", 0, 0), "");                      // FSR 4 did it
    SAME(cut(5, 0, 0), "cut reset ");                                   // the scaler is all the open command buffer holds: it stays on the main queue
    SAME(cut(6, 0, 0), "");                                             // the next one is empty
    SAME(cut(6, 1, 0), "cut reset ");
    SAME(cut(6, 0, 1), "cut reset ");
    mfx_in = 0;
    behind(0, 8, 0, 0, "light", 0, 0);
    SAME(cut(5, 0, 0), "");                                             // the older queue has it
    struct mfx_temporal_key k;
    SAME(made(1, 1, 1, 0, &k), "new"); assert(k.cfg_flags == (9 | MFX_DIRECT_KEY) && !told);
    SAME(made(1, 0, 1, 0, &k), "old"); assert(k.cfg_flags == 9 && told == 1);       // from here on the older kind, and its key says so
    SAME(made(1, 0, 0, 0, &k), "none"); assert(k.cfg_flags == (9 | MFX_DIRECT_KEY) && !told);       // too large for the chip: no word against the new kind
    SAME(made(0, 1, 1, 0, &k), "old"); assert(k.cfg_flags == 9 && !told);
    SAME(made(1, 1, 1, 1, &k), "none"); assert(!told);
    return 0;
}
C
} > "$lines"
[ "$(grep -c 'mfx_direct_encode(mfx_temporal, m4_cb, m4_fence);' "$lines")" = 1 ] && [ "$(grep -c '^#define NQ_TEILEN() do {' "$lines")" = 1 ] && [ "$(grep -c 'older() *;\|older();' "$lines")" = 1 ] || { echo "mfx-direct.sh: the bridge's lines are not where they were"; exit 1; }
clang -std=gnu11 -Wall -Werror -Wno-unused-variable -Wno-unused-function -I. -x c -o "$check" "$lines"
"$check"
# With queue barriers it does not begin: they are not the scaler's. And FSR 4 keeps the older kind, which only carries its numbers.
[ "$(grep -c 'const int direct = mfx_alone && !use_qbar && mfx_direct_on();' tools/macos/metal-bridge.sh)" = 1 ]
[ "$(grep -c '(direct ? MFX_DIRECT_KEY : 0u)' tools/macos/metal-bridge.sh)" = 1 ]
echo "ok"
