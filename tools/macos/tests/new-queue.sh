#!/bin/sh
# What the bridge does when macOS runs nothing more of the main queue (tools/metal/bridge/new-queue.h, WINMAC_M4_NEW_QUEUE), and when it begins nothing more of the second one, which builds the ray
# tracing structures (tools/metal/bridge/ray-queue.h): its own text and the guard's, with made-up queues, events and fences. No GPU is asked for anything.
# With the word "rays" behind it only the second one.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-new-queue.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check" "$tmp/rays.m" "$tmp/rays" "$tmp/said"; rmdir "$tmp"' EXIT
bridge="$root/tools/macos/metal-bridge.sh"

if [ "${1:-}" != rays ]; then
{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <dlfcn.h>
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <os/lock.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
typedef unsigned long long u64;
#define WM_X86_ORDER
#undef assert
#define assert(what) do { if (!(what)) { printf("line %d: %s\n", __LINE__, #what); exit(1); } } while (0)
static u64 now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }

// An event that never goes back, as Metal's.
@interface Event : NSObject
@end
@implementation Event { _Atomic u64 at; }
- (uint64_t)signaledValue { return atomic_load(&at); }
- (void)setSignaledValue:(uint64_t)v { u64 was = atomic_load(&at); while (was < v && !atomic_compare_exchange_weak(&at, &was, v)) { } }
- (BOOL)waitUntilSignaledValue:(uint64_t)v timeoutMS:(uint64_t)ms
{
    for (u64 i = 0; i < ms * 20 && self.signaledValue < v; i++) usleep(50);
    return self.signaledValue >= v;
}
@end
static id device;
// A main queue: what it gets is done at once, or, when macOS has closed it, comes back with an error, and then it signals nothing either (`talks`: it does).
@interface Queue : NSObject
@property int number, closed, talks, done, lost;
@property NSMutableSet *sets;
@end
@implementation Queue
- (id)device { return device; }
- (void)signalEvent:(Event *)e value:(uint64_t)v { if (!_closed || _talks) e.signaledValue = v; }
- (void)waitForEvent:(Event *)e value:(uint64_t)v { while ((!_closed || _talks) && e.signaledValue < v) usleep(50); }
- (void)addResidencySet:(id)set { [_sets addObject:set]; }
- (void)commit:(const id *)orders count:(NSUInteger)n options:(id)options { void (^work)(Queue *) = orders[0]; work(self); }
@end
@interface Device : NSObject
@end
@implementation Device
- (id)newFence { return [NSObject new]; }
- (id)newSharedEvent { return [Event new]; }
@end
static id<MTLResidencySet> residency, m4_nursery_set;
static NSMutableSet *m4_nursery_live;
static os_unfair_lock residency_lock = OS_UNFAIR_LOCK_INIT, m4_nursery_lock = OS_UNFAIR_LOCK_INIT;
static id<MTLSharedEvent> nq_vor, nq_nach, m4_handoff_event, m4_pres_done_event, m4_pres_event, m4_drain_event, m4_cut_event;
static u64 nq_vor_n, nq_nach_n, m4_handoff_val, m4_pres_done_val, m4_pres_val, m4_drain_val, m4_cut_val;
static uint8_t nh_mine[256], nh_mine_nach[256];
static int m4_need_wait_m3, nq_offen;
static u64 m4_q4_pres_waited;
static id nq_queue, m4_present_queue;
static u64 m4_ph_get(u64 h) { return h; }
static uint32_t m4_ph_marks(u64 h) { (void)h; return 0; }
static uint32_t m4_cb_bb_ring;
static int hf_auslastung(void) { return 60; }
static u64 hf_gezeigt(void) { return ~0ull; }
static id<MTL4CommandQueue> m4_queue;
static id<MTLFence> m4_fence, m4_fence_comp, m4_fence_r[2], m4_ind_fence, m4_fence_as;
static MTLStages m4_queue_dirty;
static struct { int stufe; } va_stand;
static struct { u64 cfg_flags; } mfx_temporal_k;
static id mfx_temporal;                             // MetalFX's scaler: with this mark it works in the orders of the main queue, with fences of its own
enum { MFX_DIRECT_KEY = 32 };
static __weak id<MTLResidencySet> hw_ebene;
static int detached, queues, bad;                   // how many queues there were; how many of the next ones are closed from the start
static int detach_on(void) { return detached; }
static id<MTL4CommandQueue> m4_new_queue_with_qos(const char *label)
{
    Queue *q = [Queue new];
    q.number = ++queues;
    q.sets = [NSMutableSet new];
    if (bad) { bad--; q.closed = 1; }
    return (id)q;
}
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
    sed -n '/^static void mfx_queue_new(void)/p' "$root/tools/macos/metal-bridge.sh"
    cat "$root/tools/metal/bridge/new-queue.h"
    echo 'static int wk_stands(u64 now) { (void)now; return 0; }'
    cat <<'OBJC'
// The older queue: each of its orders waits for one value of m4_handoff_event, takes a moment and signals the next. It has seen the values before its own in their order, or `muddle` is set.
static struct { u64 waits, signals; void (^done)(id); } older[4096];
static _Atomic int older_in, older_out, muddle;
static _Atomic u64 older_slow;                       // microseconds
static void *older_thread(void *arg)
{
    for (;;) {
        const int i = atomic_load(&older_out);
        if (i == atomic_load(&older_in)) { usleep(100); continue; }
        while (m4_handoff_event.signaledValue < older[i].waits) usleep(50);
        if (m4_handoff_event.signaledValue != older[i].waits) atomic_store(&muddle, 1);
        usleep((useconds_t)atomic_load(&older_slow));
        m4_handoff_event.signaledValue = older[i].signals;
        if (older[i].done) older[i].done(nil);
        atomic_store(&older_out, i + 1);
    }
    return arg;
}
// They go there through the gate, as in the bridge: with WINMAC_M4_HANDOFF_GATE it holds them back until what they wait for is there.
@interface Older : NSObject { @public u64 waits, signals; void (^done)(id); }
@end
@implementation Older
- (void)enqueue { }
- (MTLCommandBufferStatus)status { return MTLCommandBufferStatusCompleted; }
- (void)addCompletedHandler:(id)block { done = [block copy]; }
- (void)commit
{
    const int i = atomic_load(&older_in);
    assert(i < 4096);
    older[i].waits = waits;
    older[i].signals = signals;
    older[i].done = done;
    atomic_store(&older_in, i + 1);
}
@end
static u64 submission;
static dispatch_queue_t second;                      // the second queue's blocks, one after the other
@interface Second : NSObject
@end
@implementation Second
- (void)waitForEvent:(Event *)e value:(uint64_t)v { dispatch_async(second, ^{ while (e.signaledValue < v) usleep(50); }); }
- (void)signalEvent:(Event *)e value:(uint64_t)v { dispatch_async(second, ^{ e.signaledValue = v; }); }
- (void)commit:(const id *)orders count:(NSUInteger)n options:(id)options { void (^done)(void) = orders[0]; dispatch_async(second, ^{ usleep(1000); done(); }); }
@end
static unsigned nth;
static void order(void)                              // as m4_commit_cb: an order of the main queue and what its handler does
{
    if (hg_turns_on() > 1 && ++nth % 5 == 0) hg_rays = 1;       // one in five traces rays: it and the two behind it wait, the others do not
    if (m4_need_wait_m3) { hg_wait(m4_queue, m4_handoff_event, m4_handoff_val); m4_need_wait_m3 = 0; }
    if (nq_offen) { hg_wait(m4_queue, nq_nach, nq_nach_n); nq_offen = 0; }
    const int place = hf_neu('4', 0, submission, -1, 0, 0, 0);
    const u64 serial = submission;
    void (^handler)(id) = ^(id<MTL4CommitFeedback> f) {
        hf_ende(place, !f.error);
        if (f.error) hf_fehler(serial, f.error);
    };
    if (nh_closed) {
        MTL4CommitOptions *co = nh_options(1);
        [co addFeedbackHandler:(MTL4CommitFeedbackHandler)handler];
        hg_hand(m4_queue, (id)@"", co);
        return;
    }
    Event *const older_e = (id)m4_handoff_event, *const second_e = (id)nq_nach;
    const u64 older_v = m4_handoff_val, second_v = nq_nach_n;
    hg_hand(m4_queue, (id)^(Queue *q) {
        // The older queue and the second one are through with what they got, or this order begins too early.
        if (!q.closed) assert(older_e.signaledValue == older_v && second_e.signaledValue == second_v);
        if (q.closed) q.lost++; else q.done++;
        WinMacClosedReport *f = [WinMacClosedReport new];
        if (q.closed) f.error = [NSError errorWithDomain:MTL4CommandQueueErrorDomain code:1 userInfo:nil];
        handler(f);
    }, nil);
}
// One submission: two orders, then the older queue's turn (it waits for them, and what follows waits for it), two more, and a block for the second queue every third time.
static void submit(void)
{
    for (int open = 41; open > 40;) {                // the game waits for its fences: some frames under way, not any number
        open = 0;
        for (int i = 0; i < 128; i++) open += atomic_load(&hf_tab[i].seit) != 0;
        if (open > 40) usleep(100);
    }
    nh_look(++submission);
    order(); order();
    nh_mine[++m4_handoff_val & 255] = 1;
    hg_tell(m4_queue, m4_handoff_event, m4_handoff_val);
    Older *const o = [Older new];
    o->waits = m4_handoff_val;
    o->signals = hg_gives = ++m4_handoff_val;
    nh_mine[m4_handoff_val & 255] = 0;
    hg_commit((id)o, o->waits);
    m4_need_wait_m3 = 1;
    order(); order();
    if (submission % 3 == 0) {
        hg_tell(m4_queue, nq_vor, ++nq_vor_n);
        nh_mine_nach[++nq_nach_n & 255] = 0;
        hg_wait(nq_queue, nq_vor, nq_vor_n);
        const int place = hf_neu('b', 1, submission, -1, 0, 0, 0);
        hg_hand(nq_queue, (id)^{ hf_ende(place, 1); }, nil);
        hg_tell(nq_queue, nq_nach, nq_nach_n);
        nq_offen = 1;
    } else if (submission % 7 == 0) {               // no room on the second queue: the block runs on the main one, which signals for it
        if (nq_offen) hg_wait(m4_queue, nq_nach, nq_nach_n);
        order();
        nh_mine_nach[++nq_nach_n & 255] = 1;
        hg_tell(m4_queue, nq_nach, nq_nach_n);
        nq_offen = 1;
    }
    usleep(300);
}
static void rest(void) { assert(hg_through(3000000000ull)); }        // the main queue has got what is held back for it (WINMAC_M4_HANDOFF_GATE=2)
static int older_open(void) { return atomic_load(&hg_out[HG_OLD]) != atomic_load(&hg_in[HG_OLD]) || atomic_load(&older_out) != atomic_load(&older_in); }
static void begin(void)
{
    static int thread;
    if (!second) { second = dispatch_queue_create("second", DISPATCH_QUEUE_SERIAL); nq_queue = [Second new]; }
    while (nq_vor.signaledValue < nq_vor_n) nq_vor.signaledValue = nq_vor_n;
    while (atomic_load(&hg_out[HG_RAYS]) != atomic_load(&hg_in[HG_RAYS])) usleep(100);
    dispatch_sync(second, ^{ });
    rest();
    m4_need_wait_m3 = nq_offen = 0;
    while (older_open()) { if (m4_handoff_event.signaledValue < m4_handoff_val) m4_handoff_event.signaledValue++; usleep(100); }
    memset(hf_tab, 0, sizeof hf_tab);
    hf_nr = hf_fertig = hf_fehler_n = hf_fehler_bis = hf_fehler_ns = hf_fehler_serie = hf_fehler_ab = hf_abgewiesen = hf_gut = hf_gut_ns = 0;
    hf_hoch[0] = hf_hoch[1] = hf_hoch[2] = 0;
    hf_fehler_zu = 0;
    nh_made = queues = bad = nh_closed = 0;
    for (int i = 0; i < 16; i++) hg_open[i].event = nil;
    memset(hg_sent, 0, sizeof hg_sent);              // the events are new ones and begin at 0 again
    memset(hg_given, 0, sizeof hg_given);
    hg_turn = nil;
    hg_turn_n = 0;
    older_in = older_out = muddle = 0;
    older_slow = 200;
    m4_handoff_val = nq_vor_n = nq_nach_n = m4_pres_val = m4_drain_val = m4_cut_val = 0;
    m4_handoff_event = (id)[Event new]; nq_vor = (id)[Event new]; nq_nach = (id)[Event new]; m4_pres_event = (id)[Event new]; m4_drain_event = (id)[Event new];
    m4_queue = m4_new_queue_with_qos("");
    if (!detached) [m4_queue addResidencySet:residency];
    m4_fence = [device newFence];
    if (!thread) { pthread_t th; thread = !pthread_create(&th, NULL, older_thread, NULL); }
    for (int i = 0; i < 5; i++) submit();
    rest();
    assert(((Queue *)m4_queue).done >= 20 && !nh_made);
}
static Queue *main_queue(void) { return (Queue *)m4_queue; }
static void until_new(void)                          // submissions until the new queue is there, and a few on it
{
    const u64 from = now_ns();
    while (!nh_made && now_ns() - from < 2000000000ull) submit();
    for (int i = 0; i < 5; i++) submit();
    rest();
}
static void through(void)                            // the older queue has done everything it got, in the right order, and nobody waits any more
{
    rest();
    for (int i = 0; i < 4000 && (older_open() || atomic_load(&hg_out[HG_RAYS]) != atomic_load(&hg_in[HG_RAYS])); i++) usleep(500);
    dispatch_sync(second, ^{ });
    assert(!older_open());
    assert(m4_handoff_event.signaledValue == m4_handoff_val && nq_vor.signaledValue == nq_vor_n && nq_nach.signaledValue == nq_nach_n && !atomic_load(&muddle));
}

int main(void)
{
    @autoreleasepool {
        device = [Device new];
        residency = (id)@"all of it";
        const int times = nh_times();
        const char *const turns = getenv("WINMAC_M4_TURNS");
        assert(hg_turns_on() == (hg_mode() == 2 && turns ? atoi(turns) : 0));
        NSObject *fence;

        // Two orders fail, the second closes the queue: with the switch there is soon a new one, and everybody gets what they wait for. The gate holds back what waits for a lost signal until that is told
        // (hg_lost). So the ten or so submissions that the game has under way are lost with the queue, but not more.
        for (detached = 0; detached < 2; detached++) {
            begin();
            fence = (NSObject *)m4_fence;
            NSObject *const scaler = mfx_temporal = [NSObject new];
            mfx_temporal_k.cfg_flags = 8 | (detached ? MFX_DIRECT_KEY : 0);
            for (int i = 0; i < 3; i++) submit();
            assert(mfx_temporal == scaler);
            main_queue().closed = 1;
            for (int i = 0; i < 40; i++) submit();
            rest();
            if (!times) { assert(!nh_made && queues == 1 && main_queue().lost >= 160 && atomic_load(&hf_abgewiesen) >= HF_NEUE); continue; }
            assert(nh_made == 1 && queues == 2 && main_queue().number == 2 && !main_queue().closed && main_queue().done >= 100 && !atomic_load(&hf_abgewiesen));
            assert((NSObject *)m4_fence != fence && m4_fence_comp && m4_fence_r[0] && m4_fence_r[1] && m4_ind_fence && m4_fence_as);
            assert([main_queue().sets containsObject:@"all of it"] == !detached);
            assert(mfx_temporal == (detached ? nil : scaler));                   // a fence holds only within one queue: the scaler that went with the old one is not used again
            through();
            // The guard says that it goes on.
            struct hf_stand s = { .basis = 1 };
            assert(!hf_blick(&s, now_ns() + 10000000ull, now_ns(), hf_auslastung) && s.fall.ab);
            assert(!hf_blick(&s, now_ns() + 1100000000ull, now_ns() + 1100000000ull, hf_auslastung) && !s.fall.ab);
        }
        detached = 0;
        if (!times) { printf("ok: WINMAC_M4_NEW_QUEUE off\n"); return 0; }

        // WINMAC_M4_TURNS: the new queue goes on with the turns of the old one. Its first order waits for a signal that the old queue never gave, so that is told too: each order still gets its turn, and
        // none waits longer than the closed queue took to say no.
        if (hg_turns_on()) {
            begin();
            const u64 late = atomic_load(&hg_late), turns = hg_turn_n;
            assert(turns >= 20 && hg_turn.signaledValue == turns);
            main_queue().closed = 1;
            const u64 from = now_ns();
            for (int i = 0; i < 12; i++) order();
            rest();
            assert(!nh_made && hg_turn.signaledValue == turns);
            nh_look(++submission);
            assert(nh_made == 1 && hg_turn.signaledValue == hg_turn_n && hg_turn_n == turns + 12 && now_ns() - from < 500000000ull);
            const u64 told = hg_turn_n, unsaid = atomic_load(&hg_unsaid);
            for (int i = 0; i < 5; i++) submit();
            rest();
            for (int i = 0; i < 1000 && hg_turn.signaledValue < hg_turn_n; i++) usleep(100);
            assert(hg_turn.signaledValue == hg_turn_n && hg_turn_n >= told + 20 && main_queue().done >= 20 && atomic_load(&hg_late) == late && atomic_load(&hg_unsaid) == unsaid);
            through();
        }

        // As on that M1 Max: one order fails, the queue does a few more, and only then macOS closes it. Nothing is kept waiting for values that nobody signals any more.
        for (int more = 1; more <= 10; more += 3) {
            begin();
            main_queue().closed = main_queue().talks = 1;            // the order fails, the queue waits and signals
            order();
            rest();
            main_queue().closed = main_queue().talks = 0;
            for (int i = 0; i < more; i++) { order(); rest(); }
            assert(!atomic_load(&hf_abgewiesen));
            main_queue().closed = 1;
            const u64 late = atomic_load(&hg_late);
            until_new();
            assert(nh_made == 1 && queues == 2 && atomic_load(&hg_late) == late);
            through();
        }

        // The older queue is slow. Its values are waited for, so none of its orders begins before its time.
        begin();
        older_slow = 5000;
        main_queue().closed = 1;
        until_new();
        assert(nh_made == 1);
        through();

        // A closed queue that still signals: nobody else has to.
        begin();
        main_queue().closed = main_queue().talks = 1;
        until_new();
        assert(nh_made == 1);
        through();

        // Three that fail one after the other are not enough, however often: the queue is not closed.
        begin();
        main_queue().talks = 1;
        for (int i = 0; i < 20; i++) {
            main_queue().closed = 1;
            order(); order(); order();
            rest();
            main_queue().closed = 0;
            order();
            submit();
            rest();
        }
        assert(!nh_made && queues == 1);

        // One order of the main queue is still running: no new queue beside it. When it is done, the old one was not closed. When it comes back with an error, it was.
        // (With WINMAC_M4_TURNS none that is behind it would have been handed over.)
        for (int lost = hg_turns_on() ? 2 : 0; lost < 2; lost++) {
            begin();
            main_queue().closed = 1;
            order();
            rest();                                  // only what is handed over after an error was reported counts
            const int running = hf_neu('4', 0, submission, -1, 0, 0, 0);
            for (int i = 0; i < 6; i++) order();
            rest();
            const u64 from = now_ns();
            nh_look(++submission);
            assert(!nh_made && now_ns() - from >= NH_WAIT);
            nh_look(++submission);                    // not at every one
            assert(!nh_made && now_ns() - from < 2 * NH_WAIT);
            main_queue().closed = lost;
            hf_ende(running, !lost);
            usleep(NH_WAIT / 1000 + 1000);
            nh_look(++submission);
            assert(nh_made == lost && !atomic_load(&hf_abgewiesen));     // and the new one starts with a clean slate
        }

        // The new ones are closed too: so many times and no more, then it is the guard's.
        begin();
        bad = 1000;
        main_queue().closed = 1;
        for (int i = 0; i < 60; i++) submit();
        rest();
        assert(nh_made == times && atomic_load(&hf_abgewiesen) >= HF_NEUE);
        struct hf_stand s = { .basis = 1 };
        assert(!hf_blick(&s, now_ns(), now_ns(), hf_auslastung));
        assert(hf_blick(&s, now_ns() + 1100000000ull, now_ns() + 1100000000ull, hf_auslastung));

        // macOS says itself that this process may do nothing more: no new queue.
        begin();
        hf_fehler_zu = 1;
        main_queue().closed = 1;
        for (int i = 0; i < 12; i++) submit();
        rest();
        assert(!nh_made);

        // The values of an event that two queues signal, more than 256 of them, and one that does not come.
        id<MTLSharedEvent> e = (id)[Event new];
        uint8_t mine[256] = {0};
        int late = 0;
        assert(nh_tell(e, 1000, mine, 0, &late) == 0 && !late && !e.signaledValue);             // none of its own
        mine[1000 & 255] = 1;
        assert(nh_tell(e, 1003, mine, now_ns() + 20000000ull, &late) > 0 && late && e.signaledValue == 1000);
        assert(nh_tell(e, 1003, NULL, 0, &late) == 3 && e.signaledValue == 1003 && nh_tell(nil, 5, NULL, 0, &late) == 0);

        // The test's own closed queue: the same way back.
        begin();
        submission = 8999;
        for (int i = 0; i < 40; i++) { submit(); usleep(2000); }           // the gate holds the third order until the lost signal is told: some submissions are lost with it
        rest();
        assert(nh_made == 1 && !nh_closed && main_queue().number == 2 && main_queue().done >= 100);
        through();
        printf("ok: WINMAC_M4_NEW_QUEUE on%s\n", hg_turns_on() > 1 ? " WINMAC_M4_TURNS=2" : hg_turns_on() ? " WINMAC_M4_TURNS=1" : "");
    }
    return 0;
}
OBJC
} > "$tmp/check.m"

clang -Wall -Wno-unused-function -Wno-unused-variable -Wno-unguarded-availability-new -Wno-format -Wno-objc-protocol-method-implementation -Wno-incompatible-pointer-types \
    -fobjc-arc -mmacosx-version-min=26.0 -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
export WINMAC_M4_RESID_WARTEN=5 WINMAC_M4_FLUG=1 WINMAC_M4_NOTBREMSE=6 WINMAC_M4_WEITER=5 WINMAC_M4_NEW_QUEUE_TEST=9000
# env, and not `A=1 run`: this shell keeps what stands in front of a function for the calls after it.
run() { env "$@" "$tmp/check" 2> "$tmp/said" || { tail -n 20 "$tmp/said"; rm -f "$tmp/said"; exit 1; }; rm -f "$tmp/said"; }
run
run WINMAC_M4_NEW_QUEUE=2
run WINMAC_M4_NEW_QUEUE=2 WINMAC_M4_HANDOFF_GATE=2
run WINMAC_M4_NEW_QUEUE=2 WINMAC_M4_HANDOFF_GATE=2 WINMAC_M4_TURNS=1
run WINMAC_M4_NEW_QUEUE=2 WINMAC_M4_HANDOFF_GATE=2 WINMAC_M4_TURNS=2
run WINMAC_M4_HANDOFF_GATE=2
fi

# ---- the second queue ----
# The bridge has to do what is played here: the watcher looks, every block says what is in it, and one that counted as over is not counted again when its report comes.
for line in '        nx_look(now_ns());' '        nx_swap(last_serial + 1);' '    nx_block(p, nq_nach_n + 1, cb, keep_rt, prof_slot);' '            nx_ring(m4_rt_buf, 16);' \
    '        else nx_back(nq_wert, teil_von, fb.error != nil);'; do
    grep -qxF -- "$line" "$bridge" || { echo "metal-bridge.sh has not got the line:$line"; exit 1; }
done
[ "$(grep -c '^ *NX_KEEP(o\[0\])' "$bridge")" = 3 ] || { echo "not everything that a block writes is held (NX_KEEP)"; exit 1; }
{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <os/lock.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
typedef unsigned long long u64;
#define WM_X86_ORDER
#undef assert
#define assert(what) do { if (!(what)) { printf("line %d: %s\n", __LINE__, #what); fflush(stdout); _exit(1); } } while (0)
static u64 now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }

static void (*tells)(id event);                      // before an event is set
// An event that never goes back, as Metal's.
@interface Event : NSObject
@end
@implementation Event { _Atomic u64 at; }
- (uint64_t)signaledValue { return atomic_load(&at); }
- (void)setSignaledValue:(uint64_t)v { if (tells) tells(self); u64 was = atomic_load(&at); while (was < v && !atomic_compare_exchange_weak(&at, &was, v)) { } }
- (BOOL)waitUntilSignaledValue:(uint64_t)v timeoutMS:(uint64_t)ms { for (u64 i = 0; i < ms * 10 && self.signaledValue < v; i++) usleep(100); return self.signaledValue >= v; }
@end
// What an order gives back, and who wants to hear of it
@interface Report : NSObject
@property NSError *error;
@property CFTimeInterval GPUStartTime, GPUEndTime;
@end
@implementation Report @end
@interface Options : NSObject { @public void (^handler)(id); } @end
@implementation Options - (void)addFeedbackHandler:(void (^)(id))one { assert(!handler); handler = [one copy]; } @end
#define MTL4CommitOptions Options
#define MTL4CommandQueueDescriptor NSObject

// A structure. built: 0 nothing is in it, 1 a level as the game wants it, 2 one with nothing in it, 3 one that names a level with nothing built in it.
@interface Level : NSObject { @public _Atomic int built; } @end
@implementation Level @end
// A command buffer: what it does. running: a queue is at it, or may be at any time. reset: its memory has been given away.
@interface Order : NSObject { @public void (^work)(Order *); _Atomic int running, reset; NSMutableArray *levels; } @end
@implementation Order
- (void)beginCommandBufferWithAllocator:(id)a { levels = [NSMutableArray new]; }
- (id)computeCommandEncoder { return self; }
- (void)fillBuffer:(id)b range:(NSRange)r value:(uint8_t)v { }
- (void)barrierAfterEncoderStages:(MTLStages)a beforeEncoderStages:(MTLStages)b visibilityOptions:(MTL4VisibilityOptions)v { }
- (void)buildAccelerationStructure:(Level *)level descriptor:(id)d scratchBuffer:(MTL4BufferRange)s { assert([d isEqual:@"no instances"] && s.length); [levels addObject:level]; }
- (void)endEncoding { }
- (void)endCommandBuffer { NSArray *const all = levels; work = ^(Order *o) { for (Level *l in all) l->built = 2; }; }
@end
// A queue: it does what it gets in its order, one step after the other. stops: it begins no further order. still: so many it does yet, then it stops (0: it does not).
@interface Queue : NSObject { @public _Atomic int stops, still, orders, done, fails; _Atomic u64 takes; dispatch_queue_t steps; NSMutableArray *sets; int number; } @end
@implementation Queue
- (void)waitForEvent:(Event *)e value:(uint64_t)v { dispatch_async(steps, ^{ while (e.signaledValue < v) usleep(50); }); }
- (void)signalEvent:(Event *)e value:(uint64_t)v { dispatch_async(steps, ^{ e.signaledValue = v; }); }
- (void)commit:(const id *)all count:(NSUInteger)n options:(Options *)options
{
    Order *const o = all[0];
    assert(n == 1 && !o->running && !o->reset);
    o->running = 1;
    atomic_fetch_add(&orders, 1);
    dispatch_async(steps, ^{
        while (self->stops) usleep(100);
        assert(!o->reset);                           // its memory is still its own
        if (self->takes) usleep((useconds_t)self->takes);
        if (o->work) o->work(o);
        Report *const r = [Report new];
        if (self->fails) { self->fails--; r.error = [NSError errorWithDomain:MTL4CommandQueueErrorDomain code:1 userInfo:nil]; }
        r.GPUStartTime = r.GPUEndTime = now_ns() / 1e9;
        o->running = 0;
        self->done++;
        if (self->still && !--self->still) self->stops = 1;
        options->handler(r);
    });
}
- (void)addResidencySet:(id)set { [sets addObject:set]; }
@end
static int queues, dead;                             // how many there were; so many of the next ones do nothing
static id<MTL4CommandQueue> m4_new_queue_with_qos(const char *label)
{
    Queue *const q = [Queue new];
    q->steps = dispatch_queue_create(label, dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_SERIAL, QOS_CLASS_USER_INITIATED, 0));
    q->sets = [NSMutableArray new];
    q->number = ++queues;
    if (dead) { dead--; q->stops = 1; }
    return (id)q;
}
@interface Room : NSObject @property u64 length, gpuAddress; @end
@implementation Room
- (void)addAllocation:(id)a { } - (void)commit { } - (void)requestResidency { }
@end
@interface Device : NSObject @end
@implementation Device
- (id)newFence { return [NSObject new]; }
- (id)newSharedEvent { return [Event new]; }
- (id)newCommandAllocator { return [NSObject new]; }
- (id)newCommandBuffer { return [Order new]; }
- (id)newBufferWithLength:(NSUInteger)n options:(MTLResourceOptions)o { Room *const r = [Room new]; r.length = n; r.gpuAddress = 4096; return r; }
- (id)newResidencySetWithDescriptor:(id)d error:(NSError **)e { return [Room new]; }
@end
static id device;
static id rt_top_m4(u64 instances, u64 at, u64 zeros, u64 zeros_at, u64 most, u64 usage, int reuse, int v6) { assert(instances && zeros && most == 7 && usage == 3 && !reuse); return @"no instances"; }
static id<MTLResidencySet> residency, m4_nursery_set;
static NSMutableSet *m4_nursery_live;
static os_unfair_lock residency_lock = OS_UNFAIR_LOCK_INIT, m4_nursery_lock = OS_UNFAIR_LOCK_INIT;
static id<MTLSharedEvent> m4_handoff_event, m4_pres_done_event, m4_pres_event, m4_drain_event, m4_cut_event;
static u64 m4_handoff_val, m4_pres_done_val, m4_pres_val, m4_drain_val, m4_cut_val, m4_q4_pres_waited, last_serial, aw_bis_n;
static uint8_t nh_mine[256], nh_mine_nach[256];
static int m4_need_wait_m3;
static unsigned nb_phase = 7;
static id m4_present_queue;
static uint32_t m4_cb_bb_ring;
static u64 m4_ph_get(u64 h) { return h; }
static uint32_t m4_ph_marks(u64 h) { (void)h; return 0; }
static int hf_auslastung(void) { return 60; }
static u64 hf_gezeigt(void) { return ~0ull; }
static id<MTL4CommandQueue> m4_queue;
static id<MTLFence> m4_fence, m4_fence_comp, m4_fence_r[2], m4_ind_fence, m4_fence_as;
static MTLStages m4_queue_dirty;
static struct { int stufe; } va_stand;
static void mfx_queue_new(void) { }                  // MetalFX has nothing to do with the second queue
static __weak id<MTLResidencySet> hw_ebene;
static int detach_on(void) { return 0; }
static _Atomic int stands;                           // the chip does
static int wk_stands(u64 now) { (void)now; return stands; }
// What winmac.exe hears
static _Atomic u64 finished, lost_last;
static _Atomic int cb_inflight, lost_n, marks_back;
static void m4_cb_inflight_dec(void) { atomic_fetch_sub(&cb_inflight, 1); assert(cb_inflight >= 0); }
static int erh_on(void) { return 1; }
static void erh_failed(u64 submission, int with_fsr4) { assert(submission > finished && submission != lost_last); lost_last = submission; lost_n++; }       // once, and before the submission counts as finished
static void m4_prof_finish(int slot, u64 serial, int queue, int bb, double from, double to, int err) { assert(slot == 5 && queue == 1 && err == 2); marks_back++; }
static void m4_note_completed_serial(u64 serial) { u64 was = atomic_load(&finished); while (was < serial && !atomic_compare_exchange_weak(&finished, &was, serial)) { } }
OBJC
    cat "$root/tools/metal/bridge/program-marks.h"
    cat "$root/tools/metal/bridge/order-programs.h"
    sed -n '/^struct m4_cb_blackbox {/,/^static struct m4_cb_blackbox/p' "$bridge"
    cat "$root/tools/metal/bridge/error-reason.h"
    grep '^enum { M4_PROF_OFF = ' "$root/tools/metal/bridge/marks-after-error.h"
    sed -n '/^\/\/ ---- begin haenger_kopf/,/^\/\/ ---- end haenger_kopf/p' "$bridge"
    sed -n '/^\/\/ ---- begin schlange_kopf/,/^\/\/ ---- end schlange_kopf/p; /^\/\/ ---- begin verlorener block/,/^\/\/ ---- end verlorener block/p' "$bridge" |
        sed 's/^static void nq_haupt_wartet(void)/static void hg_wait(id queue, id<MTLSharedEvent> event, u64 value);\n&/; /^static void m4_note_completed_serial(u64 serial);$/d'
    echo 'static void (*_Atomic zt_auch)(int, u64, double, double, int); static u64 zt_letzter(void) { return 0; } static void zt_zurueck(u64 nr, int ja) { (void)nr; (void)ja; }'
    cat "$root/tools/metal/bridge/handoff-gate.h" "$root/tools/metal/bridge/new-queue.h" "$root/tools/metal/bridge/ray-queue.h"
    cat <<'OBJC'
static _Atomic int twin;                             // the command buffer of the next block came from an older one, whose report is not all done yet: m4_return_pair comes before nq_melde
static int unlisted;                                 // the list of the open orders has no room for a block, as when hf_neu() finds 128 of them
// As in the bridge, without the log and the times: an order of the main queue, or a block.
static void m4_commit_cb(id al, id cb, u64 serial, int is_final, int had_fsr4, id keep_scratch, id keep_tlab, id keep_rt, int unres_rt, NSMutableArray *keep_arr, int prof_slot, int bb_slot)
{
    const int nq_block = nq_block_jetzt;
    const u64 value = nq_nach_n, of = serial ? serial : last_serial + 1;
    nq_block_jetzt = 0;
    hf_dazu = (struct hf_zusatz){ nq_block ? nq_vor_n : nq_nach_n };
    if (nq_block && unlisted) hf_ohne = ++hf_nr;
    const int place = nq_block && unlisted ? -1 : hf_neu(nq_block ? 'b' : is_final ? '4' : 'i', nq_block ? 1 : 0, of, -1, 0, 0, 0);
    if (nq_block) nq_liste(nq_block - 1, place);
    MTL4CommitOptions *co = nh_options(!nq_block);
    [co addFeedbackHandler:^(Report *fb) {
        if (!nq_block || nq_kommt(nq_block - 1, value)) m4_cb_inflight_dec();
        else nx_back(value, of, fb.error != nil);
        ((Order *)cb)->reset = 1;                    // m4_return_pair
        (void)keep_arr;
        hf_ende(place, !fb.error);
        if (fb.error) hf_fehler(of, fb.error);
        if (nq_block && fb.error) nq_sagt(value);
        if (nq_block) nq_melde(0, nq_block - 1, value);
        else if (is_final) nq_melde(serial, -1, 0);
    }];
    atomic_fetch_add(&cb_inflight, 1);
    if (nq_block && atomic_exchange(&twin, 0)) { os_unfair_lock_lock(&nx_lock); nx_b[63].order = (__bridge const void *)cb; os_unfair_lock_unlock(&nx_lock); }
    hg_hand(nq_block ? (id)nq_queue : (id)m4_queue, cb, co);
}
OBJC
    sed -n '/^\/\/ ---- begin schlange.inc.m/,/^\/\/ ---- end schlange.inc.m/p' "$bridge"
    cat <<'OBJC'
static pthread_mutex_t submit_lock = PTHREAD_MUTEX_INITIALIZER;
static _Atomic int traced, met_empty, on_main;
static int many = 4;                                 // blocks of a submission
static __strong id ring[16], used[256];              // the scratch of the builds; which one each block has, by the last eight bits of its value
static void order(int final, Level *top)             // an order of the main queue; top: its rays begin there
{
    Order *const o = [Order new];
    // The one thing that must never happen: a ray in a level that nothing was built in
    o->work = ^(Order *me) { if (!top) return; assert(top->built && top->built != 3); traced++; if (top->built == 2) met_empty++; };
    if (final) last_serial++;
    m4_commit_cb(nil, o, final ? last_serial : 0, final, 0, nil, nil, nil, 0, nil, M4_PROF_OFF, 0);
}
static void block(Level *top, Level *bottom, int first)       // as NQ_BEGINN() and NQ_ENDE(1) hand it over. first: it builds the bottom level too, which its top level names
{
    nq_haupt_meldet();
    const id *scratch = &ring[last_serial % 3];
    nx_top(top, @"instances", 0, 7, 3, 256);
    Order *const o = [Order new];
    o->work = ^(Order *me) { if (first) bottom->built = 1; top->built = bottom->built ? 1 : 3; };
    if (nq_hier || nq_schalter() != 1) on_main++;
    used[(nq_nach_n + 1) & 255] = *scratch;
    nq_block_ab(nil, (id)o, nil, nil, *scratch, [NSMutableArray arrayWithObject:top], 5, 0);
}
static void submit(void)
{ @autoreleasepool {
    pthread_mutex_lock(&submit_lock);
    nh_look(last_serial + 1);
    nx_swap(last_serial + 1);
    nx_ring((__strong id<MTLBuffer> *)(void *)ring, 16);
    for (int i = 0; i < 3; i++) if (!ring[i]) ring[i] = [NSString stringWithFormat:@"scratch %d of %llu", i, last_serial];
    const int second = nq_da && (nb_phase & 4);
    Level *const bottom = [Level new];               // the first block of the submission builds it, and the top levels of all its blocks name it, but for those that are the main queue's
    for (int i = 0; i < many; i++) {
        Level *const top = [Level new];
        nq_hier = !second || (last_serial % 4 == 1 && i == 1);        // now and then a block is the main queue's, and its value lies between two of the second one's
        order(0, nil);
        block(top, nq_hier ? [Level new] : bottom, nq_hier || !i);
        order(0, nil);                               // runs beside the block
        nq_haupt_wartet();
        order(0, top);
    }
    order(1, nil);
    pthread_mutex_unlock(&submit_lock);
} }
// The game: three submissions under way and no more, so it hands over nothing while it waits. 0: it stood still for `ms`.
static int play(int n, u64 ms)
{
    while (n--) {
        const u64 from = now_ns();
        while (finished + 3 < last_serial + 1) { if (now_ns() - from > ms * 1000000ull) return 0; usleep(100); }
        submit();
    }
    return 1;
}
static void keep_resident(void) { }
static int through(void)                             // everything is done and told, and nothing is counted twice or not at all
{
    const u64 from = now_ns();
    while (finished < last_serial || cb_inflight || atomic_load(&hg_out[HG_RAYS]) != atomic_load(&hg_in[HG_RAYS])) { if (now_ns() - from > 2000000000ull) return 0; usleep(100); }
    assert(nq_nach.signaledValue == nq_nach_n && nq_vor.signaledValue == nq_vor_n);
    for (int i = 0; i < 64; i++) assert(!nq_b[i].offen);
    return 1;
}
static _Atomic int asleep;                           // the watcher does not look
static void *watcher(void *arg) { for (;;) { if (!asleep) nx_look(now_ns()); usleep(5000); } return arg; }
static Queue *rays(void) { return (Queue *)nq_queue; }
static void begin(int error)                         // error: an order of the main queue comes back with one, and it goes on
{
    static int thread;
    if (nq_queue) { rays()->stops = 0; assert(through()); usleep(20000); }
    pthread_mutex_lock(&submit_lock);
    nx_state = NX_WELL; nx_made = 0; nx_gone = NULL; nx_lost_n = 0; nx_broken = 0; nx_kept = nil;
    hf_ohne_strahlen = 0; hf_fehler_n = hf_fehler_ns = hf_fehler_ab = hf_fehler_bis = hf_abgewiesen = 0;
    nb_phase = 7; queues = dead = 0; traced = met_empty = on_main = lost_n = marks_back = 0; stands = 0;
    m4_queue = m4_new_queue_with_qos("main");
    nq_queue = m4_new_queue_with_qos("rays");
    nq_fence = [device newFence];
    nq_da = 1;
    pthread_mutex_unlock(&submit_lock);
    if (!thread) { pthread_t th; thread = !pthread_create(&th, NULL, watcher, NULL); }
    assert(play(6, 1000));
    if (error) { ((Queue *)m4_queue)->fails = 1; assert(play(3, 1000) && hf_fehler_n == 1); }
}
// The end of a block that nobody did is told. The gate must not take the GPU for one that has had nothing to do ever since the queue stopped: it would hand over waits without their values (HG_LIMIT).
static void lost(id event) { if (event == (id)nq_nach && nx_state == NX_STOPS) assert(hg_idle(3, 1, now_ns()) < NX_AFTER); }
#define LONG (NX_AFTER / 1000000ull)                 // ms
static void stopped(Queue *old, NSObject *fence)     // the second queue `old` stopped, and the game has gone on with the next one
{
    assert(nx_made == 1 && nx_state == NX_WELL && nq_queue != (id)old && queues == 3 && rays()->number == 3 && nq_fence && (NSObject *)nq_fence != fence);
    assert([rays()->sets containsObject:residency] && [rays()->sets containsObject:nx_room] && rays()->done >= 10);
    assert(hf_ohne_strahlen == 1 && met_empty >= 1 && lost_n >= 1 && atomic_load(&hg_late) == 0);
    for (int i = 0; i < 128; i++) assert(hf_tab[i].schlange != 1 || hf_tab[i].seit < 2 || hf_tab[i].weg == hf_tab[i].nr);       // what the old one still has is over for the brake (hf_blick)
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        device = [Device new];
        residency = (id)@"all of it";
        nq_vor = (id)[Event new]; nq_nach = (id)[Event new]; m4_handoff_event = (id)[Event new];
        tells = lost;
        const int times = nh_times(), played = getenv("WINMAC_M4_NEW_QUEUE_RAYS_TEST") != NULL;
        Queue *old;
        NSObject *fence;

        if (played) {                                // WINMAC_M4_NEW_QUEUE_RAYS_TEST=20:<ms>, without any error. It wakes up after the new one is there, or before anybody has given it up
            const int slow = strtoull(strchr(getenv("WINMAC_M4_NEW_QUEUE_RAYS_TEST"), ':') + 1, NULL, 10) < LONG;
            begin(0);
            old = rays(); fence = (NSObject *)nq_fence;
            assert(play(40, 3 * LONG) && through());
            if (slow) assert(!nx_made && !hf_ohne_strahlen && !met_empty);
            else {
                stopped(old, fence);
                for (int i = 0; i < 3000 && (nx_heard || old->orders > old->done); i++) usleep(1000);     // until it has woken up and is through
                assert(!nx_heard && old->orders == old->done && nx_lost_n == 1);
                assert(play(10, 1000) && through());
            }
            printf("ok: the second queue, played%s\n", slow ? ", slow" : "");
            return 0;
        }

        // It stops after an error of the main queue. Off, the game stands still, as it did for the player.
        begin(1);
        old = rays(); fence = (NSObject *)nq_fence;
        assert(through());
        const u64 before = nq_nach_n;
        old->stops = 1;
        assert(play(2, 1000));                       // the first block after that is the one it stops with
        const id stuck = used[(before + 1) & 255];
        const int goes_on = play(28, 3 * LONG);
        if (!times) {
            assert(!goes_on && !hg_instead && !nx_made && nq_nach.signaledValue <= before + 2);
            old->stops = 0;                          // and only the queue itself could have ended that
            assert(play(10, 1000) && through());
            printf("ok: the second queue, WINMAC_M4_NEW_QUEUE off\n");
            return 0;
        }
        assert(goes_on && through());
        stopped(old, fence);
        assert(nx_lost_n == 1 && marks_back >= 1);   // the gate had given it one block; the others never reached a queue, and their time marks are free again

        // It wakes up after all: the lost block does what it was to do. Its memory was still its own (Queue, Order), nothing is counted twice, no event goes back, and the game goes on.
        assert(stuck && nx_lost[0] == before + 1);
        for (int i = 0; i < 16; i++) assert(ring[i] != stuck);     // nobody else has its scratch
        const int had = old->done, open = old->orders - old->done;
        assert(open == 1);
        old->stops = 0;
        for (int i = 0; i < 1000 && old->done < had + open; i++) usleep(1000);
        assert(old->done == had + 1 && !cb_inflight && play(10, 1000) && through() && nx_made == 1 && old->orders == old->done);

        // The new one stops as well: from then on the main queue builds them, and nobody waits for a second queue again.
        Queue *const second = rays();
        second->stops = 1;
        assert(play(30, 3 * LONG) && through() && nx_made == 2 && nx_state == NX_NEVER && !(nb_phase & 4) && !atomic_load(&hg_late));
        const int main_only = on_main, given = rays()->orders;
        assert(play(5, 1000) && through() && on_main == main_only + 20 && rays()->orders == given);
        second->stops = 0;

        // An error, and nobody stops.
        begin(1);
        ((Queue *)m4_queue)->fails = 2;
        assert(play(40, 1000) && through() && !nx_made && nx_state == NX_WELL && !hf_ohne_strahlen && !met_empty && !lost_n && hf_fehler_n == 3);

        // It stops for long, but there was no error: it is left alone.
        begin(0);
        old = rays();
        old->stops = 1;
        assert(!play(30, 2 * LONG) && !nx_made && nx_state == NX_WELL);
        old->stops = 0;
        assert(play(5, 1000) && through() && !met_empty);

        // The whole process stood still, and the watcher is back before the report of a block that was done meanwhile: that time does not count. Its looks are played here.
        begin(1);
        assert(through());
        old = rays();
        old->stops = asleep = 1;
        assert(play(2, 1000));
        while (old->orders == old->done) usleep(100);
        usleep(20000);
        const u64 look = now_ns();
        nx_look(look); nx_look(look + NX_AFTER / 2); nx_look(look + NX_AFTER / 2 + 1100000000ull);
        assert(nx_state == NX_WELL);
        old->stops = asleep = 0;
        assert(play(5, 1000) && through() && !nx_made && !met_empty);

        // It is only slow: every block takes almost half of the time, and all of them together far longer than that.
        begin(1);
        old = rays();
        old->takes = NX_AFTER / 1000 * 4 / 10;
        assert(play(5, 9 * LONG) && !nx_made);
        old->takes = 0;
        assert(play(5, 9 * LONG) && through() && !nx_made && !hf_ohne_strahlen && !met_empty);

        // The chip stands: that time does not count, and the time begins anew behind it.
        begin(1);
        old = rays();
        old->stops = stands = 1;
        assert(!play(30, 2 * LONG) && !nx_made);
        stands = 0;
        const u64 from = now_ns();
        assert(play(5, 3 * LONG) && nx_made == 1 && now_ns() - from >= NX_AFTER);
        assert(through());
        old->stops = 0;

        // Both stop, the main queue in the middle of an order: it is not the second one's fault, and there is nothing to be done about it here (the brake). When the main queue goes on alone, there is.
        begin(1);
        assert(through());
        old = rays();
        old->stops = ((Queue *)m4_queue)->still = 1;                 // the order ahead of the first block is done, the one beside it is not
        assert(!play(30, 2 * LONG) && !nx_made && nx_state == NX_WELL && ((Queue *)m4_queue)->stops && old->orders > old->done);
        ((Queue *)m4_queue)->stops = 0;
        assert(play(10, 3 * LONG) && through() && nx_made == 1);
        old->stops = 0;

        // The block it stops with has the command buffer of an older one, which is still in the list. It is found all the same.
        begin(1);
        assert(through());
        old = rays();
        nq_b[63] = (typeof(*nq_b)){ .serie = ~0ull, .wert = 1, .offen = 2, .platz = -1 };
        nx_b[63].value = 1;
        old->stops = twin = 1;
        assert(play(10, 3 * LONG));
        nq_b[63].offen = 0;
        assert(!twin && through() && nx_made == 1);
        old->stops = 0;

        // So many orders are open that the list of them has no room for the blocks. The watcher sees all the same which one the queue has got.
        begin(1);
        assert(through());
        old = rays();
        unlisted = 1;
        old->stops = 1;
        assert(play(10, 3 * LONG) && through() && nx_made == 1);
        unlisted = 0;
        old->stops = 0;

        // More blocks are open than there are places for (nq_b). One without a place goes to the main queue, which would come to it behind all those that never ran: so it waits for a place here.
        begin(1);
        assert(through());
        old = rays();
        many = 30;
        old->stops = 1;
        assert(play(8, 5 * LONG) && through() && nx_made == 1);
        many = 4;
        old->stops = 0;

        // The main queue is closed (hg_refused): no block can end then, so none waits for a place. The next submission sees to it (nh_look).
        begin(1);
        assert(through());
        for (int i = 0; i < 64; i++) nq_b[i] = (typeof(*nq_b)){ .serie = ~0ull, .wert = 1, .offen = 2, .platz = -1 };
        hf_abgewiesen = HG_CLOSED;
        const u64 asked = now_ns();
        assert(nx_place(1, 1) < 0 && now_ns() - asked < NX_AFTER);
        hf_abgewiesen = 0;
        for (int i = 0; i < 64; i++) nq_b[i].offen = 0;

        // The new one does nothing either: nothing is told and nothing is taken from the old one, so the game stands still as before, and goes on if that one does.
        // Nor does the game hang in the wait for a place: it waits for one of them, and not again for each block behind it.
        begin(1);
        assert(through());
        old = rays();
        many = 25;                                   // more than the places, and not so many that the row of the main queue is full (HG_ROOM)
        old->stops = 1;
        dead = 1;
        const u64 stood = now_ns();
        assert(!play(30, 2 * LONG + 700) && nx_state == NX_NEVER && !nx_made && rays() == old && !hf_ohne_strahlen && !nx_gone);
        assert(now_ns() - stood < 12 * NX_AFTER);
        many = 4;
        old->stops = 0;
        assert(play(10, 1000) && through() && !met_empty);
        printf("ok: the second queue\n");
    }
    return 0;
}
OBJC
} > "$tmp/rays.m"

clang -Wall -Wno-unused-function -Wno-unused-variable -Wno-unused-parameter -Wno-unguarded-availability-new -Wno-format -Wno-objc-protocol-method-implementation -Wno-incompatible-pointer-types \
    -DNX_AFTER=250000000ull -fobjc-arc -mmacosx-version-min=26.0 -framework Foundation -framework Metal "$tmp/rays.m" -o "$tmp/rays"
export WINMAC_M4_RESID_WARTEN=5 WINMAC_M4_FLUG=1 WINMAC_M4_NOTBREMSE=6 WINMAC_M4_WEITER=10 WINMAC_M4_HANDOFF_GATE=2 WINMAC_M4_RT_QUEUE2=1
unset WINMAC_M4_NEW_QUEUE_TEST
rays() { env "$@" "$tmp/rays" 2> "$tmp/said" || { tail -n 20 "$tmp/said"; exit 1; }; }
said() { grep -q "$1" "$tmp/said" || { echo "the log does not say: $1"; exit 1; }; }
rays
rays WINMAC_M4_NEW_QUEUE=20
# The starter knows the first of these (tools/starter/kern/wache.py), the summary of a session the second
said '^winmac_metal: WEITER: rays hit nothing from now on'
said '^winmac_metal: WINMAC_M4_NEW_QUEUE: macOS begins nothing more of the second queue: a block of submission [0-9]* might have begun .* A new one is there (number 1 of this session'
said '^winmac_metal: WINMAC_M4_NEW_QUEUE: from submission [0-9]* on ray tracing structures are built on the new second queue$'
said 'the main queue, for the second one stopped twice$'
said 'the second queue that was given up has come back: its block of submission '
said 'a new one does not work either$'
rays WINMAC_M4_NEW_QUEUE=20 WINMAC_M4_NEW_QUEUE_RAYS_TEST=20:1000
said 'the second queue that was given up has come back: its block of submission '
rays WINMAC_M4_NEW_QUEUE=20 WINMAC_M4_NEW_QUEUE_RAYS_TEST=20:100
