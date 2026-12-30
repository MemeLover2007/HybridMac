// new-queue.h: macOS runs nothing more of the main queue, and a new one takes its place. Included by metal-bridge.sh before submit_metal4_impl().
//
// Seen on an M1 Max at its first pictures of the world. Two orders failed within a fifth of a second. From then on every order of the main queue came back at once, with the same code and without
// having run, and the events it was to signal stayed where they were: ten of 178 had been told. The older queue beside it still worked, but its orders waited for those events. The picture stood
// still until the game ended ten seconds later. D3DMetal knows the same (docs/macos.md), and there a new queue on the same device worked again every time.
//
// WINMAC_M4_NEW_QUEUE=<times a session, 1 to 20> (unset: off; needs WINMAC_M4_WEITER): when NH_AFTER orders one after the other have come back with an error and nothing of the main queue is open
// any more, the next submission begins on a new one. It gets the same lists of memory, and fences of its own, for a fence holds only within one queue. What the old one was still to signal is told
// here, in its order: between its values lie some of the older queue's, which come when that queue has done its orders. No wait is taken away: the new one waits for the other queues again. What the lost orders were to write is missing, as
// after every error, and winmac.exe has been told about each of them. The guard (hf_urteil) goes on looking: if the new queue does not work either, the game ends as before.
// NEVER seen at work behind a real error yet: only with the switch below, and with made-up queues (tools/macos/tests/new-queue.sh).
//
// WINMAC_M4_NEW_QUEUE_TEST=<submission>, up to 16 with a comma between them: from there on the main queue behaves like one that macOS has closed, until a new one is there. Nothing it gets reaches the
// GPU, every order comes back with an error, no event is signalled. So all of this can be seen in the game without an error of the GPU.
enum { NH_AFTER = 4 };                               // with one that really failed, one more has been seen to fall, never three
#define NH_WAIT 300000000ull                         // ns: for what the old queue still has, and for the older queue's values
static int nh_made, nh_closed;                       // how many there were; the main queue is one of the test's. All here: submit_lock held
static id<MTL4CommandQueue> nh_old API_AVAILABLE(macos(26.0));        // the one before: it stays until the next one goes

static int nh_times(void)
{
    static int n = -1;
    if (n < 0) {
        const char *e = getenv("WINMAC_M4_NEW_QUEUE");
        const int k = e ? atoi(e) : 0;
        n = k <= 0 ? 0 : k > 20 ? 20 : k;
        if (n) fprintf(stderr, hf_weiter() ? "winmac_metal: WINMAC_M4_NEW_QUEUE=%d: if macOS runs nothing more of the main queue, a new one takes its place\n"
                                           : "winmac_metal: WINMAC_M4_NEW_QUEUE=%d: off, it needs WINMAC_M4_WEITER\n", n);
        if (!hf_weiter()) n = 0;
    }
    return n;
}

// The test's queue. What presents wait for goes to the real one all the same: what macOS does with a picture of a closed queue is not known.
@interface WinMacClosedReport : NSObject
@property NSError *error;
@property CFTimeInterval GPUStartTime, GPUEndTime;
@end
@implementation WinMacClosedReport
@end
@interface WinMacClosedOptions : NSObject
@property (readonly) NSMutableArray *handlers;
@end
@implementation WinMacClosedOptions
- (instancetype)init { if ((self = [super init])) _handlers = [NSMutableArray new]; return self; }
- (void)addFeedbackHandler:(void (^)(id))handler { [_handlers addObject:[handler copy]]; }
@end
@interface WinMacClosedQueue : NSObject
@property id real;
@property dispatch_queue_t reports;
@end
@implementation WinMacClosedQueue
- (id)device { return [_real device]; }
- (void)commit:(const void *)orders count:(NSUInteger)count options:(WinMacClosedOptions *)options
{
    WinMacClosedReport *report = [WinMacClosedReport new];
    report.error = [NSError errorWithDomain:MTL4CommandQueueErrorDomain code:MTL4CommandQueueErrorTimeout userInfo:nil];
    NSArray *handlers = options.handlers;
    dispatch_async(_reports, ^{ for (void (^handler)(id) in handlers) handler(report); });
}
- (void)signalEvent:(id)event value:(uint64_t)value { }
- (void)waitForEvent:(id)event value:(uint64_t)value { }
- (void)addResidencySet:(id)set { }
- (void)waitForDrawable:(id)drawable { [_real waitForDrawable:drawable]; }
- (void)signalDrawable:(id)drawable { [_real signalDrawable:drawable]; }
@end

// The options of an order, `own`: of the main queue.
static MTL4CommitOptions *nh_options(int own) API_AVAILABLE(macos(26.0))
{
    return own && nh_closed ? (MTL4CommitOptions *)(id)[WinMacClosedOptions new] : [MTL4CommitOptions new];
}
static void nh_play(u64 submission) API_AVAILABLE(macos(26.0))
{
    static u64 at[16];
    static int n = -1;
    if (n < 0) {
        n = 0;
        for (const char *e = getenv("WINMAC_M4_NEW_QUEUE_TEST"); e && *e && n < 16;) {
            char *end;
            if ((at[n] = strtoull(e, &end, 10))) n++;
            e = *end == ',' ? end + 1 : NULL;
        }
    }
    for (int i = 0; i < n; i++) {
        if (at[i] != submission || nh_closed) continue;
        WinMacClosedQueue *closed = [WinMacClosedQueue new];
        closed.real = m4_queue;
        closed.reports = dispatch_queue_create("winmac.m4.closed", DISPATCH_QUEUE_SERIAL);
        m4_queue = (id<MTL4CommandQueue>)(id)closed;
        nh_closed = 1;
        fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE_TEST: from submission %llu on the main queue behaves as if macOS had closed it\n", (unsigned long long)submission);
    }
}

// Tells `event` the values that the old queue was still to signal, up to `last`, one after the other. mine: which ones those are, by their last eight bits (NULL: all of them). In between it waits for
// the other queue's, which come soon after the value before them; *late: one did not, and the rest is told without it. Returns how many were told.
static int nh_tell(id<MTLSharedEvent> event, u64 last, const uint8_t *mine, u64 until, int *late)
{
    if (!event) return 0;
    const u64 from = event.signaledValue;
    if (mine) while (last > from && last + 256 > from && !mine[last & 255]) last--;      // behind the last one of its own there is nothing to tell
    int n = 0;
    for (u64 v = from + 1; v <= last; v++) {
        if (event.signaledValue >= v) continue;
        if (mine && last - v < 256 && !mine[v & 255]) {
            const u64 t = now_ns();
            if (!hg_reached(event, v, until > t ? until - t : 0)) *late = 1;
            continue;
        }
        event.signaledValue = v;
        n++;
    }
    return n;
}
static int nh_open(void)                             // orders of the main queue that have not come back
{
    int n = 0;
    for (int i = 0; i < 128; i++)
        n += atomic_load_explicit(&hf_tab[i].seit, memory_order_acquire) > 1 && !hf_tab[i].schlange && hf_tab[i].nr + 24 >= atomic_load(&hf_hoch[0]);
    return n;
}
// At the start of a submission, before anything of it is encoded.
static void nh_look(u64 submission) API_AVAILABLE(macos(26.0))
{
    static u64 later;
    static int none;
    if (!nh_times()) return;
    nh_play(submission);
    const u64 from = now_ns();
    if (atomic_load(&hf_abgewiesen) < NH_AFTER || atomic_load(&hf_fehler_zu) || none || nh_made >= nh_times() || from < later) return;
    while (nh_open()) {
        if (now_ns() - from > NH_WAIT) { later = now_ns() + NH_WAIT; return; }           // it still has work: that may be done yet
        usleep(100);
    }
    if (!hg_through(NH_WAIT)) { later = now_ns() + NH_WAIT; return; }                    // waits and signals for it that are held back here (handoff-gate.h)
    const u64 lost = atomic_load(&hf_abgewiesen);
    if (lost < NH_AFTER) return;                                                         // and it was
    id<MTL4CommandQueue> q = m4_new_queue_with_qos("winmac.m4.main");
    id<MTLFence> fence[6];
    int all = q != nil;
    for (int i = 0; i < 6; i++) all &= (fence[i] = [device newFence]) != nil;
    if (!all) {
        none = 1;
        fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE: macOS runs nothing more of the main queue, and there is no new one to be had\n");
        return;
    }
    if (!detach_on()) {
        [q addResidencySet:residency];
        if (m4_nursery_set) [q addResidencySet:m4_nursery_set];
    }
    if (hw_fest) [q addResidencySet:hw_fest];
    hw_ebene = nil;                                                                      // the next present adds the window's pictures
    // Does it still signal? Then there is nothing to tell. That says in the log what macOS does with a closed queue, too.
    static id<MTLSharedEvent> asked;
    if (!asked) asked = [device newSharedEvent];
    [m4_queue signalEvent:asked value:(u64)nh_made + 1];
    const int signals = hg_reached(asked, (u64)nh_made + 1, 20000000ull);
    const u64 until = now_ns() + NH_WAIT;
    int late = 0, told = nh_tell(nq_vor, nq_vor_n, NULL, until, &late);                  // first: the second queue's blocks wait for it
    told += nh_tell(nq_nach, nq_nach_n, nh_mine_nach, until, &late);
    told += nh_tell(m4_pres_event, m4_pres_val, NULL, until, &late);
    told += nh_tell(m4_drain_event, m4_drain_val, NULL, until, &late);
    told += nh_tell(m4_cut_event, m4_cut_val, NULL, until, &late);
    told += nh_tell(hg_turn, hg_turn_n, NULL, until, &late);
    told += nh_tell(m4_handoff_event, m4_handoff_val, nh_mine, until, &late);
    nh_old = m4_queue;
    m4_queue = q;
    nh_closed = 0;
    m4_fence = fence[0]; m4_fence_comp = fence[1]; m4_fence_r[0] = fence[2]; m4_fence_r[1] = fence[3]; m4_ind_fence = fence[4]; m4_fence_as = fence[5];
    mfx_queue_new();                                                                     // MetalFX's scaler has some of its own
    m4_queue_dirty = 0;
    // What the old one was told to wait for went with it. The new one waits for all of it itself; what is there already costs nothing.
    m4_need_wait_m3 = m4_handoff_val != 0;
    nq_offen = nq_nach_n != 0;
    m4_q4_pres_waited = 0;
    va_stand.stufe = 0;                                                                  // what barriers of the lost orders were to do for memory with two addresses is still to be done
    atomic_store(&hf_abgewiesen, 0);
    nh_made++;
    fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE: macOS runs nothing more of the main queue, %llu orders came back with an error one after the other. From submission %llu on there is a new one "
                    "(number %d of this session, made in %.1f ms). The old one %s; %d events were told in its place%s\n", (unsigned long long)lost, (unsigned long long)submission, nh_made,
            (now_ns() - from) / 1e6, signals ? "still signals" : "signals nothing any more", told, late ? ", and one of the older queue's did not come in time" : "");
}
