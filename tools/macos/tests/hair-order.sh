#!/bin/sh
# What the bridge binds for pixel programs in raster order (WINMAC_HAIR_ORDER): its own text, with a made-up device, table and pass. No GPU is asked for anything.
# Metal's converter takes the address of the word that puts them in order from fragment buffer 5. Address 0 has to be there, with the switch, on both of the bridge's ways, and
# without it nothing.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-hair-order.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

# The table exists by then.
line() { grep -nF "$1" "$bridge" | cut -d: -f1; }
[ "$(line '    if (hair_order_on()) {')" -gt "$(line '    m4_arg_f = af;')" ]
{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
typedef unsigned long long u64;
#define NEED(what) do { if (!(what)) { printf("line %d: %s\n", __LINE__, #what); exit(1); } } while (0)
@interface Buffer : NSObject
@property NSData *holds;
@end
@implementation Buffer
- (MTLGPUAddress)gpuAddress { return (MTLGPUAddress)(__bridge void *)self; }
@end
@interface Device : NSObject
@end
@implementation Device
- (id)newBufferWithBytes:(const void *)b length:(NSUInteger)n options:(MTLResourceOptions)o { Buffer *made = [Buffer new]; made.holds = [NSData dataWithBytes:b length:n]; return made; }
@end
// Where the program finds what: a table's addresses, a pass's bytes.
@interface Bound : NSObject
@property NSMutableDictionary<NSNumber *, NSData *> *at;
@end
static NSMutableSet *resident;
@implementation Bound
- (void)setAddress:(MTLGPUAddress)a atIndex:(NSUInteger)i { Buffer *b = (__bridge Buffer *)(void *)a; NEED([resident containsObject:b]); _at[@(i)] = b.holds; }
- (void)setFragmentBytes:(const void *)b length:(NSUInteger)n atIndex:(NSUInteger)i { _at[@(i)] = [NSData dataWithBytes:b length:n]; }
@end
static id device;
static id<MTL4ArgumentTable> m4_arg_f;
static void make_resident(id b) { [resident addObject:b]; }
OBJC
    sed -n '/^static int hair_order_on(void)$/,/^enum { HAIR_ORDER_AT = /p' "$bridge"
    echo 'static void metal4(void)'
    echo '{'
    sed -n '/^    if (hair_order_on()) {$/,/^    }$/p' "$bridge"
    echo '}'
    echo 'static void metal3(id<MTLRenderCommandEncoder> render)'
    echo '{'
    grep -F 'if (hair_order_on()) [render ' "$bridge"
    echo '}'
    cat <<'OBJC'
int main(int argc, char **argv)
{
    @autoreleasepool {
        device = [Device new];
        resident = [NSMutableSet new];
        Bound *four = [Bound new], *three = [Bound new];
        four.at = [NSMutableDictionary new];
        three.at = [NSMutableDictionary new];
        m4_arg_f = (id)four;
        metal4();
        metal3((id)three);
        const u64 none = 0;
        NSDictionary *want = argc > 1 ? @{ @5 : [NSData dataWithBytes:&none length:sizeof none] } : @{};
        NEED([four.at isEqual:want]);
        NEED([three.at isEqual:want]);
    }
    return 0;
}
OBJC
} > "$tmp/check.m"

xcrun clang -fobjc-arc -Wall -Werror -Wno-unguarded-availability-new -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
WINMAC_HAIR_ORDER=1 "$tmp/check" bound
WINMAC_HAIR_ORDER=0 "$tmp/check"
env -u WINMAC_HAIR_ORDER "$tmp/check"
echo "hair-order: address 0 is at fragment buffer 5 with the switch, and nothing without it"
