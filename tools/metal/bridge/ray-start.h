// ray-start.h: what a program that traces rays starts behind, and several ways to start it in turns within one run. Included by metal-bridge.sh.
//
// On an M4 Pro every hang that the time marks could place began at a program that traces rays, and how often it hung went with where an encoder begins (22 starts of one player): 1.25 hangs in 1,000 frames with
// the encoder parted ahead of many of these programs, 0.09 without that, 0.96 with an encoder for every program. An encoder begins with a fence and a barrier with MTL4VisibilityOptionResourceAlias. That
// option has the chip write its caches back to memory, and a barrier orders work, not other barriers (MTL4CommandEncoder.h). Whether it is the option, or that rays are the first work of an encoder, is not known:
// 2, 3 and "nooption" below tell the two apart. On an M5 nothing of the kind was ever seen.
//
// WINMAC_M4_RAY_START, where the last barrier ahead of such a program has the option:
//   0  nothing more, as it always was
//   1  a program of the bridge's own goes ahead, one thread that writes one word, and behind it an ordinary barrier: the barrier with the option is over before rays are traced
//   2  the same with the option on the second barrier too: the program is no longer the first of its encoder, but still right behind the option. For telling the two apart
//   3  the small program, then a new encoder, whose barrier goes without the option: the program is the first of its encoder, but not behind the option
//   4  as 1, but the small program takes some 40 us (4,096 steps of one thread, one behind the other): time for whatever may still be going on behind the barrier
//   5  as 1, and also where the program would be the first of its encoder behind a barrier without the option: rays are never the first work of an encoder
// No barrier is ever left out, there is only more waiting.
//
// WINMAC_M4_TRIAL=SECONDS:WAY,WAY,... for a chip that loses orders: the ways take turns of so many seconds within one run, and the log counts for each how often the GPU lost an order. So all of them see the
// same place, the same picture and the same state of the Mac. A way is one word, or several with "+" between them:
//   asis         as the other switches have it
//   start0 to 5  WINMAC_M4_RAY_START for this turn
//   option       every barrier has the option, as with WINMAC_M4_VIS_ALIAS=1. For a run with 3, where hardly any has it
//   nooption     every barrier stays where it is, but none has the option. Memory with two addresses may then show old bytes, so pictures can be wrong
//   onequeue     ray tracing structures are built on the main queue, in an encoder of their own
//   cut          the same, but in an order of their own, as on the second queue: it begins when all before it is done, and what comes behind it waits for its end. An order that is lost with the rays in it
//                takes no structures with it then. Needs WINMAC_M4_RT_QUEUE2, without which there are no such cuts
//   oneencoder   the same, and everything behind them waits for them
//   nochain      every call of the title's gets its builds in a block of its own, with its barriers between them (WINMAC_M4_RT_KETTE and WINMAC_M4_RT_TOPS off)
//   rebuild      a structure that would be refitted is built anew in its place, if it has the room. Costs time
//   strict       every compute encoder behind a build waits for it, whatever it does, as with WINMAC_M4_RT_NEBEN=2. Implies nochain, but for the top levels
//   nobatch      every copy and every decoding of positions is a program of its own (WINMAC_M4_RT_BATCH_MEGA and WINMAC_M4_RT_BATCH_V2 off)
//   nolazy       a barrier of the title's goes to the GPU where the title has it, not only when something comes behind it (WINMAC_M4_LAZY_BARRIER off)
//   turns        an order goes to the main queue when the one before it is done, noturns: at once (WINMAC_M4_TURNS, handoff-gate.h)
//   calm         all of them that only add waiting to how structures are built: onequeue+cut+strict+nochain+nobatch+nolazy+rebuild
// But for "nooption", "noturns" and a "start" below that of WINMAC_M4_RAY_START none of them takes away a wait that anything needs. What an earlier way has built stays, and the next one goes on with it.
// Their order is another one in every round, so that what a loss leaves behind does not always meet the same way. The first way stays in to the end. Another one is out once it has lost three orders
// (WINMAC_M4_TRIAL_OUT, 0: never). Time counts only while rays are traced, and not in the two seconds behind a loss.
enum { RS_BITS = 7, RS_MOST = 5, TR_NO_OPTION = 8, TR_ONE_QUEUE = 16, TR_ONE_ENCODER = 32, TR_START = 64, TR_NO_CHAIN = 128, TR_REBUILD = 256, TR_OPTION = 512, TR_CUT = 1024, TR_STRICT = 2048,
       TR_NO_BATCH = 4096, TR_NO_LAZY = 8192, TR_TURNS = 16384, TR_NO_TURNS = 32768, TR_WAYS = 12 };

static int rs_set(void)
{
    static int set = -1;
    if (set < 0) {
        const char *e = getenv("WINMAC_M4_RAY_START");
        const int n = e ? atoi(e) : 0;
        set = n < 0 || n > RS_MOST ? 0 : n;
        if (set) fprintf(stderr, "winmac_metal: WINMAC_M4_RAY_START=%d: a program that traces rays does not start right behind a barrier with ResourceAlias%s\n", set, set == 5 ? ", nor as the first work of an encoder" : "");
    }
    return set;
}

static void hf_sag(const char *form, ...) __attribute__((format(printf, 1, 2)));
static void hg_turns_set(int on);                   // handoff-gate.h
// ---- the ways in turns. Everything here under submit_lock, but for what is atomic ----
static struct tr_way {
    char name[48];
    unsigned bits;
    u64 ns, rays, behind, first;                    // time that counts; programs that trace rays; those right behind the option; those that were the first of their encoder
    _Atomic int lost;
} tr_ways[TR_WAYS];
static int tr_n, tr_at, tr_order[TR_WAYS], tr_pos;  // how many; the one whose turn it is; the order of this round, and how far it is
static uint32_t tr_dice;                            // what the order of the next round comes from
static int tr_rebuild;                              // the submission that is being made goes that way
static u64 tr_built, tr_kept;                       // refits it built anew, and those it could not
static u64 tr_beat, tr_turn, tr_seen, tr_rays_at;   // the length of a turn; what this one has had; when a submission was last made, and when one traced rays
static _Atomic u64 tr_quiet;                        // nothing counts until then
static struct { _Atomic u64 submission, into; _Atomic int way; } tr_of[1024];      // into: how much of its turn was over
static _Atomic int tr_told;                         // the table is due

static int tr_out(void)
{
    static int n = -1;
    if (n < 0) { const char *e = getenv("WINMAC_M4_TRIAL_OUT"); n = e && e[0] ? atoi(e) : 3; if (n < 0) n = 0; }
    return n;
}
static int tr_asked(void) { static int on = -1; if (on < 0) { const char *e = getenv("WINMAC_M4_TRIAL"); on = e && e[0]; } return on; }
static int rs_watch(void) { return rs_set() || tr_asked(); }

static void tr_read(void)
{
    static int done;
    if (done || !tr_asked()) return;
    done = 1;
    static const struct { const char *name; unsigned bits; } words[] = {
        { "asis", 0 }, { "start0", TR_START }, { "start1", TR_START | 1 }, { "start2", TR_START | 2 }, { "start3", TR_START | 3 }, { "start4", TR_START | 4 },
        { "start5", TR_START | 5 }, { "option", TR_OPTION }, { "nooption", TR_NO_OPTION }, { "onequeue", TR_ONE_QUEUE }, { "oneencoder", TR_ONE_QUEUE | TR_ONE_ENCODER },
        { "cut", TR_ONE_QUEUE | TR_CUT }, { "nochain", TR_NO_CHAIN }, { "rebuild", TR_REBUILD }, { "strict", TR_STRICT }, { "nobatch", TR_NO_BATCH }, { "nolazy", TR_NO_LAZY },
        { "turns", TR_TURNS }, { "noturns", TR_NO_TURNS }, { "calm", TR_ONE_QUEUE | TR_CUT | TR_STRICT | TR_NO_CHAIN | TR_NO_BATCH | TR_NO_LAZY | TR_REBUILD },
    };
    char text[512];
    snprintf(text, sizeof text, "%s", getenv("WINMAC_M4_TRIAL"));
    char *list = strchr(text, ':'), *next = NULL;
    const double seconds = atof(text);
    int bad = !list || !(seconds >= 1 && seconds <= 3600);
    unsigned all = 0;
    for (char *one = bad ? NULL : strtok_r(list + 1, ",", &next); one && !bad; one = strtok_r(NULL, ",", &next)) {
        if (tr_n == TR_WAYS) { bad = 1; break; }
        struct tr_way *const way = &tr_ways[tr_n++];
        snprintf(way->name, sizeof way->name, "%s", one);
        char *more = NULL;
        for (char *word = strtok_r(one, "+", &more); word && !bad; word = strtok_r(NULL, "+", &more)) {
            int known = 0;
            for (size_t i = 0; i < sizeof words / sizeof *words; i++) if (!strcmp(word, words[i].name)) { way->bits |= words[i].bits; known = 1; }
            if (!known) bad = 1;
        }
        if (way->bits & TR_TURNS && way->bits & TR_NO_TURNS) bad = 1;
        all |= way->bits;
    }
    if (bad || !tr_n) {
        tr_n = 0;
        hf_sag("[winmac-trial] WINMAC_M4_TRIAL=%s cannot be read, so there is no trial (ray-start.h)\n", getenv("WINMAC_M4_TRIAL"));
        return;
    }
    tr_beat = (u64)(seconds * 1e9);
    for (int i = 0; i < tr_n; i++) tr_order[i] = i;
    tr_dice = (uint32_t)(now_ns() >> 10);
    hf_sag("[winmac-trial] %d ways in turns of %g s, the first one is %s. The order of the rounds behind the first comes from %u\n", tr_n, seconds, tr_ways[0].name, tr_dice);
    if (all & TR_CUT && !nq_da) hf_sag("[winmac-trial] \"cut\" and \"calm\" need WINMAC_M4_RT_QUEUE2: structures are built on the main queue then, but in no order of their own\n");
    const char *const gate = getenv("WINMAC_M4_HANDOFF_GATE");
    if (all & TR_TURNS && !(gate && atoi(gate) >= 2)) hf_sag("[winmac-trial] \"turns\" needs WINMAC_M4_HANDOFF_GATE=2: it changes nothing here\n");
}
static void tr_table(void)
{
    u64 all = 0;
    for (int i = 0; i < tr_n; i++) all += tr_ways[i].ns;
    if (tr_built + tr_kept) hf_sag("[winmac-trial] after %.0f s that count (rebuild: %llu built anew, %llu refitted as ever for want of room):\n", all / 1e9, tr_built, tr_kept);
    else hf_sag("[winmac-trial] after %.0f s that count:\n", all / 1e9);
    for (int i = 0; i < tr_n; i++) {
        const struct tr_way *const way = &tr_ways[i];
        const int lost = atomic_load(&way->lost);
        hf_sag("[winmac-trial]   %-24s lost %d in %.1f s | %llu programs traced rays, %llu right behind the option, %llu first of their encoder%s\n", way->name, lost, way->ns / 1e9, way->rays, way->behind,
               way->first, i && tr_out() && lost >= tr_out() ? " | out" : "");
    }
}
static void tr_turns(unsigned bits)                 // whether orders take turns from here on: as the way says, or as WINMAC_M4_TURNS does
{
    static int usual = -1, is;
    if (usual < 0) { const char *e = getenv("WINMAC_M4_TURNS"); is = usual = e && atoi(e) > 0; }
    const int now = bits & TR_NO_TURNS ? 0 : bits & TR_TURNS ? 1 : usual;
    if (now != is) hg_turns_set(is = now);
}
// Once for every submission, as it is begun: the bits of the way it goes.
static unsigned tr_begin(u64 submission)
{
    tr_read();
    if (!tr_n) return (unsigned)rs_set();
    if (atomic_load(&hf_ohne_strahlen)) {           // an order that built structures was lost. The programs run on, but there is nothing for a ray to hit any more: no longer what is to be compared
        tr_table();
        hf_sag("[winmac-trial] rays are switched off since the last loss, so the trial ends here\n");
        tr_n = 0;
        tr_turns(0);
        return (unsigned)rs_set();
    }
    const u64 now = now_ns(), step = tr_seen ? now - tr_seen : 0;
    tr_seen = now;
    if (now - tr_rays_at < 250000000ull && step < 250000000ull && now >= atomic_load(&tr_quiet)) { tr_ways[tr_at].ns += step; tr_turn += step; }
    if (tr_turn >= tr_beat) {
        tr_turn = 0;
        atomic_store(&tr_told, 1);
        do {
            if (++tr_pos == tr_n) {
                tr_pos = 0;
                for (int i = tr_n - 1; i > 0; i--) {
                    tr_dice = tr_dice * 1664525u + 1013904223u;
                    const int k = (int)((tr_dice >> 8) % (uint32_t)(i + 1)), other = tr_order[i];
                    tr_order[i] = tr_order[k];
                    tr_order[k] = other;
                }
            }
            tr_at = tr_order[tr_pos];
        } while (tr_at && tr_out() && atomic_load(&tr_ways[tr_at].lost) >= tr_out());
    }
    if (atomic_exchange(&tr_told, 0)) tr_table();
    atomic_store_explicit(&tr_of[submission & 1023].way, tr_at, memory_order_relaxed);
    atomic_store_explicit(&tr_of[submission & 1023].into, tr_turn, memory_order_relaxed);
    atomic_store_explicit(&tr_of[submission & 1023].submission, submission, memory_order_release);
    const unsigned bits = tr_ways[tr_at].bits;
    tr_turns(bits);
    return bits & TR_START ? bits : (bits & ~(unsigned)RS_BITS) | (unsigned)rs_set();
}
// Such a program is about to be encoded.
static void tr_ray(int behind, int first)
{
    if (!tr_n) return;
    struct tr_way *const way = &tr_ways[tr_at];
    way->rays++;
    way->behind += behind != 0;
    way->first += first != 0;
    tr_rays_at = tr_seen;
}
static const char *tr_name(u64 submission)          // the way it went, for the log
{
    if (!tr_n || atomic_load_explicit(&tr_of[submission & 1023].submission, memory_order_acquire) != submission) return "none";
    return tr_ways[atomic_load_explicit(&tr_of[submission & 1023].way, memory_order_relaxed)].name;
}
// The GPU has lost an order of this submission. On a handler's thread. Several fall together, so what comes within two seconds is the same loss.
static void tr_lost(u64 submission, long reason)
{
    if (!tr_n) return;
    const u64 now = now_ns(), quiet = atomic_exchange(&tr_quiet, now + 2000000000ull);
    if (now < quiet) return;
    const int known = atomic_load_explicit(&tr_of[submission & 1023].submission, memory_order_acquire) == submission, i = known ? atomic_load_explicit(&tr_of[submission & 1023].way, memory_order_relaxed) : -1;
    if (i < 0) { hf_sag("[winmac-trial] lost: submission %llu, too long ago to say which way it went\n", submission); return; }
    const int lost = atomic_fetch_add(&tr_ways[i].lost, 1) + 1;
    hf_sag("[winmac-trial] lost: submission %llu, the way was %s, its number %d (%s), %.1f s into its turn\n", submission, tr_ways[i].name, lost, er_name(reason) ?: "no reason given",
           atomic_load_explicit(&tr_of[submission & 1023].into, memory_order_relaxed) / 1e9);
    atomic_store(&tr_told, 1);
}

// ---- the small program ----
static int rs_step(id<MTL4ComputeCommandEncoder> encoder, id<MTL4ArgumentTable> usual, int large) API_AVAILABLE(macos(26.0))      // submit_lock held. 0: there is none
{
    static id<MTLComputePipelineState> pipeline, longer;
    static id<MTL4ArgumentTable> table;
    static id<MTLBuffer> word;
    static int asked;
    if (!asked) {
        asked = 1;
        NSError *e = nil;
        id<MTLLibrary> library = [device newLibraryWithSource:@"#include <metal_stdlib>\nusing namespace metal;\nkernel void ray_start(device uint *word [[buffer(0)]]) { word[0] = 1; }\n"
            "kernel void ray_start_longer(device uint *word [[buffer(0)]]) { uint x = word[1] | 1; for (uint i = 0; i < 4096; i++) x = (x * 1664525u + 1013904223u) ^ (x >> 7); word[1] = x; }" options:nil error:&e];
        id<MTLFunction> function = [library newFunctionWithName:@"ray_start"], second = [library newFunctionWithName:@"ray_start_longer"];
        pipeline = function ? [device newComputePipelineStateWithFunction:function error:&e] : nil;
        longer = second ? [device newComputePipelineStateWithFunction:second error:&e] : nil;
        word = [device newBufferWithLength:256 options:MTLResourceStorageModePrivate | MTLResourceHazardTrackingModeUntracked];
        MTL4ArgumentTableDescriptor *d = [MTL4ArgumentTableDescriptor new];
        d.maxBufferBindCount = 1;
        table = [device newArgumentTableWithDescriptor:d error:&e];
        if (!pipeline || !longer || !word || !table) {
            fprintf(stderr, "winmac_metal: WINMAC_M4_RAY_START: the small program did not build, so programs that trace rays start as before: %s\n", e.localizedDescription.UTF8String ?: "?");
            pipeline = nil;
        } else {
            make_resident(word);
            [table setAddress:word.gpuAddress atIndex:0];
        }
    }
    if (!pipeline) return 0;
    [encoder setComputePipelineState:large ? longer : pipeline];
    [encoder setArgumentTable:table];
    [encoder dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(1, 1, 1)];
    [encoder setArgumentTable:usual];
    return 1;
}
