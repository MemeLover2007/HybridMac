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
// second, its wait is handed over all the same and lasts on the GPU as it did without the switch. One wait stays there: for the next picture of the window (HG_PICTURE). The display ends that one, no
// queue of ours. If the game ever stands still again without made pictures, look there first.
//
// Each row has a thread of its own, so none holds up another. It waits for the event itself, and reads it every HG_LOOK all the same, should macOS forget to wake it. It takes none of the bridge's
// locks. So whoever waits on the processor while holding submit_lock (WINMAC_DRAIN_BEFORE without ":cut", nh_look, a full row) waits for something that goes on without him: every row moves on when
// its value comes, or after HG_LIMIT. And no row can wait for itself or in a circle: a value is waited for only after the order or the signal that brings it was put into its own row.
//
// What an order needs stays as it is while it is held: its number is not finished, so nobody gives its memory back, and its allocator returns with its feedback, as before. What its queue may
// reach (the residency sets) is asked for before it comes in here; after a standstill of the whole process it is as little protected as an order that the GPU already had.
//
// Measured on an M5 Pro with orders of its own, some thousand frames each: macOS reports the last order of a frame 0.06 ms after its end instead of 1.0 ms, which was all the time until the old queue
// was through. For that, each turn costs the way over the processor: the next queue begins 0.16 ms after the end of the last one instead of 0.03; from the frame to the picture it stays at 0.13 ms.
// Nothing in here can shorten most of that: from the commit to the begin on the GPU it is 0.15 ms and more, and a thread that never slept would see the end 0.02 to 0.03 ms sooner than this one.
// With 10 or 32 threads that calculate beside it, it is 0.2 ms on average and under 0.4 ms in 19 of 20. It was 0.33 and 1.2 ms when an MTLSharedEventListener had to wake one thread for all rows.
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
enum { HG_LOOK = 2 };                                // ms
enum { HG_ROOM = 512 };
enum { HG_MAIN, HG_RAYS, HG_PRESENT, HG_OLD, HG_ROWS };
static const char *const hg_name[HG_ROWS] = { "main queue", "ray queue", "present queue", "old queue" };
enum { HG_WAIT, HG_TELL, HG_HAND, HG_ORDER, HG_REACH, HG_PICTURE, HG_SHOW };
// One step. event, value: what HG_WAIT and HG_TELL are about, and what HG_ORDER waits for (0: nothing). what: the order, the residency set or the drawable. place: the order's in hf_tab, -1: none.
// line: its number in the table for the log ([winmac-hang]), 0: none. number: the value of m4_handoff_event that an HG_ORDER signals (0: none); for how many ms at least HG_SHOW shows the picture.
struct hg_step { int kind, place; id queue, what, options; id<MTLSharedEvent> event; u64 value, number, line; };
static struct hg_step hg_row[HG_ROWS][HG_ROOM];
// Steps that came into a row since the start, and those of them that are done. Whoever holds submit_lock writes the first, only the row's thread the second: where they are equal the row is empty, and
// the thread is through with the last step of it.
static _Atomic u64 hg_in[HG_ROWS], hg_out[HG_ROWS];
static _Atomic u64 hg_orders[HG_ROWS];               // orders held back just now
static _Atomic u64 hg_since[HG_ROWS], hg_for[HG_ROWS], hg_at[HG_ROWS];      // for the flight recorder, of the first step of a row that waits: since when (0: none does), for which value, how far its event was
static _Atomic u64 hg_late;                          // waits that were handed over without their value, after HG_LIMIT
static _Atomic u64 hg_done;                          // orders of the old queue that were done, without an error: MetalFX's too, which hf_tab does not have. For wake.h
static struct { _Atomic u64 value, ns; } hg_given[256];
static u64 hg_gives;                                 // the value of m4_handoff_event that the next order of the old queue signals (0: none). submit_lock held
// The order that a row's thread gives to its queue of Metal 4 just now. It may come back before that is over, and the game's thread, which does not wait for this one, would begin it anew meanwhile
// (m4_return_pair). Never seen: of 24,500 on an M5 Pro none came back sooner than 0.09 ms after it was handed over, and no commit took longer than 0.05 ms.
static _Atomic(const void *) hg_handing[HG_ROWS];
static int hg_committing(id order)
{
    for (int r = 0; r < HG_ROWS; r++) if (atomic_load(&hg_handing[r]) == (__bridge const void *)order) return 1;
    return 0;
}
static dispatch_semaphore_t hg_there[HG_ROWS];       // something came into this row, which was empty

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
// A step of row `r` was held back for `took` ns. The log says once a minute how that was. Only the row's own thread comes here.
static void hg_count(int r, u64 took, u64 now)
{
    static struct { u64 n, sum, most, told; } rows[HG_ROWS];
    typeof(*rows) *const s = &rows[r];
    if (!s->told) s->told = now;
    s->n++;
    s->sum += took;
    if (took > s->most) s->most = took;
    if (now - s->told < 60000000000ull) return;
    const double each = s->sum / 1e6 / (double)s->n, most = s->most / 1e6;
    const unsigned long long late = atomic_load(&hg_late);
    if (r == HG_OLD) fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE (60 s): %llu orders of the old queue held back until their frame was done, %.1f ms on average, %.1f ms at most; %llu went without it since the start\n",
                             s->n, each, most, late);
    else fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE (60 s): held back here instead of waiting on the GPU: the %s %llu times, %.1f ms on average, %.1f ms at most; %llu went without it since the start\n",
                 hg_name[r], s->n, each, most, late);
    *s = (typeof(*rows)){ .told = now };
}
// The first step of row `r` waits. Returns when its value is there, or after HG_LIMIT, or when the main queue does nothing more.
static void hg_hold(int r, const struct hg_step *s)
{
    const u64 from = now_ns();
    atomic_store(&hg_for[r], s->value);
    atomic_store(&hg_at[r], s->event.signaledValue);
    atomic_store(&hg_since[r], from);
    while (hg_waits(s) && !(r == HG_MAIN && hg_refused())) {
        const u64 now = now_ns();
        atomic_store(&hg_at[r], s->event.signaledValue);
        if (now - from >= HG_LIMIT) {
            if (atomic_fetch_add(&hg_late, 1) >= 8) break;
            if (r == HG_OLD)
                fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE: the frame before an order of the old queue was not done after %.0f ms (the event is at %llu, it waits for %llu): committed all the same\n",
                        (now - from) / 1e6, (unsigned long long)s->event.signaledValue, (unsigned long long)s->value);
            else
                fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE: what the %s waits for was not there after %.0f ms (the event is at %llu, it waits for %llu): it waits on the GPU from here on\n",
                        hg_name[r], (now - from) / 1e6, (unsigned long long)s->event.signaledValue, (unsigned long long)s->value);
            break;
        }
        [s->event waitUntilSignaledValue:s->value timeoutMS:HG_LOOK];
    }
    atomic_store(&hg_since[r], 0);
    const u64 over = now_ns();
    hg_count(r, over - from, over);
}
// Does all there is in row `r`, in its order.
static void hg_serve(int r) API_AVAILABLE(macos(26.0))
{
    for (u64 at = atomic_load(&hg_out[r]); at != atomic_load(&hg_in[r]); atomic_store(&hg_out[r], ++at)) { @autoreleasepool {
        struct hg_step *const s = &hg_row[r][at % HG_ROOM];
        if (hg_waits(s)) hg_hold(r, s);
        if (s->kind == HG_HAND || s->kind == HG_ORDER) {
            hf_zurueck(s->place, 0);                 // before: it may come back, and its place be taken by another, before the commit returns
            zt_zurueck(s->line, 0);
            atomic_fetch_sub(&hg_orders[r], 1);
        }
        if (s->kind == HG_HAND) atomic_store(&hg_handing[r], (__bridge const void *)s->what);
        hg_do(s);
        atomic_store(&hg_handing[r], NULL);
        *s = (struct hg_step){0};
    } }
}
static void *hg_thread(void *arg) API_AVAILABLE(macos(26.0))
{ WM_X86_ORDER
    const int r = (int)(intptr_t)arg;
    char name[64];
    snprintf(name, sizeof name, "winmac-handoff, %s", hg_name[r]);
    pthread_setname_np(name);
    pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
    hg_real_time();
    for (;;) {
        dispatch_semaphore_wait(hg_there[r], DISPATCH_TIME_FOREVER);
        hg_serve(r);
    }
    return NULL;
}
static int hg_runs(int r)                            // whether the thread of row `r` is there; the first who needs it makes it. submit_lock held
{
    static int thread[HG_ROWS], said;                // 1: it runs. -1: there is none, all of this row goes as without the switch
    if (!thread[r]) {
        pthread_t th;
        hg_there[r] = dispatch_semaphore_create(0);
        thread[r] = -1;
        if (@available(macOS 26.0, *)) if (hg_there[r] && !pthread_create(&th, NULL, hg_thread, (void *)(intptr_t)r)) { thread[r] = 1; pthread_detach(th); }
        if (thread[r] < 0) fprintf(stderr, "winmac_metal: WINMAC_M4_HANDOFF_GATE=%d: off for the %s, its thread cannot be made\n", hg_mode(), hg_name[r]);
        else if (!said++) fprintf(stderr, hg_mode() > 1 ? "winmac_metal: WINMAC_M4_HANDOFF_GATE=2: no queue waits on the GPU for another one, what waits is held back here\n"
                                                        : "winmac_metal: WINMAC_M4_HANDOFF_GATE=1: an order of the old queue goes to the GPU when its frame is done\n");
    }
    return thread[r] > 0;
}
// Does a step at once if nothing is in front of it and it waits for nothing, or puts it into row `r`. submit_lock is held, and all that these queues get comes through here, in its order.
static void hg_give(int r, struct hg_step s) API_AVAILABLE(macos(26.0))
{
    const int order = s.kind == HG_HAND || s.kind == HG_ORDER;
    s.place = order ? hf_letzter() : -1;
    s.line = order ? zt_letzter() : 0;
    const u64 in = atomic_load(&hg_in[r]);
    if (hg_mode() < (r == HG_OLD ? 1 : 2) || (in == atomic_load(&hg_out[r]) && !hg_waits(&s)) || !hg_runs(r)) { hg_do(&s); return; }
    while (in - atomic_load(&hg_out[r]) >= HG_ROOM) usleep(200);
    if (s.kind == HG_ORDER) [(id<MTLCommandBuffer>)s.what enqueue];
    if (order) { hf_zurueck(s.place, 1); zt_zurueck(s.line, 1); atomic_fetch_add(&hg_orders[r], 1); }
    hg_row[r][in % HG_ROOM] = s;
    atomic_store(&hg_in[r], in + 1);
    if (atomic_load(&hg_out[r]) == in) dispatch_semaphore_signal(hg_there[r]);   // else the thread is not through with the row and sees it by itself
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
    [order addCompletedHandler:^(id<MTLCommandBuffer> done) { if (done.status == MTLCommandBufferStatusCompleted) atomic_fetch_add(&hg_done, 1); }];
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
