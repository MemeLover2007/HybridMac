#!/bin/sh
# An indirect mesh draw runs its own number of groups, not that of the mesh draw ahead of it (tools/metal/bridge/mesh-count.h). Needs a GPU with Metal 4, no game.
#
# Builds the Objective-C source inside metal-bridge.sh with a main of its own, and hands command words to its real submit: rows of mesh draws in one pass, each with a number of groups that comes only
# once, with and without something set between them. The mesh program counts which numbers were run. Then the same with WINMAC_M4_MESH_OWN_COUNT=0, where macOS 27.2.1 on an M5 Pro gets every
# row wrong that sets nothing in between. If none is wrong there, this Mac does not need the switch, and the first run proves nothing.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-mesh-count.XXXXXX")"
trap 'rm -f "$tmp/check" "$tmp/out"; rmdir "$tmp"' EXIT

"$root/tools/macos/tests/with-bridge.sh" "$tmp/check" <<'TEST'
static NSString *const PROGRAMS = @R"MSL(
#include <metal_stdlib>
using namespace metal;
struct V { float4 at [[position]]; };
using Mesh = mesh<V, void, 3, 1, topology::triangle>;
struct A { device atomic_uint *run; ulong nothing; };
static void count(Mesh out, device atomic_uint *run, uint g) { atomic_fetch_add_explicit(run + min(g, 255u), 1u, memory_order_relaxed); out.set_primitive_count(0); }
[[mesh]] void by_arguments(Mesh out, constant A &a [[buffer(2)]], uint3 g [[threadgroup_position_in_grid]]) { count(out, a.run, g.x); }
[[mesh]] void by_arguments_too(Mesh out, constant A &a [[buffer(2)]], uint3 g [[threadgroup_position_in_grid]]) { count(out, a.run, g.x); }
[[mesh]] void by_heap(Mesh out, device atomic_uint *run [[buffer(0)]], uint3 g [[threadgroup_position_in_grid]]) { count(out, run, g.x); }
fragment float4 paint() { return 1; }
vertex V nowhere(uint i [[vertex_id]]) { return { float4(-2, -2, 0, 1) }; }
)MSL";
enum { ROWS = 40 };
struct args { u64 run, nothing; };
static id<MTLBuffer> run, records;
static id<MTLTexture> target;
static u64 p_arguments, p_too, p_heap, p_vertex, words[1 << 14], n_words, submitted;
static struct args args[ROWS];
static uint32_t n_args, n_records, told[256], n_told;         // told: the numbers of groups of this row
static _Atomic u64 completion, errors, gpu_ns;

static u64 handle(id o) { return (u64)(uintptr_t)(__bridge void *)o; }
static void word(u64 kind, int n, const u64 *o) { words[n_words++] = kind | (u64)(n + 1) << 16; for (int i = 0; i < n; i++) words[n_words++] = o[i]; }
static uint32_t any(uint32_t below) { static uint32_t dice = 5; dice = dice * 1664525 + 1013904223; return (dice >> 8) % below; }
static uint32_t new_number(void)                              // a number of groups that this row has not had
{
    for (;;) {
        const uint32_t n = 1 + any(200);
        int had = 0;
        for (uint32_t i = 0; i < n_told; i++) had |= told[i] == n;
        if (!had) return told[n_told++] = n;
    }
}
static void arguments(void) { args[n_args] = (struct args){ run.gpuAddress, n_args }; word(K_ARGS, 5, (u64[]){ 2, (u64)(uintptr_t)&args[n_args++], sizeof(struct args), 0, 0 }); }
static void pipeline(u64 p) { word(K_RENDER_PIPELINE, 2, (u64[]){ p, 0 }); }
static void indirect(int n)
{
    uint32_t *const r = records.contents;
    const uint32_t first = n_records;
    for (int i = 0; i < n; i++, n_records++) { r[4 * n_records] = new_number(); r[4 * n_records + 1] = r[4 * n_records + 2] = 1; }
    word(K_INDIRECT, 16, (u64[]){ 3, handle(records), 16 * first, 16, (u64)n, 0, 0, 65535, 1, 1, 1 });
}
static void pass(void)
{
    u64 o[52] = { handle(target), 0, 0, 0, 0 };
    o[48] = o[49] = 64; o[50] = o[51] = 1;
    word(K_PASS, 52, o);
}
// i an indirect mesh draw, m three of them in one command, d a direct one. a other arguments, h the arguments' address stays and only the heap's is told again (it is the same: nothing is set).
// p another mesh pipeline, v an ordinary draw with a pipeline of its own and back, | another pass, s a scissor. *again: indirect draws behind another mesh draw with nothing set in between.
static int row(const char *z, int by_heap, u64 *again)
{
    int new = 1;
    u64 mine = by_heap ? p_heap : p_arguments;
    n_words = n_args = n_records = n_told = 0;
    *again = 0;
    memset(run.contents, 0, run.length);
    pass();
    pipeline(mine);
    if (by_heap) word(K_ARGS, 5, (u64[]){ 2, 0, 0, handle(run), 0 }); else arguments();
    for (; *z; z++) switch (*z) {
    case 'i': indirect(1); *again += !new; new = 0; break;
    case 'm': indirect(3); *again += 2 + !new; new = 0; break;
    case 'd': word(K_DRAW_MESH, 6, (u64[]){ new_number(), 1, 1, 1, 1, 1 }); new = 0; break;
    case 'a': arguments(); new = 1; break;
    case 'h': word(K_ARGS, 5, (u64[]){ 2, 0, 0, handle(run), 0 }); break;
    case 'p': pipeline(mine = mine == p_too ? p_arguments : p_too); new = 1; break;
    case 'v': pipeline(p_vertex); word(K_DRAW, 5, (u64[]){ 3, 0, 3, 1, 0 }); pipeline(mine); new = 1; break;
    case '|': word(K_END_PASS, 0, NULL); pass(); pipeline(mine); new = 1; break;
    case 's': word(K_SCISSORS, 3, (u64[]){ 1, 0, (u64)(1 + any(64)) << 32 | (1 + any(64)) }); break;
    }
    word(K_END_PASS, 0, NULL);
    struct submit_args s = { (u64)(uintptr_t)words, n_words, 0, 0, 0 };
    submit(&s);
    if (!s.ok) { printf("a submission was refused at word %llu\n", s.bad); exit(2); }
    struct wait_args wait = { s.serial, 5000, 0 };
    wait_serial(&wait);
    if (wait.done < s.serial || atomic_load(&errors)) { printf("the GPU did not finish, or reported an error\n"); exit(2); }
    submitted++;
    const uint32_t *const h = run.contents;                   // h[g]: how many draws had more than g groups
    int good = h[0] == n_told;
    for (uint32_t i = 0; i < n_told; i++) good &= h[told[i] - 1] - h[told[i]] == 1;
    return !good;
}
int main(int argc, char **argv)
{
    const int off = argc > 1 && !strcmp(argv[1], "off");
    struct init_args i = { ABI, 0, (u64)(uintptr_t)&completion, (u64)(uintptr_t)&errors, (u64)(uintptr_t)&gpu_ns };
    init(&i);
    if (!i.ok || !metal4_active()) { printf("skipped: no Metal 4 here (%s)\n", i.err); return 77; }
    if (mc_on() == off) { printf("the bridge does not go by WINMAC_M4_MESH_OWN_COUNT\n"); return 1; }
    const MTLResourceOptions how = MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked;
    run = [device newBufferWithLength:4 * 256 options:how];
    records = [device newBufferWithLength:16 * 256 options:how];
    MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm width:64 height:64 mipmapped:NO];
    t.usage = MTLTextureUsageRenderTarget;
    t.storageMode = MTLStorageModePrivate;
    target = [device newTextureWithDescriptor:t];
    NSError *e = nil;
    id<MTLLibrary> l = [device newLibraryWithSource:PROGRAMS options:nil error:&e];
    NSString *const names[3] = { @"by_arguments", @"by_arguments_too", @"by_heap" };
    u64 *const to[3] = { &p_arguments, &p_too, &p_heap };
    for (int k = 0; k < 3; k++) {
        MTLMeshRenderPipelineDescriptor *d = [MTLMeshRenderPipelineDescriptor new];
        d.meshFunction = [l newFunctionWithName:names[k]];
        d.fragmentFunction = [l newFunctionWithName:@"paint"];
        d.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
        *to[k] = hand_out([device newRenderPipelineStateWithMeshDescriptor:d options:MTLPipelineOptionNone reflection:nil error:&e]);
    }
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    d.vertexFunction = [l newFunctionWithName:@"nowhere"];
    d.fragmentFunction = [l newFunctionWithName:@"paint"];
    d.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
    p_vertex = hand_out([device newRenderPipelineStateWithDescriptor:d error:&e]);
    if (!l || !p_arguments || !p_too || !p_heap || !p_vertex) { printf("cannot start: %s\n", e.localizedDescription.UTF8String); return 2; }
    for (id<MTLAllocation> a in @[ run, records, target ]) make_resident(a);
    int wrong = 0, rows = 0, found = 0, near = 0;
    u64 all = 0;
    for (int by_heap = 1; by_heap >= 0; by_heap--) {          // first the one that never sets the arguments: then their place in the table is still empty
        static const char *const some[] = { "iiiiiiiiiiii", "didididididi", "ddddiddddi", "mmim", "sisisisi", "ihihihi", "iaiaiaia", "ipipipip", "ivivivi", "i|i|i|i", "ii|ii|ddi", "dvdaipmiai" };
        for (size_t k = 0; k < sizeof some / sizeof *some; k++) for (int r = 0; r < 10; r++) @autoreleasepool {
            if (by_heap && strpbrk(some[k], "ap")) continue;
            u64 again;
            const u64 before = mc_again;
            const int bad = row(some[k], by_heap, &again);
            rows++;
            wrong += bad;
            near += again != 0;
            found += bad && again;
            all += again;
            if (mc_again - before != again) { printf("%s: %llu draws were counted, not %llu\n", some[k], mc_again - before, again); return 1; }
            if (bad && !off) printf("%s%s: not the numbers of groups that memory told\n", some[k], by_heap ? " (by heap)" : "");
            if (bad && !again) { printf("%s: wrong, though something was set ahead of every draw\n", some[k]); return 1; }
        }
    }
    char z[31];
    for (int r = 0; r < 200; r++) @autoreleasepool {
        int n = 1 + (int)any(30);
        for (int k = 0; k < n; k++) z[k] = "iiiiimddaapvs|h"[any(15)];
        z[n] = 0;
        u64 again;
        const u64 before = mc_again;
        const int bad = row(z, 0, &again);
        rows++; wrong += bad; near += again != 0; found += bad && again; all += again;
        if (mc_again - before != again || (bad && !again)) { printf("%s: wrong, or not counted right\n", z); return 1; }
        if (bad && !off) printf("%s: not the numbers of groups that memory told\n", z);
    }
    printf("%d rows of mesh draws, %d with a draw that found nothing new (%llu draws): wrong %d\n", rows, near, all, wrong);
    if (off && !found) printf("note: nothing was wrong without the switch either, so this Mac does not need it\n");
    return off ? 0 : wrong != 0;
}
TEST

look() {        # what it is, then the program's arguments
    echo "$1:"; shift
    r=0
    WINMAC_METAL4=1 WINMAC_METAL_RESIDENCY=1 "$tmp/check" "$@" > "$tmp/out" 2>&1 || r=$?
    grep -v -e '^winmac_metal' -e '^GPUCLOCK' "$tmp/out" | sed 's/^/  /'
    if [ "$r" = 77 ]; then exit 0; fi
    if [ "$r" != 0 ]; then echo "FAILED ($r)"; exit 1; fi
}
unset WINMAC_M4_MESH_OWN_COUNT
look "each mesh draw has its own number"
WINMAC_M4_MESH_OWN_COUNT=0
export WINMAC_M4_MESH_OWN_COUNT
look "WINMAC_M4_MESH_OWN_COUNT=0" off
echo "Metal mesh count tests passed"
