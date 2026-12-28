#!/bin/sh
# What the bridge does when macOS runs nothing more of the main queue (tools/metal/bridge/new-queue.h, WINMAC_M4_NEW_QUEUE): its own text and the guard's, with made-up queues, events and fences.
# No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-new-queue.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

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
    echo 'static void keep_resident(void) { } static void nq_nachsehen(u64 t) { (void)t; }'
    echo 'static void (*_Atomic zt_auch)(int, u64, double, double, int); static u64 zt_letzter(void) { return 0; } static void zt_zurueck(u64 nr, int ja) { (void)nr; (void)ja; }'
    cat "$root/tools/metal/bridge/handoff-gate.h"
    sed -n '/^\/\/ ---- begin haenger_waechter/,/^\/\/ ---- end haenger_waechter/p' "$root/tools/macos/metal-bridge.sh" |
        sed '/^\/\/ ---- begin auslastung/,/^\/\/ ---- end auslastung/d'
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
            main_queue().closed = 1;
            for (int i = 0; i < 40; i++) submit();
            rest();
            if (!times) { assert(!nh_made && queues == 1 && main_queue().lost >= 160 && atomic_load(&hf_abgewiesen) >= HF_NEUE); continue; }
            assert(nh_made == 1 && queues == 2 && main_queue().number == 2 && !main_queue().closed && main_queue().done >= 100 && !atomic_load(&hf_abgewiesen));
            assert((NSObject *)m4_fence != fence && m4_fence_comp && m4_fence_r[0] && m4_fence_r[1] && m4_ind_fence && m4_fence_as);
            assert([main_queue().sets containsObject:@"all of it"] == !detached);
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
