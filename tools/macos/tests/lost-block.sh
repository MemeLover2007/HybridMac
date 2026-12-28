#!/bin/sh
# What the bridge does when macOS never reports a block of ray tracing structures after an error of the GPU (nq_nachsehen in tools/macos/metal-bridge.sh): its own text with made-up blocks and a
# made-up event. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-lost-block.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <os/lock.h>
#include <stdatomic.h>
typedef unsigned long long u64;
#undef assert
#define assert(what) do { if (!(what)) { printf("line %d: %s\n", __LINE__, #what); exit(1); } } while (0)
@interface Event : NSObject
@property u64 signaledValue;
@end
@implementation Event
@end
static struct { _Atomic u64 seit; u64 nr; _Atomic u64 weg; } hf_tab[128];
static _Atomic u64 hf_hoch[3], hf_fehler_n;
static uint8_t nh_mine_nach[256];
static id m4_queue;
static void hg_wait(id queue, id<MTLSharedEvent> event, u64 value) { (void)queue; (void)event; (void)value; }
static int inflight;
static void m4_cb_inflight_dec(void) { inflight--; }
OBJC
    sed -n '/^\/\/ ---- begin schlange_kopf/,/^\/\/ ---- end schlange_kopf/p; /^\/\/ ---- begin verlorener block/,/^\/\/ ---- end verlorener block/p' "$bridge"
    cat <<'OBJC'
static u64 told;                                    // the number that counts as finished
static void m4_note_completed_serial(u64 serial) { if (serial > told) told = serial; }
static u64 now = 1000000000ull, orders;
static Event *event;
struct block { int place; u64 value; };
// As nq_block_ab() and m4_commit_cb() do it: a block of submission `serial`, and what its handler does.
static struct block block(u64 serial)
{
    struct block b = { nq_platz(serial, nq_nach_n + 1), 0 };
    assert(b.place >= 0);
    nh_mine_nach[++nq_nach_n & 255] = 0;
    b.value = nq_nach_n;
    const int slot = (int)(++orders & 127);
    hf_tab[slot].nr = orders;
    hf_tab[slot].seit = now;
    nq_liste(b.place, slot);
    inflight++;
    return b;
}
static void report(struct block b)
{
    if (nq_kommt(b.place, b.value)) m4_cb_inflight_dec();
    nq_melde(0, b.place, b.value);
}
static void begin(int error)
{
    memset(hf_tab, 0, sizeof hf_tab);
    memset(nq_b, 0, sizeof nq_b);
    memset(nh_mine_nach, 0, sizeof nh_mine_nach);
    hf_hoch[1] = 0;
    hf_fehler_n = (u64)error;
    nq_haupt = nq_nach_n = told = orders = 0;
    inflight = 0;
    event = [Event new];
    nq_nach = (id)event;
}
static void look(int times) { while (times--) nq_nachsehen(now += 250000000); }
static int open_blocks(void) { int n = 0; for (int i = 0; i < 64; i++) n += nq_b[i].offen != 0; return n; }

int main(void)
{
    nq_da = 1;
    // As ever: the submission is finished when the main queue and its blocks are.
    begin(0);
    struct block a = block(1);
    nq_melde(1, -1, 0);
    assert(told == 0);
    event.signaledValue = 1;
    look(8);                                        // without an error nothing is taken for lost, however long it takes
    assert(told == 0 && inflight == 1);
    report(a);
    assert(told == 1 && !inflight && !open_blocks());

    // After an error the report of a block does not come, though its value is there: the game gets its submission after two looks.
    begin(1);
    a = block(1);
    nq_melde(1, -1, 0);
    look(8);
    assert(told == 0);                              // the value is not there: it may still run
    event.signaledValue = 1;
    look(1);
    assert(told == 0);                              // the report may be on its way
    look(1);
    assert(told == 1 && !inflight && !open_blocks() && hf_tab[1].weg == 1 && hf_tab[1].seit);
    // Its place goes to another block, and then its report comes after all: that one stays open, and nothing is counted twice.
    struct block b = block(2);
    assert(b.place == a.place);
    nq_melde(2, -1, 0);
    report(a);
    assert(told == 1 && inflight == 1 && open_blocks() == 1);
    event.signaledValue = 2;
    report(b);
    assert(told == 2 && !inflight);

    // The report comes between the two looks, or its handler has just begun: that is the ordinary way.
    begin(1);
    a = block(1);
    nq_melde(1, -1, 0);
    event.signaledValue = 1;
    look(1);
    assert(nq_kommt(a.place, a.value));
    look(8);
    assert(told == 0 && inflight == 1);
    m4_cb_inflight_dec();
    nq_melde(0, a.place, a.value);
    assert(told == 1 && !inflight);

    // One of several is missing: the ones behind it had their report, but did not count without it. And a later order of the second queue says as much as the value, should that be lost too.
    for (int by_order = 0; by_order < 2; by_order++) {
        begin(1);
        a = block(5);
        struct block c = block(5), d = block(6);
        nq_melde(5, -1, 0);
        nq_melde(6, -1, 0);
        report(c); report(d);
        assert(told == 4);
        if (by_order) hf_hoch[1] = 3; else event.signaledValue = 3;
        look(2);
        assert(told == 6 && !inflight && !open_blocks());
    }
    begin(1);                                       // the block itself is the latest that was reported: that says nothing of it
    a = block(1);
    nq_melde(1, -1, 0);
    hf_hoch[1] = 1;
    look(8);
    assert(told == 0);

    // The value came from the main queue, which had no room on the second one: it may have gone past a wait that macOS gave up on. That proves nothing.
    begin(1);
    a = block(1);
    nh_mine_nach[++nq_nach_n & 255] = 1;
    nq_melde(1, -1, 0);
    event.signaledValue = 2;
    look(8);
    assert(told == 0 && inflight == 1);
    event.signaledValue = 1;                        // (an event never does that; as if it had not come yet)
    look(2);
    assert(told == 1);

    // Without a list of open orders there is only the value.
    begin(1);
    a.place = nq_platz(1, ++nq_nach_n);
    nq_liste(a.place, -1);
    inflight++;
    nq_melde(1, -1, 0);
    hf_hoch[1] = 9;
    look(8);
    assert(told == 0);
    event.signaledValue = 1;
    look(2);
    assert(told == 1 && !inflight);
    puts("ok: a block without a report");
    return 0;
}
OBJC
} > "$tmp/check.m"

clang -Wall -Wno-unused-function -Wno-unused-variable -Wno-unguarded-availability-new -fobjc-arc -mmacosx-version-min=26.0 -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
"$tmp/check" 2> /dev/null
