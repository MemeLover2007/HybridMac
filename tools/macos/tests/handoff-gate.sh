#!/bin/sh
# When the bridge hands an order of the old queue over (WINMAC_M4_HANDOFF_GATE, tools/metal/bridge/handoff-gate.h): its own text
# with made-up orders and a made-up event. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-gate.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
typedef unsigned long long u64;
#define WM_X86_ORDER
static u64 now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }

// The event: `deaf` waits are never woken, as if macOS had forgotten them.
static _Atomic u64 reached;
static _Atomic int deaf, waits;
@interface Event : NSObject
@end
@implementation Event
- (uint64_t)signaledValue { return atomic_load(&reached); }
- (BOOL)waitUntilSignaledValue:(uint64_t)value timeoutMS:(uint64_t)ms
{
    atomic_fetch_add(&waits, 1);
    const u64 until = now_ns() + ms * 1000000ull;
    while (now_ns() < until) {
        if (!atomic_load(&deaf) && atomic_load(&reached) >= value) return YES;
        usleep(50);
    }
    return NO;
}
@end
// An order remembers what became of it: its place in the queue, and how far the event was at the commit.
static _Atomic int committed, enqueued, gone;
enum { MOST = 4000 };
static int came[MOST];
static u64 at_value[MOST], at_time[MOST];
@interface Order : NSObject { @public int number, place, commits; }
@end
@implementation Order
- (void)enqueue { assert(!place && !commits); place = atomic_fetch_add(&enqueued, 1) + 1; }
- (void)commit
{
    assert(!commits++);
    const int n = atomic_load(&committed);
    came[n] = number;
    at_value[n] = atomic_load(&reached);
    at_time[n] = now_ns();
    atomic_store(&committed, n + 1);
}
- (void)dealloc { atomic_fetch_add(&gone, 1); }
@end
static id<MTLSharedEvent> m4_handoff_event;
OBJC
    cat "$root/tools/metal/bridge/handoff-gate.h"
    cat <<'OBJC'
static int made;
static void order(u64 value)
{
    @autoreleasepool {
        Order *o = [Order new];
        o->number = made++;
        hg_commit((id<MTLCommandBuffer>)o, value);
    }
}
static void settle(int n)                           // until `n` are committed, two seconds at most
{
    for (int i = 0; i < 20000 && atomic_load(&committed) < n; i++) usleep(100);
    assert(atomic_load(&committed) == n);
}
static _Atomic u64 say_until;
static void *signals(void *arg)                     // the frames: each is done after a while, sometimes several at once
{
    (void)arg;
    unsigned seed = 7;
    while (atomic_load(&reached) < atomic_load(&say_until)) {
        usleep(rand_r(&seed) % 300);
        atomic_fetch_add(&reached, 1 + rand_r(&seed) % 3);
    }
    return NULL;
}
static void *later(void *arg) { usleep(30000); atomic_store(&reached, (u64)(uintptr_t)arg); return NULL; }
int main(int argc, char **argv)
{
    (void)argv;
    m4_handoff_event = (id<MTLSharedEvent>)[Event new];
    if (argc > 1) {                                 // without the switch every order goes at once, whatever it waits for
        for (int i = 0; i < 20; i++) { order(100 + i); assert(atomic_load(&committed) == i + 1); }
        assert(!atomic_load(&enqueued) && !atomic_load(&waits) && !hg_there);
        return 0;
    }

    order(0);                                       // it waits for nothing, or for what is there: at once, and no thread is made
    atomic_store(&reached, 5);
    order(5);
    order(3);
    assert(atomic_load(&committed) == 3 && !atomic_load(&enqueued) && !hg_there);

    order(6);                                       // the frame is not done: it has its place, and those behind it wait too, even what waits for nothing
    order(0);
    order(4);
    order(8);
    usleep(30000);
    assert(atomic_load(&enqueued) == 4 && atomic_load(&committed) == 3);
    atomic_store(&reached, 6);
    settle(6);
    usleep(10000);
    assert(atomic_load(&committed) == 6);
    u64 then = now_ns();
    atomic_store(&reached, 8);
    settle(7);
    assert(at_time[6] - then < 50000000ull);
    usleep(1000);
    order(8);                                       // nothing is held back any more: at once again
    assert(atomic_load(&committed) == 8 && atomic_load(&enqueued) == 4);

    atomic_store(&deaf, 1);                         // macOS wakes nobody: the event is read again and again, so it is a matter of milliseconds
    order(9);
    usleep(20000);
    then = now_ns();
    atomic_store(&reached, 9);
    settle(9);
    assert(at_time[8] - then < 50000000ull);
    {   // The processor's own wait (WINMAC_DRAIN_BEFORE without ":cut") goes the same way: over at once if the event is there, at its limit without it, and soon after it although nobody wakes it
        then = now_ns();
        assert(hg_reached(m4_handoff_event, 9, 5000000000ull) && now_ns() - then < 20000000ull);
        then = now_ns();
        assert(!hg_reached(m4_handoff_event, 10, 40000000ull) && now_ns() - then >= 40000000ull && now_ns() - then < 200000000ull);
        pthread_t frame;
        then = now_ns();
        pthread_create(&frame, NULL, later, (void *)(uintptr_t)10);
        assert(hg_reached(m4_handoff_event, 10, 5000000000ull) && now_ns() - then < 200000000ull);
        pthread_join(frame, NULL);
        atomic_store(&reached, 9);
    }
    atomic_store(&deaf, 0);

    then = now_ns();                                // the event never comes: after half a second the order goes all the same, and the next one gets its own half second
    order(10);
    order(11);
    settle(10);
    assert(at_time[9] - then >= 500000000ull && at_time[9] - then < 900000000ull && at_value[9] == 9);
    assert(atomic_load(&hg_late) == 1);
    atomic_store(&reached, 11);
    settle(11);
    assert(atomic_load(&hg_late) == 1);

    // More of them than there is room for: the one who brings them waits until some have gone.
    pthread_t th;
    pthread_create(&th, NULL, later, (void *)(uintptr_t)12);
    for (int i = 0; i < 100; i++) order(12);
    assert(atomic_load(&reached) == 12);
    pthread_join(th, NULL);
    settle(111);

    // Many of them while the event moves: all are committed once, in the order they came, and none before its time.
    static u64 wanted[MOST];
    unsigned seed = 3;
    u64 value = 12;
    atomic_store(&say_until, 12 + 1500);
    pthread_create(&th, NULL, signals, NULL);
    while (value < 12 + 1500 && made < MOST) {
        const int free_one = rand_r(&seed) % 3 == 0;
        if (!free_one) value++;
        wanted[made] = free_one ? 0 : value;
        order(wanted[made]);
        if (rand_r(&seed) % 4 == 0) usleep(rand_r(&seed) % 400);
    }
    pthread_join(th, NULL);
    settle(made);
    for (int i = 0; i < made; i++) assert(came[i] == i && at_value[i] >= wanted[i]);     // those before were looked at above, and want nothing here
    assert(atomic_load(&hg_late) == 1 && atomic_load(&hg_in) == atomic_load(&hg_out));
    usleep(20000);
    assert(atomic_load(&gone) == made);             // none is kept
    printf("ok: WINMAC_M4_HANDOFF_GATE (%d orders, %d of them held back)\n", made, atomic_load(&enqueued));
    return 0;
}
OBJC
} > "$tmp/check.m"

clang -Wall -Wno-unused-function -Wno-incomplete-implementation -fobjc-arc -mmacosx-version-min=26.0 \
    -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
"$tmp/check" off
WINMAC_M4_HANDOFF_GATE=1 "$tmp/check"
