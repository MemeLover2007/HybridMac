// draw-told.h: a draw without a whole primitive runs nothing, and the log says the most that memory has told a draw. Included by metal-bridge.sh ahead of the program on the GPU that looks at these
// numbers (CLAMP_SOURCE).
//
// One or two vertices of a triangle list make no triangle, but a GPU goes through their instances all the same. On an M4 with macOS 27.0.1, 2 vertices with 6 million instances hung it after 25 to 35 ms,
// told by memory or not, while 3 vertices with 8 million were fine and took 290 ms (measured by another project, macbox-gdk issue 201). What memory tells a draw was only cut to 2^26 vertices with all
// instances: 2 vertices with 33 million of them went through. And what came behind too much (the budget of a submission) lost its vertices and kept its instances.
//
// So a draw with fewer vertices than its primitive has gets 0 vertices and 0 instances, one that is left out for the budget too, and one that the title gives straight away is not handed over.
// WINMAC_METAL_WHOLE_PRIMITIVES=0 (unset: on, for both ways to the GPU): as it was. For finding out what stops a GPU.
//
// The same program on the GPU keeps the most that memory told, whatever became of it, in the first bytes of the submission's scratch memory. The processor reads them when that memory is free again: a line
// in the log when one of them has doubled, and one a minute. A failed order says its own. With WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=3 those bytes are the limit's, which says more (group-limit.h).
struct dt_head {                                        // the first bytes of a submission's scratch memory
    uint32_t spent;                                     // vertices with all instances and threads of the calls so far (the budget)
    uint32_t drawn, groups, empty;                      // the most: vertices of one draw with all its instances, groups of one mesh draw, instances of one draw without a whole primitive
};
_Static_assert(sizeof(struct dt_head) == 16, "the program on the GPU counts these words (CLAMP_SOURCE)");

static int dt_on(void)                                                              // submit_lock held
{
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("WINMAC_METAL_WHOLE_PRIMITIVES");
        on = !(e && e[0] == '0');
        if (!on) fprintf(stderr, "winmac_metal: WINMAC_METAL_WHOLE_PRIMITIVES=0: draws with fewer vertices than a primitive has are handed over with all their instances\n");
    }
    return on;
}
// The fewest vertices that make one (MTLPrimitiveType). 0: whatever comes is handed over.
static u64 dt_least(u64 primitive) { return !dt_on() ? 0 : primitive == MTLPrimitiveTypePoint ? 1 : primitive <= MTLPrimitiveTypeLineStrip ? 2 : 3; }
// The kind of an indirect draw `c` (K_INDIRECT) for the program on the GPU, with that number behind it. An emulated geometry stage always takes triangles; a mesh draw has no vertices.
static uint32_t dt_kind(const u64 *c) { return (uint32_t)c[0] | (uint32_t)(c[0] == 3 ? 0 : dt_least(c[0] == 4 || c[0] == 5 ? MTLPrimitiveTypeTriangle : c[8])) << 16; }

// A submission is through: what the GPU has left in the first bytes of its scratch memory. submit_lock held.
static void dt_take(const void *memory, u64 now)
{
    static uint32_t most[3], said[3];
    static u64 said_at;
    struct dt_head h;
    memcpy(&h, memory, sizeof h);
    const uint32_t is[3] = { h.drawn, h.groups, h.empty };
    int doubled = 0;
    for (int i = 0; i < 3; i++) {
        if (is[i] > most[i]) most[i] = is[i];
        doubled |= most[i] > said[i] && most[i] / 2 >= said[i];
    }
    if (said_at && now - said_at < (doubled ? 5000000000ull : 60000000000ull)) return;
    memcpy(said, most, sizeof said);
    said_at = now;
    fprintf(stderr, "winmac_metal: the most memory has told a draw so far: %u vertices with all instances, %u groups for a mesh draw, %u instances for one without a whole primitive%s\n", most[0], most[1], most[2],
            dt_on() ? " (it runs nothing)" : " (not looked at)");
}
