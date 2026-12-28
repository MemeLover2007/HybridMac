#!/bin/sh
# What memory tells a draw (tools/metal/bridge/draw-told.h). Needs a GPU, no game.
#
# First the bridge's own program that looks at such numbers (CLAMP_SOURCE), both kernels of it, with thousands of made-up records against a sum of the same on the processor: a draw without a whole
# primitive and one that is left out for the budget have 0 vertices and 0 instances, everything else is as it always was, and the first bytes hold the most that was told. Then a few small draws
# through the real submit, by Metal 4 and by Metal 3: how often the vertex program ran, which direct ones Metal got, and the line in the log. All of it again with WINMAC_METAL_WHOLE_PRIMITIVES=0, and the first part
# with WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=3, whose limit has these bytes for itself.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-draw-told.XXXXXX")"
trap 'rm -f "$tmp/check" "$tmp/out"; rmdir "$tmp"' EXIT

"$root/tools/macos/tests/with-bridge.sh" "$tmp/check" <<'TEST'
static NSString *const PROGRAMS = @R"MSL(
#include <metal_stdlib>
using namespace metal;
struct A { device atomic_uint *ran; };
vertex float4 count(uint i [[vertex_id]], constant A &a [[buffer(2)]]) { atomic_fetch_add_explicit(a.ran, 1u, memory_order_relaxed); return float4(i == 1 ? 3 : -1, i == 2 ? 3 : -1, 0, 1); }
fragment float4 paint() { return 1; }
)MSL";
static _Atomic u64 completion, errors, gpu_ns;
static uint32_t any(uint32_t below) { static uint32_t dice = 9; dice = dice * 1664525 + 1013904223; return (dice >> 8) % below; }
static uint32_t told_number(void)
{
    static const uint32_t some[] = { 0, 0, 1, 1, 2, 2, 3, 4, 5, 6, 7, 36, 1000, 3445, 65535, 65536, 1 << 20, (1 << 23) - 1, 1 << 23, 1 << 24, (1 << 24) + 1, 1 << 26, 8000000, 0x7fffffff, 0xffffffff };
    return any(3) ? some[any(sizeof some / sizeof *some)] : any(2) ? any(200) : any(70000);
}

// ---- the program that looks at the numbers, and the same in C ----
enum { JOBS = 64, RECORDS = 200, HEAD = 128 };
struct sum { uint32_t spent, most[3]; };
static uint32_t whole(uint64_t n) { return n > 0xffffffffull ? 0xffffffffu : (uint32_t)n; }
// What a record comes to; the cost. least: the vertices of a primitive, 0 for none. limit: WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=3, only for numbers that it does not call garbage.
static uint32_t looked_at(const uint32_t *a, uint32_t *d, uint32_t kind, uint32_t widest, uint32_t vertices, uint32_t least, struct sum *s)
{
    if (kind == 3) {
        const uint32_t x = a[0] > 65535 ? 65535 : a[0];
        const uint64_t sides = (uint64_t)(a[1] ? a[1] : 1) * (a[2] ? a[2] : 1), all = whole((uint64_t)a[0] * whole(sides));
        if (all > s->most[1]) s->most[1] = (uint32_t)all;
        d[0] = x; d[1] = a[1] ? 1 : 0; d[2] = a[2] ? 1 : 0; d[3] = d[4] = 0;
        return d[0] * d[1] * d[2] * 128;
    }
    if (kind == 2) {
        uint32_t g[3] = { a[0] <= widest ? a[0] : 65535, a[1] > 65535 ? 65535 : a[1], a[2] > 65535 ? 65535 : a[2] };
        if ((uint64_t)g[0] * g[1] > 1 << 20 || (uint64_t)(uint32_t)(g[0] * g[1]) * g[2] > 1 << 20) g[0] = g[1] = g[2] = 0;
        memcpy(d, g, 12); d[3] = d[4] = 0;
        return g[0] * g[1] * g[2] * 64;
    }
    const uint32_t all = whole((uint64_t)a[0] * a[1]);
    if (all > s->most[0]) s->most[0] = all;
    if (a[0] < least && a[1] > s->most[2]) s->most[2] = a[1];
    uint32_t count = kind == 6 ? (a[0] > 1 << 23 ? 1 << 23 : a[0]) / 3 * 6 : a[0] > 1 << 24 ? 1 << 24 : a[0];
    const uint32_t room = (1u << 26) / (count ? count : 1);
    uint32_t instances = a[1] < room ? a[1] : room;
    if (least && (count < least || !instances)) count = instances = 0;
    d[0] = count; d[1] = instances; d[2] = kind == 6 ? a[2] / 3 * 6 : a[2]; d[3] = a[3]; d[4] = kind == 1 || kind == 5 ? a[4] : 0;
    if (kind == 4 || kind == 5) {
        const uint32_t x = count && instances && vertices ? (count + vertices - 1) / vertices : 0;
        d[5] = x; d[6] = x ? instances : 0; d[7] = x ? 1 : 0;
    }
    return count * instances;
}
static int programs(int limit, int rounds)
{
    const MTLResourceOptions how = MTLResourceStorageModeShared;
    id<MTLBuffer> in = [device newBufferWithLength:JOBS * RECORDS * 20 options:how], counts = [device newBufferWithLength:4 * JOBS options:how], jobs = [device newBufferWithLength:JOBS * sizeof(struct clamp_job) options:how],
        out = [device newBufferWithLength:HEAD + JOBS * RECORDS * 32 options:how];
    id<MTLCommandQueue> q = [device newCommandQueue];
    uint32_t *const should = malloc(JOBS * RECORDS * 32);
    long seen = 0, empty = 0, cut = 0;
    for (int round = 0; round < rounds; round++) @autoreleasepool {
        const int one = round & 1;                      // clamp_batch_1: up to 64 jobs of one record; clamp_batch: one job of up to 200. So the order in which the budget is spent is known
        id<MTLComputePipelineState> p = one ? clamp_batch_1_pipeline() : clamp_batch_pipeline();
        if (!p) { printf("the program was not built\n"); return 2; }
        const uint32_t n = one ? 1 + any(JOBS) : 1, small = any(2);
        struct sum s = { 0 };
        memset(out.contents, 0, HEAD); memset((uint8_t *)out.contents + HEAD, 0xee, out.length - HEAD); memset(should, 0xee, JOBS * RECORDS * 32);
        uint32_t at = 0, cost[RECORDS], least_of[RECORDS], kind_of[RECORDS], *to[RECORDS], walked = 0;
        for (uint32_t j = 0; j < n; j++) {
            uint32_t kind = any(7);
            const uint64_t c[9] = { kind, 0, 0, 0, 0, 0, 0, 0, kind == 6 ? 3 : any(5) };
            const uint32_t records = one ? 1 : 1 + any(RECORDS), stride = 20, words = kind == 4 || kind == 5 ? 8 : 5, widest = any(2) ? 65535 : 115200, vertices = kind == 4 || kind == 5 ? 3 * any(40) : 0;
            const uint32_t given = any(3) ? any(records + 3) : 0xffffffff, counted = any(3) == 0, is = kind == 2 ? 2 : dt_kind(c), least = is >> 16;
            ((uint32_t *)counts.contents)[j] = given;
            ((struct clamp_job *)jobs.contents)[j] = (struct clamp_job){ .in_gpu = in.gpuAddress + (uint64_t)j * RECORDS * 20, .count_gpu = counts.gpuAddress + 4 * j, .out_off = HEAD + 4 * at, .kind = is | (uint32_t)limit << 8,
                .stride = stride, .records = records, .counted = counted, .widest = widest, .vertices = vertices };
            for (uint32_t r = 0; r < records; r++, at += words) {
                uint32_t *const a = (uint32_t *)((uint8_t *)in.contents + (uint64_t)j * RECORDS * 20) + 5 * r, *const d = should + at;
                for (int k = 0; k < 5; k++) a[k] = small ? any(9) : told_number();
                if (limit) {                            // what it calls garbage is not looked at here, and dispatches have a budget of their own
                    if (kind == 2) a[0] = 1 + any(9), a[1] = a[2] = 1;
                    else if (kind == 3) a[0] &= (1 << 20) - 1;
                    else if (a[0] && a[1] && (a[0] > 1u << (kind == 6 ? 23 : 24) || a[1] > (1u << 26) / a[0])) a[0] = any(9), a[1] = any(9);
                }
                const int i = one ? (int)j : (int)r;
                kind_of[i] = kind; least_of[i] = least; to[i] = d; cost[i] = 0;
                if (r >= (counted ? given : records)) memset(d, 0, 4 * words);
                else { cost[i] = looked_at(a, d, kind, widest, vertices, least, &s); if (limit && kind == 2) cost[i] = 0; empty += least && a[0] < least && a[1]; }
                walked = (uint32_t)i + 1;
                seen++;
            }
        }
        // The budget, 64 at a time in their order.
        for (uint32_t group = 0; group < walked; group += 64) {
            uint32_t left = (1u << 27) - (s.spent < 1u << 27 ? s.spent : 1u << 27);
            for (uint32_t i = group; i < group + 64 && i < walked; i++) {
                if (cost[i] <= left) { left -= cost[i]; s.spent += cost[i]; continue; }
                left = 0;
                cut++;
                to[i][0] = 0;
                if (least_of[i]) to[i][1] = 0;
                if (kind_of[i] == 4 || kind_of[i] == 5) to[i][5] = to[i][6] = to[i][7] = 0;
            }
        }
        id<MTLCommandBuffer> cb = [q commandBuffer];
        id<MTLComputeCommandEncoder> e = [cb computeCommandEncoder];
        [e setComputePipelineState:p];
        [e setBuffer:jobs offset:0 atIndex:0]; [e setBuffer:out offset:0 atIndex:1]; [e setBuffer:out offset:0 atIndex:2]; [e setBytes:&n length:4 atIndex:3];
        [e useResource:in usage:MTLResourceUsageRead]; [e useResource:counts usage:MTLResourceUsageRead];
        [e dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
        [e endEncoding]; [cb commit]; [cb waitUntilCompleted];
        if (cb.error) { printf("the GPU reported an error: %s\n", cb.error.localizedDescription.UTF8String); return 2; }
        const uint32_t *const is = (const uint32_t *)((const uint8_t *)out.contents + HEAD), *const head = out.contents;
        for (uint32_t k = 0; k < at; k++) if (is[k] != should[k]) { printf("%s, round %d: word %u of the records is %u, not %u\n", one ? "clamp_batch_1" : "clamp_batch", round, k, is[k], should[k]); return 1; }
        if (head[0] != s.spent) { printf("round %d: the budget says %u, not %u\n", round, head[0], s.spent); return 1; }
        if (!limit && memcmp(head + 1, s.most, 12)) { printf("round %d: the most is %u %u %u, not %u %u %u\n", round, head[1], head[2], head[3], s.most[0], s.most[1], s.most[2]); return 1; }
        if (limit && (head[2] || head[3])) { printf("round %d: the limit's bytes were written by somebody else\n", round); return 1; }
    }
    printf("%ld records looked at as they should be, %ld of them with instances and without a whole primitive, %ld left out for the budget\n", seen, empty, cut);
    free(should);
    return !dt_on() ? empty != 0 : !empty || !cut;
}

// ---- small draws through the real submit ----
// Whether Metal gets a draw at all: a GPU may run no vertex program for one without a whole primitive (an M5 Pro does not), and then nothing else tells.
static int handed, less;                                // direct draws that Metal got, and those of them that have no whole primitive
static void got(MTLPrimitiveType p, NSUInteger n) { handed++; less += n < (p == MTLPrimitiveTypePoint ? 1 : p <= MTLPrimitiveTypeLineStrip ? 2 : 3); }
static void count_draws(id encoder, SEL indexed)
{
    const Class c = object_getClass(encoder);
    const SEL plain = @selector(drawPrimitives:vertexStart:vertexCount:instanceCount:baseInstance:);
    Method m = class_getInstanceMethod(c, plain);
    IMP was = method_getImplementation(m);
    IMP now = imp_implementationWithBlock(^(id e, MTLPrimitiveType p, NSUInteger a, NSUInteger n, NSUInteger i, NSUInteger b) {
        got(p, n); ((void (*)(id, SEL, MTLPrimitiveType, NSUInteger, NSUInteger, NSUInteger, NSUInteger))was)(e, plain, p, a, n, i, b); });
    if (!class_addMethod(c, plain, now, method_getTypeEncoding(m))) method_setImplementation(m, now);
    m = class_getInstanceMethod(c, indexed);            // the buffer is an object or an address, and behind it comes an offset or a length: a word each
    was = method_getImplementation(m);
    now = imp_implementationWithBlock(^(id e, MTLPrimitiveType p, NSUInteger n, MTLIndexType t, void *buffer, NSUInteger x, NSUInteger i, NSInteger v, NSUInteger b) {
        got(p, n); ((void (*)(id, SEL, MTLPrimitiveType, NSUInteger, MTLIndexType, void *, NSUInteger, NSUInteger, NSInteger, NSUInteger))was)(e, indexed, p, n, t, buffer, x, i, v, b); });
    if (!class_addMethod(c, indexed, now, method_getTypeEncoding(m))) method_setImplementation(m, now);
}
static u64 words[4096], n_words;
static u64 handle(id o) { return (u64)(uintptr_t)(__bridge void *)o; }
static void word(u64 kind, int n, const u64 *o) { words[n_words++] = kind | (u64)(n + 1) << 16; for (int i = 0; i < n; i++) words[n_words++] = o[i]; }
static int draws(void)
{
    const MTLResourceOptions how = MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked;
    enum { ROW = 5 };                                   // for each primitive, 0 to 4 vertices with 7 instances: a point, a line, a strip of lines, a triangle, a strip of triangles
    static const uint32_t fewest[ROW] = { 1, 2, 2, 3, 3 };
    id<MTLBuffer> ran = [device newBufferWithLength:4 * 4 * 25 options:how], told = [device newBufferWithLength:32 * 25 options:how], indices = [device newBufferWithLength:64 options:how];
    MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm width:16 height:16 mipmapped:NO];
    t.usage = MTLTextureUsageRenderTarget;
    t.storageMode = MTLStorageModePrivate;
    id<MTLTexture> target = [device newTextureWithDescriptor:t];
    NSError *e = nil;
    id<MTLLibrary> l = [device newLibraryWithSource:PROGRAMS options:nil error:&e];
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    d.vertexFunction = [l newFunctionWithName:@"count"];
    d.fragmentFunction = [l newFunctionWithName:@"paint"];
    d.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
    const u64 pipeline = hand_out([device newRenderPipelineStateWithDescriptor:d error:&e]);
    if (!pipeline) { printf("cannot start: %s\n", e.localizedDescription.UTF8String); return 2; }
    for (id<MTLAllocation> a in @[ ran, told, indices, target ]) make_resident(a);
    memset(ran.contents, 0, ran.length);
    for (int i = 0; i < 32; i++) ((uint16_t *)indices.contents)[i] = (uint16_t)i;
    if (@available(macOS 26.0, *)) if (metal4_active()) {
        id<MTL4CommandBuffer> cb = [device newCommandBuffer];
        [cb beginCommandBufferWithAllocator:[device newCommandAllocator]];
        MTL4RenderPassDescriptor *p = [MTL4RenderPassDescriptor new];
        p.colorAttachments[0].texture = target;
        id<MTL4RenderCommandEncoder> look = [cb renderCommandEncoderWithDescriptor:p];
        count_draws(look, @selector(drawIndexedPrimitives:indexCount:indexType:indexBuffer:indexBufferLength:instanceCount:baseVertex:baseInstance:));
        [look endEncoding]; [cb endCommandBuffer];
    }
    if (!metal4_active()) {
        MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor new];
        p.colorAttachments[0].texture = target;
        id<MTLRenderCommandEncoder> look = [[queue commandBuffer] renderCommandEncoderWithDescriptor:p];
        count_draws(look, @selector(drawIndexedPrimitives:indexCount:indexType:indexBuffer:indexBufferOffset:instanceCount:baseVertex:baseInstance:));
        [look endEncoding];
    }
    static u64 args[4 * 25];
    u64 pass[52] = { handle(target), 0, 0, 0, 0 };
    pass[48] = pass[49] = 16; pass[50] = pass[51] = 1;
    u64 serial = 0;
    for (int again = 0; again < 2; again++) {           // the second one reads what the first left behind
        n_words = 0;
        word(K_PASS, 52, pass);
        word(K_VIEWPORTS, 4, (u64[]){ 1, 0, (u64)0x41800000 << 32 | 0x41800000, (u64)0x3f800000 << 32 });
        word(K_RENDER_PIPELINE, 2, (u64[]){ pipeline, 0 });
        for (int i = 0; i < (again ? 1 : 4 * 25); i++) {
            const uint32_t n = (uint32_t)i % 5, primitive = (uint32_t)i / 5 % 5;
            uint32_t *const r = (uint32_t *)told.contents + 8 * (i % 25);
            if (!again && i < 25) memcpy(r, (uint32_t[]){ n, 7, 0, 0, 0 }, 20);
            args[i] = ran.gpuAddress + 4 * i;
            word(K_ARGS, 5, (u64[]){ 0, (u64)(uintptr_t)&args[i], 8, 0, 0 });
            if (again) word(K_INDIRECT, 16, (u64[]){ 0, handle(told), 0, 20, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 });
            else if (i < 25) word(K_DRAW, 5, (u64[]){ primitive, 0, n, 7, 0 });
            else if (i < 50) word(K_DRAW_INDEXED, 8, (u64[]){ primitive, n, 0, handle(indices), 0, 7, 0, 0 });
            else word(K_INDIRECT, 16, (u64[]){ i < 75 ? 0 : 1, handle(told), 32 * (i % 25), 20, 1, 0, 0, 0, primitive, 0, handle(indices), 0, 0, 0, 0, 0 });
        }
        word(K_END_PASS, 0, NULL);
        struct submit_args s = { (u64)(uintptr_t)words, n_words, 0, 0, 0 };
        submit(&s);
        if (!s.ok) { printf("a submission was refused at word %llu\n", s.bad); return 2; }
        struct wait_args wait = { serial = s.serial, 5000, 0 };
        wait_serial(&wait);
        if (wait.done < serial || atomic_load(&errors)) { printf("the GPU did not finish, or reported an error\n"); return 2; }
    }
    if (handed != (dt_on() ? 28 : 50) || less != (dt_on() ? 0 : 22)) { printf("Metal got %d of the 50 direct draws, %d of them without a whole primitive\n", handed, less); return 1; }
    int ran_whole = 0, ran_less = 0;
    for (int i = 0; i < 4 * 25; i++) {
        const uint32_t n = (uint32_t)i % 5, primitive = (uint32_t)i / 5 % 5, times = ((uint32_t *)ran.contents)[i];
        if (n >= fewest[primitive]) { if (!times) { printf("draw %d of %u vertices was left out\n", i, n); return 1; } ran_whole++; }
        else if (times) ran_less++;
    }
    printf("of 100 draws all %d with a whole primitive ran, and the vertex program of %d without one\n", ran_whole, ran_less);
    return dt_on() && ran_less;
}
int main(int argc, char **argv)
{
    struct init_args i = { ABI, 0, (u64)(uintptr_t)&completion, (u64)(uintptr_t)&errors, (u64)(uintptr_t)&gpu_ns };
    init(&i);
    if (!i.ok) { printf("skipped: no GPU here (%s)\n", i.err); return 77; }
    if (!strcmp(argv[1], "draws")) { if (atoi(argv[2]) == 4 && !metal4_active()) { printf("skipped: no Metal 4 here\n"); return 0; } return draws(); }
    return programs(!strcmp(argv[1], "limit"), atoi(argv[2]));
}
TEST

look() {        # what it is, a switch, then the program's arguments
    echo "$1:"; set=$2; shift 2
    r=0
    env "$set" "$tmp/check" "$@" > "$tmp/out" 2>&1 || r=$?
    grep -v -e '^winmac_metal' -e '^GPUCLOCK' "$tmp/out" | sed 's/^/  /'
    if [ "$r" = 77 ]; then exit 0; fi
    if [ "$r" != 0 ]; then echo "FAILED ($r)"; exit 1; fi
}
said() { grep -q "$1" "$tmp/out" || { echo "FAILED: the log does not say: $1, but:"; grep "memory has told" "$tmp/out" || echo nothing; exit 1; }; }
export WINMAC_METAL_RESIDENCY=1
for on in 1 0; do
    export WINMAC_METAL_WHOLE_PRIMITIVES=$on
    look "the program that looks at the numbers, WINMAC_METAL_WHOLE_PRIMITIVES=$on" WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=1 programs 3000
    look "the same with the limit" WINMAC_METAL_DIRECT_INDIRECT_COMPUTE=3 limit 1000
    for metal in 4 3; do
        look "draws through Metal $metal, WINMAC_METAL_WHOLE_PRIMITIVES=$on" WINMAC_METAL4=$((metal - 3)) draws $metal
        grep -q skipped "$tmp/out" || said "the most memory has told a draw so far: 28 vertices with all instances, 0 groups for a mesh draw, $((7 * on)) instances for one without a whole primitive"
    done
done
echo "Metal draw numbers tests passed"
