// indirect-row.h: work comes before a row of compute calls that memory tells how many groups to run. Included by metal-bridge.sh.
//
// With WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=0 (and 3) a program looks at the numbers of such calls first. It begins behind a barrier, and takes a whole row at once. So the row came after everything
// ahead of it in the encoder, also where the title had recorded no barrier. With 1 and 2 the GPU reads the numbers straight from the title's memory, and that barrier was gone: such a call could begin
// while the work ahead of it was still going on. Now the first such call of a row waits for it here too. Inside the row nothing changes: its calls may run at the same time, as the title has it.
// A row: dispatches with nothing else between them, told by memory or not. A barrier of the title's ends it, and behind that one there is nothing left to wait for.
//
// WINMAC_M4_ROW_WAIT=0 (unset: on, for both ways to the GPU): it does not wait, as it was. For finding out what stops a GPU.
static _Atomic u64 ir_waits;                                                        // rows that had to wait for work without a barrier of the title's, for the line a minute

static int ir_on(void)                                                              // submit_lock held
{
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("WINMAC_M4_ROW_WAIT");
        on = !(e && e[0] == '0');
        if (!on) fprintf(stderr, "winmac_metal: WINMAC_M4_ROW_WAIT=0: a row of indirect compute calls begins while the work ahead of it may still be running, unless the title has put a barrier there\n");
    }
    return on;
}
// Is the call at `at`, which memory tells how much to do, the first of those in its row? `end`: where the last row ended, then where this one does.
static int ir_first(const u64 *w, u64 words, u64 at, u64 *end)
{
    if (at < *end || !ir_on()) return 0;
    while (at < words) {
        const u64 kind = w[at] & 0xffff, len = w[at] >> 16 & 0xffff;
        if (!len || !(kind == K_DISPATCH || (kind == K_INDIRECT && len == 17 && w[at + 1] == 2))) break;
        at += len;
    }
    *end = at;
    return 1;
}
