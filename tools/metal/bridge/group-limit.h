// group-limit.h: garbage where memory tells a program of the title how much to do runs nothing. Included by metal-bridge.sh ahead of the program on the GPU that looks at these numbers
// (CLAMP_SOURCE, the parts with STRICT).
//
// Some 800 times a frame memory says how many groups a program runs, and thousands of times how much is drawn; a program of the title has written the number there before.
// WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=2 lets the GPU take the first kind as it stands there. If that is garbage, the order never ends. The second kind has always been looked at, but garbage is
// only cut there: to 2^24 vertices and 2^26 together with the instances. That still takes some 20 ms on an M5 Pro, and two of them use up what an order may draw, so that everything real behind
// them is left out.
//
// 3: both kinds are looked at first. What the title can mean runs as it is, everything else runs nothing. The compute encoder is parted behind it, as 2 does ahead of such a program, so the GPU
// fetches the number that was looked at. The log says what was garbage, and the most that was not.
//
// Garbage is
//   a dispatch    of more than 2^20 groups, or more than 65,535 in y or z. The most that was ever seen is 67,440: a group for each 8x4 tile of one class in a picture of 2560x1440, and both classes
//                 together are all 115,200 tiles of it (docs/macos.md). 3840x2160 has 259,200. So the limit is 15 times the most that was seen, and 4 times what 4K can ask for.
//   a draw        of more than 2^24 vertices, or 2^26 with all its instances: the numbers it has always been cut to. What the title asks for at most nobody had measured; now the log says it.
//   a mesh draw   of more than 2^20 groups. The title keeps its lists of meshlets by a number of 21 bits, for all draws together. From 65,536 on it is cut to 65,535, as ever.
// All dispatches of a submission together may have 2^24 groups, 64 times all tiles of a picture at 4K. What comes behind that runs nothing either. They no longer count for what may be drawn.
enum { GL_WORDS = 24, GL_ORDERS = 64, GL_LINES = 24 };
struct gl_head {                                        // the first bytes of a submission's scratch memory
    uint32_t drawn, groups;                             // vertices (and mesh threads) of its draws so far, groups of its dispatches
    uint32_t bad_dispatches, bad_draws;                 // garbage
    uint32_t dispatch[3], dispatch_program[2];          // the first of each: the numbers, and the pipeline they were for
    uint32_t draw[3], draw_kind, draw_program[2];
    uint32_t most_groups, most_vertices, most_drawn, most_mesh;     // the most that was no garbage: a dispatch; one instance of a draw, and all its instances; a mesh draw
    uint32_t over_dispatches, over_draws;               // no garbage, but the submission had too much together
    uint32_t rest[3];
};
_Static_assert(sizeof(struct gl_head) == 4 * GL_WORDS && offsetof(struct gl_head, draw_kind) == 48 && offsetof(struct gl_head, most_groups) == 60 && offsetof(struct gl_head, over_draws) == 80,
               "the program on the GPU counts these words (CLAMP_SOURCE)");
static u64 m4_ph_get(u64 h);
static void gc_name(char s[24], u64 program);

static int gl_turns;                                    // WINMAC_METAL_DIRECT_INDIRECT_ALT
static int gl_set(void)                                 // WINMAC_METAL_DIRECT_INDIRECT_COMPUTE. First asked for with submit_lock held
{
    static int set = -1;
    if (set < 0) {
        const char *v = getenv("WINMAC_METAL_DIRECT_INDIRECT_COMPUTE"), *alt = getenv("WINMAC_METAL_DIRECT_INDIRECT_ALT");
        const int is = v && v[0] ? atoi(v) : 0;
        if (is == 3) {
            gl_turns = alt && atoi(alt) > 0 ? atoi(alt) : 0;
            fprintf(stderr, "winmac_metal: WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=3: garbage where memory says how much to calculate or to draw runs nothing\n");
            if (gl_turns) fprintf(stderr, "winmac_metal: WINMAC_METAL_DIRECT_INDIRECT_ALT=%d: 3 and 2 in turns, for a measurement\n", gl_turns);
        }
        set = is;
    }
    return set;
}
// What holds for the submission that is being made. With turns: 3 for so many pictures, then 2 for as many, by the picture's number in the lines GPUCLOCK.
static int gl_now(u64 picture)
{
    const int set = gl_set();
    return set == 3 && gl_turns && picture / (u64)gl_turns % 2 ? 2 : set;
}

// The title's pipeline goes along in two words of the job that only a draw through an emulated geometry stage needs.
#define GL_PROGRAM(p) .vertices = (uint32_t)(u64)(p), ._pad = (uint32_t)((u64)(p) >> 32)

static void gl_first(char s[160], const struct gl_head *h, int draw)
{
    const uint32_t *const n = draw ? h->draw : h->dispatch, *const p = draw ? h->draw_program : h->dispatch_program;
    const u64 program = (u64)p[1] << 32 | p[0];
    char name[24] = "unknown";
    if (program) gc_name(name, program);
    if (!draw) snprintf(s, 160, "%u x %u x %u groups for program %s", n[0], n[1], n[2], name);
    else if (h->draw_kind == 3) snprintf(s, 160, "a mesh draw of %u x %u x %u groups with program %s", n[0], n[1], n[2], name);
    else snprintf(s, 160, "a draw of %u vertices and %u instances with program %s", n[0], n[1], name);
}
// A submission is through: what the GPU has left in the first bytes of its scratch memory. submit_lock held.
static void gl_take(const void *memory, u64 submission, u64 now)
{
    static u64 bad_dispatches, bad_draws, over_dispatches, over_draws, said_at, next = 1;
    static uint32_t most[4], said[4];
    static int lines;
    struct gl_head h;
    memcpy(&h, memory, sizeof h);
    bad_dispatches += h.bad_dispatches; bad_draws += h.bad_draws; over_dispatches += h.over_dispatches; over_draws += h.over_draws;
    const u64 all = bad_dispatches + bad_draws + over_dispatches + over_draws;
    if ((h.bad_dispatches || h.bad_draws || h.over_dispatches || h.over_draws) && (lines < GL_LINES || all >= next)) {
        char first[160];
        lines++;
        next = 2 * all;
        fprintf(stderr, "winmac_metal: GARBAGE: submission %llu: memory told %u dispatches and %u draws garbage, they run nothing", (unsigned long long)submission, h.bad_dispatches, h.bad_draws);
        if (h.over_dispatches || h.over_draws) fprintf(stderr, "; %u dispatches and %u draws more were too much together", h.over_dispatches, h.over_draws);
        fprintf(stderr, " (so far %llu and %llu, %llu and %llu)", (unsigned long long)bad_dispatches, (unsigned long long)bad_draws, (unsigned long long)over_dispatches, (unsigned long long)over_draws);
        for (int draw = 0; draw < 2; draw++) if (draw ? h.bad_draws : h.bad_dispatches) { gl_first(first, &h, draw); fprintf(stderr, "; the first: %s", first); }
        fprintf(stderr, "\n");
    }
    // The most that was no garbage: when one of the four has doubled, and once a minute if any has grown.
    const uint32_t is[4] = { h.most_groups, h.most_mesh, h.most_vertices, h.most_drawn };
    int grown = 0, doubled = 0;
    for (int i = 0; i < 4; i++) {
        if (is[i] > most[i]) most[i] = is[i];
        grown |= most[i] > said[i];
        doubled |= most[i] / 2 >= said[i] && most[i] > said[i];
    }
    if (!doubled && !(grown && now - said_at > 60000000000ull)) return;
    memcpy(said, most, sizeof said);
    said_at = now;
    fprintf(stderr, "winmac_metal: the most memory has told so far, without garbage: %u groups for a dispatch, %u for a mesh draw, %u vertices for one instance of a draw and %u for all\n", most[0], most[1], most[2], most[3]);
}

// The same for an order that failed or does not end: then nobody comes back to its scratch memory. Read as in group-counts.h, for it may be gone.
static struct { const void *memory; int limit; } gl_orders[GL_ORDERS];              // by their place in m4_cb_bb
static void gl_close(int place, const void *memory, int limit) { gl_orders[place].memory = memory; gl_orders[place].limit = limit; }   // NULL: nothing in it is told by memory. limit 0: see draw-told.h
static void gl_say(int place, u64 submission, const char *queue)
{
    static _Atomic int times;
    struct gl_head h;
    mach_vm_size_t got = 0;
    if (place < 0 || place >= GL_ORDERS || !gl_orders[place].memory || atomic_fetch_add(&times, 1) >= GL_LINES) return;
    if (mach_vm_read_overwrite(mach_task_self(), (mach_vm_address_t)(uintptr_t)gl_orders[place].memory, sizeof h, (mach_vm_address_t)(uintptr_t)&h, &got) != KERN_SUCCESS || got != sizeof h) return;
    if (!gl_orders[place].limit) {
        const struct dt_head *const d = (const struct dt_head *)&h;
        hf_sag("[winmac-hang] order of submission %llu (%s queue): the most that memory told a draw of the whole submission, as far as it got: %u vertices with all instances, %u groups for a mesh draw, "
               "%u instances for one without a whole primitive; %u vertices and threads together\n", (unsigned long long)submission, queue, d->drawn, d->groups, d->empty, d->spent);
        return;
    }
    hf_sag("[winmac-hang] order of submission %llu (%s queue): the limit was on. In the whole submission, as far as it got: %u groups together, the most for one dispatch %u, for a mesh draw %u, and %u vertices "
           "for a draw; garbage: %u dispatches and %u draws; too much together: %u and %u\n", (unsigned long long)submission, queue, h.groups, h.most_groups, h.most_mesh, h.most_drawn,
           h.bad_dispatches, h.bad_draws, h.over_dispatches, h.over_draws);
    for (int draw = 0; draw < 2; draw++) if (draw ? h.bad_draws : h.bad_dispatches) {
        char first[160];
        gl_first(first, &h, draw);
        hf_sag("[winmac-hang]   GARBAGE that ran nothing, the first: %s\n", first);
    }
}
