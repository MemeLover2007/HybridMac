// handoff-gate.h: no queue waits on the GPU for another one; an order goes there when all it waits for is there. Included by metal-bridge.sh behind m4_finish_m3_handoff().
//
// The game's work runs on two queues of Metal 4, the picture, a made picture and MetalFX's upscaler on the old queue, and events let them take turns: the picture waits for the
// frame, the next frame for the picture. All of them used to wait on the GPU, and now and then they do not come loose again: the GPU has nothing to do, an order of the old queue
// lies there although the event has come, and only four seconds later, when macOS gives up on the wait of the other queue, it goes on. Seen on an M4 Max, an M5 Pro, an M5 and an M6.
//
// WINMAC_M4_HANDOFF_GATE=1 (unset: off) holds back the orders of the old queue only: such an order takes its place in the queue at once, so that the order of things stays what it
// was, but it is committed only when the event has come as far as it waits for. That was not enough: an M5 stood still six times in 36 minutes with it. Each time the event was there and the
// order of the old queue with the GPU, while the main queue already waited on the GPU for the end of that order. macOS reports the last order before a wait of its queue only when that wait
// is over (measured), so an open wait of a Metal 4 queue holds up its news, and that an order of another queue may begin now seems to get lost with them (assumed, not proven).
//
// WINMAC_M4_HANDOFF_GATE=2: that wait is not there any more either. What each queue gets (waits, signals, orders, what belongs to a drawable) keeps its order. As long as nothing in front of it
// waits, the thread that brings it hands it over itself, as ever. A wait whose value has not come yet, and all behind it, stays in a row here, one row for each queue, until the value is there.
// Every wait is still given to its queue, ahead of what it is there for; it is only over already. Nothing is let through that was held up before. If a value does not come within half a
// second, its wait is handed over all the same and lasts on the GPU as it did without the switch.
//
// One thread serves all rows and never blocks on one of them: an event tells it by a listener, and it looks by itself every HG_LOOK, should macOS forget to. It takes none of the bridge's locks.
// So whoever waits on the processor while holding submit_lock (WINMAC_DRAIN_BEFORE without ":cut", nh_look, a full row) waits for something that goes on without him: every row moves on when
// its value comes, or after HG_LIMIT. And no row can wait for itself or in a circle: a value is waited for only after the order or the signal that brings it was put into its own row.
//
// What an order needs stays as it is while it is held: its number is not finished, so nobody gives its memory back, and its allocator returns with its feedback, as before. What its queue may
// reach (the residency sets) is asked for before it comes in here; after a standstill of the whole process it is as little protected as an order that the GPU already had.
//
// Measured on an M5 Pro with orders of its own, 2200 frames each: macOS reports the last order of a frame 0.06 ms after its end instead of 1.0 ms, which was all the time until the old queue was
// through. For that, each turn costs the way over the processor: the next queue begins 0.17 to 0.18 ms after the end of the last one instead of 0.02; from the frame to the picture it stays at 0.13 ms.
// That a freeze is gone can only be seen in many hours of play: none could be made with orders of its own.
static int hg_mode(void)
{
    static int mode = -1;
    if (mode < 0) { const char *e = getenv("WINMAC_M4_HANDOFF_GATE"); const int n = e ? atoi(e) : 0; mode = n < 0 ? 0 : n > 2 ? 2 : n; }
    return mode;
}
#ifndef HG_LIMIT
#define HG_LIMIT 500000000ull                        // ns
#endif
#ifndef HG_LOOK
#define HG_LOOK 2000000ull                           // ns
#endif
enum { HG_ROOM = 512 };
enum { HG_MAIN, HG_RAYS, HG_PRESENT, HG_OLD, HG_ROWS };
static const char *const hg_name[HG_ROWS] = { "main queue", "ray queue", "present queue", "old queue" };
enum { HG_WAIT, HG_TELL, HG_HAND, HG_ORDER, HG_REACH, HG_PICTURE, HG_SHOW };
// One step. event, value: what HG_WAIT and HG_TELL are about, and what HG_ORDER waits for (0: nothing). what: the order, the residency set or the drawable. place: the order's in hf_tab, -1: none.
// line: its number in the table for the log ([winmac-hang]), 0: none. number: the value of m4_handoff_event that an HG_ORDER signals (0: none); for how many ms at least HG_SHOW shows the picture.
struct hg_step { int kind, place; id queue, what, options; id<MTLSharedEvent> event; u64 value, number, line; };
static struct hg_step hg_row[HG_ROWS][HG_ROOM];
// Steps that came into a row since the start, and those of them that are done. Whoever holds submit_lock writes the first, only the thread the second: where they are equal the row is empty, and the
// thread is through with the last step of it.
static _Atomic u64 hg_in[HG_ROWS], hg_out[HG_ROWS];
static _Atomic u64 hg_orders[HG_ROWS];               // orders held back just now
static _Atomic u64 hg_since[HG_ROWS], hg_for[HG_ROWS], hg_at[HG_ROWS];      // for the flight recorder, of the first step of a row that waits: since when (0: none does), for which value, how far its event was
static _Atomic u64 hg_late;                          // waits that were handed over without their value, after HG_LIMIT
static struct { _Atomic u64 value, ns; } hg_given[256];
static u64 hg_gives;                                 // the value of m4_handoff_event that the next order of the old queue signals (0: none). submit_lock held
// The order that the thread gives to a queue of Metal 4 just now. It may come back before that is over, and the game's thread, which does not wait for this one, would begin it anew meanwhile
// (m4_return_pair). Never seen: of 24,500 on an M5 Pro none came back sooner than 0.09 ms after it was handed over, and no commit took longer than 0.05 ms.
static _Atomic(const void *) hg_handing;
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
// Since when the GPU has had the order of the old queue that signals `value`. 0: it has not got it, or no order of that queue signals it. For wake.h.
static u64 hg_given_ns(u64 value)
{
    return value && atomic_load(&hg_given[value & 255].value) == value ? atomic_load(&hg_given[value & 255].ns) : 0;
}
static void hg_do(const struct hg_step *s) API_AVAILABLE(macos(26.0))
{
    switch (s->kind) {
        case HG_WAIT: [(id<MTL4CommandQueue>)s->queue waitForEvent:s->event value:s->value]; break;
        case HG_TELL: [(id<MTL4CommandQueue>)s->queue signalEvent:s->event value:s->value]; break;
        case HG_HAND: {
            const id<MTL4CommandBuffer> one[1] = { s->what };
            [(id<MTL4CommandQueue>)s->queue commit:one count:1 options:s->options];
            break;
        }
        case HG_ORDER:
            if (s->number) {                         // it signals this value
                atomic_store(&hg_given[s->number & 255].value, 0);
                atomic_store(&hg_given[s->number & 255].ns, now_ns());
                atomic_store(&hg_given[s->number & 255].value, s->number);
            }
            [(id<MTLCommandBuffer>)s->what commit];
            break;
        case HG_REACH: [(id<MTL4CommandQueue>)s->queue addResidencySet:s->what]; break;
        case HG_PICTURE: [(id<MTL4CommandQueue>)s->queue waitForDrawable:s->what]; break;
        case HG_SHOW: {
            const id<MTLDrawable> picture = s->what;
            [(id<MTL4CommandQueue>)s->queue signalDrawable:picture];
            if (s->number && [picture respondsToSelector:@selector(presentAfterMinimumDuration:)]) [picture presentAfterMinimumDuration:(CFTimeInterval)s->number * 0.001];
            else [picture present];
            break;
        }
    }
}
// The main queue has reported an error and finished nothing since, or it did finish some more, but the last one that it got after that error failed as well. It may be that macOS runs nothing more of it
// and what it gets comes back at once (new-queue.h). The values it waits for then never come, for what brings them waits for signals of its own that are lost: nothing is kept for it until it does
// something again. Only with the list of open orders, which knows what finished.
static int hg_refused(void)
{
    const u64 bad = hf_an() ? atomic_load(&hf_fehler_ns) : 0;
    return bad > 1 && (atomic_load(&hf_gut_ns) < bad || atomic_load(&hf_abgewiesen));
}
static int hg_waits(const struct hg_step *s) { return (s->kind == HG_WAIT || s->kind == HG_ORDER) && s->value && s->event.signaledValue < s->value; }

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
static struct hg_sum { u64 n, sum, most; } hg_sums[HG_ROWS];         // waits that were not over when their turn came, in the last minute. The thread's
static void hg_tells(u64 now)
{
    static u64 told;
    if (!told) told = now;
    if (now - told < 60000000000ull) return;
    told = now;
    const struct hg_sum old = hg_sums[HG_OLD];
    const unsigned long long late = atomic_load(&hg_late);
    if (old.n) fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE (60 s): %llu orders of the old queue held back until their frame was done, %.1f ms on average, %.1f ms at most; %llu went without it since the start\n",
                       old.n, old.sum / 1e6 / (double)old.n, old.most / 1e6, late);
    char line[400] = "";
    int at = 0;
    for (int r = 0; r < HG_OLD; r++) {
        const struct hg_sum s = hg_sums[r];
        if (s.n) at += snprintf(line + at, sizeof line - (size_t)at, "%s the %s %llu times, %.1f ms on average, %.1f ms at most", at ? ";" : "", hg_name[r], s.n, s.sum / 1e6 / (double)s.n, s.most / 1e6);
    }
    if (at) fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE (60 s): held back here instead of waiting on the GPU:%s; %llu went without it since the start\n", line, late);
    memset(hg_sums, 0, sizeof hg_sums);
}
// Does what can be done of row `r`. Returns whether something is left that waits.
static int hg_serve(int r, MTLSharedEventListener *listener) API_AVAILABLE(macos(26.0))
{
    static u64 from[HG_ROWS];                        // when the first step of the row began to wait, 0: it does not
    for (;;) {
        const u64 at = atomic_load(&hg_out[r]);
        if (at == atomic_load(&hg_in[r])) return 0;
        struct hg_step *const s = &hg_row[r][at % HG_ROOM];
        if (hg_waits(s)) {
            const u64 now = now_ns();
            const int refused = r == HG_MAIN && hg_refused();
            if (!from[r]) {
                from[r] = now;
                atomic_store(&hg_for[r], s->value);
                atomic_store(&hg_since[r], now);
                [s->event notifyListener:listener atValue:s->value block:^(id<MTLSharedEvent> event, uint64_t value) { (void)event; (void)value; dispatch_semaphore_signal(hg_there); }];
            }
            atomic_store(&hg_at[r], s->event.signaledValue);
            if (!refused && now - from[r] < HG_LIMIT) return 1;
            if (!refused && atomic_fetch_add(&hg_late, 1) < 8) {
                if (r == HG_OLD)
                    fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE: the frame before an order of the old queue was not done after %.0f ms (the event is at %llu, it waits for %llu): committed all the same\n",
                            (now - from[r]) / 1e6, (unsigned long long)s->event.signaledValue, (unsigned long long)s->value);
                else
                    fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE: what the %s waits for was not there after %.0f ms (the event is at %llu, it waits for %llu): it waits on the GPU from here on\n",
                            hg_name[r], (now - from[r]) / 1e6, (unsigned long long)s->event.signaledValue, (unsigned long long)s->value);
            }
        }
        if (from[r]) {
            const u64 took = now_ns() - from[r];
            hg_sums[r].n++;
            hg_sums[r].sum += took;
            if (took > hg_sums[r].most) hg_sums[r].most = took;
            from[r] = 0;
            atomic_store(&hg_since[r], 0);
        }
        if (s->kind == HG_HAND || s->kind == HG_ORDER) {
            hf_zurueck(s->place, 0);                 // before: it may come back, and its place be taken by another, before the commit returns
            zt_zurueck(s->line, 0);
            atomic_fetch_sub(&hg_orders[r], 1);
        }
        if (s->kind == HG_HAND) atomic_store(&hg_handing, (__bridge const void *)s->what);
        hg_do(s);
        atomic_store(&hg_handing, NULL);
        *s = (struct hg_step){0};
        atomic_store(&hg_out[r], at + 1);
    }
}
static void *hg_thread(void *arg) API_AVAILABLE(macos(26.0))
{ WM_X86_ORDER
    (void)arg;
    pthread_setname_np("winmac-handoff");
    pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
    hg_real_time();
    MTLSharedEventListener *listener = [[MTLSharedEventListener alloc] initWithDispatchQueue:
        dispatch_queue_create("winmac.handoff", dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_SERIAL, QOS_CLASS_USER_INTERACTIVE, 0))];
    for (int left = 0;;) {
        dispatch_semaphore_wait(hg_there, left ? dispatch_time(DISPATCH_TIME_NOW, HG_LOOK) : DISPATCH_TIME_FOREVER);
        @autoreleasepool {
            left = 0;
            for (int r = 0; r < HG_ROWS; r++) left |= hg_serve(r, listener);
            hg_tells(now_ns());
        }
    }
    return NULL;
}
static int hg_runs(void)                             // whether the thread is there; the first who needs it makes it. submit_lock held
{
    static int thread;                               // 1: it runs. -1: there is none, all goes as without the switch
    if (!thread) {
        pthread_t th;
        hg_there = dispatch_semaphore_create(0);
        thread = -1;
        if (@available(macOS 26.0, *)) if (hg_there && !pthread_create(&th, NULL, hg_thread, NULL)) { thread = 1; pthread_detach(th); }
        if (thread < 0) fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE=%d: off, its thread cannot be made\n", hg_mode());
        else fprintf(stderr, hg_mode() > 1 ? "winmac_metal: WINMAC_M4_HANDOFF_GATE=2: no queue waits on the GPU for another one, what waits is held back here\n"
                                           : "winmac_metal: WINMAC_M4_HANDOFF_GATE=1: an order of the old queue goes to the GPU when its frame is done\n");
    }
    return thread > 0;
}
// Does a step at once if nothing is in front of it and it waits for nothing, or puts it into row `r`. submit_lock is held, and all that these queues get comes through here, in its order.
static void hg_give(int r, struct hg_step s) API_AVAILABLE(macos(26.0))
{
    const int order = s.kind == HG_HAND || s.kind == HG_ORDER;
    s.place = order ? hf_letzter() : -1;
    s.line = order ? zt_letzter() : 0;
    const u64 in = atomic_load(&hg_in[r]);
    if (hg_mode() < (r == HG_OLD ? 1 : 2) || (in == atomic_load(&hg_out[r]) && !hg_waits(&s)) || !hg_runs()) { hg_do(&s); return; }
    while (in - atomic_load(&hg_out[r]) >= HG_ROOM) usleep(200);
    if (s.kind == HG_ORDER) [(id<MTLCommandBuffer>)s.what enqueue];
    if (order) { hf_zurueck(s.place, 1); zt_zurueck(s.line, 1); atomic_fetch_add(&hg_orders[r], 1); }
    hg_row[r][in % HG_ROOM] = s;
    atomic_store(&hg_in[r], in + 1);
    if (atomic_load(&hg_out[r]) == in) dispatch_semaphore_signal(hg_there);      // else the thread is not through with the row and sees it by itself
}
static int hg_row_of(id queue) { return queue == (id)nq_queue ? HG_RAYS : queue == (id)m4_present_queue ? HG_PRESENT : HG_MAIN; }
static void hg_wait(id queue, id<MTLSharedEvent> event, u64 value) { hg_give(hg_row_of(queue), (struct hg_step){ .kind = HG_WAIT, .queue = queue, .event = event, .value = value }); }
static void hg_tell(id queue, id<MTLSharedEvent> event, u64 value) { hg_give(hg_row_of(queue), (struct hg_step){ .kind = HG_TELL, .queue = queue, .event = event, .value = value }); }
static void hg_hand(id queue, id<MTL4CommandBuffer> order, MTL4CommitOptions *options) { hg_give(hg_row_of(queue), (struct hg_step){ .kind = HG_HAND, .queue = queue, .what = order, .options = options }); }
static void hg_reach(id queue, id<MTLResidencySet> set) { hg_give(hg_row_of(queue), (struct hg_step){ .kind = HG_REACH, .queue = queue, .what = set }); }
static void hg_picture(id queue, id<MTLDrawable> picture) { hg_give(hg_row_of(queue), (struct hg_step){ .kind = HG_PICTURE, .queue = queue, .what = picture }); }
static void hg_show(id queue, id<MTLDrawable> picture, int least_ms) { hg_give(hg_row_of(queue), (struct hg_step){ .kind = HG_SHOW, .queue = queue, .what = picture, .number = least_ms > 0 ? (u64)least_ms : 0 }); }
// Commits an order of the old queue, which waits for `value` of m4_handoff_event (0: for nothing), or holds it back until that is there.
static void hg_commit(id<MTLCommandBuffer> order, u64 value)
{
    const u64 gives = hg_gives;
    hg_gives = 0;
    if (@available(macOS 26.0, *)) hg_give(HG_OLD, (struct hg_step){ .kind = HG_ORDER, .what = order, .event = m4_handoff_event, .value = value, .number = gives });
    else [order commit];
}
// Whether the main queue has got all there was for it within `limit` ns. submit_lock held.
static int hg_through(u64 limit)
{
    const u64 from = now_ns();
    while (atomic_load(&hg_out[HG_MAIN]) != atomic_load(&hg_in[HG_MAIN])) {
        if (now_ns() - from > limit) return 0;
        usleep(100);
    }
    return 1;
}
