// drain-cost.h: what it costs that the processor waits for the GPU where K_DRAIN says so (WINMAC_DRAIN_BEFORE without ":cut", as on an M3 or M4). Included by metal-bridge.sh behind handoff-gate.h.
//
// The game's thread hands over all it has, waits until the GPU is through with that, and only then makes what comes next. So the GPU has nothing to do from the end of the one order until the next one of
// the main queue begins, but for what other queues run meanwhile. In the reports of the orders stands when each began and ended there. That is all this looks at: nothing here waits, and nothing is
// handed over in another way because of it. The log says it once a minute. Without such a wait nobody asks for the reports, and there is no line.
//
// It is the time the GPU stood, not what a picture would be sooner without the wait: where the processor is late with a picture anyway, some of it would be there all the same.
enum { DC_RAN = 64, DC_WAITS = 64, DC_LATER = 24 };  // a wait is counted once so many orders have been reported behind it: then all that may have run meanwhile is known, and what was before it is still in the list
#ifndef DC_MINUTE
#define DC_MINUTE 60000000000ull
#endif
#define DC_STILL 50000000ull                         // ns: longer than that is a standstill of the GPU, not the way over the processor
struct dc_order { u64 line, from, to; int queue; };  // its number in the table for the log ([winmac-hang]); its times by the GPU's clock
static struct {
    os_unfair_lock lock;
    struct dc_order ran[DC_RAN];                     // the latest that were reported
    struct { u64 line, at; } wait[DC_WAITS];         // the newest number an order had when it was over; how many had been reported by then
    u64 rans, waits, looked;                         // looked: how many of `wait` are counted
    u64 told, since, n, left, sum, most, stood;      // of this minute. since: at which picture it began. left: a standstill, or its orders are not known. stood: for how long the processor waited
} dc = { .lock = OS_UNFAIR_LOCK_INIT };
// For how many ns no order at all ran between the last one of the main queue before this wait and the first behind it. 1: that is known. The lock is held.
static int dc_nothing(u64 line, u64 *idle)
{
    const struct dc_order *before = NULL, *behind = NULL;
    for (int i = 0; i < DC_RAN; i++) {
        const struct dc_order *const o = &dc.ran[i];
        if (!o->line || o->queue) continue;
        if (o->line <= line) { if (!before || o->line > before->line) before = o; }
        else if (!behind || o->line < behind->line) behind = o;
    }
    if (!before || !behind) return 0;
    *idle = 0;
    for (u64 t = before->to; t < behind->from;) {
        u64 next = behind->from, over = t;
        for (int i = 0; i < DC_RAN; i++) {
            const struct dc_order *const o = &dc.ran[i];
            if (!o->line) continue;
            if (o->from <= t && o->to > over) over = o->to;
            if (o->from > t && o->from < next) next = o->from;
        }
        if (over == t) { *idle += next - t; over = next; }
        t = over;
    }
    return 1;
}
// An order has been reported (zt_ende()): of queue `queue`, with the number `line`; from, to: seconds by the GPU's clock.
static void dc_ran(int queue, u64 line, double from, double to, int lost)
{
    (void)lost;
    if (from <= 0 || to < from) return;
    const u64 now = now_ns(), picture = atomic_load_explicit(&tm_bild, memory_order_relaxed);
    char said[400] = "";
    os_unfair_lock_lock(&dc.lock);
    dc.ran[dc.rans++ % DC_RAN] = (struct dc_order){ line, (u64)(from * 1e9), (u64)(to * 1e9), queue };
    for (; dc.looked < dc.waits && dc.rans - dc.wait[dc.looked % DC_WAITS].at >= DC_LATER; dc.looked++) {
        u64 idle;
        if (!dc_nothing(dc.wait[dc.looked % DC_WAITS].line, &idle) || idle > DC_STILL) { dc.left++; continue; }
        dc.n++;
        dc.sum += idle;
        if (idle > dc.most) dc.most = idle;
    }
    if (now - dc.told >= DC_MINUTE) {
        const u64 pictures = picture - dc.since, all = dc.n + dc.left;
        const double each = pictures ? 1.0 / (double)pictures : 0;
        if (all)
            snprintf(said, sizeof said, "winmac_metal: WINMAC_DRAIN_BEFORE (%.0f s): %.1f times a picture the processor waited until the GPU was through, %.2f ms a picture; for that the GPU had nothing to do "
                     "for %.2f ms a picture (%.2f ms each, %.2f ms at most; %llu pictures, %llu standstills left out)\n", (now - dc.told) / 1e9, (double)all * each, dc.stood / 1e6 * each, dc.sum / 1e6 * each,
                     dc.n ? dc.sum / 1e6 / (double)dc.n : 0.0, dc.most / 1e6, (unsigned long long)pictures, (unsigned long long)dc.left);
        dc.told = now;
        dc.since = picture;
        dc.n = dc.left = dc.sum = dc.most = dc.stood = 0;
    }
    os_unfair_lock_unlock(&dc.lock);
    if (*said) fputs(said, stderr);
}
// The processor has waited for `took` ns. The next order of the main queue is not made yet: submit_lock is held.
static void dc_waited(u64 took)
{
    os_unfair_lock_lock(&dc.lock);
    if (!dc.told) {                                  // the first of the session: the order before it was not listened to
        dc.told = now_ns();
        dc.since = atomic_load_explicit(&tm_bild, memory_order_relaxed);
        atomic_store(&zt_drain, dc_ran);
        took = 0;
    } else if (dc.waits - dc.looked < DC_WAITS) {
        dc.wait[dc.waits % DC_WAITS].line = atomic_load_explicit(&zt_nr, memory_order_relaxed);
        dc.wait[dc.waits++ % DC_WAITS].at = dc.rans;
    }
    dc.stood += took;
    os_unfair_lock_unlock(&dc.lock);
}
