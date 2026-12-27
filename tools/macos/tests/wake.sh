#!/bin/sh
# When the bridge wakes a GPU that has nothing to do while orders are open (WINMAC_M4_WAKE, tools/metal/bridge/wake.h): its own text
# with a made-up clock and made-up orders. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-wake.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
typedef unsigned long long u64;
#define WM_X86_ORDER
static u64 now = 1000000000000ull;
static u64 now_ns(void) { return now; }
static id<MTLDevice> device;
static id<MTLSharedEvent> m4_handoff_event, nq_vor, nq_nach;
static struct { _Atomic u64 seit; u64 nr; int schlange; } hf_tab[128];
static _Atomic u64 hf_fertig, hf_fertig_ns, hf_hoch[3];
static int hf_an(void) { return 1; }
static char said[1 << 14];
static void hf_sag(const char *form, ...) __attribute__((format(printf, 1, 2)));
static void hf_sag(const char *form, ...)
{
    va_list l;
    va_start(l, form);
    const size_t at = strlen(said);
    vsnprintf(said + at, sizeof said - at, form, l);
    va_end(l);
}
OBJC
    cat "$root/tools/metal/bridge/wake.h"
    cat <<'OBJC'
static struct wk_state s;
static u64 orders;
static int places[128];
static int from, to;                                // the open ones, oldest first

static void begin(void)
{
    memset(hf_tab, 0, sizeof hf_tab);
    memset(hf_hoch, 0, sizeof hf_hoch);
    s = (struct wk_state){0};
    orders = 0;
    from = to = 0;
    said[0] = 0;
    now += 60000000000ull;
    hf_fertig_ns = now;
    assert(!wk_look(&s, now));                      // the first look only learns the time
}
static void order(int queue)
{
    const u64 nr = ++orders;
    const int at = (int)(nr & 127);
    hf_tab[at].nr = nr;
    hf_tab[at].schlange = queue;
    hf_tab[at].seit = now;
    places[to++ % 128] = at;
}
static void done(void)
{
    const int at = places[from++ % 128];
    u64 *high = (u64 *)&hf_hoch[hf_tab[at].schlange];
    if (hf_tab[at].nr > *high) *high = hf_tab[at].nr;
    hf_tab[at].seit = 0;
    hf_fertig_ns = now;
    hf_fertig++;
}
// `ms` milliseconds pass with a look every 10: how many wake-ups there were, and when the first and the last came.
static int first, last;
static int pass(int ms)
{
    int n = 0;
    first = last = -1;
    for (int t = 10; t <= ms; t += 10) {
        now += 10000000;
        if (!wk_look(&s, now)) continue;
        s.sent++;
        wk_sent = now;
        if (!n++) first = t;
        last = t;
    }
    return n;
}
int main(void)
{
    assert(wk_ms() == 50);

    begin();                                        // nothing is open
    assert(pass(3000) == 0);

    begin();                                        // frames of 33 ms, two orders each, one of them open all the time
    order(0);
    for (int i = 0; i < 300; i++) { order(0); assert(pass(30) == 0); done(); }

    begin();                                        // all of it stands still: three rounds, then no more
    order(0);
    order(1);
    assert(pass(100) == 1 && first == 50);
    assert(pass(100) == 2 && last == 70);           // 60 and 120 ms after the first
    assert(pass(3800) == 9);
    assert(pass(10000) == 0 && !said[0]);
    done();                                         // one finishes: a line, and it may wake again
    assert(pass(10) == 0 && strstr(said, "2 orders were open") && strstr(said, "12 wake-ups"));
    assert(pass(90) == 1 && first == 40);
    done();
    assert(pass(5000) == 0);

    begin();                                        // the oldest came in only now: it gets its time although nothing finished for long
    now += 700000000;
    order(0);
    assert(pass(40) == 0 && pass(20) == 1);

    begin();                                        // the Mac slept
    order(0);
    now += 7000000000ull;
    assert(pass(40) == 0 && pass(30) == 1);

    begin();                                        // an order whose report got lost: 24 younger ones of its queue are over
    order(0);
    from++;
    for (int i = 0; i < 25; i++) { order(0); now += 1000000; done(); }
    assert(pass(5000) == 0);
    order(1);                                       // another queue
    assert(pass(60) == 1);

    begin();                                        // the line for short ones comes eight times at most, for long ones always
    for (int i = 0; i < 30; i++) { order(0); assert(pass(80) == 1); done(); pass(10); }
    int lines = 0;
    for (const char *p = said; (p = strchr(p, '\n')); p++) lines++;
    assert(lines == 7);                             // and one before
    said[0] = 0;
    order(0);
    assert(pass(400) == 4);
    done();
    pass(10);
    assert(strstr(said, "4 wake-ups"));
    puts("ok: WINMAC_M4_WAKE");
    return 0;
}
OBJC
} > "$tmp/check.m"

clang -Wall -Wno-unused-function -Wno-unguarded-availability-new -Wno-incomplete-implementation -fobjc-arc -mmacosx-version-min=26.0 \
    -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
WINMAC_M4_WAKE=50 "$tmp/check"
