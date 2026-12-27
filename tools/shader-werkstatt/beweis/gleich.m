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
// The step is for every kind of program, so every kind has its own: the names of programs that draw end with _corner, _pixel and _mesh.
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
struct Heap2 { array<texture_buffer<T2>, 8> b [[id(0)]]; };
kernel void same_without_sign(device uint4 *o [[buffer(0)]], constant Heap2 &h [[buffer(1)]], uint i [[thread_position_in_grid]]) {
    o[i] = BITS(h.b[0].read(i)) + BITS(h.b[1].read(0xffffffffu)); }

struct Corner { float4 p [[position]]; float4 a; uint n [[flat]]; };
struct Face { float4 q; };
using Triangles = mesh<Corner, Face, 64, 126, topology::triangle>;
static uint4 many(constant Heap &h, uint i, uint n) { uint4 s = 0; for (uint k = 0; k < n; k++) s = s * 31u ^ BITS(h.b[k & 7u].read(i + k)); return s; }
#define TABLES constant Heap &h [[buffer(1)]], constant uint *c [[buffer(3)]]
#define DRAWS(name, value) \
    vertex Corner name##_corner(TABLES, uint i [[vertex_id]]) { uint4 v = value; return {as_type<float4>(v), float4(v), i}; } \
    fragment float4 name##_pixel(Corner in [[stage_in]], TABLES) { uint i = in.n; uint4 v = value; return float4(v); } \
    [[mesh, max_total_threads_per_threadgroup(64)]] void name##_mesh(Triangles m, TABLES, uint i [[thread_index_in_threadgroup]]) { \
        uint4 v = value; m.set_vertex(i, Corner{as_type<float4>(v), float4(v), i}); m.set_index(i, v.x & 63u); if (i == 0) m.set_primitive_count(c[0]); }
DRAWS(same_all, BITS(h.b[0].read(i)))
DRAWS(same_many, many(h, i, c[0]))
DRAWS(other_sum, BITS(h.b[0].read(i) + h.b[1].read(i)))
vertex Corner plain_corner(uint i [[vertex_id]]) { return {float4(i), float4(1), i}; }
fragment float4 plain_pixel(Corner in [[stage_in]]) { return in.a; }
)MSL";

/// One program in a new archive. A program that draws needs a second one beside it: always the same plain one
static BOOL put(id<MTLLibrary> lib, NSString *name, id<MTLBinaryArchive> archive, NSError **err) {
    id<MTLFunction> f = [lib newFunctionWithName:name];
    if (f.functionType == MTLFunctionTypeKernel) {
        MTLComputePipelineDescriptor *d = [MTLComputePipelineDescriptor new];
        d.computeFunction = f;
        return [archive addComputePipelineFunctionsWithDescriptor:d error:err];
    }
    if (f.functionType == MTLFunctionTypeMesh) {
        MTLMeshRenderPipelineDescriptor *d = [MTLMeshRenderPipelineDescriptor new];
        d.meshFunction = f;
        d.fragmentFunction = [lib newFunctionWithName:@"plain_pixel"];
        d.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA32Float;
        return [archive addMeshRenderPipelineFunctionsWithDescriptor:d error:err];
    }
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    const BOOL pixel = f.functionType == MTLFunctionTypeFragment;
    d.vertexFunction = pixel ? [lib newFunctionWithName:@"plain_corner"] : f;
    d.fragmentFunction = pixel ? f : [lib newFunctionWithName:@"plain_pixel"];
    d.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA32Float;
    return [archive addRenderPipelineFunctionsWithDescriptor:d error:err];
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) { fprintf(stderr, "gleich FOLDER\n"); return 2; }
        NSURL *folder = [NSURL fileURLWithPath:@(argv[1]) isDirectory:YES];
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        for (NSString *kind in @[ @"whole", @"point" ]) {
            NSError *err = nil;
            MTLCompileOptions *o = [MTLCompileOptions new];
            o.mathMode = MTLMathModeSafe;
            const BOOL whole = [kind isEqual:@"whole"];
            o.preprocessorMacros = @{ @"T": whole ? @"int" : @"float", @"T2": whole ? @"uint" : @"float" };
            id<MTLLibrary> lib = [dev newLibraryWithSource:KERNELS options:o error:&err];
            if (!lib) { printf("{\"error\":\"the programs do not compile\"}\n"); fprintf(stderr, "%s\n", err.localizedDescription.UTF8String); return 3; }
            for (NSString *name in [lib.functionNames sortedArrayUsingSelector:@selector(compare:)]) {
                if ([name hasPrefix:@"plain_"]) continue;
                id<MTLBinaryArchive> archive = [dev newBinaryArchiveWithDescriptor:[MTLBinaryArchiveDescriptor new] error:&err];
                NSURL *file = [folder URLByAppendingPathComponent:[NSString stringWithFormat:@"%@.%@", name, kind]];
                if (!archive || !put(lib, name, archive, &err) || ![archive serializeToURL:file error:&err]) {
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
