#!/bin/sh
# Ray tracing structures on the older way to the GPU (tools/metal/bridge/build-order.h): none is copied, measured or built upon in the encoder that builds it, for the commands of such an encoder have no order.
# With WINMAC_RT_FENCE_SPLIT=0 it is as it was. The bridge's own text with made-up encoders, and a book of who has waited for whom. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-build-order.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

# Each of the four commands says what it reads and writes before it asks for an encoder.
order="$(grep -A1 '^ *ACCEL_ORDER(' "$bridge" | grep -v '^--' | tr -s ' \n' ' ')"
[ "$order" = " ACCEL_ORDER(0, o[0]) ACCEL ACCEL_ORDER(0, o[0]) ACCEL ACCEL_ORDER(o[1], o[0]) ACCEL ACCEL_ORDER(o[0], o[1] + o[2]) ACCEL " ] || { echo "FAILED: $order"; exit 1; }
[ "$(grep -c '^ *ACCEL$' "$bridge")" = 4 ] || { echo "FAILED: a structure command without its order"; exit 1; }

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
typedef unsigned long long u64;
@interface Fence : NSObject { @public int behind; } @end        // everything up to this encoder is done for whoever waits for it
@implementation Fence @end
@interface Device : NSObject @end
@implementation Device
- (id)newFence { return [Fence new]; }
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o { (void)n; (void)o; return [NSObject new]; }
@end
#define device ((id<MTLDevice>)(id)the_device)
static Device *the_device;
static id<MTLFence> fence;
OBJC
    cat "$root/tools/metal/bridge/build-order.h"
    cat <<'OBJC'
#define IS(what, is) do { const int _v = (int)(what); if (_v != (is)) { printf("line %d: %s is %d, not %d\n", __LINE__, #what, _v, (is)); exit(1); } } while (0)
static uint32_t dice = 5;
static uint32_t any(uint32_t below) { dice = dice * 1664525 + 1013904223; return (dice >> 8) % below; }
enum { MOST = 300, NAMES = 24 };
static int encoders, same_fence, lost, needless;        // how many there were; those that waited for the fence they update; those that begin before the one ahead of them is done; those begun for nothing
@interface Encoder : NSObject { @public int number, up_to; id waited; } @end    // up_to: it begins behind all encoders up to this one; -1: it waits for none
@implementation Encoder
- (void)waitForFence:(id)f { waited = f; up_to = ((Fence *)f)->behind; }
- (void)updateFence:(id)f { if (waited == f) same_fence++; ((Fence *)f)->behind = number; }
- (void)fillBuffer:(id)b range:(NSRange)r value:(uint8_t)v { (void)b; (void)r; (void)v; }
- (void)setLabel:(NSString *)s { (void)s; }
- (void)endEncoding { if (up_to != number - 1) lost++; }
@end
@interface Order : NSObject @end
@implementation Order
- (id)encoder { Encoder *e = [Encoder new]; e->number = ++encoders; e->up_to = -1; return e; }
- (id)blitCommandEncoder { return [self encoder]; }
- (id)accelerationStructureCommandEncoder { return [self encoder]; }
@end
struct command { u64 kind, r, s; int encoder; };
enum { K_BUILD_BOTTOM = 29, K_BUILD_TOP, K_RT_COPY = 34, K_RT_SIZE };

static int touch(const struct command *a, const struct command *b) { return a->s == b->s || a->s == b->r || (a->r && a->r == b->s); }
// Commands on a few structures, some with work of another kind between them. Returns how many pairs of one encoder touch the same thing, one of them writing.
static int run(int commands_n, int names, int *parts)
{
    static struct command c[MOST];
    id<MTLCommandBuffer> commands = (id)[Order new];
    id<MTLAccelerationStructureCommandEncoder> accel = nil;
    struct bo_enc bo_enc = {0};
    id gt_cur = nil, enc_notes = nil;
    int wrong = 0, other = 0;                           // other: work of another kind came ahead of this command
    encoders = same_fence = lost = 0;
    ((Fence *)(id)fence)->behind = 0;
#define ACCEL if (!accel) { accel = [commands accelerationStructureCommandEncoder]; [accel waitForFence:fence]; }
OBJC
    sed -n '/^#define END_ACCEL if/,/} }$/p; /^#define ACCEL_ORDER(/p' "$bridge"
    cat <<'OBJC'
    for (int i = 0; i < commands_n; i++) {
        static const u64 kinds[] = { K_BUILD_BOTTOM, K_BUILD_BOTTOM, K_BUILD_BOTTOM, K_BUILD_TOP, K_RT_COPY, K_RT_COPY, K_RT_SIZE };
        const u64 kind = kinds[any(7)], a = 1 + any(names), b = 1 + (a + any(names - 1)) % names;
        c[i] = (struct command){ kind, kind == K_RT_COPY || kind == K_RT_SIZE ? a : 0, kind == K_RT_SIZE ? 1000 + 8 * any(names) : b, 0 };
        ACCEL_ORDER(c[i].r, c[i].s)
        ACCEL
        c[i].encoder = ((Encoder *)(id)accel)->number;
        for (int j = i - 1; j >= 0 && c[j].encoder == c[i].encoder; j--) wrong += touch(&c[j], &c[i]);
        if (i && !other && c[i].encoder != c[i - 1].encoder) {                  // did it have to begin another one?
            int need = c[i].kind != c[i - 1].kind, held = 0;
            for (int j = i - 1; j >= 0 && c[j].encoder == c[i - 1].encoder; j--) { need |= touch(&c[j], &c[i]); held += 1 + (c[j].r != 0); }
            needless += !need && held <= 126;
        }
        other = any(9) == 0;
        if (other) { END_ACCEL }
    }
    END_ACCEL
    (void)gt_cur; (void)enc_notes;
    *parts = encoders;
    return wrong;
}

int main(void)
{
    const char *const set = getenv("WINMAC_RT_FENCE_SPLIT");
    const int on = !set || atoi(set);
    the_device = [Device new];
    fence = [device newFence];
    bo_make();
    IS(bo_fence != nil, on);
    int wrong = 0, parts = 0, all = 0;
    for (int round = 0; round < 3000; round++) @autoreleasepool {
        wrong += run(2 + (int)any(MOST - 2), 3 + (int)any(NAMES), &parts);
        all += parts;
        IS(lost, 0);                                    // every encoder still waits for everything ahead of it
        if (on) IS(same_fence, 0);
        else IS(same_fence, parts);
    }
    if (on) IS(wrong, 0);
    else IS(wrong > 1000, 1);
    IS(needless, 0);                                    // each one costs time
    if (on) {                                           // what does not depend on each other stays in one encoder, up to what the list holds; and none is written behind its end
        struct bo_enc e = {0};
        for (u64 i = 1; i <= 100; i++) { IS(bo_ends(&e, K_BUILD_BOTTOM, 0, i), 0); bo_note(&e, K_BUILD_BOTTOM, 0, i); }
        IS(bo_ends(&e, K_BUILD_TOP, 0, 500), 1);        // the top level comes behind them
        IS(bo_ends(&e, K_BUILD_BOTTOM, 0, 50), 1);      // the same one again
        for (u64 i = 101; i < 1000; i++) bo_note(&e, K_RT_COPY, i, 2000 + i);       // Metal gave no encoder
        IS(e.n, 128); IS(e.kind, K_RT_COPY);
        IS(bo_ends(&e, K_RT_COPY, 5000, 5001), 1);
    }
    printf("ok, WINMAC_RT_FENCE_SPLIT=%s: %d pairs in one encoder that need each other, %d encoders\n", set ? set : "(unset)", wrong, all);
    return 0;
}
OBJC
} > "$tmp/check.m"
xcrun clang -fobjc-arc -Wall -Wextra -Werror -Wno-unused-parameter -Wno-objc-method-access -Wno-incomplete-implementation -O1 -framework Foundation "$tmp/check.m" -o "$tmp/check"
unset WINMAC_RT_FENCE_SPLIT
"$tmp/check"
WINMAC_RT_FENCE_SPLIT=1 "$tmp/check"
WINMAC_RT_FENCE_SPLIT=0 "$tmp/check" 2>/dev/null
