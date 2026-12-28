#!/bin/sh
# When the bridge wakes a GPU that has nothing to do while orders are open (WINMAC_M4_WAKE, tools/metal/bridge/wake.h): its own text
# with a made-up clock, made-up orders and a made-up GPU for the wake-ups. No real one is asked for anything.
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
@interface Event : NSObject
@property u64 signaledValue;
@end
@implementation Event
@end
static id<MTLSharedEvent> m4_handoff_event, nq_vor, nq_nach;
static struct { u64 value, ns; } given;             // the order of the old queue that the GPU has: what it signals, and since when it has it
static u64 hg_given_ns(u64 value) { return given.value == value ? given.ns : 0; }
static _Atomic u64 hg_done;                          // orders of the old queue that were done
static struct { _Atomic u64 seit; u64 nr; int schlange; _Atomic u64 weg; } hf_tab[128];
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
// The GPU as the wake-ups see it: what they send comes back after half a millisecond, or stays out while it is busy, or comes back with an error, or cannot even be made. By queue: the old kind, Metal 4.
enum { FREE, BUSY, ILL, FULL };
static int gpu[2];
static NSMutableArray *out[2];                      // whom to tell when an order is through
static void reports(void)
{
    now += 500000;
    for (int q = 0; q < 2; q++) if (gpu[q] != BUSY) while (out[q].count) {
        void (^handler)(id) = out[q][0];
        [out[q] removeObjectAtIndex:0];
        handler(@{ @"error": gpu[q] == ILL ? [NSError errorWithDomain:MTLCommandBufferErrorDomain code:1 userInfo:nil] : [NSNull null] });
    }
    now -= 500000;
}
@interface NSDictionary (Report)
@property (readonly) NSError *error;
@end
@implementation NSDictionary (Report)
- (NSError *)error { return self[@"error"] == [NSNull null] ? nil : self[@"error"]; }
@end
static int filled;
@interface Order : NSObject { @public void (^handler)(id); }
@end
@implementation Order
- (id)blitCommandEncoder { return self; }
- (id)computeCommandEncoder { return self; }
- (void)beginCommandBufferWithAllocator:(id)memory { assert(memory); }
- (void)endCommandBuffer { }
- (void)encodeWaitForEvent:(Event *)event value:(u64)value { assert(event.signaledValue < value); }
- (void)fillBuffer:(id)buffer range:(NSRange)range value:(uint8_t)value { assert(range.length == 16); filled++; }
- (void)endEncoding { }
- (void)addCompletedHandler:(void (^)(id))block { handler = [block copy]; }
- (void)commit { [out[0] addObject:handler]; }
@end
@interface Options : MTL4CommitOptions { @public void (^handler)(id); }
@end
@implementation Options
- (void)addFeedbackHandler:(MTL4CommitFeedbackHandler)block { handler = [block copy]; }
@end
#define MTL4CommitOptions Options
@interface Queue : NSObject
@end
@implementation Queue
- (id)commandBuffer { return gpu[0] == FULL ? nil : [Order new]; }
- (id)newCommandBuffer { return gpu[1] == FULL ? nil : [Order new]; }
- (id)newCommandAllocator { return [NSObject new]; }
- (void)commit:(const id *)orders count:(NSUInteger)n options:(Options *)options { assert(orders[0] && n == 1); [out[1] addObject:options->handler]; }
@end
OBJC
    cat "$root/tools/metal/bridge/wake.h"
    cat <<'OBJC'
static struct wk_state s;
static u64 orders;
static int places[128];
static int from, to;                                // the open ones, oldest first

static void begin(void)
{
    gpu[0] = gpu[1] = FREE;
    reports();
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
    if (hf_tab[at].schlange == 2) hg_done++;
    hf_tab[at].seit = 0;
    hf_fertig_ns = now;
    hf_fertig++;
}
// `ms` milliseconds pass with a turn of the thread every 10: how many wake-ups there were, and when the first and the last came.
static int first, last;
static int pass(int ms)
{
    int n = 0;
    first = last = -1;
    for (int t = 10; t <= ms; t += 10) {
        const u64 before = wk_number;
        now += 10000000;
        wk_turn(&s, now);
        reports();
        if (wk_number == before) continue;
        if (!n++) first = t;
        last = t;
    }
    return n;
}
// The same, but how often a value was told, `told` after how many milliseconds.
static int told;
static int wait_told(int ms)
{
    int n = 0;
    told = 0;
    for (int t = 10; t <= ms; t += 10) {
        const u64 before = m4_handoff_event.signaledValue;
        pass(10);
        if (m4_handoff_event.signaledValue != before && !n++) told = t;
    }
    return n;
}
// An order of the old queue lies there from now on and is to signal 8. `has`: the GPU has got it.
static void lies(int has)
{
    begin();
    m4_handoff_event.signaledValue = 7;
    order(2);
    order(0);
    given.value = has ? 8 : 0;
    given.ns = now;
}
static int lines(const char *what)
{
    int n = 0;
    for (const char *p = said; (p = strstr(p, what)); p++) n++;
    return n;
}
int main(void)
{
    assert(wk_ms() == 50);
    out[0] = [NSMutableArray new]; out[1] = [NSMutableArray new];
    device = (id)[Queue new]; wk_old = (id)[Queue new]; wk_new = (id)[Queue new]; wk_event = (id)[Event new];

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
    assert(filled == 9 && !out[0].count && !out[1].count);      // of each four one only tells the events again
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
    assert(lines("\n") == 7);                       // and one before
    said[0] = 0;
    order(0);
    assert(pass(400) == 4);
    done();
    pass(10);
    assert(strstr(said, "4 wake-ups"));

    // An order of the old queue may begin and does not: after 300 ms what it was to signal is told in its place, once all orders of the wake-ups have come back.
    m4_handoff_event = (id)[Event new];
    lies(0);                                        // the GPU does not have the order that signals next (it is held back, or the main queue signals next)
    assert(!wait_told(3000));
    lies(1);
    assert(wait_told(3000) == 1 && told >= 300 && told <= 330 && m4_handoff_event.signaledValue == 8 && strstr(said, "value 8, which that order was to signal") && strstr(said, "number 1 of this session"));
    // The GPU is busy, or worse: they do not come back, and nothing is told, however often the events are told once more. The log says so once.
    lies(1);
    gpu[0] = gpu[1] = BUSY;
    assert(!wait_told(10000) && wk_out == 9 && lines("still out") == 1 && strstr(said, "orders 3 are still out: the GPU may be busy, so value 8 is not told"));
    // When it is through with them, it is told all the same.
    gpu[0] = gpu[1] = FREE;
    assert(wait_told(20) == 1);
    // One of the two kinds of queue answers, the other does not.
    for (int q = 0; q < 2; q++) {
        lies(1);
        gpu[q] = BUSY;
        assert(!wait_told(3000) && lines("still out") == 1);
    }
    // They come back with an error or cannot be made: only one that was done after that counts, the next goes out at 710 ms.
    for (int how = ILL; how <= FULL; how++) {
        lies(1);
        gpu[0] = gpu[1] = how;
        assert(!wait_told(600) && lines("the last order of the wake-ups failed") == 1);
        gpu[0] = gpu[1] = FREE;
        assert(!wait_told(100) && wait_told(200) == 1);
        lies(1);
        gpu[0] = how;                               // the last of the first four is one of the old kind
        assert(!wait_told(600) && lines("failed") == 1);
        lies(1);
        gpu[1] = how;                               // the one before it goes through Metal 4
        assert(!wait_told(180) && wk_failed && wait_told(150) == 1);
    }
    begin();                                        // what it waits for came only just now, or it did: it has its time from there
    order(2);
    given.value = 8; given.ns = now;
    m4_handoff_event.signaledValue = 6;
    assert(!wait_told(1000));
    m4_handoff_event.signaledValue = 7;
    assert(wait_told(290) == 0 && wait_told(40) == 1);
    begin();                                        // something finishes every 250 ms: slow, not stuck
    m4_handoff_event.signaledValue = 7;
    order(2);
    given.value = 8; given.ns = now;
    for (int i = 0; i < 10; i++) { assert(!wait_told(250)); hf_fertig_ns = now; hf_fertig++; }
    begin();                                        // the process stood still: that time does not count
    m4_handoff_event.signaledValue = 7;
    order(2);
    given.value = 8; given.ns = now;
    assert(!wait_told(100));
    now += 5000000000ull;
    assert(!wait_told(290) && wait_told(60) == 1);
    begin();                                        // it does not help: three times, then it is macOS' and the brake's. One of the old queue finishes, and it may be told again
    m4_handoff_event.signaledValue = 7;
    order(2);
    order(2);
    for (int i = 0; i < 5; i++) {
        given.value = m4_handoff_event.signaledValue + 1; given.ns = now;
        assert(wait_told(1000) == (i < 3));
        if (i < 3) m4_handoff_event.signaledValue++;         // the main queue goes on, and the next picture gets stuck as well
    }
    done();
    given.ns = now;
    assert(wait_told(1000) == 1);
    begin();                                        // MetalFX's orders are not in the list of open ones. If some are done in between, the next that gets stuck is the first of its kind again
    m4_handoff_event.signaledValue = 7;
    for (int i = 0; i < 8; i++) {
        order(0);
        given.value = m4_handoff_event.signaledValue + 1; given.ns = now;
        assert(wait_told(1000) == 1);
        m4_handoff_event.signaledValue++;
        hg_done += 5;
        done();
    }
    // The value came by itself between the look and the telling: it stays as it is.
    m4_handoff_event.signaledValue = 20;
    said[0] = 0;
    wk_tell(20, now);
    assert(m4_handoff_event.signaledValue == 20 && !said[0]);
    m4_handoff_event = nil;
    assert(!wk_stuck(&s, now));
    puts("ok: WINMAC_M4_WAKE");
    return 0;
}
OBJC
} > "$tmp/check.m"

clang -Wall -Wno-unused-function -Wno-unguarded-availability-new -Wno-incomplete-implementation -fobjc-arc -mmacosx-version-min=26.0 \
    -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
WINMAC_M4_WAKE=50 "$tmp/check"
