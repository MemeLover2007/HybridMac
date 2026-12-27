// handoff-gate.h: an order of the old queue goes to the GPU when what it waits for is there. Included by metal-bridge.sh behind m4_finish_m3_handoff().
//
// The picture, a made picture and MetalFX's upscaler run on the old queue, the game's work on the one of Metal 4, and one event lets them take turns: the picture waits for the
// frame, the next frame for the picture. Both used to wait on the GPU, and now and then the two do not come loose again: the GPU has nothing to do, the order of the old queue
// lies there and waits, and only four seconds later, when macOS gives up on the wait of the other queue, it goes on. Seen on an M5 Pro, twice in seven sessions, and on an M4 Max,
// where the old queue gave up as well and the game was ended. What macOS does there is not known. (That it reports the last order of the frame four seconds late belongs to it:
// it reports the last order before a wait of its queue only when that wait is over.) What all of them have in common is an order that is committed long before its frame is done.
//
// WINMAC_M4_HANDOFF_GATE=1 (unset: off): such an order takes its place in the old queue at once, so that the order of things stays what it was, but it is committed only when the
// event has come as far as it waits for. The first processor that may runs a thread of its own for that. The wait stays in the order, it is only over already: nothing
// is let through that was held up before. If the event does not come within half a second, the order is committed all the same and waits on the GPU as it did without the switch.
// Measured on an M5 Pro with orders of its own: from the end of the frame to the beginning of the picture 0.11 to 0.13 ms, with it and without.
static int hg_on(void)
{
    static int on = -1;
    if (on < 0) { const char *e = getenv("WINMAC_M4_HANDOFF_GATE"); on = e && atoi(e) > 0; }
    return on;
}
#define HG_LIMIT 500000000ull                        // ns
enum { HG_ROOM = 64 };
static id<MTLCommandBuffer> hg_order[HG_ROOM];
static u64 hg_value[HG_ROOM];
static _Atomic u64 hg_in, hg_out;                    // orders held back since the start, and those of them that are committed. Only hg_commit() writes the first, only the thread the second
static _Atomic u64 hg_late;                          // of them without the event, after HG_LIMIT
static dispatch_semaphore_t hg_there;

// Whether `event` comes as far as `value` within `limit` ns. Many short waits, and after each the event is read: should macOS forget to wake this thread, that costs two milliseconds.
static int hg_reached(id<MTLSharedEvent> event, u64 value, u64 limit)
{
    const u64 from = now_ns();
    while (event.signaledValue < value) {
        if (now_ns() - from > limit) return 0;
        [event waitUntilSignaledValue:value timeoutMS:2];
    }
    return 1;
}
static void hg_real_time(void)                       // up at once when the event comes, whatever the game's threads do; it runs for a few microseconds
{
    mach_timebase_info_data_t base;
    if (mach_timebase_info(&base) != KERN_SUCCESS || !base.numer) return;
    const double ms = 1e6 * base.denom / base.numer;
    thread_time_constraint_policy_data_t p = { .period = 0, .computation = (uint32_t)(0.3 * ms), .constraint = (uint32_t)ms, .preemptible = 1 };
    const mach_port_t self = mach_thread_self();
    thread_policy_set(self, THREAD_TIME_CONSTRAINT_POLICY, (thread_policy_t)&p, THREAD_TIME_CONSTRAINT_POLICY_COUNT);
    mach_port_deallocate(mach_task_self(), self);
}
static void *hg_thread(void *arg)
{ WM_X86_ORDER
    (void)arg;
    pthread_setname_np("winmac-handoff");
    pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
    hg_real_time();
    u64 told = now_ns(), since = 0, sum = 0, most = 0;
    for (;;) {
        dispatch_semaphore_wait(hg_there, DISPATCH_TIME_FOREVER);
        @autoreleasepool {
            const u64 at = atomic_load(&hg_out), from = now_ns();
            const int came = hg_reached(m4_handoff_event, hg_value[at % HG_ROOM], HG_LIMIT);
            id<MTLCommandBuffer> order = hg_order[at % HG_ROOM];
            hg_order[at % HG_ROOM] = nil;
            [order commit];
            atomic_store(&hg_out, at + 1);
            const u64 now = now_ns(), took = now - from;
            sum += took;
            if (took > most) most = took;
            if (!came && atomic_fetch_add(&hg_late, 1) < 8)
                fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE: the frame before an order of the old queue was not done after %.0f ms (the event is at %llu, it waits for %llu): committed all the same\n",
                        took / 1e6, (unsigned long long)m4_handoff_event.signaledValue, (unsigned long long)hg_value[at % HG_ROOM]);
            if (now - told >= 60000000000ull) {
                const u64 n = at + 1 - since;
                fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE (60 s): %llu orders of the old queue held back until their frame was done, %.1f ms on average, %.1f ms at most; %llu went without it since the start\n",
                        (unsigned long long)n, sum / 1e6 / (double)n, most / 1e6, (unsigned long long)atomic_load(&hg_late));
                told = now; since = at + 1; sum = most = 0;
            }
        }
    }
    return NULL;
}
// Commits `order`, which waits for `value` of m4_handoff_event (0: for nothing), or holds it back until that is there. submit_lock is held, and all that goes to the old queue
// beside Metal 4 comes through here, in its order.
static void hg_commit(id<MTLCommandBuffer> order, u64 value)
{
    static int thread;                               // 1: it runs. -1: there is none, all goes as without the switch
    const u64 in = atomic_load(&hg_in);
    if (!hg_on() || thread < 0 || (in == atomic_load(&hg_out) && (!value || m4_handoff_event.signaledValue >= value))) { [order commit]; return; }
    if (!thread) {
        pthread_t th;
        hg_there = dispatch_semaphore_create(0);
        thread = hg_there && !pthread_create(&th, NULL, hg_thread, NULL) ? 1 : -1;
        if (thread > 0) pthread_detach(th);
        fprintf(stderr, thread > 0 ? "winmac_metal: WINMAC_M4_HANDOFF_GATE=1: an order of the old queue goes to the GPU when its frame is done\n"
                                   : "winmac_metal: WINMAC_M4_HANDOFF_GATE=1: off, its thread cannot be made\n");
        if (thread < 0) { [order commit]; return; }
    }
    while (in - atomic_load(&hg_out) >= HG_ROOM) usleep(200);
    [order enqueue];
    hg_order[in % HG_ROOM] = order;
    hg_value[in % HG_ROOM] = value;
    atomic_store(&hg_in, in + 1);
    dispatch_semaphore_signal(hg_there);
}
