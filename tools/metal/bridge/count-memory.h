// count-memory.h: the memory for the counts of indirect calls begins empty. Included by metal-bridge.sh.
//
// What the title's memory tells a call to do is checked by a program on the GPU, which writes it, cut to what is allowed, into memory of this library's own (CLAMP_SOURCE). The calls read it there.
// That memory is used again as soon as the submission that had it is done, and only its first bytes were cleared. The rest still held what that one had there: counts, but also addresses and sizes,
// and the next one has its records in other places. If the GPU loses the command buffer with that program, the calls in the next buffer of the same submission still run. Then they must find nothing to
// do, and not an address as a number of vertices.
//
// WINMAC_M4_COUNTS_CLEAR=0 (unset: on, for both ways to the GPU): only the first bytes are cleared, as it was. For finding out what stops a GPU.
static int cm_whole(void)                                                           // submit_lock held
{
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("WINMAC_M4_COUNTS_CLEAR");
        on = !(e && e[0] == '0');
        if (!on) fprintf(stderr, "winmac_metal: WINMAC_M4_COUNTS_CLEAR=0: the memory for the counts of indirect calls keeps what an earlier submission left there\n");
    }
    return on;
}
// `bytes`: what this submission takes, `room`: what there is, `head`: the first bytes, which are always cleared.
static void cm_clear(void *memory, u64 room, u64 bytes, u64 head)
{
    if (!cm_whole()) bytes = head;
    if (memory) memset(memory, 0, bytes < room ? bytes : room);
}
