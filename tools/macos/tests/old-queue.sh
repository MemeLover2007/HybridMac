#!/bin/sh
# What becomes of the game when the queue that shows the pictures does nothing more, and when an order of the main queue hangs: the bridge's own text of the gate (tools/metal/bridge/handoff-gate.h), of the
# wake-ups (wake.h) and of the guard with its emergency brake, all of it running, with made-up queues and a clock that goes ten times as fast (FAST). No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-old-queue.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check" "$tmp/said"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <dlfcn.h>
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <os/lock.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
typedef unsigned long long u64;
#define WM_X86_ORDER
static u64 zero, fast;
static u64 now_ns(void) { return zero + (clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - zero) * fast; }
static double seconds(void) { return (now_ns() - zero) / 1e9; }
static void sleeps(useconds_t us) { usleep((useconds_t)(us / fast)); }
#define usleep(us) sleeps(us)
static _Atomic u64 braked;                           // when the brake ended the game
static void ends(int code) { u64 none = 0; if (code == 97) atomic_compare_exchange_strong(&braked, &none, now_ns()); for (;;) pause(); }
#define _exit(code) ends(code)
// An event that never goes back, as Metal's.
@interface Event : NSObject
@end
@implementation Event { _Atomic u64 at; }
- (uint64_t)signaledValue { return atomic_load(&at); }
- (void)setSignaledValue:(uint64_t)v { u64 was = atomic_load(&at); while (was < v && !atomic_compare_exchange_weak(&at, &was, v)) { } }
- (BOOL)waitUntilSignaledValue:(uint64_t)v timeoutMS:(uint64_t)ms
{
    const u64 until = now_ns() + ms * 1000000ull;
    while (self.signaledValue < v && now_ns() < until) usleep(200);
    return self.signaledValue >= v;
}
@end
static id device;
static id<MTLResidencySet> residency, m4_nursery_set;
static NSMutableSet *m4_nursery_live;
static os_unfair_lock residency_lock = OS_UNFAIR_LOCK_INIT, m4_nursery_lock = OS_UNFAIR_LOCK_INIT;
static id<MTLSharedEvent> nq_vor, nq_nach, m4_handoff_event, m4_pres_done_event;
static u64 nq_vor_n, nq_nach_n, m4_handoff_val, m4_pres_done_val;
static id nq_queue, m4_present_queue;
static id<MTL4CommandQueue> m4_queue;
static u64 m4_ph_get(u64 h) { return h; }
static uint32_t m4_ph_marks(u64 h) { (void)h; return 0; }
static uint32_t m4_cb_bb_ring;
static __weak id<MTLResidencySet> hw_ebene;
static int hf_auslastung(void) { return 0; }         // as the driver said while the pictures stood still
static u64 hf_gezeigt(void) { return ~0ull; }
OBJC
    # The Objective-C source is embedded in the bridge's build script.
    cat "$root/tools/metal/bridge/program-marks.h"
    cat "$root/tools/metal/bridge/order-programs.h"
    sed -n '/^struct m4_cb_blackbox {/,/^static struct m4_cb_blackbox/p' "$root/tools/macos/metal-bridge.sh"
    cat "$root/tools/metal/bridge/error-reason.h"
    sed -n '/^\/\/ ---- begin haenger_kopf/,/^\/\/ ---- end haenger_kopf/p' "$root/tools/macos/metal-bridge.sh"
    echo 'static void keep_resident(void) { } static void nq_nachsehen(u64 t) { (void)t; } static void nx_look(u64 t) { (void)t; }'
    echo 'static void (*_Atomic zt_auch)(int, u64, double, double, int); static u64 zt_letzter(void) { return 0; } static void zt_zurueck(u64 nr, int ja) { (void)nr; (void)ja; }'
    cat "$root/tools/metal/bridge/handoff-gate.h"
    sed -n '/^\/\/ ---- begin haenger_waechter/,/^\/\/ ---- end haenger_waechter/p' "$root/tools/macos/metal-bridge.sh" |
        sed '/^\/\/ ---- begin auslastung/,/^\/\/ ---- end auslastung/d'
    cat "$root/tools/metal/bridge/wake.h"
    cat <<'OBJC'
// The main queue does one thing after the other: an order takes 4 ms, or hangs for as long as `hangs` says and is lost. macOS gives up on a wait after 4.00 s, and reports the last order before a wait only
// when that wait is over.
enum { WAIT, TELL, HAND, ROOM = 1 << 16 };
static struct thing { int kind; __strong id event; u64 value; __strong void (^report)(int well); } things[ROOM];
static _Atomic u64 things_in, things_out, hangs;
static _Atomic int given_up, chip;                   // chip: it stands, so the wake-ups do not come back either
static void add(struct thing t) { const u64 at = atomic_load(&things_in); things[at % ROOM] = t; atomic_store(&things_in, at + 1); }
@interface Main : NSObject
@end
@implementation Main
- (id)device { return device; }
- (void)signalEvent:(Event *)e value:(uint64_t)v { add((struct thing){ TELL, e, v, nil }); }
- (void)waitForEvent:(Event *)e value:(uint64_t)v { add((struct thing){ WAIT, e, v, nil }); }
- (void)commit:(const id *)orders count:(NSUInteger)n options:(id)options { add((struct thing){ HAND, nil, 0, orders[0] }); }
@end
static void *main_thread(void *arg)
{
    void (^report)(int) = nil;
    int well = 1;
    for (;;) { @autoreleasepool {
        const u64 at = atomic_load(&things_out);
        const struct thing t = at == atomic_load(&things_in) ? (struct thing){ .kind = -1 } : things[at % ROOM];
        const u64 from = now_ns();
        if (t.kind == WAIT) {
            while ([t.event signaledValue] < t.value && now_ns() - from < 4000000000ull) usleep(100);
            if ([t.event signaledValue] < t.value) atomic_fetch_add(&given_up, 1);
        }
        if (report) { report(well); report = nil; }
        if (t.kind < 0) { usleep(100); continue; }
        if (t.kind == TELL) [t.event setSignaledValue:t.value];
        if (t.kind == HAND) {
            usleep(4000);
            const u64 hang = atomic_exchange(&hangs, 0);
            while (now_ns() - from < hang) usleep(500);
            if (hang) atomic_store(&chip, 0);
            well = !hang;
            report = t.report;
        }
        things[at % ROOM] = (struct thing){0};
        atomic_store(&things_out, at + 1);
    } }
    return arg;
}
// The old queue: an order may wait for a value, which macOS gives up on after five seconds with an error, takes 1.5 ms and may signal the next. `dead`: after so many more it does nothing, and none of these is
// reported (as on the M4 Pro). `stuck`: it does nothing until then.
static NSMutableArray *old;
static os_unfair_lock old_lock = OS_UNFAIR_LOCK_INIT;
static _Atomic int dead = -1, pictures, lost;
static _Atomic u64 stuck, shown;
@interface Old : NSObject { @public u64 waits, tells; int picture, well; NSMutableArray *reports; }
@end
@implementation Old
- (void)enqueue { }
- (MTLCommandBufferStatus)status { return well ? MTLCommandBufferStatusCompleted : MTLCommandBufferStatusError; }
- (void)addCompletedHandler:(id)block { if (!reports) reports = [NSMutableArray new]; [reports addObject:[block copy]]; }
- (void)commit { os_unfair_lock_lock(&old_lock); [old addObject:self]; os_unfair_lock_unlock(&old_lock); }
@end
static void *old_thread(void *arg)
{
    for (;;) { @autoreleasepool {
        os_unfair_lock_lock(&old_lock);
        Old *const o = old.firstObject;
        if (o) [old removeObjectAtIndex:0];
        os_unfair_lock_unlock(&old_lock);
        if (!o) { usleep(100); continue; }
        while (!atomic_load(&dead)) usleep(1000000);
        const int silent = atomic_load(&dead) > 0;
        if (silent) atomic_fetch_sub(&dead, 1);
        while (now_ns() < atomic_load(&stuck)) usleep(500);
        const u64 from = now_ns();
        while (m4_handoff_event.signaledValue < o->waits && now_ns() - from < 5000000000ull) usleep(100);
        o->well = m4_handoff_event.signaledValue >= o->waits;
        if (o->well) {
            usleep(1500);
            if (o->tells) m4_handoff_event.signaledValue = o->tells;
            if (o->picture) { atomic_fetch_add(&pictures, 1); atomic_store(&shown, now_ns()); }
        } else atomic_fetch_add(&lost, 1);
        if (!silent) for (void (^report)(id) in o->reports) report(o);
    } }
    return arg;
}
// The wake-ups' own queue does all at once, but nothing while the chip stands.
@interface Wake : NSObject { NSMutableArray *reports; }
@property NSString *label;
@end
@implementation Wake
- (id)commandBuffer { return [Wake new]; }
- (id)blitCommandEncoder { return self; }
- (id)error { return nil; }
- (void)fillBuffer:(id)b range:(NSRange)r value:(uint8_t)v { }
- (void)endEncoding { }
- (void)encodeWaitForEvent:(id)e value:(uint64_t)v { }
- (void)addCompletedHandler:(id)block { reports = [NSMutableArray arrayWithObject:[block copy]]; }
- (void)commit
{
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        do usleep(300); while (atomic_load(&chip));
        for (void (^report)(id) in self->reports) report(self);
    });
}
@end
@interface Chip : NSObject
@end
@implementation Chip
- (id)newSharedEvent { return [Event new]; }
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o { return [NSObject new]; }
- (id)newMTL4CommandQueue { return nil; }            // then all wake-ups go to the old kind
- (id)newResidencySetWithDescriptor:(id)d error:(id *)e { return nil; }
- (id)newCommandQueueWithMaxCommandBufferCount:(NSUInteger)n { return [Wake new]; }
@end

// The game: a frame has three orders of the main queue, between them MetalFX's on the old queue, and then a made picture and its own.
static _Atomic u64 frame, frame_done;
static u64 submission;
static int need;
static void main_order(u64 last)
{
    if (need) { hg_wait(m4_queue, m4_handoff_event, m4_handoff_val); need = 0; }
    const u64 serial = submission;
    const int place = hf_neu('4', 0, serial, -1, 0, 0, 0);
    hg_hand(m4_queue, (id)^(int well) {
        hf_ende(place, well);
        if (!well) hf_fehler(serial, [NSError errorWithDomain:MTL4CommandQueueErrorDomain code:1 userInfo:nil]);
        if (last) atomic_store(&frame_done, last);
    }, nil);
}
static u64 main_tells(void) { hg_tell(m4_queue, m4_handoff_event, ++m4_handoff_val); return m4_handoff_val; }
static void old_order(char kind, u64 waits, int tells)
{
    Old *const o = [Old new];
    static u64 window;
    o->waits = waits;
    o->picture = kind == 'p';
    if (waits > window) window = waits;
    if (tells) {                                     // as m4_finish_m3_handoff()
        const u64 v = o->tells = hg_gives = ++m4_handoff_val;
        [o addCompletedHandler:^(id<MTLCommandBuffer> done) { if (done.status == MTLCommandBufferStatusError) m4_handoff_event.signaledValue = v; }];
        need = 1;
    }
    const u64 serial = submission;
    const int place = kind == 'm' ? -1 : hf_neu(kind, 2, serial, -1, 0, 0, 1 + window);         // as tm_alt(). MetalFX's are not in the list
    [o addCompletedHandler:^(id<MTLCommandBuffer> done) {
        const int well = done.status != MTLCommandBufferStatusError;
        hf_ende(place, well);
        if (!well) hf_fehler(serial, [NSError errorWithDomain:MTLCommandBufferErrorDomain code:2 userInfo:nil]);
    }];
    if (kind == 'm') hf_platz_neu = -1;
    hg_commit((id)o, waits);
}
static void *game(void *arg)
{
    for (;;) @autoreleasepool {
        const u64 n = atomic_fetch_add(&frame, 1) + 1;
        while (atomic_load(&frame_done) + 2 < n) usleep(500);          // it waits for its fences
        submission++;
        main_order(0); main_order(0);
        old_order('m', main_tells(), 1);
        main_order(n);
        atomic_store(&hf_bild, n);
        old_order('g', main_tells(), 0);
        old_order('p', 0, 1);
        usleep(20000);
    }
    return arg;
}
static void until(double s) { while (seconds() < s && !atomic_load(&braked)) usleep(20000); }
int main(int argc, char **argv)
{
    // What happens, for how many seconds the game is looked at after that, and when the brake is to end it at the earliest and at the latest (0: it goes on, with pictures).
    const char *const what = argv[1];
    const double look = atof(argv[2]), early = atof(argv[3]), late = atof(argv[4]);
    fast = (u64)atoi(getenv("FAST"));
    zero = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    device = [Chip new];
    old = [NSMutableArray new];
    m4_handoff_event = (id)[Event new];
    m4_queue = (id)[Main new];
    pthread_t th;
    pthread_create(&th, NULL, main_thread, NULL);
    pthread_create(&th, NULL, old_thread, NULL);
    hf_start();
    wk_start();
    pthread_create(&th, NULL, game, NULL);
    until(3);
    const double from = seconds();
    const int before = atomic_load(&pictures);
    if (!strcmp(what, "dead")) atomic_store(&dead, 30);
    if (!strcmp(what, "stuck")) atomic_store(&stuck, now_ns() + 4000000000ull);
    if (!strcmp(what, "stands")) { atomic_store(&chip, 1); atomic_store(&hangs, 10000000000ull); }
    if (!strcmp(what, "hangs")) atomic_store(&hangs, 9000000000ull);
    until(from + look);
    const double end = atomic_load(&braked) ? (atomic_load(&braked) - zero) / 1e9 - from : 0, still = (now_ns() - atomic_load(&shown)) / 1e9;
    printf("%s: %s after %.1f s, %d pictures before and %d after, the last one %.1f s ago, %d orders of the old queue lost, %llu handed over without their value, %d waits given up by macOS\n", what,
           end ? "ended by the brake" : "goes on", end ? end : look, before, atomic_load(&pictures) - before, still, atomic_load(&lost), atomic_load(&hg_late), atomic_load(&given_up));
    const int well = late ? end >= early && end <= late : !end && still < 1 && atomic_load(&pictures) > before + 40 && !atomic_load(&lost);
    return !well;
}
OBJC
} > "$tmp/check.m"
clang -Wall -Wno-unused-function -Wno-unused-variable -Wno-unguarded-availability-new -Wno-format -Wno-objc-protocol-method-implementation -Wno-incompatible-pointer-types -Wno-deprecated-declarations \
    -fobjc-arc -mmacosx-version-min=26.0 -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
# run <what happens> <seconds> <the brake: from> <to> [NAME=value ...], with what the launcher sets.
# On a busy computer a thread can stand still for an eighth of a second, which is more than a second by the fast clock. So what fails is tried again with a slower one, and at last with the true time: a
# fault of ours is there every time.
run() {
    what="$1 $2 $3 $4"
    shift 4
    for fast in 10 3 1; do
        env FAST=$fast WINMAC_M4_RESID_WARTEN=5 WINMAC_M4_FLUG=1 WINMAC_M4_NOTBREMSE=6 WINMAC_M4_WEITER=5 WINMAC_M4_WAKE=50 WINMAC_M4_HANDOFF_GATE=2 "$@" "$tmp/check" $what 2> "$tmp/said" && return
    done
    grep -v FLUG "$tmp/said" | tail -n 12
    echo "FAILED: $what $*"
    exit 1
}
said() { grep -q "$1" "$tmp/said" || { echo "FAILED: the log does not say: $1"; exit 1; }; }
run nothing 8 0 0
run dead 30 6 12
said 'the old queue does nothing more'
said 'NOTBREMSE: Seit [0-9.]* s macht die Anzeige-Schlange nichts mehr'
run dead 30 6 12 WINMAC_M4_HANDOFF_GATE=1
run dead 30 6 12 WINMAC_M4_TURNS=1
run nothing 30 6 40 WINMAC_M4_OLD_QUEUE_TEST=400     # the switch that shows it in the game
said 'WINMAC_M4_OLD_QUEUE_TEST: the old queue gets nothing from here on'
run stuck 12 0 0                                     # it comes loose by itself, as macOS gives up on a wait after four seconds
run stands 16 0 0                                    # the whole chip stands: macOS lets go of it, and the game goes on
run hangs 15 0 0                                     # an order of the main queue hangs, and the wake-ups come back: none of the old queue lies in the chip meanwhile
run hangs 15 0 0 WINMAC_M4_TURNS=1
echo "ok: the old queue at its end, and what hangs ahead of it"
