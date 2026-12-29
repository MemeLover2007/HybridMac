// ray-queue.h: after an error of the GPU macOS begins nothing more of the second queue, and a new one takes its place. Included by metal-bridge.sh behind new-queue.h.
//
// Seen on an M4 with 16 GB, and told by a player of an M4 Max. An order of the main queue ended with a page fault. The main queue went on, and the second one, which builds the ray tracing structures, did
// so for less than a second. Then it began nothing more: its oldest block had what it waits for and lay there for 10.5 s, while the orders of the wake-ups were back within 0.2 ms. There was no error and no
// report. The main queue waits for the end of each block, so the picture stood still until the emergency brake ended a game that had survived the error itself. The driver called the chip 100 % busy both
// times it was asked, so it may also be that the block had begun and never ended: nothing here can tell the two apart, and the remedy is the same.
//
// On wherever WINMAC_M4_NEW_QUEUE is (new-queue.h; so it needs WINMAC_M4_WEITER) and there is a second queue. It relies on WINMAC_M4_HANDOFF_GATE=2, as every start has it.
//
// When (nx_look, by the watcher, every 250 ms). All of this has to hold for NX_AFTER without a break: the GPU has reported an error in this session; the oldest open block is with the GPU, not held back
// here; the main queue has signalled what it waits for; the value behind it has not come; the main queue does no order (hg_works); and the chip does not stand (wk_stands: our own small orders come back).
// Any of them missing, and the time begins anew. NX_AFTER is 1.5 s. In 29 logs of players the longest block took 0.62 s, and the chip stood then, which does not count here; all others were done 0.02 s
// after the main queue had come to them, or sooner. It is over well before anything else happens: the gate hands a wait over without its value after 3 s (HG_LONG), macOS gives up on orders of the
// old queue after 5 s, the brake ends the game after 6. With the 250 ms of two looks it is 2 s at most.
//
// What happens (nx_thread, on a thread of its own: the watcher is the brake too and must not wait for macOS, and the game's thread may have nothing more to hand over, for it waits for the picture):
//   1. From now on the old queue gets nothing. A block that it has already is LOST. One that is still in the gate's row, or comes there, is DROPPED: no queue ever gets it (nx_instead). Its commands were
//      made before anybody knew, they update and copy structures of the lost ones, and those were never built.
//   2. Nothing that was not built is used. A ray that meets such a structure can hang the chip. So before anybody hears that a block is over, each top level it was to build is built with no instances, on
//      the new queue (nx_empty). A ray begins at a top level, so it never comes to the bottom ones. For all that is made from then on hf_ohne_strahlen does the same, as after a block that came back with
//      an error: rays hit nothing until the game is started again. That first order also shows whether the new queue works. If it does not, all stays as it was, and the brake ends the game as before.
//   3. The block counts as over (nx_over): winmac.exe hears that its submission was lost, and its memory and the game's fences are free once the rest of the submission is done.
//   4. Only then is the value behind it told, block after block in their order. If the main queue is to signal a value in between (nh_mine_nach), that one is waited for. The values of the dropped blocks
//      are told by the gate's thread, when their turn in the row comes. So the main queue goes on in the order in which it would have.
//   5. The next submission begins on the new queue, with a fence of its own (nx_swap): a fence holds only within one queue.
// If the new queue stops too, everything is built on the main queue from then on (nb_phase, as with WINMAC_M4_RT_QUEUE2=0). That costs about 0.9 ms a picture and needs no second queue.
//
// The old queue may wake up late and do the lost blocks after all. Never seen, and nothing in Metal can take back what a queue has got. As a rule it is one block: the gate hands a block over only when the
// main queue is that far, and the main queue waits for the end of the last one. What each of them touches stays its own for as long as it has not reported:
//   its commands       nobody resets their allocator: that is done with its report (m4_return_pair).
//   what it builds     its handler holds every structure that it writes or copies from (NX_KEEP), so that memory is never given to another one.
//   its scratch        leaves the ring (nx_ring): no other build writes there.
//   its signal         an event never goes back (measured, wake.h), and the value has been told.
//   its report         it was taken from the list, so nothing is counted twice (nq_kommt), and the log says that it came (nx_back).
// Its bottom levels are of no use to anybody, for no top level that is built from then on names them. What it reads of the game's may be gone: a page fault at worst, one more error for the guard.
// What is left: it writes where it was to write. A top level of a lost block is a full one again then, until the game builds it the next time, empty, as a rule with the next picture. If a ray meets it, it
// names structures that were never built or are gone. And the copies in the block (what a top level is made of, sizes for the game) go into buffers that may be in other use by then. All that needs a queue that
// comes back after more than 1.5 s, and ends at worst as it would have ended without all this.
// With 64 blocks open the next one would go to the main queue (nq_platz), behind all those that never ran, and name structures that were never built. So after an error it waits for a place (nx_place). That is
// not far off: on that M4 32 were open when the queue stopped, and half a minute before a picture had had 31 of them (on average over ten seconds).
// Not covered: orders of the main queue that were made before the new queue was there, and held back, are done as they are. Two kinds of them can use what was never built: a block that the main queue gets because
// the trial (ray-start.h) has just gone over to a way with "cut", and a refit of a structure without a copy of its positions that a lost or dropped block was to copy.
//
// WINMAC_M4_NEW_QUEUE_RAYS_TEST=<submission>[:<ms>]: from this submission on the second queue does nothing of what it gets, as if macOS began nothing more of it. After so many ms it does all of it after all.
// So all of this can be seen in the game without an error of the GPU. Less than NX_AFTER plays a slow queue: nothing may happen then.
#ifndef NX_AFTER
#define NX_AFTER 1500000000ull                       // ns
#endif
#define NX_PATIENCE 500000000ull                     // ns: for an order that empties top levels
enum { NX_WELL, NX_STOPS, NX_READY, NX_NEVER };      // the second queue works; nx_thread is at it; a new one is there for the next submission; it is left as it is
static _Atomic int nx_state;
static int nx_made;                                  // how many there were. Written by nx_thread, read by the next submission behind NX_READY

@interface WinMacTop : NSObject                      // a top level that a block builds, and with what (rt_top_m4)
@property id top, instances;
@property u64 at, most, usage, room;
@end
@implementation WinMacTop
@end

// What the open blocks have in them, by their place in nq_b. needs: the value of nq_vor that it waits for. order: the command buffer, only to be compared. given: the queue has got it. marks: its place in
// m4_prof_slots.
static struct { u64 value, needs; const void *order; int given, marks; id scratch; NSArray<WinMacTop *> *tops; } nx_b[64];
static NSMutableArray *nx_kept;                      // the queues that were given up, and the scratch of what they still had
static _Atomic(const void *) nx_gone;                // the queue that gets nothing more
static u64 nx_lost[64], nx_lost_n, nx_lost_ns;       // the values of the blocks that it had, and since when they count as over
static os_unfair_lock nx_lock = OS_UNFAIR_LOCK_INIT; // for all of these; nq_lock may be taken inside it
static NSMutableArray<WinMacTop *> *nx_now;          // the top levels of the block that is being made. submit_lock held
static id<MTL4CommandQueue> nx_next API_AVAILABLE(macos(26.0));       // the new one. It empties the top levels of the dropped blocks as well
static id<MTLFence> nx_fence;
static id<MTLResidencySet> nx_room;                  // what nx_empty needs: scratch, and zeros for the number of instances
static id<MTLBuffer> nx_scratch, nx_zeros;
static _Atomic int nx_broken;                        // the new one did not empty the top levels of a dropped block: nothing more is told, the rest is the brake's

// While a block is encoded: it builds this top level. submit_lock held.
static void nx_top(id top, id instances, u64 at, u64 most, u64 usage, u64 room)
{
    if (!hg_instead) return;
    WinMacTop *const t = [WinMacTop new];
    t.top = top; t.instances = instances; t.at = at; t.most = most; t.usage = usage; t.room = room;
    if (!nx_now) nx_now = [NSMutableArray new];
    [nx_now addObject:t];
}
// A place in nq_b for the block that has just been encoded. -1: all of them are taken, so the main queue does it. Not after an error of the GPU: should the second queue have stopped, the main queue would come to
// that block behind all those that never ran, and it names what they should have built. So it waits here until one of them is over: for some ms if the queue works, and else until nx_thread has told the first
// one. Not if the main queue is closed: then no block can end (nh_look). submit_lock is held; nobody who ends a block needs it.
static int nx_place(u64 submission, u64 value)
{
    static int vain;                                 // a wait was for nothing: nobody waits again until there has been a place
    const u64 from = now_ns();
    int place;
    while ((place = nq_platz(submission, value)) < 0 && !vain && hg_instead && atomic_load(&hf_fehler_n) && !hg_refused()) {
        if (now_ns() - from < 2 * NX_AFTER) usleep(200);
        else vain = 1;
    }
    if (place >= 0) vain = 0;
    return place;
}
// That block gets this place and signals `value`. place -1: the main queue does it. submit_lock held, before it is handed over.
static void nx_block(int place, u64 value, id order, id scratch, int marks)
{
    NSArray *const tops = nx_now;
    nx_now = nil;
    if (!hg_instead || place < 0) return;
    __strong id old[128];                            // released behind the lock
    int n = 0;
    os_unfair_lock_lock(&nx_lock);
    os_unfair_lock_lock(&nq_lock);
    for (int i = 0; i < 64; i++) {
        if (!nx_b[i].value || (i != place && nq_b[i].offen && nq_b[i].wert == nx_b[i].value)) continue;
        old[n++] = nx_b[i].tops; old[n++] = nx_b[i].scratch;
        nx_b[i].value = 0; nx_b[i].order = NULL; nx_b[i].tops = nil; nx_b[i].scratch = nil;
    }
    os_unfair_lock_unlock(&nq_lock);
    nx_b[place].value = value; nx_b[place].needs = nq_vor_n; nx_b[place].order = (__bridge const void *)order; nx_b[place].given = 0; nx_b[place].marks = marks;
    nx_b[place].scratch = scratch; nx_b[place].tops = tops;
    os_unfair_lock_unlock(&nx_lock);
}
// The scratch of the lost blocks leaves the ring; it is not taken from the GPU, for they may run yet. submit_lock held, before a submission looks for its own.
static void nx_ring(__strong id<MTLBuffer> *buf, int n)
{
    if (!atomic_load(&nx_gone)) return;
    os_unfair_lock_lock(&nx_lock);
    for (int i = 0; i < n; i++) if (buf[i] && [nx_kept indexOfObjectIdenticalTo:buf[i]] != NSNotFound) buf[i] = nil;
    os_unfair_lock_unlock(&nx_lock);
}
// Builds these top levels with no instances, on the new queue, and waits for it. Also with none of them: then it shows that the queue works. One thread at a time: nx_thread, and from NX_READY on the
// gate's, which waits for that.
static int nx_empty(NSArray<WinMacTop *> *tops) API_AVAILABLE(macos(26.0))
{
    u64 room = 1 << 20;
    for (WinMacTop *t in tops) if (t.room > room) room = t.room;
    if (nx_scratch.length < room) {
        nx_scratch = [device newBufferWithLength:room options:MTLResourceStorageModePrivate | MTLResourceHazardTrackingModeUntracked];
        if (!nx_scratch) return 0;
        [nx_room addAllocation:nx_scratch];
        [nx_room commit];
        [nx_room requestResidency];
    }
    id<MTL4CommandAllocator> memory = [device newCommandAllocator];
    id<MTL4CommandBuffer> cb = [device newCommandBuffer];
    if (!memory || !cb) return 0;
    [cb beginCommandBufferWithAllocator:memory];
    id<MTL4ComputeCommandEncoder> work = [cb computeCommandEncoder];
    [work fillBuffer:nx_scratch range:NSMakeRange(0, 256) value:0];
    MTLStages before = MTLStageBlit;
    for (WinMacTop *t in tops) {                     // one after the other: they share the scratch
        [work barrierAfterEncoderStages:before beforeEncoderStages:MTLStageAccelerationStructure visibilityOptions:MTL4VisibilityOptionDevice];
        MTL4AccelerationStructureDescriptor *const none = rt_top_m4((u64)(uintptr_t)(__bridge void *)t.instances, t.at, (u64)(uintptr_t)(__bridge void *)nx_zeros, 0, t.most, t.usage, 0, 0);
        [work buildAccelerationStructure:t.top descriptor:none scratchBuffer:MTL4BufferRangeMake(nx_scratch.gpuAddress, t.room)];
        before = MTLStageAccelerationStructure;
    }
    [work endEncoding];
    [cb endCommandBuffer];
    __block _Atomic int well = 0;
    dispatch_semaphore_t over = dispatch_semaphore_create(0);
    MTL4CommitOptions *options = [MTL4CommitOptions new];
    [options addFeedbackHandler:^(id<MTL4CommitFeedback> feedback) {
        (void)memory; (void)cb; (void)tops;          // for as long as the GPU may be at it
        atomic_store(&well, !feedback.error);
        dispatch_semaphore_signal(over);
    }];
    const id<MTL4CommandBuffer> one[1] = { cb };
    [nx_next commit:one count:1 options:options];
    return !dispatch_semaphore_wait(over, dispatch_time(DISPATCH_TIME_NOW, NX_PATIENCE)) && atomic_load(&well);
}
// A block counts as over although it did not run. given: the queue has it, so its report may still come and its place in hf_tab stays taken (as in nq_nachsehen). 0: it has reported meanwhile.
static int nx_over(int place, u64 value, int given, int marks) API_AVAILABLE(macos(26.0))
{
    static _Atomic u64 told;
    u64 submission = 0, done = 0;
    int line = -1;
    os_unfair_lock_lock(&nq_lock);
    if (nq_b[place].offen == 1 && nq_b[place].wert == value) submission = nq_b[place].serie;
    os_unfair_lock_unlock(&nq_lock);
    if (!submission) return 0;
    if (erh_on() && atomic_exchange(&told, submission) != submission) erh_failed(submission, 0);       // before the submission counts as finished; its blocks come one after the other: once for all of them
    os_unfair_lock_lock(&nq_lock);
    const int open = nq_b[place].offen == 1 && nq_b[place].wert == value;
    if (open) {
        nq_b[place].offen = 0;
        line = nq_b[place].platz;
        // The GPU had it until now. Without this the gate would think that there had been nothing to do ever since the queue stopped (hg_idle), and hand over waits without their values.
        if (given) atomic_store(&hf_fertig_ns, now_ns());
        if (given && line >= 0) atomic_store(&hf_tab[line].weg, nq_b[place].nr);
        done = nq_fertig();
    }
    os_unfair_lock_unlock(&nq_lock);
    if (!open) return 0;
    if (!given) {
        hf_ende(line, 0);
        m4_prof_finish(marks, submission, 1, -1, 0, 0, 2);
    }
    m4_cb_inflight_dec();
    m4_note_completed_serial(done);
    return 1;
}
// The report of a block that counted as over is here. Only those of a queue that was given up are said.
static void nx_back(u64 value, u64 submission, int error)
{
    static _Atomic int said;
    u64 since = 0;
    os_unfair_lock_lock(&nx_lock);
    for (u64 i = 0; i < nx_lost_n; i++) if (nx_lost[i] == value) since = nx_lost_ns;
    os_unfair_lock_unlock(&nx_lock);
    if (since && atomic_fetch_add(&said, 1) < 16)
        fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE: the second queue that was given up has come back: its block of submission %llu is reported %.1f s after that, %s. Nobody uses what it built\n",
                (unsigned long long)submission, (now_ns() - since) / 1e9, error ? "with an error" : "without an error");
}

// The test's queue: what it gets is kept here.
static struct { u64 from, ms; const void *queue; int asked, plays; } nx_test;     // under nx_lock, but for `asked`
static NSMutableArray<dispatch_block_t> *nx_heard;
static void nx_play(void)                            // submit_lock held
{
    if (nx_test.asked++) return;
    char *end = NULL;
    const char *e = getenv("WINMAC_M4_NEW_QUEUE_RAYS_TEST");
    nx_test.from = e ? strtoull(e, &end, 10) : 0;
    nx_test.ms = end && *end == ':' ? strtoull(end + 1, NULL, 10) : 0;
}
// nx_lock is held. 1: this step is kept.
static int nx_deaf(const struct hg_step *s, int place) API_AVAILABLE(macos(26.0))
{
    if (nx_test.from && !nx_test.plays && s->kind == HG_HAND && place >= 0 && nq_b[place].serie >= nx_test.from) {
        nx_test.plays = 1;
        nx_test.queue = (__bridge const void *)s->queue;
        nx_heard = [NSMutableArray new];
        fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE_RAYS_TEST: from submission %llu on the second queue behaves as if macOS began nothing more of it\n", (unsigned long long)nq_b[place].serie);
        if (nx_test.ms) dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)nx_test.ms * 1000000), dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{ WM_X86_ORDER
            os_unfair_lock_lock(&nx_lock);           // held to the end: what comes meanwhile comes behind these
            fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE_RAYS_TEST: after %llu ms the second queue does what it got, %d steps\n", (unsigned long long)nx_test.ms, (int)nx_heard.count);
            for (dispatch_block_t step in nx_heard) step();
            nx_heard = nil;
            nx_test.queue = NULL;
            os_unfair_lock_unlock(&nx_lock);
        });
    }
    if (!nx_test.queue || nx_test.queue != (__bridge const void *)s->queue || (s->kind != HG_HAND && s->kind != HG_TELL)) return 0;
    const id<MTL4CommandQueue> queue = s->queue;
    const id<MTL4CommandBuffer> order = s->what;
    const id<MTLSharedEvent> event = s->event;
    const id options = s->options;
    const u64 value = s->value;
    if (s->kind == HG_HAND) [nx_heard addObject:^{ const id<MTL4CommandBuffer> one[1] = { order }; [queue commit:one count:1 options:options]; }];
    else [nx_heard addObject:^{ [queue signalEvent:event value:value]; }];
    return 1;
}
// Every step of the second queue comes through here, in its order, right before the queue would get it (hg_do). 1: it does not.
static int nx_instead(const struct hg_step *s) API_AVAILABLE(macos(26.0))
{
    if (s->queue != (id)nq_queue && (__bridge const void *)s->queue != atomic_load(&nx_gone)) return 0;
    int place = -1;
    for (;;) {
        os_unfair_lock_lock(&nx_lock);
        const int gone = atomic_load(&nx_gone) == (__bridge const void *)s->queue;
        place = -1;
        // Of two the newer one: a command buffer may be in use again while the report of the block that had it before is not all done (m4_return_pair comes before nq_melde).
        if (s->kind == HG_HAND) for (int i = 0; i < 64; i++)
            if (nx_b[i].value && nx_b[i].order == (__bridge const void *)s->what && (place < 0 || nx_b[i].value > nx_b[place].value)) place = i;
        int kept = 0;
        if (!gone) {
            if (place >= 0) nx_b[place].given = 1;   // before it is: one that is given just as the queue is given up is a lost one, for the queue may run it at any time
            kept = nx_deaf(s, place);
        }
        os_unfair_lock_unlock(&nx_lock);
        if (!gone) return kept;
        if (atomic_load(&nx_state) != NX_STOPS) break;
        usleep(200);                                 // the lost ones come first. nx_thread takes none of the bridge's locks that whoever comes here may hold
    }
    switch (s->kind) {
        case HG_WAIT: hg_reached(s->event, s->value, HG_LONG); break;       // the row has waited for it. This is for one that does not (WINMAC_M4_HANDOFF_GATE)
        case HG_HAND: {
            if (place < 0 || atomic_load(&nx_broken)) break;
            os_unfair_lock_lock(&nx_lock);
            const u64 value = nx_b[place].value;
            const int marks = nx_b[place].marks;
            NSArray *const tops = nx_b[place].tops;
            const id scratch = nx_b[place].scratch;  // released behind the lock
            nx_b[place].value = 0; nx_b[place].order = NULL; nx_b[place].tops = nil; nx_b[place].scratch = nil;
            os_unfair_lock_unlock(&nx_lock);
            if (tops.count && !nx_empty(tops)) {
                atomic_store(&nx_broken, 1);
                fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE: the new second queue does not work either: the top levels of a block that never ran could not be emptied, so its end is not told\n");
                break;
            }
            nx_over(place, value, 0, marks);
            (void)scratch;
            break;
        }
        case HG_TELL:
            if (atomic_load(&nx_broken)) break;
            nq_sagt(s->value);
            hg_send(s->event, s->value);
            break;
    }
    return 1;
}

static void *nx_thread(void *arg) API_AVAILABLE(macos(26.0))
{ WM_X86_ORDER
    const u64 submission = (u64)(uintptr_t)arg, from = now_ns();
    pthread_setname_np("winmac-rays");
    @autoreleasepool {
        id<MTL4CommandQueue> q = m4_new_queue_with_qos("winmac.m4.rays");
        id<MTLFence> fence = [device newFence];
        if (!nx_zeros) nx_zeros = [device newBufferWithLength:256 options:MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked];
        if (!nx_room && nx_zeros) {
            MTLResidencySetDescriptor *d = [MTLResidencySetDescriptor new];
            d.label = @"winmac.rays";
            nx_room = [device newResidencySetWithDescriptor:d error:nil];
            [nx_room addAllocation:nx_zeros];
            [nx_room commit];
            [nx_room requestResidency];
        }
        if (!q || !fence || !nx_room) {
            atomic_store(&nx_state, NX_NEVER);
            fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE: macOS begins nothing more of the second queue, and there is no new one to be had\n");
            return NULL;
        }
        if (!detach_on()) {
            [q addResidencySet:residency];
            if (m4_nursery_set) [q addResidencySet:m4_nursery_set];
        }
        if (hw_fest) [q addResidencySet:hw_fest];
        [q addResidencySet:nx_room];
        nx_next = q;
        nx_fence = fence;

        // From here on the old one gets nothing more. What it has by now is lost.
        struct { int place, marks; u64 value; } lost[64];
        int n = 0;
        NSMutableArray<WinMacTop *> *const tops = [NSMutableArray new];
        os_unfair_lock_lock(&nx_lock);
        if (!nx_kept) nx_kept = [NSMutableArray new];
        [nx_kept addObject:nq_queue];
        atomic_store(&nx_gone, (__bridge const void *)nq_queue);
        os_unfair_lock_lock(&nq_lock);
        for (int i = 0; i < 64; i++) {
            if (!nx_b[i].value || !nx_b[i].given || nq_b[i].offen != 1 || nq_b[i].wert != nx_b[i].value) continue;
            int at = n++;
            for (; at && lost[at - 1].value > nx_b[i].value; at--) lost[at] = lost[at - 1];
            lost[at] = (typeof(*lost)){ i, nx_b[i].marks, nx_b[i].value };
            [tops addObjectsFromArray:nx_b[i].tops ?: @[]];
            if (nx_b[i].scratch) [nx_kept addObject:nx_b[i].scratch];
        }
        os_unfair_lock_unlock(&nq_lock);
        os_unfair_lock_unlock(&nx_lock);

        if (!nx_empty(tops)) {
            os_unfair_lock_lock(&nx_lock);
            atomic_store(&nx_gone, NULL);            // the old one gets everything again
            os_unfair_lock_unlock(&nx_lock);
            atomic_store(&nx_state, NX_NEVER);
            fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE: macOS begins nothing more of the second queue, and a new one does not work either\n");
            return NULL;
        }
        if (!atomic_exchange(&hf_ohne_strahlen, 1))
            fprintf(stderr, "winmac_metal: WEITER: rays hit nothing from now on, until the game is started again: the second queue stopped with %d of its blocks of ray tracing structures, and those behind them "
                            "are left out\n", n);
        os_unfair_lock_lock(&nx_lock);
        for (int i = 0; i < n; i++) nx_lost[i] = lost[i].value;
        nx_lost_n = (u64)n;
        nx_lost_ns = now_ns();
        os_unfair_lock_unlock(&nx_lock);
        int told = 0;
        const u64 until = now_ns() + NH_WAIT;
        for (int i = 0; i < n; i++) {
            nx_over(lost[i].place, lost[i].value, 1, lost[i].marks);
            for (u64 v = nq_nach.signaledValue + 1; v < lost[i].value; v++) {                     // the main queue's own, in between: they come soon after the one before
                const u64 t = now_ns();
                if (nh_mine_nach[v & 255]) hg_reached(nq_nach, v, until > t ? until - t : 0);
            }
            if (nq_nach.signaledValue < lost[i].value) told++;
            nq_sagt(lost[i].value);
        }
        nx_made++;
        fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE: macOS begins nothing more of the second queue: a block of submission %llu might have begun %.1f s ago and did not. A new one is there (number %d of this "
                        "session, made in %.1f ms, and it works). The old one had %d blocks: they are lost, %d top levels of theirs are empty now, and %d events were told in its place\n",
                (unsigned long long)submission, NX_AFTER / 1e9, nx_made, (now_ns() - from) / 1e6, n, (int)tops.count, told);
        atomic_store(&nx_state, NX_READY);
    }
    return NULL;
}
// By the watcher, at the time `t`. It must not wait for anything here.
static void nx_look(u64 t)
{
    static u64 value, since, last;
    const u64 before = last;
    last = t;
    if (!hg_instead || atomic_load(&nx_state) != NX_WELL) { value = 0; return; }
    if (!atomic_load(&hf_fehler_n) && !nx_test.plays) return;
    u64 first = 0, submission = 0, needs = 0;
    int given = 0;                                   // not from hf_tab: with 128 orders open those that follow have no place there. On that M4 82 were
    os_unfair_lock_lock(&nx_lock);
    os_unfair_lock_lock(&nq_lock);
    for (int i = 0; i < 64; i++) {
        if (nq_b[i].offen != 1 || (first && nq_b[i].wert >= first)) continue;
        first = nq_b[i].wert;
        submission = nq_b[i].serie;
        given = nx_b[i].value == first && nx_b[i].given;
        needs = nx_b[i].needs;
    }
    os_unfair_lock_unlock(&nq_lock);
    os_unfair_lock_unlock(&nx_lock);
    const int may = given && nq_vor.signaledValue >= needs && nq_nach.signaledValue < first;
    if (!may || hg_works(t) || wk_stands(t) || t > before + 1000000000ull) { value = 0; return; }      // the last: the process or the Mac stood still
    if (value != first) { value = first; since = t; return; }
    if (t < since + NX_AFTER) return;
    value = 0;
    if (@available(macOS 26.0, *)) {
        pthread_t th;
        atomic_store(&nx_state, NX_STOPS);
        if (pthread_create(&th, NULL, nx_thread, (void *)(uintptr_t)submission)) atomic_store(&nx_state, NX_NEVER);
        else pthread_detach(th);
    }
}
// At the start of a submission, before anything of it is encoded. submit_lock held.
static void nx_swap(u64 submission) API_AVAILABLE(macos(26.0))
{
    nx_now = nil;                                    // of one that was thrown away
    if (!hg_instead) {
        if (!nq_da || !nh_times()) return;
        nx_play();
        hg_instead = nx_instead;
    }
    if (atomic_load(&nx_state) != NX_READY) return;
    nq_queue = nx_next;                              // the old one stays in nx_kept, and what is still in the gate's row for it is dropped there
    nq_fence = nx_fence;
    const int again = nx_made > 1;
    if (again) nb_phase &= ~4u;
    atomic_store(&nx_state, again ? NX_NEVER : NX_WELL);
    fprintf(stderr, "winmac_metal: WINMAC_M4_NEW_QUEUE: from submission %llu on ray tracing structures are built on %s\n", (unsigned long long)submission,
            again ? "the main queue, for the second one stopped twice" : "the new second queue");
}
