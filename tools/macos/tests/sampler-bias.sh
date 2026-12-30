#!/bin/sh
# Which level of a texture is read by a sampler with a level-of-detail bias, with WINMAC_M4_LODBIAS=1 and without. Needs Apple's toolkit, no game, and an M5 or newer, or an older chip
# whose driver says that a sampler can hold the bias (M4 Pro and M4 Max in macOS 27.2.1).
#
# Builds the Objective-C source inside metal-bridge.sh with a main of its own, and takes its real way from DXIL to a Metal program (convert) and its real samplers
# (make_sampler). Level k of the texture holds the number k, so what a program reads is the level. These ways are compared:
#   M1 to M4            the converter puts code into the programs that adds the bias it finds beside the heap's entry
#   M5, switch off      the converter leaves that code out, the bias is lost
#   M5 and M6, switch on     the bias is in the Metal sampler
#   M4, switch on            the programs have that code, but find a bias of 0 beside the entry: the sampler alone adds it, and only once
# From one column to the next the programs ask for a level 1/8 further on. So a bias of -1.5 is right if each column reads what the one 12 columns before it reads
# without a bias: that holds for the limits of the levels too, which come after the bias.
#
#   sampler-bias.sh [FOLDER]        with libmetalirconverter.dylib and libdxcompiler.dylib (default: those of the installed HybridMac)
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
lib="${1:-$HOME/Library/Application Support/WinMac-Hybrid/apple/gptk/lib/external/D3DMetal.framework/Versions/A/Resources}"
for f in libmetalirconverter.dylib libdxcompiler.dylib; do [ -f "$lib/$f" ] || { echo "skipped: no $f of Apple's toolkit"; exit 77; }; done
tmp="$(mktemp -d "${TMPDIR:-/tmp}/hybridmac-bias.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

cat > "$tmp/read.hlsl" <<'HLSL'
#define RS "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | SAMPLER_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=4, b0), " \
           "StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_LINEAR, mipLODBias=-1.5)"
cbuffer Asked : register(b0) { uint picture, how, answer, unused; };
SamplerState fixed_one : register(s0);
float level(uint2 p) {
    float l = float(p.x / 8) / 8 - 2;
    float2 at = 0.5 + (float2(p & 1) - 0.5) * exp2(l) / 1024, dx = float2(exp2(l) / 1024, 0), dy = dx.yx;
    Texture2D<float> t = ResourceDescriptorHeap[picture];
#ifdef FIXED
    SamplerState s = fixed_one;
#else
    SamplerState s = SamplerDescriptorHeap[how];
#endif
#if READ == 0
    return t.Sample(s, at);
#elif READ == 1
    return t.SampleBias(s, at, 0.5);
#elif READ == 2
    return t.SampleLevel(s, at, l);
#elif READ == 3
    return t.SampleGrad(s, at, dx, dy);
#elif READ == 4
    SamplerComparisonState c = SamplerDescriptorHeap[how];
    return t.SampleCmp(c, at, 0.2);
#else
    return t.CalculateLevelOfDetailUnclamped(s, at);
#endif
}
#ifdef COMPUTE
[RootSignature(RS)] [numthreads(8, 8, 1)]
void main(uint3 p : SV_DispatchThreadID) { RWByteAddressBuffer o = ResourceDescriptorHeap[answer]; o.Store((p.y * 512 + p.x) * 4, asuint(level(p.xy))); }
#else
[RootSignature(RS)]
float main(float4 p : SV_Position) : SV_Target0 { return level(uint2(p.xy)); }
#endif
HLSL
sh "$root/tools/macos/dxc-d3dmetal.sh" "$tmp/dxc"
for read in 0 1 2 3 4 5; do
    for stage in ps cs; do
        for one in heap fixed; do
            [ "$one" = heap ] || [ "$read" != 4 ] || continue
            [ "$stage" = ps ] || [ "$read" -lt 4 ] || continue
            set -- -D "READ=$read"
            [ "$stage" = ps ] || set -- "$@" -D COMPUTE
            [ "$one" = heap ] || set -- "$@" -D FIXED
            DXC_LIB="$lib/libdxcompiler.dylib" "$tmp/dxc" -T "${stage}_6_6" -E main -Fo "$tmp/$stage-$read-$one.dxil" "$tmp/read.hlsl" -O3 "$@" || { echo "skipped: DXC does not run here"; exit 77; }
        done
    done
done

{
    sed -n "/<<'OBJC'\$/,/^OBJC\$/p" "$root/tools/macos/metal-bridge.sh" | sed '1d;$d'
    cat <<'TEST'

enum { COLUMNS = 64, W = 512, H = 8 };
struct entry { u64 gpu, view, metadata; };
static id<MTLCommandQueue> asks;
static id<MTLBuffer> heap, how, fixed_one, answer;
static id<MTLTexture> picture, depth, target;
static id<MTLFunction> corner;

static id<MTLTexture> levels(MTLPixelFormat format, float (*value)(int))
{
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format width:1024 height:1024 mipmapped:YES];
    d.usage = MTLTextureUsageShaderRead;
    d.storageMode = MTLStorageModePrivate;
    id<MTLTexture> t = [device newTextureWithDescriptor:d];
    id<MTLCommandBuffer> c = [asks commandBuffer];
    id<MTLBlitCommandEncoder> b = [c blitCommandEncoder];
    for (int k = 0; k < (int)t.mipmapLevelCount; k++) {
        const NSUInteger n = 1024u >> k, row = MAX(n * 4, 256u);
        id<MTLBuffer> from = [device newBufferWithLength:row * n options:MTLResourceStorageModeShared];
        for (NSUInteger i = 0; i < row * n / 4; i++) ((float *)from.contents)[i] = value(k);
        [b copyFromBuffer:from sourceOffset:0 sourceBytesPerRow:row sourceBytesPerImage:row * n sourceSize:MTLSizeMake(n, n, 1) toTexture:t destinationSlice:0 destinationLevel:k destinationOrigin:MTLOriginMake(0, 0, 0)];
    }
    [b endEncoding];
    [c commit];
    [c waitUntilCompleted];
    return t;
}
static float number_of(int k) { return k; }
static float depth_of(int k) { return (k + .5f) / 16; }

// What the program reads in each column. `inside`: the bias is in the sampler, as with the switch on.
static int reads(NSString *folder, int compute, int read, int fixed, int family, int inside, float bias, float least, float *out)
{
    static NSMutableDictionary *made;
    if (!made) made = [NSMutableDictionary new];
    NSString *name = [NSString stringWithFormat:@"%s-%d-%s", compute ? "cs" : "ps", read, fixed ? "fixed" : "heap"], *key = [name stringByAppendingFormat:@" %d", family];
    if (!made[key]) {
        NSData *dxil = [NSData dataWithContentsOfFile:[folder stringByAppendingFormat:@"/%@.dxil", name]];
        char err[256] = "";
        NSString *json = nil;
        NSError *e = nil;
        const int own = gpu_family;
        gpu_family = family;        // the converter's flags and lowest chip are made of it
        id<MTLFunction> f = convert((u64)(uintptr_t)dxil.bytes, dxil.length, err, sizeof err, &json);
        gpu_family = own;
        if (f && compute) made[key] = [device newComputePipelineStateWithFunction:f error:&e];
        else if (f) {
            MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
            d.vertexFunction = corner;
            d.fragmentFunction = f;
            d.colorAttachments[0].pixelFormat = MTLPixelFormatR32Float;
            made[key] = [device newRenderPipelineStateWithDescriptor:d error:&e];
        }
        if (!made[key]) { printf("%s: no program: %s %s\n", key.UTF8String, err, e.localizedDescription.UTF8String ?: ""); return 0; }
    }
    struct sampler_args s = { 1, 1, 2, 2, 2, 2, read == 4 ? 3 : 0, 1 };
    const float most = 1000;
    uint32_t bits;
    memcpy(&bits, &least, 4); s.lod_min = bits;
    memcpy(&bits, &most, 4); s.lod_max = bits;
    s.normalized = 1 | (inside ? (u64)(uint16_t)(int16_t)lroundf(bias * 64) << 16 : 0);      // as sampler_args in descriptor/metal.rs
    make_sampler(&s);
    if (!s.ok) { printf("no sampler\n"); return 0; }
    memcpy(&bits, &bias, 4);
    const struct entry e = { s.resource_id, 0, inside ? 0 : bits };
    id<MTLTexture> t = read == 4 ? depth : picture;
    ((struct entry *)heap.contents)[3] = (struct entry){ 0, t.gpuResourceID._impl, 0 };
    ((struct entry *)heap.contents)[4] = (struct entry){ answer.gpuAddress, 0, answer.length };
    ((struct entry *)how.contents)[2] = ((struct entry *)fixed_one.contents)[0] = e;
    const struct { uint32_t picture, how, answer, unused; u64 fixed; } a = { 3, 2, 4, 0, fixed_one.gpuAddress };
    id<MTLCommandBuffer> c = [asks commandBuffer];
    if (compute) {
        id<MTLComputeCommandEncoder> x = [c computeCommandEncoder];
        [x setComputePipelineState:made[key]];
        [x useResource:t usage:MTLResourceUsageRead];
        [x useResource:fixed_one usage:MTLResourceUsageRead];
        [x useResource:answer usage:MTLResourceUsageWrite];
        [x setBuffer:heap offset:0 atIndex:0];
        [x setBuffer:how offset:0 atIndex:1];
        [x setBytes:&a length:sizeof a atIndex:2];
        [x dispatchThreadgroups:MTLSizeMake(W / 8, 1, 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)];
        [x endEncoding];
    } else {
        MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor new];
        p.colorAttachments[0].texture = target;
        p.colorAttachments[0].loadAction = MTLLoadActionClear;
        p.colorAttachments[0].storeAction = MTLStoreActionStore;
        id<MTLRenderCommandEncoder> x = [c renderCommandEncoderWithDescriptor:p];
        [x setRenderPipelineState:made[key]];
        [x useResource:t usage:MTLResourceUsageRead stages:MTLRenderStageFragment];
        [x useResource:fixed_one usage:MTLResourceUsageRead stages:MTLRenderStageFragment];
        [x setFragmentBuffer:heap offset:0 atIndex:0];
        [x setFragmentBuffer:how offset:0 atIndex:1];
        [x setFragmentBytes:&a length:sizeof a atIndex:2];
        [x drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        [x endEncoding];
    }
    [c commit];
    [c waitUntilCompleted];
    CFRelease((void *)(uintptr_t)s.handle);
    if (c.error) { printf("%s: %s\n", key.UTF8String, c.error.localizedDescription.UTF8String); return 0; }
    static float all[W * H];
    if (compute) memcpy(all, answer.contents, sizeof all);
    else [target getBytes:all bytesPerRow:W * 4 fromRegion:MTLRegionMake2D(0, 0, W, H) mipmapLevel:0];
    for (int k = 0; k < COLUMNS; k++) out[k] = all[2 * W + 8 * k + 4];
    return 1;
}
// Whether `with` is `plain` moved by `columns`.
static int moved(const float *with, const float *plain, int columns)
{
    for (int k = MAX(0, -columns); k < COLUMNS - MAX(0, columns); k++) if (!(fabsf(with[k] - plain[k + columns]) < .03f)) return 0;
    return 1;
}

int main(int argc, char **argv)
{
    static _Atomic u64 completion, errors, gpu_ns;
    struct init_args i = { ABI, 0, (u64)(uintptr_t)&completion, (u64)(uintptr_t)&errors, (u64)(uintptr_t)&gpu_ns };
    init(&i);
    if (!i.ok) { printf("skipped: no Metal here (%s)\n", i.err); return 77; }
    // The starter asks the same (tools/einrichten/geraet.py). It is not in Apple's headers.
    const SEL can = NSSelectorFromString(@"supportsExtendedSamplerLODBiasRange");
    const int m5 = gpu_family >= 1010, holds = m5 || ([device respondsToSelector:can] && ((BOOL (*)(id, SEL))[(NSObject *)device methodForSelector:can])(device, can));
    if (!holds) { printf("skipped: %s adds a bias in the programs, and its driver does not say that a sampler can hold it\n", device.name.UTF8String); return 77; }
    asks = [device newCommandQueue];
    NSError *e = nil;
    id<MTLLibrary> l = [device newLibraryWithSource:@"[[vertex]] metal::float4 corner(metal::uint i [[vertex_id]]) { return metal::float4(i == 1 ? 3 : -1, i == 2 ? 3 : -1, 0, 1); }" options:nil error:&e];
    corner = [l newFunctionWithName:@"corner"];
    if (!corner) { printf("%s\n", e.localizedDescription.UTF8String); return 1; }
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatR32Float width:W height:H mipmapped:NO];
    d.usage = MTLTextureUsageRenderTarget;
    d.storageMode = MTLStorageModeShared;
    target = [device newTextureWithDescriptor:d];
    heap = [device newBufferWithLength:4096 options:MTLResourceStorageModeShared];
    how = [device newBufferWithLength:4096 options:MTLResourceStorageModeShared];
    fixed_one = [device newBufferWithLength:4096 options:MTLResourceStorageModeShared];
    answer = [device newBufferWithLength:W * H * 4 options:MTLResourceStorageModeShared];
    picture = levels(MTLPixelFormatR32Float, number_of);
    depth = levels(MTLPixelFormatDepth32Float, depth_of);

    static const char *const names[] = { "Sample", "SampleBias", "SampleLevel", "SampleGrad", "SampleCmp", "CalculateLevelOfDetail" };
    static const float biases[] = { -1.5f, -.5f, .75f, -3 };
    int wrong = 0, lost = 0, of = 0;
    for (int read = 0; read < 6; read++) for (int compute = 0; compute < 2; compute++) {
        if (compute && read > 3) continue;
        int older_adds = 1, older_leaves = 1;
        for (int fixed = 0; fixed < 2; fixed++) for (int b = 0; b < (fixed ? 1 : 4); b++) for (int least = 0; least < 2; least++) @autoreleasepool {
            if (fixed && read == 4) continue;
            const float bias = biases[b], low = least ? 1.25f : 0;
            float plain[COLUMNS], older[COLUMNS], off[COLUMNS], on[COLUMNS], next[COLUMNS], m4[COLUMNS];
            NSString *folder = @(argv[1]);
            // An older chip does not take programs made for an M5.
            if (!reads(folder, compute, read, fixed, m5 ? 1010 : 1009, 1, 0, low, plain) || !reads(folder, compute, read, fixed, 1009, 0, bias, low, older) || !reads(folder, compute, read, fixed, 1009, 1, bias, low, m4)) return 1;
            if (m5 && (!reads(folder, compute, read, fixed, 1010, 0, bias, low, off) || !reads(folder, compute, read, fixed, 1010, 1, bias, low, on) || !reads(folder, compute, read, fixed, 1011, 1, bias, low, next))) return 1;
            const int columns = (int)lroundf(bias * 8);
            of++;
            if (!moved(m4, plain, columns) || (m5 && (!moved(on, plain, columns) || !moved(next, plain, columns)))) { wrong++; printf("  %s in %s, bias %g, %s sampler: NOT the level it asks for\n", names[read], compute ? "compute" : "pixels", bias, fixed ? "static" : "heap"); }
            lost += !m5 || moved(off, plain, 0);
            older_adds &= moved(older, plain, columns);
            older_leaves &= moved(older, plain, 0);
        }
        // The converter turns a Sample of a compute program into one with gradients. Where the M1 to M4 leave the bias out, the M5 is nearer to Direct3D than they are.
        const int gradients = read == 3 || read == 5 || (compute && read < 2);
        printf("  %-22s in %-7s M1 to M4: %s\n", names[read], compute ? "compute" : "pixels", older_adds ? "the same levels" : older_leaves ? "leave the bias out" : "SOMETHING ELSE");
        if (gradients ? !older_adds && !older_leaves : !older_adds) wrong++;
    }
    if (m5) printf("M4, M5 and M6 with the switch: %d of %d cases read the level asked for with the bias; without it %d of %d on an M5 lose the bias\n", of - wrong, of, lost, of);
    else printf("M4 with the switch: %d of %d cases read the level asked for with the bias\n", of - wrong, of);
    return wrong || lost != of;       // without the switch nothing may change, or this proves nothing
}
TEST
} > "$tmp/check.m"

xcrun clang++ -arch arm64 -std=c++20 -mmacosx-version-min=26.0 -O1 -fobjc-arc -w -I"$root/tools/metal/bridge" -x objective-c++ -c "$root/tools/metal/bridge/redstone-glue.h" -o "$tmp/redstone.o"
xcrun clang -arch arm64 -O1 -mmacosx-version-min=26.0 -fobjc-arc -w -I"$root/tools/metal/bridge" "$tmp/check.m" "$root/tools/macos/dualsense.m" "$tmp/redstone.o" -o "$tmp/check" \
    -framework Metal -framework MetalFX -framework QuartzCore -framework Foundation -framework AppKit -framework GameController -framework CoreHaptics -framework ImageIO -framework IOKit -lz -lc++
r=0
env WINMAC_METAL_NO_CACHE=1 WINMAC_MSC_LIB="$lib/libmetalirconverter.dylib" "$tmp/check" "$tmp" > "$tmp/said" 2>&1 || r=$?
grep -v -e '^winmac_metal' -e '^GPUCLOCK' -e '^\[metal-shaderconverter\]' "$tmp/said" || true
if [ "$r" = 77 ]; then exit 77; fi
if [ "$r" != 0 ]; then echo "FAILED ($r)"; exit 1; fi
echo "sampler bias tests passed"
