#!/bin/sh
# Converted shaders are used in their files, without a copy in memory (tools/metal/bridge/shader-file.h, WINMAC_METAL_IR_MAPPED): the bridge's own text with made-up files and a made-up
# Metal that only takes the bytes. No GPU is asked for anything.
#
#   shader-file.sh metal FOLDER [HOW MANY]      with Apple's Metal, to see what it does with them: makes libraries and functions out of the .ir files in FOLDER, once from copies and once in
#                                               place, compares them, and says what each way takes. It opens the GPU but gives it no work. Never without these words
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-shader-file.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check" "$tmp/one.ir" "$tmp/new.ir" "$tmp/said"; rmdir "$tmp"' EXIT

# Every library of a converted shader goes this way, and a file of the cache only ever gets its name when it is written.
[ "$(grep -c 'newLibraryWithData:data' "$bridge")" = 2 ]
[ "$(grep -c '= shader_library(' "$bridge")" = 2 ]
grep -q 'if (\[out_blob writeToFile:tmp atomically:NO\]) {' "$bridge"
grep -q 'rename(tmp.UTF8String, file_path.UTF8String);' "$bridge"
if grep -n 'writeToFile:file_path' "$bridge"; then echo "this writes into a file that may be mapped"; exit 1; fi

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <libproc.h>
#include <mach/mach.h>
#include <stdatomic.h>
#include <sys/stat.h>
#include <unistd.h>
typedef unsigned long long u64;
OBJC
    cat "$root/tools/metal/bridge/shader-file.h"
    cat <<'OBJC'
static double footprint(void)           // MB, what macOS counts as this program's own
{
    task_vm_info_data_t v;
    mach_msg_type_number_t n = TASK_VM_INFO_COUNT;
    assert(!task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&v, &n));
    return v.phys_footprint / 1e6;
}
static const void *place(dispatch_data_t d)
{
    __block const void *at = NULL;
    dispatch_data_apply(d, ^bool(dispatch_data_t r, size_t o, const void *b, size_t n) { assert(!at); at = b; return true; });
    return at;
}
static NSString *file_at(const void *p)        // the file whose pages these are, "" if they are the program's own
{
    char name[4096] = "";
    int n = proc_regionfilename(getpid(), (u64)p, name, sizeof name);
    return n > 0 ? [[NSString alloc] initWithBytes:name length:n encoding:NSUTF8StringEncoding] : @"";
}
static NSData *made_up(size_t n, int seed)
{
    NSMutableData *d = [NSMutableData dataWithLength:n];
    for (size_t i = 0; i < n; i++) ((uint8_t *)d.mutableBytes)[i] = (uint8_t)(i * 31 % 251 + seed);
    return d;
}
static void let_go(long long soll)              // Metal's side lets go on another thread
{
    for (int i = 0; i < 500 && atomic_load(&shader_held) != soll; i++) usleep(10000);
    if (atomic_load(&shader_held) != soll) { printf("%lld are still held, not %lld\n", atomic_load(&shader_held), soll); exit(1); }
}

static void with_metal(NSString *folder, int most)
{
    id<MTLDevice> device = MTLCreateSystemDefaultDevice();
    assert(device);
    NSMutableArray *kept = [NSMutableArray new];
    int n = 0, functions = 0;
    double before = footprint();
    unsigned long sum = 5381;
    for (NSString *name in [[[NSFileManager defaultManager] contentsOfDirectoryAtPath:folder error:NULL] sortedArrayUsingSelector:@selector(compare:)]) @autoreleasepool {
        if (![name hasSuffix:@".ir"] || n >= most) continue;
        NSData *blob = shader_file([folder stringByAppendingPathComponent:name]);
        uint32_t h[4];
        if (blob.length < 16) continue;
        memcpy(h, blob.bytes, 16);
        NSString *entry = [[NSString alloc] initWithBytes:(const char *)blob.bytes + 16 length:h[1] encoding:NSUTF8StringEncoding];
        __block NSError *e = nil;
        id<MTLLibrary> lib = shader_library(blob, (size_t)16 + h[1] + h[2], h[3], 1, ^id(dispatch_data_t data) { return [device newLibraryWithData:data error:&e]; });
        if (!lib) { printf("%s: %s\n", name.UTF8String, e.localizedDescription.UTF8String); exit(1); }
        for (NSString *f in lib.functionNames) for (const char *c = f.UTF8String; *c; c++) sum = sum * 33 + (unsigned char)*c;
        id<MTLFunction> f = [lib newFunctionWithName:entry];
        if (f) { functions++; sum = sum * 33 + f.functionType; [kept addObject:f]; }          // as in the game: the function stays, the library need not
        n++;
    }
    printf("%d libraries, %d functions, names %lx\n", n, functions, sum);
    fprintf(stderr, "%s: the program takes %.0f MB more; Metal still has %lld of them with %.0f MB\n", shader_mapped_on() ? "in place" : "copied", footprint() - before,
            atomic_load(&shader_held), atomic_load(&shader_held_bytes) / 1e6);
}

int main(int argc, char **argv)
{
    if (argc > 2) { with_metal(@(argv[1]), atoi(argv[2])); return 0; }
    NSString *one = @(argv[1]), *new = [one.stringByDeletingLastPathComponent stringByAppendingPathComponent:@"new.ir"];
    const int mapped = !getenv("WINMAC_METAL_IR_MAPPED");
    assert(shader_mapped_on() == mapped);
    assert(!shader_file(@"/nowhere/at all.ir").length);
    // Small and large files, and a library that begins at any address
    for (NSNumber *size in @[@1, @77, @16383, @16384, @16385, @700001]) for (size_t at = 0; at < 18; at += size.intValue > 20 ? 1 : 20) {
        dispatch_data_t taken;
        NSData *soll = made_up(size.unsignedLongValue, 1);
        const size_t len = soll.length - at;
        @autoreleasepool {
            assert([soll writeToFile:one atomically:NO]);
            __block dispatch_data_t given;
            id got = shader_library(shader_file(one), at, len, 1, ^id(dispatch_data_t data) { given = data; return @"library"; });
            assert([got isEqual:@"library"] && dispatch_data_get_size(given) == len);
            taken = given;
        }
        assert(atomic_load(&shader_held) == mapped && atomic_load(&shader_held_bytes) == (mapped ? (long long)len : 0));
        assert([file_at(place(taken)) hasSuffix:@"/one.ir"] == mapped);
        // Another file takes its name, and that one is deleted: what Metal has stays what it was
        assert([made_up(soll.length, 9) writeToFile:new atomically:NO]);
        assert(!rename(new.UTF8String, one.UTF8String));
        assert(!memcmp(place(taken), (const char *)soll.bytes + at, len));
        unlink(one.UTF8String);
        assert(!memcmp(place(taken), (const char *)soll.bytes + at, len));
        taken = nil;
        let_go(0);
        assert(!atomic_load(&shader_held_bytes));
    }
    // Bytes that are in memory anyway (a shader converted just now) are not copied either, and stay as long
    @autoreleasepool {
        __block dispatch_data_t given;
        const void *from;
        __weak NSData *gone;
        @autoreleasepool {
            NSData *bytes = made_up(5000, 3);
            from = bytes.bytes, gone = bytes;
            shader_library(bytes, 0, bytes.length, 0, ^id(dispatch_data_t data) { given = data; return @1; });
        }
        assert((place(given) == from) == mapped && (gone != nil) == mapped);
        assert(((const uint8_t *)place(given))[1] == 34);
        given = nil;
        let_go(0);
        for (int i = 0; i < 500 && gone; i++) usleep(10000);
        assert(!gone);
    }
    // What it is for: a session holds thousands of them
    enum { MANY = 4000, SIZE = 23000 };
    assert([made_up(SIZE, 5) writeToFile:one atomically:NO]);
    NSMutableArray *kept = [NSMutableArray new];
    const double before = footprint();
    unsigned long sum = 0;
    for (int i = 0; i < MANY; i++) @autoreleasepool {
        shader_library(shader_file(one), 13, SIZE - 13, 1, ^id(dispatch_data_t data) { [kept addObject:data]; return data; });
        for (int k = 0; k < SIZE - 13; k += 4096) sum += ((const uint8_t *)place(kept.lastObject))[k];
    }
    const double took = footprint() - before;
    printf("%d shaders of 23 KB, %s: %.0f MB of the program's own memory\n", MANY, mapped ? "in their files" : "copied", took);
    assert(sum && (mapped ? took < 20 : took > 60));
    [kept removeAllObjects];
    let_go(0);
    // Metal refuses one, but not as a copy: from then on all are copied, and the log says so once
    if (mapped) for (int i = 0; i < 3; i++) @autoreleasepool {
        __block int asked = 0;
        id got = shader_library(shader_file(one), 13, SIZE - 13, 1, ^id(dispatch_data_t data) { asked++; return [file_at(place(data)) hasSuffix:@"/one.ir"] ? nil : @"library"; });
        assert([got isEqual:@"library"] && asked == (i ? 1 : 2) && !shader_mapped_on());
    }
    // One that is broken stays broken, with either
    assert(!shader_library(made_up(100, 1), 0, 100, 1, ^id(dispatch_data_t data) { return nil; }));
    let_go(0);
    return 0;
}
OBJC
} > "$tmp/check.m"
/usr/bin/clang -O2 -fobjc-arc -Wall -Wno-unused-function -mmacosx-version-min=15.0 -o "$tmp/check" "$tmp/check.m" -framework Foundation -framework Metal

if [ "${1:-}" = metal ]; then
    [ -d "${2:-}" ] || { echo "usage: $0 metal FOLDER [HOW MANY]" >&2; exit 2; }
    copied="$(WINMAC_METAL_IR_MAPPED=0 "$tmp/check" "$2" "${3:-3000}")"
    placed="$("$tmp/check" "$2" "${3:-3000}")"
    [ "$copied" = "$placed" ] || { echo "not the same: $copied, and $placed" >&2; exit 1; }
    echo "the same both ways: $placed"
    exit
fi
unset WINMAC_METAL_IR_MAPPED
WINMAC_METAL_IR_MAPPED=0 "$tmp/check" "$tmp/one.ir" 2> "$tmp/said"
[ ! -s "$tmp/said" ]                                # with copies the log is as it was
"$tmp/check" "$tmp/one.ir" 2> "$tmp/said"
[ "$(grep -c 'converted shaders are used in their files' "$tmp/said")" = 1 ]        # once a minute at most
[ "$(grep -c 'takes a converted shader only as a copy' "$tmp/said")" = 1 ]
echo "converted shaders in their files: ok"
