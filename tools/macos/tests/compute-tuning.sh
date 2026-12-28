#!/bin/sh
# What Metal is told about the title's compute programs (tools/metal/bridge/compute-tuning.h, WINMAC_METAL_FWD_PROGRESS and WINMAC_METAL_CONTENTION_RELIEF): the bridge's own text makes
# two small pipelines, on both of its ways, and Metal says what it got. The pipelines are compiled and never run. Before macOS 27 the switches do nothing, and that is looked at everywhere.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-compute-tuning.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check" "$tmp/check-old" "$tmp/said"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <objc/runtime.h>
#include <stdatomic.h>
typedef unsigned long long u64;
static u64 now_ns(void) { return 0; }
#ifdef BEFORE_27
// A descriptor and a pipeline that do not know these two properties
@interface OldDescriptor : NSObject
@property id computeFunction, binaryArchives;
@end
@implementation OldDescriptor
- (id)copy { return self; }
@end
@interface OldPipeline : NSObject
@end
@implementation OldPipeline
@end
@interface OldDevice : NSObject
@end
@implementation OldDevice
- (id)newComputePipelineStateWithDescriptor:(OldDescriptor *)d options:(NSUInteger)o reflection:(id *)r error:(NSError **)e { return [OldPipeline new]; }
- (id)newComputePipelineStateWithFunction:(id)f error:(NSError **)e { return [OldPipeline new]; }
@end
#define MTLComputePipelineDescriptor OldDescriptor
static OldDevice *device;
#else
static id<MTLDevice> device;
#endif
// What stands around the piece of make_pipeline
struct pipeline_args { u64 build_us; };
static int prepared;                                                    // whether there is an archive, as in every session of the game
static id<MTLBinaryArchive> archive;
static NSArray *binary_archives_ro;
static int archive_write_on, added, plain;
static id archive_save_queue;
static int use_binary_archive(void) { return prepared; }
static void archive_enqueue_add(MTLComputePipelineDescriptor *d) { added++; if (archive) assert([archive addComputePipelineFunctionsWithDescriptor:(id)d error:nil]); }
#define RETRY_COMPILE(what, make) do { } while (0)
OBJC
    cat "$root/tools/metal/bridge/compute-tuning.h"
    echo 'static id<MTLComputePipelineState> made(id<MTLFunction> function, NSError **why)'
    echo '{'
    echo '        struct pipeline_args args, *a = &args; u64 t = 0; NSError *error = nil;'
    # From the bridge: how make_pipeline makes the pipeline
    sed -n '/^static NTSTATUS make_pipeline/,/^}/p' "$root/tools/macos/metal-bridge.sh" |
        sed -n '/id<MTLComputePipelineState> pipeline = nil;/,/a->build_us = /p' |
        sed -e 's/archive_enqueue_add(^BOOL(NSError \*\*e) { return \[binary_archive addComputePipelineFunctionsWithDescriptor:cdc error:e\]; });/archive_enqueue_add(cdc);/' \
            -e 's/pipeline = \[device newComputePipelineStateWithFunction:function error:&error\];/{ plain++; & }/'
    echo '        if (error) *why = error;'
    echo '        return pipeline;'
    echo '}'
    cat <<'OBJC'
static int value(id o, const char *key) { return [[o valueForKey:@(key)] intValue]; }
static int found(id<MTLFunction> f, int progress, int relief)           // whether the archive has a pipeline that fits
{
    MTLComputePipelineDescriptor *d = [MTLComputePipelineDescriptor new];
    d.computeFunction = f;
    d.binaryArchives = @[archive];
    if (progress) [d setValue:@(progress) forKey:@"forwardProgressUsage"];
    if (relief) [d setValue:@(relief) forKey:@"contentionRelief"];
    return [device newComputePipelineStateWithDescriptor:(id)d options:MTLPipelineOptionFailOnBinaryArchiveMiss reflection:nil error:nil] != nil;
}

int main(int argc, char **argv)
{
    assert(argc == 3);
    const int progress = atoi(argv[1]), relief = atoi(argv[2]);         // what is to come of the switches
    @autoreleasepool {
#ifdef BEFORE_27
        device = [OldDevice new];
        const int knows = 0;
        id<MTLFunction> f[2] = {(id)[NSObject new], (id)[NSObject new]};
#else
        device = MTLCreateSystemDefaultDevice();
        if (!device) { puts("compute tuning: no graphics chip here, left out"); return 0; }
        const int knows = [[MTLComputePipelineDescriptor new] respondsToSelector:sel_registerName("setForwardProgressUsage:")];
        NSError *e = nil;
        id<MTLLibrary> l = [device newLibraryWithSource:@"#include <metal_stdlib>\nusing namespace metal;\n"
            "kernel void none(device uint *o [[buffer(0)]], uint i [[thread_position_in_grid]]) { o[i] = i; }\n"
            "kernel void lock(device atomic_uint *o [[buffer(0)]], uint i [[thread_position_in_grid]]) {\n"
            "    for (uint n = 0; n < 4096; n++) {\n"
            "        uint want = 0;\n"
            "        if (atomic_compare_exchange_weak_explicit(o, &want, i + 1, memory_order_relaxed, memory_order_relaxed)) break;\n"
            "    }\n"
            "    atomic_store_explicit(o, 0, memory_order_relaxed);\n"
            "}\n" options:nil error:&e];
        if (!l) { puts(e.localizedDescription.UTF8String); return 1; }
        id<MTLFunction> f[2] = {[l newFunctionWithName:@"none"], [l newFunctionWithName:@"lock"]};
#endif
        const int on = progress || relief;
        for (int way = 0; way < 3; way++) {                             // without an archive, with an empty one, with one that has the pipelines as ever
            prepared = way > 0;
            archive_write_on = way > 0;
            archive_save_queue = way > 0 ? @1 : nil;
            binary_archives_ro = nil;
            archive = nil;
#ifndef BEFORE_27
            if (way) archive = [device newBinaryArchiveWithDescriptor:[MTLBinaryArchiveDescriptor new] error:nil];
#endif
            if (way == 2 && archive) {
                for (int i = 0; i < 2; i++) {
                    MTLComputePipelineDescriptor *d = [MTLComputePipelineDescriptor new];
                    d.computeFunction = f[i];
                    assert([archive addComputePipelineFunctionsWithDescriptor:(id)d error:nil]);
                }
                binary_archives_ro = @[archive];
            }
            added = plain = 0;
            for (int i = 0; i < 2; i++) {
                NSError *why = nil;
                id<MTLComputePipelineState> p = made(f[i], &why);
                if (!p) { puts(why.localizedDescription.UTF8String); return 1; }
                if (progress) assert(value(p, "forwardProgressUsage") == progress);
                tune_say(p, 0x1234 + (u64)i);
            }
            assert(plain == (way == 0 && !on ? 2 : 0));                 // without the switches the way without an archive is the one it always was
            assert(tune_progress == progress && tune_relief == relief);
            // The ready ones fit whatever is said about waiting, and not without the relief. What was built then lies beside them
            if (way == 1 || (way == 2 && !archive)) assert(added == 2);
            if (way == 2 && archive) {
                assert(added == (relief ? 2 : 0));
                for (int i = 0; i < 2; i++) assert(found(f[i], 0, 0));
                if (knows) for (int i = 0; i < 2; i++) assert(found(f[i], 1, 0) && found(f[i], 2, 0) && found(f[i], 0, 1) == relief && found(f[i], 2, 1) == relief);
            }
        }
        // The descriptor itself: only what was asked for is said
        MTLComputePipelineDescriptor *d = [MTLComputePipelineDescriptor new];
        tune_set(d);
        if (knows) assert(value(d, "forwardProgressUsage") == progress && value(d, "contentionRelief") == relief);
        printf("compute tuning: %s, progress %d, relief %d\n", knows ? "macOS 27" : "before macOS 27", progress, relief);
    }
    return 0;
}
OBJC
} > "$tmp/check.m"

for old in "" -old; do
    clang -fobjc-arc -Wall -Wno-unused-function -Werror ${old:+-DBEFORE_27} -framework Foundation -framework Metal -o "$tmp/check$old" "$tmp/check.m"
done
# check SWITCHES PROGRAM PROGRESS RELIEF WORDS...: runs it with these switches and looks for the words in what it says on the way, or that they are not there (!)
check() {
    switches=$1; program=$2; p=$3; r=$4; shift 4
    # shellcheck disable=SC2086
    env $switches "$tmp/$program" "$p" "$r" 2> "$tmp/said" || { cat "$tmp/said"; exit 1; }
    for words in "$@"; do
        case $words in
            !*) if grep -qF -- "${words#!}" "$tmp/said"; then echo "should not be there: ${words#!}"; cat "$tmp/said"; exit 1; fi ;;
            *) grep -qF -- "$words" "$tmp/said" || { echo "missing: $words"; cat "$tmp/said"; exit 1; } ;;
        esac
    done
}
unset WINMAC_METAL_FWD_PROGRESS WINMAC_METAL_CONTENTION_RELIEF
f=WINMAC_METAL_FWD_PROGRESS c=WINMAC_METAL_CONTENTION_RELIEF n=00000000
if [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 27 ]; then
    check "" check 0 0 "compute program ${n}00001234: forward progress" "Metal's own choice" "!is not known" "!needs macOS" "!relief"
    check "$f= $c=0" check 0 0 "Metal's own choice" "!is not known" "!relief"
    check "$f=2" check 2 0 "${n}00001234: forward progress 2 (SIMD groups in parallel), as $f says" "!relief"
    if [ -s "$tmp/said" ]; then [ "$(grep -c 'forward progress' "$tmp/said")" = 1 ]; fi
    check "$f=1" check 1 0 "forward progress 1 (weak), as $f says"
    check "$c=1" check 0 1 "Metal's own choice; built without contention relief"
    check "$f=2 $c=1" check 2 1 "as $f says; built without contention relief"
    check "$f=3 $c=2" check 0 0 "$f=3 is not known, Metal decides" "$c=2 is not known, Metal decides" "Metal's own choice"
    check "$f=21" check 0 0 "$f=21 is not known"
    check "$f=on" check 0 0 "$f=on is not known"
fi
check "" check-old 0 0 "!winmac_metal"
check "$f=2 $c=1" check-old 0 0 "$f=2 needs macOS 27, it does nothing here" "$c=1 needs macOS 27, it does nothing here"
echo "compute-tuning.sh: all good"
