// wake.h: the game stands still for seconds while the GPU has nothing to do. Included by metal-bridge.sh behind the list of open orders.
//
// What was seen in two sessions on one Mac and in one on another: Metal 4 and the old queue waited for each other's orders and did not come loose, so nobody gave the GPU
// anything to do. Four seconds later, when macOS gives up on a wait, all of it went on. There was no error at first, and the GPU had been idle all the time. The cause is not known.
// handoff-gate.h takes away what all of them had in common. This is the second net, and it says in the session log what it met.
//
// WINMAC_M4_WAKE=<ms> (unset: off; 40 to 2000): orders are open, and none has finished for so long. Then the events by which the queues wait for each other are told once more what
// they have reached already: no wait ends by that which is not over, but macOS has to look who waits for them. If still nothing finishes, an order that fills 16 bytes goes to a
// queue of its own, so that the GPU has something new to report, then the same through Metal 4, and then an order that waits for an event which this process signals at once.
// After three rounds of the four it is left at that until something finishes. No order of the game's is touched and no wait is taken away: what waits for a good reason
// (a picture for a covered window, a long pass) goes on waiting. It needs the list of open orders (WINMAC_M4_FLUG or WINMAC_M4_NOTBREMSE).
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
    void (^back)(void) = ^{ if (atomic_load(&wk_number) == number) atomic_store(&wk_back, now_ns()); };
    if (kind == 0) {
        // An event that is told less than it has reached stays where it is (measured, 70 million times while the GPU signalled it), so nothing is lost if it moves in between.
        id<MTLSharedEvent> const all[] = { m4_handoff_event, nq_vor, nq_nach };
        for (int i = 0; i < 3; i++) if (all[i]) all[i].signaledValue = all[i].signaledValue;
        back();
        return;
    }
    const NSRange here = NSMakeRange((NSUInteger)kind * 16, 16);
    if (kind == 2 && wk_new) {
        id<MTL4CommandAllocator> memory = [device newCommandAllocator];
        id<MTL4CommandBuffer> cb = [device newCommandBuffer];
        if (!memory || !cb) return;
        [cb beginCommandBufferWithAllocator:memory];
        id<MTL4ComputeCommandEncoder> fill = [cb computeCommandEncoder];
        [fill fillBuffer:wk_room range:here value:(uint8_t)number];
        [fill endEncoding];
        [cb endCommandBuffer];
        MTL4CommitOptions *options = [MTL4CommitOptions new];
        [options addFeedbackHandler:^(id<MTL4CommitFeedback> feedback) { (void)feedback; (void)memory; (void)cb; back(); }];
        const id<MTL4CommandBuffer> one[1] = { cb };
        [wk_new commit:one count:1 options:options];
        return;
    }
    id<MTLCommandBuffer> cb = [wk_old commandBuffer];
    if (!cb) return;
    if (kind == 3) [cb encodeWaitForEvent:wk_event value:++wk_value];
    id<MTLBlitCommandEncoder> fill = [cb blitCommandEncoder];
    [fill fillBuffer:wk_room range:here value:(uint8_t)number];
    [fill endEncoding];
    [cb addCompletedHandler:^(id<MTLCommandBuffer> done) { (void)done; back(); }];
    [cb commit];
    if (kind == 3) wk_event.signaledValue = wk_value;
}
// What one look remembers for the next.
struct wk_state { u64 last, base, finished, since, open; int sent; };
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
        s->sent = 0;
    }
    const u64 wait = (u64)wk_ms() * 1000000ull;
    if (s->sent >= WK_ALL || t < at + wait) return 0;
    u64 oldest = 0, open = 0;
    for (int i = 0; i < 128; i++) {
        const u64 from = atomic_load_explicit(&hf_tab[i].seit, memory_order_acquire);
        if (from < 2 || hf_tab[i].nr + 24 < atomic_load(&hf_hoch[hf_tab[i].schlange])) continue;       // free, or its report got lost long ago
        open++;
        if (!oldest || from < oldest) oldest = from;
    }
    if (!open) return 0;
    u64 since = at > oldest ? at : oldest;
    if (s->base > since) since = s->base;
    if (t < since + wait + wk_after[s->sent] * 1000000ull) return 0;
    s->since = since;
    s->open = open;
    return 1;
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
        if (wk_look(&s, now_ns())) @autoreleasepool { wk_wake(s.sent++ % WK_KINDS); }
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
    fprintf(stderr, "winmac_metal: WINMAC_M4_WAKE=%d: orders open and none finished for so many ms: macOS is made to look again\n", wk_ms());
}
