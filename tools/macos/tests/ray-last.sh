#!/bin/sh
# How far the GPU had come in an order that it lost, by the words of the tiny programs ahead of rays (tools/metal/bridge/ray-last.h). The bridge's own text with made-up orders: the GPU gets the same commands as
# before, only another address, and what is read back says between which two places it stood. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-ray-last.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <os/lock.h>
#include <stdatomic.h>
typedef unsigned long long u64;
static u64 now_ns(void) { return 1; }
static int nq_da = 1;
static _Atomic int hf_ohne_strahlen;
static const char *er_name(long code) { (void)code; return NULL; }
static id device;
static int resident;
static void make_resident(id a) { assert(a); resident++; }
static u64 m4_ph_get(u64 h) { return h; }
static uint32_t m4_ph_marks(u64 h) { (void)h; return 0; }
static u64 last_serial = 499;
OBJC
    cat "$root/tools/metal/bridge/ray-start.h" "$root/tools/metal/bridge/program-marks.h" "$root/tools/metal/bridge/order-programs.h"
    grep '^static uint32_t m4_cb_bb_ring = 0;' "$bridge"
    cat "$root/tools/metal/bridge/ray-last.h"
    cat <<'OBJC'
static void hg_turns_set(int on) { (void)on; }
static char said[4096];
static void hf_sag(const char *form, ...) { va_list l; va_start(l, form); vsnprintf(said + strlen(said), sizeof said - strlen(said), form, l); va_end(l); }
// ---- a GPU that writes down what it is told, and runs as many of the tiny programs as it is asked to ----
static char book[4096];
static u64 told[4096];                              // the address each tiny program had when it was begun
static int programs;
@interface Buffer : NSObject { @public uint8_t *bytes; NSUInteger size, how; } @property (readonly) void *contents; @property (readonly) u64 gpuAddress; @end
@implementation Buffer - (void *)contents { return bytes; } - (u64)gpuAddress { return (u64)bytes; } @end
@interface Table : NSObject { @public u64 at; } @end
@implementation Table - (void)setAddress:(u64)a atIndex:(NSUInteger)i { assert(!i); at = a; } @end
@interface Pipe : NSObject @end
@implementation Pipe @end
@interface Library : NSObject @end
@implementation Library - (id)newFunctionWithName:(NSString *)n { return n; } @end
static Buffer *words;
@interface Device : NSObject @end
@implementation Device
- (id)newLibraryWithSource:(NSString *)s options:(id)o error:(NSError **)e { (void)s; (void)o; (void)e; return [Library new]; }
- (id)newComputePipelineStateWithFunction:(id)f error:(NSError **)e { (void)f; (void)e; return [Pipe new]; }
- (id)newBufferWithLength:(NSUInteger)n options:(MTLResourceOptions)o { words = [Buffer new]; words->bytes = malloc(n); memset(words->bytes, 0xee, n); words->size = n; words->how = o; return words; }
- (id)newArgumentTableWithDescriptor:(id)d error:(NSError **)e { (void)d; (void)e; return [Table new]; }
@end
@interface Encoder : NSObject { Table *table; } @end
@implementation Encoder
- (void)setComputePipelineState:(id)p { assert(p); strcat(book, "P"); }
- (void)setArgumentTable:(Table *)t { table = t; strcat(book, t ? "T" : "U"); }
- (void)dispatchThreadgroups:(MTLSize)g threadsPerThreadgroup:(MTLSize)t { assert(g.width * g.height * g.depth * t.width * t.height * t.depth == 1); strcat(book, "D"); told[programs++] = table->at; }
@end
// One pass of the title's, and ahead of its program with rays the tiny one
static void pass(int with_rays, u64 program)
{
    static Encoder *encoder;
    if (!encoder) encoder = [Encoder new];
    pl_begin(OP_COMPUTE, (struct pl_counts){ 0 });
    if (with_rays) assert(rs_step((id)encoder, nil, with_rays > 1));
    op_note(OP_COMPUTE, program, 0, 0);
}
static int hand_over(void) { const int at = (int)(m4_cb_bb_ring++ & 63); op_close(at); return at; }           // the order is made: its place
static void run(int from, int n) { for (int i = from; i < from + n; i++) *(uint32_t *)told[i] = 1; }
#define SAYS(text) do { if (strcmp(said, text)) { printf("line %d: %snot %s", __LINE__, said, text); return 1; } said[0] = 0; } while (0)

int main(void)
{
    @autoreleasepool {
        device = [Device new];
        // An order with three such places, the GPU came to the second. It has got the four commands that it always got for each, and nothing else
        pass(0, 0xa1); pass(1, 0xb1); pass(0, 0xa2); pass(1, 0xb2); pass(1, 0xb3); pass(0, 0xa3);
        int at = hand_over();
        assert(!strcmp(book, "PTDUPTDUPTDU") && programs == 3 && resident == 1 && words->how == (MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked));
        for (int i = 0; i < 3; i++) assert(!*(uint32_t *)told[i]);
        rl_say(at, 500, "main");
        SAYS("[winmac-hang] order of submission 500 (main queue): of the 3 checkpoints ahead of its rays the GPU had reached none. The first is in pass 2 of 6, ahead of program 00000000000000b1\n");
        run(0, 2);
        rl_say(at, 500, "main");
        SAYS("[winmac-hang] order of submission 500 (main queue): of the 3 checkpoints ahead of its rays the GPU had reached 2, the last in pass 4 of 6, ahead of program 00000000000000b2. "
             "The next is in pass 5 of 6, ahead of program 00000000000000b3\n");
        run(2, 1);
        rl_say(at, 500, "main");
        SAYS("[winmac-hang] order of submission 500 (main queue): of the 3 checkpoints ahead of its rays the GPU had reached all, the last in pass 5 of 6, ahead of program 00000000000000b3\n");
        // The next order of the same submission has none, and one whose place had another order before says nothing either
        pass(0, 0xa1);
        rl_say(hand_over(), 500, "main");
        SAYS("");
        rl_say(at, 501, "main"); rl_say(-1, 500, "main");
        SAYS("");
        // 63 others later its place is taken again: the words of that order begin at 0, and no two orders that the GPU can have at the same time share one
        for (int i = 0; i < 62; i++) { last_serial++; pass(1, 0xb1); hand_over(); }
        for (int i = 3; i < programs; i++) for (int k = 3; k < i; k++) assert(told[i] != told[k]);
        last_serial = 599;
        const int first = programs;
        pass(1, 0xb7);
        assert(hand_over() == at && told[first] == told[0] && !*(uint32_t *)told[first]);
        rl_say(at, 600, "main");
        SAYS("[winmac-hang] order of submission 600 (main queue): of the 1 checkpoint ahead of its rays the GPU had reached none. The first is in pass 1 of 1, ahead of program 00000000000000b7\n");
        // More of them than there is room for, and the longer program of WINMAC_M4_RAY_START=4, which does not write that word: each has its place in the memory, and none writes over another order's
        const int from = programs;
        for (int i = 0; i < 40; i++) pass(1, 0xc0);
        pass(2, 0xc0);
        at = hand_over();
        for (int i = from; i < programs; i++) assert(told[i] >= (u64)words->bytes && told[i] + 16 <= (u64)words->bytes + words->size && told[i] % 16 == (u64)words->bytes % 16);
        for (int i = from + 32; i < programs; i++) assert(told[i] == (u64)words->bytes + words->size - 16);
        run(from, 41);
        rl_say(at, 600, "main");
        SAYS("[winmac-hang] order of submission 600 (main queue): of the 32 checkpoints ahead of its rays the GPU had reached all, the last in pass 32 of 41, ahead of program 00000000000000c0. "
             "For 8 more behind them there was no room\n");
        printf("ok: the words of a lost order say how far the GPU had come, and it is told nothing more than before\n");
    }
    return 0;
}
OBJC
} > "$tmp/check.m"
xcrun clang -fobjc-arc -Wall -Wextra -Wno-unused-function -Wno-unused-parameter -Wno-unused-variable -Wno-sign-compare -Wno-objc-method-access -mmacosx-version-min=26.0 -O1 -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
unset WINMAC_M4_RAY_START WINMAC_M4_TRIAL
"$tmp/check"
# It is read when an order is lost, and when one never comes back
[ "$(grep -c 'if (!never_ran) rl_say(bb_slot, teil_von, zt_schlange(schlange));' "$bridge")" = 1 ]
[ "$(grep -c '^#define HF_MEHR(bb, ring, schlange) do { rl_say(bb, a->serie, zt_schlange(schlange)); ' "$bridge")" = 1 ]
