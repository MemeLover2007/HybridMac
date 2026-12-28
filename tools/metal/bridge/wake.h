// wake.h: the game stands still for seconds while the GPU has nothing to do. Included by metal-bridge.sh behind the list of open orders.
//
// What was seen in two sessions on one Mac and in one on another: Metal 4 and the old queue waited for each other's orders and did not come loose, so nobody gave the GPU
// anything to do. Four seconds later, when macOS gives up on a wait, all of it went on. There was no error at first, and the GPU had been idle all the time. The cause is not known.
// handoff-gate.h takes away what all of them had in common. This is the second net, and it says in the session log what it met.
//
// WINMAC_M4_WAKE=<ms> (unset: off; 40 to 2000): orders are open, and none has finished for so long. Then the events by which the queues wait for each other are told once more what
// they have reached already: no wait ends by that which is not over, but macOS has to look who waits for them. If still nothing finishes, an order that fills 16 bytes goes to a
// queue of its own, so that the GPU has something new to report, then the same through Metal 4, and then an order that waits for an event which this process signals at once.
// After three rounds of the four it is left at that until something finishes. No order of the game's is touched. It needs the list of open orders (WINMAC_M4_FLUG or WINMAC_M4_NOTBREMSE).
//
// None of the wake-ups has ever ended a freeze. What did, after 4.00 s, was macOS: it gave up on the main queue's wait for the old queue, and at once the old queue went on too. So here the same is done
// sooner (wk_stuck): the GPU has had an order of the old queue for WK_STUCK whose event is there, nothing at all has finished for as long, and all orders of the wake-ups have come back. Then the
// event is told the value that this order was to signal. The main queue goes on, and may take up what the order has not read or written yet: a few pictures can be wrong. The order's own
// signal comes later and changes nothing, for an event never goes back (measured, for a signal of either kind of queue). Three times one after the other without an order of the old queue being done in
// between, and no more is told: that queue is at its end, and the pictures lie on it. Seen once, on an M4 Pro. The GPU had stood still for ten seconds, two orders of the old queue were lost with it, and
// after half a second more nothing came back from that queue, while the main one and those of the wake-ups went on. The picture stood still until the player gave up after 80 s, for macOS ended a wait of
// the main queue every four seconds, and so the emergency brake saw an order finish each time. Now the brake is told (hf_stumm). A queue that is only stuck comes loose after four seconds, and it has six.
// To see that in the game without an error of the GPU: WINMAC_M4_OLD_QUEUE_TEST (handoff-gate.h).
//
// An order of the wake-ups that is still out, or failed, means that the GPU may be busy or worse: nothing is told then, and the log says so. In five dropouts of half a second (four on
// M4 Max, one on an M3 Pro) the fourth came back only when the GPU did. The other way round it is no proof: in two hangs of five seconds on M4 Max the twelfth was back within 7 ms. There an order of the
// main queue hung, and then it is not the old queue's turn to signal. What the driver calls its load is not asked, although it was 0 % on an M6 that had not done such an order after two seconds: it was
// 0 % as well for 41 s on an M5 Pro whose frozen GPU drew 11 to 23 W, and on an M3 Pro right ahead of errors of the GPU.
//
// After 300 ms the log says once what this standstill is (wk_say). None of our own three orders is back: "the chip stands", and macOS will let go of it after 10.0 s at the latest. Some are: "a queue
// waits". All are, and the driver says that the chip is busy: "the chip works", on something that takes long; it is not: "a queue waits", while the chip is free. The load stands beside it, for it can be
// wrong (above). As long as the chip stands (wk_stands), handing it more changes nothing: the gate and the processor's own wait give it time then (handoff-gate.h), and so does the emergency brake.
//
// Each time it says what it did and how long the next order took from there. An order that macOS reported long after its end is told with or without a wake-up. By itself
// that says little: macOS reports the last order before a wait of its queue only when that wait is over (measured).
static int wk_ms(void)
{
    static int ms = -1;
    if (ms < 0) {
        const char *e = getenv("WINMAC_M4_WAKE");
        const int n = e ? atoi(e) : 0;
        ms = n <= 0 ? 0 : n < 40 ? 40 : n > 2000 ? 2000 : n;
    }
    return ms;
}
#define WK_LATE 40000000ull                          // ns between an order's end and the report: this much is no longer the processor being busy
enum { WK_KINDS = 4, WK_ALL = 12 };
static const char *const wk_name[WK_KINDS] = { "the events told once more", "an order", "an order through Metal 4", "an order behind an event" };
static const uint32_t wk_after[WK_ALL] = { 0, 60, 120, 180, 600, 660, 720, 780, 1600, 1660, 1720, 1780 };       // ms after the first
static id<MTLCommandQueue> wk_old;
static id<MTL4CommandQueue> wk_new API_AVAILABLE(macos(26.0));
static id<MTLSharedEvent> wk_event;
static id<MTLBuffer> wk_room;
static u64 wk_value;                                 // of wk_event, only the thread below counts it
static _Atomic u64 wk_number, wk_sent, wk_back;      // the latest wake-up: which one, when it went out, when the GPU was through with it (0: not yet)
static _Atomic int wk_failed;                        // whether the last order of the wake-ups failed, which is an error or that there was no room to make it
// The orders of each kind: how many were sent, up to which they are back (each kind has one queue, so none comes back ahead of the one before it, and a report that got lost is made up for by the next),
// since when the oldest that is not has been out, when the latest one was sent and how long the latest one took that is back.
static struct { _Atomic u64 sent, back, since, at, took; } wk_kind[WK_KINDS];
static _Atomic u64 wk_still;                         // since when nothing has finished, at the latest wake-up
#ifndef WK_LONGEST
#define WK_LONGEST 11000000000ull                    // ns that nothing has finished. macOS lets go after 10.0 s, the emergency brake ends the game after 12
#endif
static int wk_outs(void)                             // how many orders of the wake-ups have not come back
{
    u64 n = 0;
    for (int k = 1; k < WK_KINDS; k++) { const u64 back = atomic_load(&wk_kind[k].back); n += atomic_load(&wk_kind[k].sent) - back; }
    return (int)n;
}
// Whether the chip stands at the time `now`: one of our own orders has been out for longer than any takes on a chip that does something. 2: and nothing has finished for WK_LONGEST. 0: no, or nobody knows.
static int wk_stands(u64 now)
{
    for (int k = 1; k < WK_KINDS; k++) {
        const u64 back = atomic_load(&wk_kind[k].back);
        if (atomic_load(&wk_kind[k].sent) == back || now < atomic_load(&wk_kind[k].since) + WK_LATE) continue;
        return now < atomic_load(&wk_still) + WK_LONGEST ? 1 : 2;
    }
    return 0;
}

// The report of an order of the game's: `end` is its end by the GPU's clock in seconds, `seen` when the handler ran.
static void wk_report(char kind, u64 frame, double end, u64 seen)
{
    if (end <= 0) return;
    const u64 over = (u64)(end * 1e9);
    if (seen < over + WK_LATE || seen > over + 60000000000ull) return;
    static _Atomic int said;                         // while the processor is busy some come a little late: only the first of those are told
    if (seen < over + 500000000ull && atomic_fetch_add(&said, 1) >= 30) return;
    const u64 sent = atomic_load(&wk_sent);
    char wake[64] = "";
    if (sent > over && sent < seen) snprintf(wake, sizeof wake, ", %.1f ms after wake-up %llu", (seen - sent) / 1e6, (unsigned long long)atomic_load(&wk_number));
    fprintf(stderr, "winmac_metal: an order of frame %llu (%c) had ended on the GPU %.0f ms before macOS reported it%s\n", (unsigned long long)frame, kind, (seen - over) / 1e6, wake);
}
static void wk_wake(int kind) API_AVAILABLE(macos(26.0))
{
    const u64 number = atomic_load(&wk_number) + 1;
    atomic_store(&wk_back, 0);
    atomic_store(&wk_number, number);
    atomic_store(&wk_sent, now_ns());
    if (kind == 0) {
        // An event that is told less than it has reached stays where it is (measured, 70 million times while the GPU signalled it), so nothing is lost if it moves in between.
        id<MTLSharedEvent> const all[] = { m4_handoff_event, nq_vor, nq_nach };
        for (int i = 0; i < 3; i++) if (all[i]) all[i].signaledValue = all[i].signaledValue;
        atomic_store(&wk_back, now_ns());
        return;
    }
    const u64 mine = atomic_load(&wk_kind[kind].sent) + 1, at = now_ns();
    void (^back)(NSError *) = ^(NSError *e) {
        const u64 t = now_ns();
        atomic_store(&wk_failed, e != nil);
        atomic_store(&wk_kind[kind].took, t > at ? t - at : 0);
        hw_hoch(&wk_kind[kind].back, mine);
        if (atomic_load(&wk_number) == number) atomic_store(&wk_back, t);
    };
    void (^goes)(void) = ^{                          // right before the commit
        if (atomic_load(&wk_kind[kind].back) == mine - 1) atomic_store(&wk_kind[kind].since, at);
        atomic_store(&wk_kind[kind].at, at);
        atomic_store(&wk_kind[kind].sent, mine);
    };
    const NSRange here = NSMakeRange((NSUInteger)kind * 16, 16);
    if (kind == 2 && wk_new) {
        id<MTL4CommandAllocator> memory = [device newCommandAllocator];
        id<MTL4CommandBuffer> cb = [device newCommandBuffer];
        if (!memory || !cb) { atomic_store(&wk_failed, 1); return; }
        [cb beginCommandBufferWithAllocator:memory];
        id<MTL4ComputeCommandEncoder> fill = [cb computeCommandEncoder];
        [fill fillBuffer:wk_room range:here value:(uint8_t)number];
        [fill endEncoding];
        [cb endCommandBuffer];
        MTL4CommitOptions *options = [MTL4CommitOptions new];
        [options addFeedbackHandler:^(id<MTL4CommitFeedback> feedback) { (void)memory; (void)cb; back(feedback.error); }];
        const id<MTL4CommandBuffer> one[1] = { cb };
        goes();
        [wk_new commit:one count:1 options:options];
        return;
    }
    id<MTLCommandBuffer> cb = [wk_old commandBuffer];
    if (!cb) { atomic_store(&wk_failed, 1); return; }
    if (kind == 3) [cb encodeWaitForEvent:wk_event value:++wk_value];
    id<MTLBlitCommandEncoder> fill = [cb blitCommandEncoder];
    [fill fillBuffer:wk_room range:here value:(uint8_t)number];
    [fill endEncoding];
    [cb addCompletedHandler:^(id<MTLCommandBuffer> done) { back(done.error); }];
    goes();
    [cb commit];
    if (kind == 3) wk_event.signaledValue = wk_value;
}
// What one look remembers for the next.
struct wk_state { u64 last, base, finished, since, open, value, value_ns, done, kept; int sent, told, said; };
// One look at time `t`: whether the next wake-up is due.
static int wk_look(struct wk_state *s, u64 t)
{
    if (!s->last || t - s->last > 1000000000ull) s->base = t;        // the process or the Mac stood still
    s->last = t;
    const u64 finished = atomic_load(&hf_fertig), at = atomic_load(&hf_fertig_ns);
    if (finished != s->finished) {
        static int brief;                            // a long frame wakes too: only the first few of those are told
        if (s->sent && (at > s->since + 200000000ull || brief++ < 8)) {
            const u64 sent = atomic_load(&wk_sent), back = atomic_load(&wk_back);
            char own[64] = "is not back yet";
            if (back > sent) snprintf(own, sizeof own, "was back after %.1f ms", (back - sent) / 1e6);
            hf_sag("winmac_metal: WINMAC_M4_WAKE: %llu orders were open and none finished for %.0f ms, %d wake-ups; the next one finished %.1f ms after the last (%s), which itself %s\n",
                   (unsigned long long)s->open, at > s->since ? (at - s->since) / 1e6 : 0.0, s->sent, at > sent ? (at - sent) / 1e6 : 0.0, wk_name[(s->sent - 1) % WK_KINDS], own);
        }
        s->finished = finished;
        s->sent = s->said = 0;
    }
    const u64 wait = (u64)wk_ms() * 1000000ull;
    if (s->sent >= WK_ALL || t < at + wait) return 0;
    u64 oldest = 0, open = 0;
    for (int i = 0; i < 128; i++) {
        const u64 from = atomic_load_explicit(&hf_tab[i].seit, memory_order_acquire);
        if (from < 2 || hf_tab[i].nr + 24 < atomic_load(&hf_hoch[hf_tab[i].schlange]) || atomic_load(&hf_tab[i].weg) == hf_tab[i].nr) continue;       // free, or its report got lost
        open++;
        if (!oldest || from < oldest) oldest = from;
    }
    if (!open) return 0;
    u64 since = at > oldest ? at : oldest;
    if (s->base > since) since = s->base;
    if (t < since + wait + wk_after[s->sent] * 1000000ull) return 0;
    s->since = since;
    s->open = open;
    atomic_store(&wk_still, since);
    return 1;
}
#define WK_STUCK 300000000ull                        // ns
// Behind wk_look, at the same time `t`: once for each standstill, what it is.
static void wk_say(struct wk_state *s, u64 t)
{
    if (s->said || s->sent < WK_KINDS || t < s->since + WK_STUCK) return;
    s->said = 1;
    static const char *const who[WK_KINDS] = { "", "of the old queue", "of a Metal 4 queue of its own", "behind an event" };
    char own[300] = "";
    int back = 0, all = 0, k = 0;
    for (int i = 1; i < WK_KINDS; i++) {
        const char *const name = i == 2 && !wk_new ? "of the old queue again" : who[i];
        const u64 at = atomic_load(&wk_kind[i].at);
        if (at < s->since) { k += snprintf(own + k, sizeof own - (size_t)k, "%sthe one %s could not be made", k ? ", " : "", name); continue; }
        all++;
        if (atomic_load(&wk_kind[i].back) == atomic_load(&wk_kind[i].sent)) {
            back++;
            k += snprintf(own + k, sizeof own - (size_t)k, "%sthe one %s came back after %.1f ms", k ? ", " : "", name, atomic_load(&wk_kind[i].took) / 1e6);
        } else k += snprintf(own + k, sizeof own - (size_t)k, "%sthe one %s has been out for %.0f ms", k ? ", " : "", name, t > at ? (t - at) / 1e6 : 0.0);
    }
    const int load = hf_auslastung();
    static int lines;
    if (lines++ < 100)
        hf_sag("winmac_metal: WINMAC_M4_WAKE: %llu orders are open and none has finished for %.0f ms. Of our own orders %s; the driver calls the chip %d %% busy: %s\n", (unsigned long long)s->open,
               (t - s->since) / 1e6, own, load, !all ? "nobody knows what it does" : !back ? "the chip stands" : back < all ? "a queue waits, the chip does work of others" : load >= 50 ? "the chip works" : "a queue waits, the chip is free");
}
// Behind wk_look, at the same time `t`: the value of m4_handoff_event to tell in the place of an order of the old queue that does not begin, 0: none.
static u64 wk_stuck(struct wk_state *s, u64 t)
{
    if (!m4_handoff_event) return 0;
    const u64 done = atomic_load(&hg_done);
    if (done != s->done) { s->done = done; s->told = 0; atomic_store(&hf_stumm, 0); }    // the old queue has done an order
    const u64 value = m4_handoff_event.signaledValue, given = hg_given_ns(value + 1);
    if (!s->value_ns || value != s->value) { s->value = value; s->value_ns = t; }        // what the order waits for came not before the look ahead of this one
    if (!given || s->sent < WK_KINDS) return 0;                                          // the old queue is not the one to signal next, or not each kind has been sent yet
    u64 since = atomic_load(&hf_fertig_ns);
    if (given > since) since = given;
    if (s->value_ns > since) since = s->value_ns;
    if (s->base > since) since = s->base;
    if (t < since + WK_STUCK) return 0;
    const int out = wk_outs();
    if (s->told >= 3) {
        if (out || atomic_load(&wk_failed)) atomic_store(&hf_stumm, 0);                  // it may be the whole chip that stands
        else if (!atomic_load(&hf_stumm)) {
            static int lines;
            atomic_store(&hf_stumm, t);
            if (lines++ < 5) hf_sag("winmac_metal: WINMAC_M4_WAKE: the old queue does nothing more. It has not done one order since three values were told in its place, and all orders of the wake-ups came back. "
                                    "The pictures lie on that queue: if it stays like that, the emergency brake ends the game\n");
        }
        return 0;
    }
    if (out || atomic_load(&wk_failed)) {
        static int lines;
        char why[80] = "the last order of the wake-ups failed";
        if (s->kept == value + 1 || t < atomic_load(&wk_sent) + WK_LATE) return 0;
        s->kept = value + 1;
        if (out) snprintf(why, sizeof why, "of the wake-ups' own orders %d are still out", out);
        if (lines++ < 20) hf_sag("winmac_metal: WINMAC_M4_WAKE: the GPU has had an order of the old queue for %.0f ms that may begin, but %s: the GPU may be busy, so value %llu is not told in its place\n",
                                 t > given ? (t - given) / 1e6 : 0.0, why, (unsigned long long)value + 1);
        return 0;
    }
    s->told++;
    return value + 1;
}
static void wk_tell(u64 value, u64 t)
{
    static u64 number;
    const u64 given = hg_given_ns(value);
    if (m4_handoff_event.signaledValue != value - 1) return;                            // it has just come
    m4_handoff_event.signaledValue = value;
    hf_sag("winmac_metal: WINMAC_M4_WAKE: the GPU has had an order of the old queue for %.0f ms that may begin and does not, and all orders of the wake-ups came back: value %llu, which that order was to signal, "
           "is told in its place, so that the main queue goes on (number %llu of this session). A few pictures may be wrong\n", t > given ? (t - given) / 1e6 : 0.0, (unsigned long long)value, (unsigned long long)++number);
}
// One turn of the thread, at time `t`. The next wake-up goes out last: what the ones before it say counts, and they had ten milliseconds.
static void wk_turn(struct wk_state *s, u64 t) API_AVAILABLE(macos(26.0))
{
    const int due = wk_look(s, t);
    wk_say(s, t);
    const u64 value = wk_stuck(s, t);
    if (value) wk_tell(value, t);
    if (due) wk_wake(s->sent++ % WK_KINDS);
}
static void *wk_thread(void *arg) API_AVAILABLE(macos(26.0))
{ WM_X86_ORDER
    (void)arg;
    pthread_setname_np("winmac-wake");
    pthread_set_qos_class_self_np(QOS_CLASS_USER_INITIATED, 0);
    struct wk_state s = {0};
    for (;;) {
        // While orders finish, the next look that can matter is `wait` after the last one: at 30 frames a second some 20 looks a second.
        const u64 t = now_ns(), due = atomic_load(&hf_fertig_ns) + (u64)wk_ms() * 1000000ull;
        usleep(due > t + 10000000ull ? (useconds_t)((due - t > 500000000ull ? 500000000ull : due - t) / 1000) : 10000);
        @autoreleasepool { wk_turn(&s, now_ns()); }
    }
    return NULL;
}
static void wk_start(void) API_AVAILABLE(macos(26.0))
{
    if (!wk_ms() || wk_old) return;
    if (!hf_an()) { fprintf(stderr, "winmac_metal: WINMAC_M4_WAKE=%d: off, it needs WINMAC_M4_FLUG=1\n", wk_ms()); return; }
    wk_room = [device newBufferWithLength:WK_KINDS * 16 options:MTLResourceStorageModeShared];
    wk_event = [device newSharedEvent];
    wk_new = [device newMTL4CommandQueue];
    MTLResidencySetDescriptor *d = [MTLResidencySetDescriptor new];
    d.label = @"winmac.wake";
    id<MTLResidencySet> set = [device newResidencySetWithDescriptor:d error:nil];
    if (set && wk_room) { [set addAllocation:wk_room]; [set commit]; [set requestResidency]; [wk_new addResidencySet:set]; }
    else wk_new = nil;
    id<MTLCommandQueue> q = [device newCommandQueueWithMaxCommandBufferCount:WK_ALL + 1];
    q.label = @"winmac.wake";
    pthread_t th;
    if (!q || !wk_room || !wk_event || (wk_old = q, pthread_create(&th, NULL, wk_thread, NULL))) { fprintf(stderr, "winmac_metal: WINMAC_M4_WAKE=%d: off, it cannot be made\n", wk_ms()); return; }
    pthread_detach(th);
    fprintf(stderr, "winmac_metal: WINMAC_M4_WAKE=%d: orders open and none finished for so many ms: macOS is made to look again, and after %.0f ms, if the GPU does other work, what holds up the main queue is told in place of the old one\n", wk_ms(), WK_STUCK / 1e6);
}
