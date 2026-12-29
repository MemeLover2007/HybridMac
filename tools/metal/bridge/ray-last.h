// ray-last.h: how far the GPU had come in an order that it lost: which of the programs that trace rays were about to begin. Included by metal-bridge.sh behind order-programs.h.
//
// At the first hang there are no time marks yet, and most sessions that hang lose one order and end with it. But ahead of rays goes a tiny program of the bridge's own that writes one word (rs_step in ray-start.h), and
// until now nobody read that word. Now each of them has a word of its own, in memory that the processor sees, too: 0 when the order is made, 1 once the tiny program has run. All that has to be done ahead of it is
// done then, and rays begin behind it. So the words of a lost order say between which two of these places the GPU stood.
//
// The GPU gets the same commands and the same barriers as before, only another address for that word.
//
// What the words do not say: a program with rays that has no tiny one ahead of it is not among them (WINMAC_M4_RAY_START says where there is one; with 6 more than half have none, mostly behind another one with rays in
// the same pass). So the log speaks of checkpoints: the GPU stood behind the last one it had reached, and that need not be in the program right behind it. And nobody knows whether a word that was written right before the
// GPU was reset always gets to memory. So a place that was reached surely was, and the next one probably was not.
struct rl_place { uint32_t pass, change; };                 // the pass it is in, from 1 on, and which change of the program comes next: that is the one with rays
struct rl_order { u64 submission; uint32_t ring, n, all; struct rl_place place[RL_MOST]; };
static struct rl_order rl_orders[RL_ORDERS];                // the last orders by their place in m4_cb_bb

// The tiny program is about to be told where its word is, submit_lock held. Returns how far that is from the first one.
static u64 rl_next(void)
{
    const uint32_t at = m4_cb_bb_ring & (RL_ORDERS - 1);
    struct rl_order *const o = &rl_orders[at];
    if (o->submission != last_serial + 1 || o->ring != m4_cb_bb_ring) { o->n = o->all = 0; o->submission = last_serial + 1; o->ring = m4_cb_bb_ring; }
    if (!rl_words || o->all++ >= RL_MOST) return RL_SPARE;
    const u64 word = (at * RL_MOST + o->n) * RL_STEP;
    *(volatile uint32_t *)(rl_words + word) = 0;
    o->place[o->n++] = (struct rl_place){ pl_open.all, op_open[OP_COMPUTE].n };
    return word;
}
static int rl_name(char *s, size_t n, const struct rl_place *p, int at)      // "pass 17 of 34, ahead of program 0123456789abcdef"
{
    const struct op_list *const l = &op_orders[at][OP_COMPUTE];
    const int k = snprintf(s, n, "pass %u of %u", p->pass, pl_orders[at].all);
    if (p->change >= l->n) return k;
    const int m = snprintf(s + k, n - (size_t)k, ", ahead of program");
    return k + m + op_name(s + k + m, n - (size_t)(k + m), l->program[p->change]);
}
// The order of this submission at this place in m4_cb_bb was lost, or it never came back.
static void rl_say(int at, u64 submission, const char *queue)
{
    if (!rl_words || at < 0 || at >= RL_ORDERS) return;
    const struct rl_order *const o = &rl_orders[at];
    const uint32_t n = o->n;
    static _Atomic u64 often;
    if (o->submission != submission || !n || n > RL_MOST) return;
    const u64 line = atomic_fetch_add(&often, 1) + 1;
    if (line > 64 && line & (line - 1)) return;
    int last = -1;
    uint32_t reached = 0;
    for (uint32_t i = 0; i < n; i++) if (*(volatile const uint32_t *)(rl_words + ((u64)at * RL_MOST + i) * RL_STEP)) { reached++; last = (int)i; }
    char head[160], was[120], next[120], more[80] = "";
    snprintf(head, sizeof head, "[winmac-hang] order of submission %llu (%s queue): of the %u checkpoint%s ahead of its rays the GPU had reached", (unsigned long long)submission, queue, n, n == 1 ? "" : "s");
    if (last >= 0) rl_name(was, sizeof was, &o->place[last], at);
    if (last + 1 < (int)n) rl_name(next, sizeof next, &o->place[last + 1], at);
    if (o->all > n) snprintf(more, sizeof more, ". For %u more behind them there was no room", o->all - n);
    if (last < 0) hf_sag("%s none. The first is in %s%s\n", head, next, more);
    else if (last + 1 < (int)n) hf_sag("%s %u, the last in %s. The next is in %s%s\n", head, reached, was, next, more);
    else if (reached < n) hf_sag("%s %u, the last in %s%s\n", head, reached, was, more);
    else hf_sag("%s all, the last in %s%s\n", head, was, more);
}
