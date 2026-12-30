// group-counts.h: how many groups the programs of a failed order had been told to run. Included by metal-bridge.sh behind the record of what an order holds.
//
// Some 800 times a frame a program of the title is told by memory how many groups to run, and a program before it has written that number there (an indirect dispatch). With
// WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=1 and 2 the GPU takes it as it is. Garbage there can be more groups than a GPU gets through in a year: then the order never ends, and macOS does not stop
// it either, because the GPU does get on with it. An M4 Max stood still like that for 11 s, busy all the time and at 50 W, where a scene takes 35. What its programs had been told, its log
// did not say, so this is a guess.
//
// So every order keeps a list of the places. After an error, and when the GPU has been at one order for seconds, the numbers that stand there now are read and said, in lines with [winmac-hang].
// They may be newer than what the program took, if another order has written there since, or older, if the GPU still has the new one in a cache of its own. Garbage that is found is a proof, and
// none found is not the opposite. A program that the processor has given the number itself (group-check.h, behind a wait) is in the list with that one.
// Always on: a dispatch costs four stores, an order one copy of its list, and nothing that the GPU does is changed.
enum { GC_MOST = 1024, GC_ORDERS = 64, GC_LINES = 8, GC_SAID = 24 };
struct gc_place { const uint8_t *here; u64 there, program; uint32_t widest; };      // the number for the processor (NULL: it cannot see it) and for the GPU; the pipeline; how wide it may be told to run
struct gc_list { uint32_t n, all; struct gc_place place[GC_MOST]; };
static struct gc_list gc_open, gc_orders[GC_ORDERS];                                // the order that is being made (submit_lock held), and the last ones by their place in m4_cb_bb

static inline void gc_note(const uint8_t *here, u64 there, u64 program, u64 widest)
{
    if (gc_open.all++ < GC_MOST) gc_open.place[gc_open.n++] = (struct gc_place){ here, there, program, (uint32_t)widest };
}
static void gc_close(int place)                      // the open order gets its place among the last ones
{
    struct gc_list *const l = &gc_orders[place];
    memcpy(l->place, gc_open.place, gc_open.n * sizeof *l->place);
    l->n = gc_open.n;
    l->all = gc_open.all;
    gc_open.n = gc_open.all = 0;
}
// What stands there now. Not through the pointer: the title may have given the memory back since, and nothing may fail here.
static int gc_read(const uint8_t *here, uint32_t g[3])
{
    mach_vm_size_t got = 0;
    return here && mach_vm_read_overwrite(mach_task_self(), (mach_vm_address_t)(uintptr_t)here, 12, (mach_vm_address_t)(uintptr_t)g, &got) == KERN_SUCCESS && got == 12;
}
// The groups that `n` of an order's programs from number `from` on were told, together. Returns how many of the numbers can be read.
static uint32_t gc_told(int place, uint32_t from, uint32_t n, double *groups)
{
    uint32_t read = 0, g[3];
    *groups = 0;
    if (place < 0 || place >= GC_ORDERS) return 0;
    for (uint32_t i = from; i < from + n && i < GC_MOST; i++) if (gc_read(gc_orders[place].place[i].here, g)) { read++; *groups += (double)g[0] * g[1] * g[2]; }
    return read;
}
static int gc_garbage(const uint32_t g[3], uint32_t widest)                         // more than the title may ask for, by the rules of the clamp (CLAMP_SOURCE)
{
    return g[0] > (widest > 65535 ? widest : 65535) || g[1] > 65535 || g[2] > 65535 || (double)g[0] * g[1] * g[2] > 1 << 20;
}
static void gc_name(char s[24], u64 program)
{
    const u64 dx = m4_ph_get(program);
    snprintf(s, 24, dx ? "%016llx" : "pipe:0x%llx", (unsigned long long)(dx ? dx : program));
}
// `place`: of the order in m4_cb_bb. On the handlers' threads and the watcher's.
static void gc_say(int place, u64 submission, const char *queue)
{
    static _Atomic int times;
    if (place < 0 || place >= GC_ORDERS) return;
    const struct gc_list *const l = &gc_orders[place];
    const uint32_t n = l->n < GC_MOST ? l->n : GC_MOST, all = l->all;
    if (!n || atomic_fetch_add(&times, 1) >= GC_SAID) return;
    struct { uint32_t g[3], nr; struct gc_place p; } bad[GC_LINES], most = {{0}};
    uint32_t garbage = 0, unread = 0;
    double sum = 0, top = -1;
    for (uint32_t i = 0; i < n; i++) {
        const struct gc_place p = l->place[i];
        uint32_t g[3];
        if (!gc_read(p.here, g)) { unread++; continue; }
        const double groups = (double)g[0] * g[1] * g[2];
        sum += groups;
        if (groups > top) { top = groups; most.p = p; most.nr = i + 1; memcpy(most.g, g, sizeof g); }
        if (!gc_garbage(g, p.widest)) continue;
        if (garbage < GC_LINES) { bad[garbage].p = p; bad[garbage].nr = i + 1; memcpy(bad[garbage].g, g, sizeof g); }
        garbage++;
    }
    char name[24], more[160] = "";
    int k = 0;
    if (unread) k += snprintf(more, sizeof more, "; %u could not be read", unread);
    if (all > n) snprintf(more + k, sizeof more - (size_t)k, "; only the first %u of %u were noted", n, all);
    if (top < 0) { hf_sag("[winmac-hang] order of submission %llu (%s queue): memory told %u of its programs how many groups to run, and none of these numbers can be read now\n", (unsigned long long)submission, queue, all); return; }
    gc_name(name, most.p.program);
    hf_sag("[winmac-hang] order of submission %llu (%s queue): memory told %u of its programs how many groups to run. As it stands there now, that is %.0f groups together, and the most are %u x %u x %u "
           "(program %s, number %u of these); %u of the numbers are garbage%s\n",
           (unsigned long long)submission, queue, all, sum, most.g[0], most.g[1], most.g[2], name, most.nr, garbage, more);
    for (uint32_t i = 0; i < garbage && i < GC_LINES; i++) {
        gc_name(name, bad[i].p.program);
        hf_sag("[winmac-hang]   GARBAGE: %u x %u x %u groups%s for program %s, number %u of these, at 0x%llx\n", bad[i].g[0], bad[i].g[1], bad[i].g[2],
               bad[i].g[0] && bad[i].g[1] && bad[i].g[2] ? "" : " (it runs nothing)", name, bad[i].nr, (unsigned long long)bad[i].p.there);
    }
    if (garbage > GC_LINES) hf_sag("[winmac-hang]   and %u more like that\n", garbage - GC_LINES);
}
