// SPDX-License-Identifier: GPL-3.0-or-later
// gleich.m: does this Mac's compiler really make the same machine code out of two programs that say the same in two ways?
// Tiny programs written for this purpose. They are only built, nothing runs on the graphics chip. No shader of any game is read, contained or built.
//
//   gleich FOLDER      builds every program twice and writes FOLDER/NAME.whole and FOLDER/NAME.point, each a pipeline archive with one program;
//                      beweisen.py compares the machine code in them
//
// same_...   reads a buffer with a number format as whole numbers and as numbers with a point: has to be the same code (optimizer step "raute")
// other_...  is really something else for the two kinds: has to be different code, otherwise the comparison would be blind
//
// Output: one JSON object per pair.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>

static NSString *const KERNELS = @R"MSL(
#include <metal_stdlib>
using namespace metal;
struct Heap { array<texture_buffer<T>, 8> b [[id(0)]]; };
struct Writable { texture_buffer<T, access::read_write> b [[id(0)]]; };
#define PROGRAM(name, body) kernel void name(device uint4 *o [[buffer(0)]], constant Heap &h [[buffer(1)]], constant Writable &w [[buffer(2)]], \
        constant uint *c [[buffer(3)]], uint i [[thread_position_in_grid]]) { body }
#define BITS(x) as_type<uint4>(x)
PROGRAM(same_all, o[i] = BITS(h.b[0].read(i));)
PROGRAM(same_first, o[i].x = BITS(h.b[0].read(i)).x;)
PROGRAM(same_last, o[i].x = BITS(h.b[0].read(i)).w;)
PROGRAM(same_outside, o[i] = BITS(h.b[0].read(0xffffffffu)) + BITS(h.b[1].read(c[0]));)
PROGRAM(same_any_buffer, o[i] = BITS(h.b[c[0] & 7u].read(c[1]));)
PROGRAM(same_writable, o[i] = BITS(w.b.read(i));)
PROGRAM(same_many, uint4 s = 0; for (uint k = c[0]; k < c[1]; k++) s ^= BITS(h.b[0].read(k)) + BITS(h.b[1].read(s.x + i)); o[i] = s;)
PROGRAM(same_way, if (c[0] > i) { uint4 a = BITS(h.b[0].read(i)); o[a.x & 15u].x = a.y; } else o[i] = BITS(h.b[2].read(i + 1u));)
PROGRAM(other_sum, o[i] = BITS(h.b[0].read(i) + h.b[1].read(i));)
PROGRAM(other_write, w.b.write(vec<T, 4>(c[0]), i); o[i] = 0u;)
)MSL";

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) { fprintf(stderr, "gleich FOLDER\n"); return 2; }
        NSURL *folder = [NSURL fileURLWithPath:@(argv[1]) isDirectory:YES];
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        for (NSString *kind in @[ @"whole", @"point" ]) {
            NSError *err = nil;
            MTLCompileOptions *o = [MTLCompileOptions new];
            o.mathMode = MTLMathModeSafe;
            o.preprocessorMacros = @{ @"T": [kind isEqual:@"whole"] ? @"int" : @"float" };
            id<MTLLibrary> lib = [dev newLibraryWithSource:KERNELS options:o error:&err];
            if (!lib) { printf("{\"error\":\"the programs do not compile\"}\n"); fprintf(stderr, "%s\n", err.localizedDescription.UTF8String); return 3; }
            for (NSString *name in [lib.functionNames sortedArrayUsingSelector:@selector(compare:)]) {
                id<MTLBinaryArchive> archive = [dev newBinaryArchiveWithDescriptor:[MTLBinaryArchiveDescriptor new] error:&err];
                MTLComputePipelineDescriptor *d = [MTLComputePipelineDescriptor new];
                d.computeFunction = [lib newFunctionWithName:name];
                NSURL *file = [folder URLByAppendingPathComponent:[NSString stringWithFormat:@"%@.%@", name, kind]];
                if (![archive addComputePipelineFunctionsWithDescriptor:d error:&err] || ![archive serializeToURL:file error:&err]) {
                    printf("{\"error\":\"%s cannot be built\"}\n", name.UTF8String);
                    fprintf(stderr, "%s\n", err.localizedDescription.UTF8String);
                    return 3;
                }
                if ([kind isEqual:@"point"]) printf("{\"pair\":\"%s\"}\n", name.UTF8String);
            }
        }
    }
    return 0;
}
