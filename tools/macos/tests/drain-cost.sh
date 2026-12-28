#!/bin/sh
# What it costs that the processor waits for the GPU (WINMAC_DRAIN_BEFORE without ":cut", tools/metal/bridge/drain-cost.h): the bridge's own text with made-up orders and a clock of its own. Plain C,
# without Metal: no GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-drain-cost.XXXXXX")"
trap 'rm -f "$tmp/check.c" "$tmp/check"; rmdir "$tmp"' EXIT
{
    cat <<'C'
#include <assert.h>
#include <os/lock.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef unsigned long long u64;
static u64 now = 1000000000ull;                     // ns
static u64 now_ns(void) { return now; }
static _Atomic u64 tm_bild, zt_nr;
static char told[4096];
#define fputs(text, where) strlcat(told, text, sizeof told)
C
    grep '^static void (\*_Atomic zt_drain)' "$bridge"
    cat "$root/tools/metal/bridge/drain-cost.h"
    cat <<'C'
#define SAYS(text) do { if (!strstr(told, text)) { printf("line %d, missing: %s\nin: %s\n", __LINE__, text, told); exit(1); } } while (0)
static u64 at = 5000000000ull;                      // the GPU's clock, where the main queue is
// One order of queue `queue`, from `from` on for `ms`. Reported at once, or as the caller likes.
static u64 number(void) { return atomic_fetch_add(&zt_nr, 1) + 1; }
static void report(int queue, u64 line, u64 from, double ms)
{
    void (*const drain)(int, u64, double, double, int) = atomic_load(&zt_drain);
    if (drain) drain(queue, line, (double)from / 1e9, (double)from / 1e9 + ms / 1e3, 0);
}
static void order(double ms) { report(0, number(), at, ms); at += (u64)(ms * 1e6); }
static void after(double gap) { at += (u64)(gap * 1e6); }

int main(void)
{
    for (int i = 0; i < 100; i++) order(1);
    assert(!atomic_load(&zt_drain) && !dc.rans);    // nobody waits: nobody listens
    dc_waited(1);                                   // the first one only makes the listening begin
    assert(atomic_load(&zt_drain) == dc_ran && !dc.waits);
    // 200 pictures: two waits in each. After one the GPU stands for 0.2 ms; in the 0.5 ms after the other a block of the second queue runs for 0.3
    for (int i = 0; i < 200; i++) {
        atomic_fetch_add(&tm_bild, 1);
        order(8);
        dc_waited(3000000);
        after(.2);
        order(5);
        const u64 beside = number(), last = number();       // handed over before the wait, and the block is reported late
        report(0, last, at, 6);
        at += 6000000;
        dc_waited(1000000);
        const u64 from = at + 100000;
        after(.5);
        order(4);
        report(1, beside, from, .3);
        for (int k = 0; k < 8; k++) order(1);
        now += 45000000;
    }
    assert(dc.waits == 400 && dc.looked >= 396 && !dc.left);
    assert(dc.n == dc.looked && dc.sum > dc.n * 199000 && dc.sum < dc.n * 201000 && dc.most < 201000);
    // A standstill is not the price of the wait. It is counted, but its time is not
    order(8);
    dc_waited(1000000);
    after(700);
    for (int i = 0; i < 30; i++) order(1);
    assert(dc.left == 1 && dc.n == 400 && dc.most < 201000 && !told[0]);
    now += 60000000000ull;
    order(1);
    SAYS("winmac_metal: WINMAC_DRAIN_BEFORE (69 s): 2.0 times a picture the processor waited until the GPU was through, 4.00 ms a picture; for that the GPU had nothing to do for 0.40 ms a picture "
         "(0.20 ms each, 0.20 ms at most; 200 pictures, 1 standstills left out)\n");
    // A minute without a wait says nothing, and an order without times is no order
    told[0] = 0;
    now += 61000000000ull;
    order(1);
    dc_ran(0, 9999, 0, 0, 1);
    assert(!told[0] && !dc.n && !dc.left);
    // The order behind the wait is not known: left out, not guessed
    dc_waited(1);
    for (int i = 0; i < 30; i++) report(2, number(), at, 1);
    assert(dc.left == 1 && !dc.n);
    puts("ok: what the wait of WINMAC_DRAIN_BEFORE costs");
    return 0;
}
C
} > "$tmp/check.c"
clang -Wall -Wextra -Wno-unused-function -Wno-format -fsanitize=address,undefined "$tmp/check.c" -o "$tmp/check"
"$tmp/check"
# In the bridge: counted right behind the wait, and only there.
[ "$(grep -c 'dc_waited(now_ns() - since);' "$bridge")" = 1 ]
grep -A1 'const int through = hg_drained(m4_drain_event, dv, 5000000000ull);' "$bridge" | grep -q 'dc_waited(now_ns() - since);'
