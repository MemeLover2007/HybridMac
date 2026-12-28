// order-programs.h: every program an order runs, and how many calls each of them got. Included by metal-bridge.sh ahead of the record of what an order holds (m4_cb_blackbox).
//
// When the GPU loses an order, the log says which programs were in it. An order can change its program a thousand times, and the log had the first 128 different ones and the last 128 changes: what lay
// between was missing, and the program that is looked for can be there. So every change is kept, with the number of calls the order had made by then. Only when an order has failed, or was very slow, is
// that worked out into what the log says: every program once with its calls, and the last changes in their order.
// Always on: a change costs four stores, and an order one copy of its list. That is less than the search through the first 128 that this takes the place of.
enum { OP_COMPUTE, OP_DRAW, OP_KINDS, OP_ORDERS = 64, OP_MOST = 2048, OP_LAST = 128 };
struct op_list { uint32_t n, all, before[OP_MOST]; u64 program[OP_MOST]; };         // `all` can be more than `n`, if there was no room
static struct op_list op_open[OP_KINDS], op_orders[OP_ORDERS][OP_KINDS];           // the order that is being made (submit_lock held), and the last ones by their place in m4_cb_bb
struct op_program { u64 program; uint32_t calls; };

static inline void op_note(int kind, u64 program, uint32_t before)                  // `before`: the calls of this kind so far
{
    struct op_list *const l = &op_open[kind];
    if (l->all++ >= OP_MOST) return;
    l->program[l->n] = program;
    l->before[l->n++] = before;
}
static void op_close(int place)                                                     // the open order gets its place among the last ones
{
    for (int k = 0; k < OP_KINDS; k++) {
        const struct op_list *const o = &op_open[k];
        struct op_list *const l = &op_orders[place][k];
        memcpy(l->program, o->program, o->n * sizeof *l->program);
        memcpy(l->before, o->before, o->n * sizeof *l->before);
        l->n = o->n;
        l->all = o->all;
        op_open[k].n = op_open[k].all = 0;
    }
}
// Every program of a list once, in the order they came. `calls`: all of this kind that the order made. Returns how many there are. `to` has room for OP_MOST.
static uint32_t op_each(const struct op_list *l, uint32_t calls, struct op_program *to)
{
    const uint32_t n = l->n < OP_MOST ? l->n : OP_MOST;
    uint16_t seen[2 * OP_MOST] = { 0 };                                             // by the program: its place in `to` + 1
    uint32_t each = 0;
    for (uint32_t i = 0; i < n; i++) {
        const u64 p = l->program[i];
        uint32_t at = (uint32_t)((p ^ p >> 13) >> 4) & (2 * OP_MOST - 1);
        while (seen[at] && to[seen[at] - 1].program != p) at = (at + 1) & (2 * OP_MOST - 1);
        if (!seen[at]) { to[each].program = p; to[each].calls = 0; seen[at] = (uint16_t)++each; }
        to[seen[at] - 1].calls += (i + 1 < n ? l->before[i + 1] : l->all > n ? l->before[i] : calls) - l->before[i];       // of the last one that had room nobody knows
    }
    return each;
}
// A program by its DXIL hash. One the title did not make has none: then the pipeline's handle.
static int op_name(char *s, size_t n, u64 program)
{
    const u64 dx = m4_ph_get(program);
    return snprintf(s, n, dx ? " %016llx" : " pipe:0x%llx", (unsigned long long)(dx ? dx : program));
}
// `what`: "slow-cb-cs". Eight programs in a line.
static void op_say(const char *what, const struct op_list *l, uint32_t calls)
{
    struct op_program p[OP_MOST];
    const uint32_t each = op_each(l, calls, p), n = l->n < OP_MOST ? l->n : OP_MOST, from = n > OP_LAST ? n - OP_LAST : 0;
    char s[8 * 40 + 1];
    for (uint32_t i = 0; i < each;) {
        const uint32_t first = i;
        int k = 0;
        for (; i < each && i < first + 8; i++) {
            k += op_name(s + k, sizeof s - (size_t)k, p[i].program);
            k += snprintf(s + k, sizeof s - (size_t)k, " x%u", p[i].calls);
        }
        fprintf(stderr, "  [%s each once, with its calls %u-%u/%u]%s\n", what, first + 1, i, each, s);
    }
    if (l->all > n) fprintf(stderr, "  [%s] no room for the last %u changes of the program, so there may be more programs, and the last calls are not counted\n", what, l->all - n);
    for (uint32_t i = from; i < n;) {
        const uint32_t first = i;
        int k = 0;
        for (; i < n && i < first + 8; i++) k += op_name(s + k, sizeof s - (size_t)k, l->program[i]);
        fprintf(stderr, "  [%s in order %u-%u/%u]%s\n", what, first + 1, i, l->all, s);
    }
}
