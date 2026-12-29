// group-check.h: garbage where memory tells a program how many groups to run does not reach the GPU as it stands there. Included by metal-bridge.sh behind group-counts.h.
//
// WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=1 and 2 let the GPU take such a number straight from the title's memory. On an M4 one of them was more than 4 billion in each direction: the order never ended,
// macOS did not stop it, for the GPU did get on with it, and the game was over. Values 0 and 3 look at every number on the GPU first, but they part some 120 passes a frame for that, and that is a
// suspect of its own on an M3 and M4 (docs/tuning.md). So the processor looks, which costs the GPU nothing, and there are two places where it can:
//
//   behind its own wait   (WINMAC_DRAIN_BEFORE without ":cut"). The GPU is through with everything before the program, so what stands there is what the program would be told. The program then gets the
//                         numbers that were looked at and does not go to memory for them again: whoever writes there in the meantime changes nothing any more. Garbage runs nothing.
//   before a submission   All other places are read in one go before the first command is made. What stands there is from earlier, and a program of this submission may still write the real number. So
//                         garbage does not mean that the real one is garbage, but if nobody writes it, or the GPU fetches it too early, that is what would run. Only such a call takes the way of value 0:
//                         behind a barrier a small program of this library copies the number, cut to what is allowed (CLAMP_SOURCE, 2^20 groups at most), and the pass is parted behind it.
//                         Everything else goes as it always has.
//                         Garbage at this time is nothing special: where the title takes other memory for a number with every picture, something else has left old data there. In two pictures on an M5 Pro
//                         that was so for a single program out of all, the one that an M3 and M4 wait ahead of. The other Macs have two or three such calls a picture. None of 9,305 numbers of 17 orders
//                         in the logs of players was garbage, but those were read once the orders had gone wrong, so they say nothing about the time before an order.
//
//                         GK_PARTS calls a picture at most take that way; the most ever counted of that program were eleven. For parting some 120 passes a picture is the suspect above, and this must
//                         never come near it. If there were more, the rest would go as it did before anybody looked, and the log says how many.
//
// So only garbage behind a wait is a find. The log has lines with [winmac-garbage] for that alone. Garbage ahead of a submission is said once for each program.
//
// If the wait ran into its limit, or a place cannot be read, nobody on the processor knows the number: that call takes the way of value 0 as well.
// What is not covered: a number that is fine before the submission and that a program in it makes garbage, where the processor does not wait.
//
// WINMAC_M4_GROUP_CHECK=0 (unset: 2, for both ways to the GPU): nobody looks, as it was. 1: only behind the wait.
#include <errno.h>
#include <fcntl.h>
#include <sys/uio.h>
enum { GK_MOST = 1024, GK_CALLS = 1 << 16, GK_LAST = 16, GK_LINES = 24, GK_NAMED = 8, GK_PARTS = 16 };        // GK_MOST: no more than writev() takes at once
#define GK_AGAIN 50000000ull                                                         // ns after which GK_PARTS begins anew without another picture, as while the title loads
_Static_assert(12 * GK_MOST <= 16384, "a pipe holds all that is read at once");
enum { GK_AS_IT_IS, GK_KNOWN, GK_NOTHING, GK_LOOK };                                 // what becomes of a call: the GPU reads the number; it is this one; nothing runs; the GPU has to look at it first
struct gk_place { const uint8_t *here; u64 program, call; uint32_t widest; int waits; };                   // waits: the processor will wait right ahead of it
static struct {                                                                      // all of it with submit_lock held
    u64 waited;                                                                      // the place in the stream right behind a wait of the processor that has ended, ~0: none
    int through, order;                                                              // whether the GPU was through then; which order it waited for (its place in m4_cb_bb), -1: not known
    u64 will_wait;                                                                   // the same while the stream is looked through beforehand
    uint32_t n;
    struct gk_place place[GK_MOST];
    uint32_t is[GK_MOST][3];
    u64 look[GK_CALLS / 64];                                                         // the calls of this submission whose number the GPU has to look at
    int any;
    struct { u64 call; int read; uint32_t g[3]; } before[GK_LAST];                   // what stood there when the submission began, for the calls behind a wait
    uint32_t befores;
    struct { const uint8_t *here; u64 program, picture; uint32_t g[3]; } last[GK_LAST];          // the numbers that were looked at last behind a wait
    u64 lasts;
    u64 parts_of, parts_at;                                                          // the picture that `parts` is of, and when it began
    int parts, parts_most;                                                           // how many of its calls the GPU looks at because of what stood there ahead of a submission; the most of this minute
    u64 since, bild, n_waited, n_ahead, ns, bad_waited, bad_ahead, late, unread, over, same;       // of this minute. same: behind a wait, but still what stood there when the submission began
    int lines;                                                                       // finds behind a wait that the log has told, GK_LINES at most, with up to nine lines each
    u64 named[GK_NAMED];                                                             // the programs of which it has told what stood there ahead of a submission
    int nameds;
} gk = { .waited = ~0ull, .will_wait = ~0ull };

static int gk_on(void)
{
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("WINMAC_M4_GROUP_CHECK");
        on = e && (e[0] == '0' || e[0] == '1') ? e[0] - '0' : 2;
        if (on != 2) fprintf(stderr, "winmac_metal: WINMAC_M4_GROUP_CHECK=%d: %s\n", on, on == 1 ? "how many groups memory tells a program to run is only looked at where the processor waits for the GPU anyway"
                                     : "nobody looks at how many groups memory tells a program to run");
    }
    return on;
}
// `n` places from number `at` on, all at once: the kernel copies them into a pipe, and from there they come back. A place that is gone makes that fail, where reading it here would end the game.
// 1: gk.is has them.
static int gk_at_once(uint32_t at, uint32_t n)
{
    static int ends[2] = { -1, -1 }, tried;
    static struct iovec v[GK_MOST];
    if (!tried) {
        tried = 1;
        if (pipe(ends)) ends[0] = ends[1] = -1;
        for (int i = 0; i < 2 && ends[i] >= 0; i++) { fcntl(ends[i], F_SETFL, O_NONBLOCK); fcntl(ends[i], F_SETFD, FD_CLOEXEC); }
    }
    if (ends[0] < 0) return 0;
    for (uint32_t i = 0; i < n; i++) v[i] = (struct iovec){ (void *)(uintptr_t)gk.place[at + i].here, 12 };
    const ssize_t all = 12 * (ssize_t)n;
    if (writev(ends[1], v, (int)n) == all && read(ends[0], gk.is[at], (size_t)all) == all) return 1;
    // A pipe can hold less than usual when the system is short of memory: then a part is in it. Nothing of that may stay, or every later number would be the one of another place.
    char rest[4096];
    ssize_t got;
    do got = read(ends[0], rest, sizeof rest); while (got > 0 || (got < 0 && errno == EINTR));
    if (got == 0 || errno != EAGAIN) ends[0] = ends[1] = -1;                          // nobody knows what is in there: from now on one by one
    return 0;
}
static inline int gk_looks(u64 call) { return gk.any && call < GK_CALLS && (gk.look[call / 64] >> call % 64 & 1); }
static void gk_let_look(u64 call)
{
    if (call >= GK_CALLS) return;
    gk.look[call / 64] |= 1ull << call % 64;
    gk.any = 1;
}
static u64 gk_picture(void) { return atomic_load_explicit(&tm_bild, memory_order_relaxed); }
// Garbage ahead of a submission: a line for each program, the first time.
static void gk_name(u64 program, const uint32_t g[3])
{
    for (int i = 0; i < gk.nameds; i++) if (gk.named[i] == program) return;
    if (gk.nameds == GK_NAMED) return;
    gk.named[gk.nameds++] = program;
    char name[24];
    gc_name(name, program);
    hf_sag("winmac_metal: WINMAC_M4_GROUP_CHECK: before a submission began (picture %llu), %u x %u x %u groups stood where memory tells program %s how many to run. That can be old data, with the real number "
           "still to come: the GPU looks at it first. This is said once for a program, and no error\n", (unsigned long long)gk_picture(), g[0], g[1], g[2], name);
}
static void gk_read(void)
{
    const u64 from = now_ns();
    gk.n_ahead += gk.n;
    // Where that fails, half as many, and so on: neither one place that is gone nor a pipe that holds less makes a thousand ways to the kernel out of one. That was 0.8 ms on an M5 Pro, and is 0.15 now.
    static uint8_t got[GK_MOST];
    for (uint32_t at = 0, n, most = gk.n; at < gk.n; at += n, most = 2 * n) {
        n = gk.n - at < most ? gk.n - at : most;
        while (n > 1 && !gk_at_once(at, n)) n /= 2;
        if (n > 1) memset(got + at, 1, n); else got[at] = (uint8_t)gc_read(gk.place[at].here, gk.is[at]);
    }
    for (uint32_t i = 0; i < gk.n; i++) {
        const struct gk_place p = gk.place[i];
        uint32_t *const g = gk.is[i];
        const int seen = got[i];
        if (p.waits) {
            if (gk.befores < GK_LAST) { gk.before[gk.befores].call = p.call; gk.before[gk.befores].read = seen; memcpy(gk.before[gk.befores++].g, g, 12); }
            continue;
        }
        if (seen && !gc_garbage(g, p.widest)) continue;
        if (seen) { gk.bad_ahead++; gk_name(p.program, g); } else gk.unread++;
        if (gk.parts == GK_PARTS) { gk.over++; continue; }
        if (++gk.parts > gk.parts_most) gk.parts_most = gk.parts;
        gk_let_look(p.call);
    }
    gk.n = 0;
    gk.ns += now_ns() - from;
}
// A submission begins: nothing is known yet.
static void gk_begin(void)
{
    gk.waited = gk.will_wait = ~0ull;
    gk.n = gk.befores = 0;
    if (gk.any) { memset(gk.look, 0, sizeof gk.look); gk.any = 0; }
    if (gk_on() < 2) return;
    const u64 picture = gk_picture(), now = now_ns();
    if (picture == gk.parts_of && now - gk.parts_at <= GK_AGAIN) return;
    gk.parts_of = picture;
    gk.parts_at = now;
    gk.parts = 0;
}
// While the stream is looked through before anything is made of it: a K_INDIRECT at `at` with the operands `o`, the one with the number `call` ...
static inline void gk_see(u64 at, const u64 *o, u64 call)
{
    if (o[0] != 2 || o[5] || o[4] != 1 || !o[1] || !gk_on()) return;
    const int waits = at == gk.will_wait;
    if (!waits && gk_on() < 2) return;
    m4_bmeta_lookup(o[1], NULL);
    const uint8_t *const here = m4_bmeta_cpu(o[1]);
    if (!here) return;                                                               // no memory of the title's: it stays as it was
    if (gk.n == GK_MOST) gk_read();
    gk.place[gk.n++] = (struct gk_place){ here + o[2], o[8], call, (uint32_t)o[7], waits };
}
// ... and its end. One line a minute.
static void gk_look(void)
{
    if (!gk_on()) return;
    if (gk.n) gk_read();
    const u64 now = now_ns();
    if (!gk.since) { gk.since = now; gk.bild = gk_picture(); }
    if (now - gk.since < 60000000000ull) return;
    const u64 pictures = gk_picture() - gk.bild;
    if (gk.n_ahead + gk.n_waited)
        fprintf(stderr, "winmac_metal: WINMAC_M4_GROUP_CHECK (%.0f s): the processor looked at %.0f numbers of groups a picture ahead of the GPU, in %.3f ms a picture, and at %llu behind a wait, %llu of them "
                "as they were when the submission began. Behind a wait %llu were garbage, which ran nothing. Ahead of the GPU %.1f a picture were, which can be old data, and %llu in all could not be read: there the GPU looked first, %d times a picture at most, "
                "and behind the %llu waits that ran into their limit. %llu more went as they stood there, for %d a picture are the limit\n",
                (now - gk.since) / 1e9, pictures ? (double)gk.n_ahead / (double)pictures : 0.0, pictures ? gk.ns / 1e6 / (double)pictures : 0.0, (unsigned long long)gk.n_waited,
                (unsigned long long)gk.same, (unsigned long long)gk.bad_waited, pictures ? (double)gk.bad_ahead / (double)pictures : 0.0, (unsigned long long)gk.unread, gk.parts_most, (unsigned long long)gk.late,
                (unsigned long long)gk.over, GK_PARTS);
    gk.since = now;
    gk.bild = gk_picture();
    gk.n_waited = gk.n_ahead = gk.ns = gk.bad_waited = gk.bad_ahead = gk.late = gk.unread = gk.over = gk.same = 0;
    gk.parts_most = 0;
}
// The processor has waited for the GPU, and `next` is the place in the stream right behind that. through: 0 if the limit came first. order: what it waited for.
static void gk_waited(u64 next, int through, int order)
{
    gk.waited = next;
    gk.through = through;
    gk.order = order;
}
// Garbage behind a wait: all that may tell where it came from. `buffer`: the handle of what it lies in.
static void gk_say(const uint8_t *here, u64 buffer, u64 offset, u64 program, u64 call, const uint32_t g[3])
{
    if (gk.lines++ >= GK_LINES) return;
    char name[24], s[2000];                                                          // the last line is the longest: GK_LAST times 105
    uint32_t w[3];
    int k = 0;
    u64 length = 0;
    const u64 there = m4_bmeta_lookup(buffer, &length);
    gc_name(name, program);
    hf_sag("[winmac-garbage] picture %llu: GARBAGE: %u x %u x %u groups for program %s, which runs nothing now. The GPU was through with all before it\n", (unsigned long long)gk_picture(), g[0], g[1], g[2], name);
    const int kept = gk_resident(buffer);
    hf_sag("[winmac-garbage]   it stands at 0x%llx for the processor and at 0x%llx for the GPU, %llu bytes into a buffer of %llu, %s\n", (unsigned long long)(uintptr_t)here, (unsigned long long)(there + offset),
           (unsigned long long)offset, (unsigned long long)length, kept > 0 ? "which the GPU is told to keep in memory" : !kept ? "which is in NO list of what the GPU keeps in memory: writes there are lost"
           : "and nobody can say now whether the GPU keeps that in memory");
    for (uint32_t i = 0; i < gk.befores; i++) if (gk.before[i].call == call)
        hf_sag("[winmac-garbage]   when the submission began, %s\n", !gk.before[i].read ? "it could not be read" : memcmp(gk.before[i].g, g, 12) ? "something else stood there, so it was written since"
               : "the same stood there, so nobody has written the number");
    if (gc_read(here, w) && memcmp(w, g, 12)) hf_sag("[winmac-garbage]   now %u x %u x %u stands there: somebody is writing right now\n", w[0], w[1], w[2]);
    for (int at = -36; at < 48; at += 12) {                                          // what lies around it. Three words at a time, for the memory may end there
        if (!at) k += snprintf(s + k, sizeof s - (size_t)k, " [");
        if (gc_read(here + at, w)) k += snprintf(s + k, sizeof s - (size_t)k, " %08x %08x %08x", w[0], w[1], w[2]);
        else k += snprintf(s + k, sizeof s - (size_t)k, " -");
        if (!at) k += snprintf(s + k, sizeof s - (size_t)k, " ]");
    }
    hf_sag("[winmac-garbage]   around it:%s\n", s);
    if (gk.order >= 0 && gk.order < OP_ORDERS) {
        const struct op_list *const l = &op_orders[gk.order][OP_COMPUTE];
        const uint32_t n = l->n < OP_MOST ? l->n : OP_MOST;
        k = 0;
        for (uint32_t i = n > 12 ? n - 12 : 0; i < n; i++) { gc_name(name, l->program[i]); k += snprintf(s + k, sizeof s - (size_t)k, " %s", name); }
        if (k) hf_sag("[winmac-garbage]   what the order ahead of it calculated last:%s\n", s);
    }
    k = 0;
    for (u64 i = gk.lasts > GK_LAST ? gk.lasts - GK_LAST : 0; i < gk.lasts; i++) {
        const uint32_t *const o = gk.last[i % GK_LAST].g;
        k += snprintf(s + k, sizeof s - (size_t)k, " %llu:0x%llx:%ux%ux%u", (unsigned long long)gk.last[i % GK_LAST].picture, (unsigned long long)(uintptr_t)gk.last[i % GK_LAST].here, o[0], o[1], o[2]);
        if (gc_read(gk.last[i % GK_LAST].here, w) && memcmp(w, o, 12)) k += snprintf(s + k, sizeof s - (size_t)k, ">%ux%ux%u", w[0], w[1], w[2]);
    }
    if (k) hf_sag("[winmac-garbage]   the numbers before it (picture:place:groups, and behind > what stands there now, if that is something else: a number that can be meant may be the one that is missing here):%s\n", s);
}
// What becomes of the K_INDIRECT at `at`, whose number the GPU would read itself. GK_KNOWN: `g` is what it is to run.
static int gk_told(u64 at, const u64 *o, u64 call, uint32_t g[3])
{
    if (at != gk.waited || !gk_on()) return GK_AS_IT_IS;
    gk.n_waited++;
    m4_bmeta_lookup(o[1], NULL);
    const uint8_t *const cpu = m4_bmeta_cpu(o[1]), *const here = cpu ? cpu + o[2] : NULL;
    if (!gk.through) { gk.late++; gk_let_look(call); return GK_LOOK; }
    if (!gc_read(here, g)) { gk.unread++; gk_let_look(call); return GK_LOOK; }
    for (uint32_t i = 0; i < gk.befores; i++) gk.same += gk.before[i].call == call && gk.before[i].read && !memcmp(gk.before[i].g, g, 12);        // if nearly all were, the processor would not see what the GPU has written
    const int garbage = gc_garbage(g, (uint32_t)o[7]);
    if (garbage) { gk.bad_waited++; gk_say(here, o[1], o[2], o[8], call, g); }
    gk.last[gk.lasts % GK_LAST].here = here;
    gk.last[gk.lasts % GK_LAST].program = o[8];
    gk.last[gk.lasts % GK_LAST].picture = gk_picture();
    memcpy(gk.last[gk.lasts++ % GK_LAST].g, g, 12);
    return garbage ? GK_NOTHING : GK_KNOWN;
}
// The numbers that such a call was given, for what is said about a lost order (group-counts.h, hang-dump.h): by then something else may stand in the title's memory, and garbage there would look like a
// proof. They stay for GK_LAST more waits, and the order is over by the next one. NULL: the GPU takes the title's.
static const uint8_t *gk_given(int told) { return told == GK_KNOWN ? (const uint8_t *)gk.last[(gk.lasts - 1) % GK_LAST].g : NULL; }
