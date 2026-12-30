#!/bin/sh
# Whether a program runs as many groups as the graphics chip has just written down, where garbage stood before (tools/metal/bridge/group-check.h), and whether the processor sees that number behind a wait.
# Needs a GPU, no game. group-check.sh and group-check-order.sh go through the same text without one; only this one asks the chip.
#
# Builds the Objective-C source inside metal-bridge.sh with a main of its own, and hands command words to its real submit. As in the game, programs write a number one after the other, at a place that is
# another one each time and still holds garbage when the submission is made. Then a program is told by that place how many groups to run, and it writes down what it was told.
#
#   behind a commit       (WINMAC_DRAIN_BEFORE with ":cut": M1, M2, M5 and newer) or a barrier alone: the chip looks at the number first, and it has to find the new one
#   behind a wait         (M3 and M4) the processor has to see the new one: if it still saw the garbage, nothing would run
#   nobody writes there, or the chip writes garbage: nothing runs
#
# The garbage is harmless: 1,114,112 groups that do nothing. With WINMAC_M4_GROUP_CHECK=0 the chip gets it, once for each of the three. That shows that the rest proves something.
#
#   group-check-chip.sh [SUBMISSIONS]       so many for each set of switches (default 1000)
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-group-chip.XXXXXX")"
trap 'rm -f "$tmp/check" "$tmp/out"; rmdir "$tmp"' EXIT

"$root/tools/macos/tests/with-bridge.sh" "$tmp/check" <<'TEST'
static NSString *const PROGRAMS = @R"MSL(
#include <metal_stdlib>
using namespace metal;
struct A { device atomic_uint *p; ulong nothing; };
static void put(device atomic_uint *p, uint x, uint y, uint z) {
    atomic_store_explicit(p, x, memory_order_relaxed); atomic_store_explicit(p + 1, y, memory_order_relaxed); atomic_store_explicit(p + 2, z, memory_order_relaxed);
}
kernel void begin(constant A &a [[buffer(2)]]) { put(a.p, 0, 1, 1); }
// One more for each group, and it takes a while: whoever looks too early finds too few.
kernel void more(constant A &a [[buffer(2)]], uint i [[thread_index_in_threadgroup]], uint3 g [[threadgroup_position_in_grid]]) {
    float x = float(g.x);
    for (int k = 0; k < 400; k++) x = sin(x) + 1.5f;
    if (i == 0 || x > 9) atomic_fetch_add_explicit(a.p, 1u, memory_order_relaxed);
}
kernel void spoil(constant A &a [[buffer(2)]]) { put(a.p, 17, 65536, 1); }
kernel void told(constant A &a [[buffer(2)]], uint3 g [[threadgroup_position_in_grid]], uint3 n [[threadgroups_per_grid]]) { if (all(g == uint3(0))) put(a.p, n.x, n.y, n.z); }
)MSL";
enum { CUT, BARRIER, WAIT, WAYS };                      // what is between the programs that write a number and the one that is told it
enum { WRITTEN, NONE, NOBODY, SPOILT, KINDS };          // the chip writes a number that can be meant; it writes 0; nobody writes; it writes garbage
enum { MOST = 11, PLACES = 1 << 14 };                   // calls in a submission: the most of that program that were ever counted in a picture
struct args { u64 p, nothing; };
struct call { int way, kind; uint32_t is[3]; };         // is: what the program has to be told, 0: it must not run
static const uint32_t GARBAGE[3] = { 17, 65536, 1 };
static id<MTLBuffer> numbers, answers;
static u64 p_begin, p_more, p_spoil, p_told, words[1 << 13], n_words;
static struct args args[5 * MOST];
static int n_args, bad;
static uint32_t dice = 3, next_place, done[WAYS][KINDS];
static _Atomic u64 completion, errors, gpu_ns;

static uint32_t any(uint32_t below) { dice = dice * 1664525 + 1013904223; return (dice >> 8) % below; }
static u64 handle(id o) { return (u64)(uintptr_t)(__bridge void *)o; }
static void word(u64 kind, int n, const u64 *o) { words[n_words++] = kind | (u64)(n + 1) << 16; for (int i = 0; i < n; i++) words[n_words++] = o[i]; }
static u64 arg(u64 p) { args[n_args] = (struct args){ p, 0 }; return (u64)(uintptr_t)&args[n_args++]; }
static void program(u64 pipeline, u64 there, uint32_t groups, uint32_t threads) { word(K_DISPATCH, 11, (u64[]){ pipeline, 0, 0, arg(there), sizeof(struct args), groups, 1, 1, threads, 1, 1 }); word(K_BARRIER, 0, NULL); }
static int is_garbage(const uint32_t n[3]) { return !memcmp(n, GARBAGE, 12); }

// One call and what writes its number. `old`: what stands there when the submission is made. The answer goes to place `i`.
static struct call call(int i, int way, int kind, const uint32_t old[3], int off)
{
    const uint32_t place = next_place++ % PLACES, x = 1 + any(40);
    const u64 there = numbers.gpuAddress + 12 * place;
    uint32_t now[3];
    memcpy((char *)numbers.contents + 12 * place, old, 12);
    memcpy(now, old, 12);
    if (kind == WRITTEN || kind == NONE) { program(p_begin, there, 1, 1); memcpy(now, (uint32_t[]){ 0, 1, 1 }, 12); }
    if (kind == WRITTEN) { program(p_more, there, x, 64); now[0] = x; }
    if (kind == SPOILT) { program(p_spoil, there, 1, 1); memcpy(now, GARBAGE, 12); }
    if (way != BARRIER) word(K_DRAIN, 1, (u64[]){ way == WAIT });
    word(K_INDIRECT, 16, (u64[]){ 2, handle(numbers), 12 * place, 20, 1, 0, 0, 65535, p_told, 0, 0, arg(answers.gpuAddress + 16 * i), sizeof(struct args), 1, 1, 1 });
    word(K_BARRIER, 0, NULL);
    struct call c = { way, kind };
    if (now[0] && (off || !is_garbage(now))) memcpy(c.is, now, 12);
    return c;
}
static void run(const struct call *c, int n)
{
    static const char *const way[] = { "a commit", "a barrier", "a wait" }, *const kind[] = { "the chip wrote it", "the chip wrote 0", "nobody wrote it", "the chip wrote garbage" };
    memset(answers.contents, 0xff, answers.length);
    atomic_fetch_add(&tm_bild, 1);                      // each one is a picture
    struct submit_args s = { (u64)(uintptr_t)words, n_words, 0, 0, 0 };
    submit(&s);
    if (!s.ok) { printf("a submission was refused at word %llu\n", s.bad); exit(2); }
    struct wait_args wait = { s.serial, 5000, 0 };
    wait_serial(&wait);
    if (wait.done < s.serial || atomic_load(&errors)) { printf("the GPU did not finish, or reported an error\n"); exit(2); }
    for (int i = 0; i < n; i++) {
        const uint32_t *const a = (const uint32_t *)answers.contents + 4 * i, none[3] = { ~0u, ~0u, ~0u };
        done[c[i].way][c[i].kind]++;
        if (!memcmp(a, c[i].is[0] ? c[i].is : none, 12) || bad++ >= 12) continue;
        printf("behind %s, %s: ", way[c[i].way], kind[c[i].kind]);
        if (a[0] == ~0u) printf("it did not run"); else printf("it was told %u x %u x %u", a[0], a[1], a[2]);
        if (c[i].is[0]) printf(", not %u x %u x %u (call %d of %d)\n", c[i].is[0], c[i].is[1], c[i].is[2], i + 1, n); else printf(", and should not have run (call %d of %d)\n", i + 1, n);
    }
    n_words = 0;
    n_args = 0;
}
int main(int argc, char **argv)
{
    const int off = !strcmp(argv[1], "off");
    struct init_args i = { ABI, 0, (u64)(uintptr_t)&completion, (u64)(uintptr_t)&errors, (u64)(uintptr_t)&gpu_ns };
    init(&i);
    if (!i.ok) { printf("skipped: no Metal here (%s)\n", i.err); return 77; }
    if (gk_on() != (off ? 0 : 2)) { printf("the bridge does not go by WINMAC_M4_GROUP_CHECK\n"); return 1; }
    const MTLResourceOptions how = MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked;
    numbers = [device newBufferWithLength:12 * PLACES options:how];
    answers = [device newBufferWithLength:16 * MOST options:how];
    for (id<MTLAllocation> a in @[ numbers, answers ]) make_resident(a);
    NSError *e = nil;
    id<MTLLibrary> l = [device newLibraryWithSource:PROGRAMS options:nil error:&e];
    NSString *const names[4] = { @"begin", @"more", @"spoil", @"told" };
    u64 *const to[4] = { &p_begin, &p_more, &p_spoil, &p_told };
    for (int k = 0; k < 4 && l; k++) *to[k] = hand_out([device newComputePipelineStateWithFunction:[l newFunctionWithName:names[k]] error:&e]);
    if (!l || !p_begin || !p_more || !p_spoil || !p_told) { printf("cannot start: %s\n", e.localizedDescription.UTF8String); return 2; }
    struct call c[MOST];
    if (off) {                                          // the chip gets what stands there
        for (int way = 0; way < WAYS; way++) @autoreleasepool { c[0] = call(0, way, NOBODY, GARBAGE, 1); run(c, 1); }
        printf("%s: %s\n", metal4_active() ? "Metal 4" : "Metal 3", bad ? "FAILED" : "garbage reaches the chip, as before there was a check");
        return bad != 0;
    }
    u64 waited = 0, same = 0, finds = 0, saw_waited = 0, saw_same = 0, saw_finds = 0;
    for (int r = 0; r < atoi(argv[1]) && bad < 12; r++) @autoreleasepool {
        const int n = 1 + (int)any(MOST);
        u64 now_waited = 0, now_same = 0, now_finds = 0;
        for (int k = 0; k < n; k++) {
            const int way = (int)any(WAYS), kind = any(4) ? WRITTEN : 1 + (int)any(KINDS - 1);
            // Now and then a number that can be meant stood there before. Where nobody waits, the chip then reads the place itself, and with a barrier alone it may do that too early (docs/tuning.md):
            // that is as it was, and nothing that this looks at.
            uint32_t old[3] = { 1 + any(40), 1, 1 };
            if (way == BARRIER || (way == CUT && kind == SPOILT) || any(8)) memcpy(old, GARBAGE, 12);
            c[k] = call(k, way, kind, old, 0);
            if (way != WAIT) continue;
            const uint32_t *const new = c[k].is;
            const int spoilt = kind == SPOILT || (kind == NOBODY && is_garbage(old));
            now_waited++;
            now_finds += spoilt;
            now_same += kind == NOBODY || (kind == SPOILT && is_garbage(old)) || (kind == WRITTEN && !memcmp(new, old, 12));
        }
        const u64 since = gk.since, w = gk.n_waited, s = gk.same, f = gk.bad_waited;
        run(c, n);
        if (gk.since != since) continue;                // a minute was over, and it counts from 0 again
        waited += now_waited; same += now_same; finds += now_finds;
        saw_waited += gk.n_waited - w; saw_same += gk.same - s; saw_finds += gk.bad_waited - f;
    }
    int all = 0;
    for (int way = 0; way < WAYS; way++) for (int k = 0; k < KINDS; k++) all += done[way][k];
    printf("%s: %d calls, wrong %d. New numbers where garbage or another number stood: %u behind a commit, %u behind a barrier, %u behind a wait. Garbage or 0: %u\n", metal4_active() ? "Metal 4" : "Metal 3", all, bad,
           done[CUT][WRITTEN], done[BARRIER][WRITTEN], done[WAIT][WRITTEN], (uint32_t)all - done[CUT][WRITTEN] - done[BARRIER][WRITTEN] - done[WAIT][WRITTEN]);
    printf("the processor looked at %llu numbers behind a wait (%llu), %llu were as before the submission (%llu), %llu garbage (%llu)\n", saw_waited, waited, saw_same, same, saw_finds, finds);
    return bad || saw_waited != waited || saw_same != same || saw_finds != finds;
}
TEST

# The Metal switches a game starts with.
switches() {
    /usr/bin/python3 -B - "$root/tools/starter/kern/grundschalter.json" <<'PY'
import json, sys
for name, value in (pair for group in json.load(open(sys.argv[1])).values() for pair in group.items()):
    if name.startswith(('WINMAC_M4_', 'WINMAC_METAL4', 'WINMAC_METAL_RESIDENCY', 'WINMAC_METAL_SERIAL', 'WINMAC_METAL_DIRECT')) and isinstance(value, str) and '/' not in value and ' ' not in value:
        print(f'{name}={value}')
PY
}
look() {        # how many submissions, then what is different
    n=$1; shift
    r=0
    # shellcheck disable=SC2046
    env $(switches) "$@" "$tmp/check" "$n" > "$tmp/out" 2>&1 || r=$?
    echo "$*:"
    grep -v -e '^winmac_metal' -e '^GPUCLOCK' -e '^\[winmac-garbage\]' "$tmp/out" | sed 's/^/  /'
    if [ "$r" = 77 ]; then exit 0; fi
    if [ "$r" != 0 ]; then echo "FAILED ($r)"; exit 1; fi
}
unset WINMAC_M4_GROUP_CHECK
rounds=${1:-1000}
look "$rounds" WINMAC_M4_VIS_ALIAS=1 WINMAC_METAL4_TBDR_OVERLAP=1                                                   # an M5
look "$rounds" WINMAC_M4_VIS_ALIAS=3 WINMAC_METAL4_TBDR_OVERLAP=0                                                   # an M1 or M2
look "$rounds" WINMAC_M4_VIS_ALIAS=3 WINMAC_METAL4_TBDR_OVERLAP=0 WINMAC_M4_RAY_START=6 WINMAC_M4_TURNS=2           # an M3 or M4
look "$rounds" WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=2
look "$rounds" WINMAC_METAL4=0
look off WINMAC_M4_GROUP_CHECK=0
look off WINMAC_M4_GROUP_CHECK=0 WINMAC_METAL4=0
echo "ok: a program runs as many groups as the chip has written down, whatever stood there before"
