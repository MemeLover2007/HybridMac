// `WINMAC_METALFX_DROPS`: raindrops no longer leave small boxes in MetalFX's picture.
//
// A raindrop is one or two points wide, falls by dozens of points from one picture to the next and says so in the title's motion picture. MetalFX's
// temporal scaler lets the nearest thing around a point say where that point was, which is right for the edge of a car. Around a drop it is wrong: a box
// of five points is fetched from where the drop was, far away, and shows whatever was there. FSR 4 does not do that. So the scaler gets a depth picture
// of its own, in which something that thin and that fast is as far away as what is behind it: the drop still says where it was itself, but nobody else
// listens to it. The title's own depth is never written, and nothing but the scaler gets this one. A drop goes the way it is long, as every streak does.
// A post or a fence one drives past goes across itself, however thin and fast it is, and is left alone: it stays as sharp as it was. A wire or a handrail
// along the road goes along itself and is taken for a drop. It looks the same all along, so that should not show, but nobody has compared it in a drive yet.

// What decides, written once: these lines are part of the kernels below, and tools/macos/tests/mfx-drops.sh runs them on the processor.
// The names of functions stand in brackets for the reason in cloud-motion.h.
#define DROP_MATH \
    /* Whether a point went another way than one beside it: by `least` points or more, and not mostly towards that one or away from it. `across` is what lies */ \
    /* between them on the line from one to the other, `along` what lies athwart. What is no number, or far outside the picture, is a title's way to say that */ \
    /* it does not know: that is no drop. */ \
    static int drop_past(float across, float along, float least) \
    { \
        const float a = across * across, b = along * along; \
        return a + b >= least * least && b >= a && a + b < 4096.0f * 4096.0f; \
    } \
    /* Its depth for the scaler, from its own and that of the two sides, where 1 is near and 0 endlessly far: the farther side's, if it is nearer than both. */ \
    static float drop_depth(float own, float a, float b) { return own > a && own > b ? (fmin)(a, b) : own; } \
    /* How far away the two sides are: a drop is wider in a larger picture. */ \
    static int drop_reach(int height) { return height >= 1080 ? height / 360 : 2; }

#define DROP_TEXT2(...) #__VA_ARGS__
#define DROP_TEXT(...) DROP_TEXT2(__VA_ARGS__)
// The part of the picture in use; from the title's numbers to points; how unlike what is beside it a drop moves at least; beyond this depth nothing is looked at.
struct drop_args { uint32_t w, h; float scale_x, scale_y, least, far_z, pad[2]; };
enum { DROP_FAR = 20 };                         // metres: farther away a drop falls by less than `least`

static const char *DROP_SOURCE =
    "#include <metal_stdlib>\n"
    "using namespace metal;\n"
    DROP_TEXT(DROP_MATH) "\n"
    "struct Args { uint2 size; float2 scale; float least; float far_z; float2 pad; };\n"
    "typedef texture2d<float, access::read> Picture;\n"
    "typedef depth2d<float, access::read> Deep;\n"
    "static float at(Deep deep, uint2 p) { return deep.read(p); }\n"
    "static float at(Picture deep, uint2 p) { return deep.read(p).r; }\n"
    "template <class D> static float seen(D deep, Picture motion, uint2 p, constant Args &a)\n"
    "{\n"
    "    const float own = at(deep, p);\n"
    "    if (!(own > a.far_z)) return own;\n"
    "    const float2 m = motion.read(p).xy * a.scale;\n"
    "    const int2 last = int2(a.size) - 1;\n"
    "    for (int way = 0; way < 2; way++) {                      // first left and right of it, then above and below\n"
    "        const int2 to = (way ? int2(0, 1) : int2(1, 0)) * drop_reach(int(a.size.y));\n"
    "        const uint2 one = uint2(max(int2(p) - to, int2(0))), other = uint2(min(int2(p) + to, last));\n"
    "        const float2 n = m - motion.read(one).xy * a.scale;\n"
    "        if (!drop_past(way ? n.y : n.x, way ? n.x : n.y, a.least)) continue;      // nearly every point: the other side need not be read\n"
    "        const float2 o = m - motion.read(other).xy * a.scale;\n"
    "        if (drop_past(way ? o.y : o.x, way ? o.x : o.y, a.least)) return drop_depth(own, at(deep, one), at(deep, other));\n"
    "    }\n"
    "    return own;\n"
    "}\n"
    "#define DROPS(NAME, DEEP) \\\n"
    "kernel void NAME(DEEP deep [[texture(0)]], Picture motion [[texture(1)]], texture2d<float, access::write> to [[texture(2)]], \\\n"
    "                 constant Args &a [[buffer(0)]], uint2 p [[thread_position_in_grid]]) \\\n"
    "{ \\\n"
    "    if (any(p >= a.size)) return; \\\n"
    "    to.write(float4(seen(deep, motion, p, a), 0.0f, 0.0f, 0.0f), p); \\\n"
    "}\n"
    "DROPS(mfx_drops, Deep)\n"
    "DROPS(mfx_drops_r32f, Picture)\n";

// What the pass is told; 0: this picture's depth goes to the scaler as it is.
static int drop_fit(struct drop_args *a, uint64_t flags, uint32_t w, uint32_t h, uint64_t depth_w, uint64_t depth_h, uint64_t motion_w, uint64_t motion_h, float scale_x, float scale_y,
                    float near_z)
{
    const int at_output_size = (flags & 0x2ull) != 0, reversed = (flags & 0x8ull) != 0;
    if (at_output_size || !reversed || !w || !h || depth_w < w || depth_h < h || motion_w < w || motion_h < h || !isfinite(scale_x) || !isfinite(scale_y)) return 0;
    // 8 points a picture in one of 720 lines. Without the title's near plane the whole picture is looked at.
    *a = (struct drop_args){ .w = w, .h = h, .scale_x = scale_x, .scale_y = scale_y, .least = 8.0f * (float)h / 720.0f,
                             .far_z = near_z > 0.0f && isfinite(near_z) ? near_z / (float)DROP_FAR : 0.0f };
    return 1;
}

#ifdef __OBJC__
// Below: under submit_lock.
static id<MTLTexture> drop_depth_laid;
static id<MTLComputePipelineState> drop_pso[2];                 // the second reads a depth that is an R32Float picture
// Made beside the game, as cloud-motion.h's: 0 until then and when they were refused (said), and then every picture is as without them.
static int drop_ready(void)
{
    static _Atomic int made;                    // 1: on the way, 2: there
    const int now = atomic_load_explicit(&made, memory_order_acquire);
    if (now || !device) return now == 2;
    atomic_store(&made, 1);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{ WM_X86_ORDER
        NSError *e = nil;
        MTLCompileOptions *options = [MTLCompileOptions new];
        options.mathMode = MTLMathModeSafe;     // a motion may be no number
        id<MTLLibrary> lib = [device newLibraryWithSource:@(DROP_SOURCE) options:options error:&e];
        NSString *names[2] = { @"mfx_drops", @"mfx_drops_r32f" };
        for (int i = 0; i < 2; i++) {
            id<MTLFunction> f = [lib newFunctionWithName:names[i]];
            drop_pso[i] = f ? [device newComputePipelineStateWithFunction:f error:&e] : nil;
            if (!drop_pso[i]) {
                fprintf(stderr, "winmac_metal: WINMAC_METALFX_DROPS: no kernel (%s), MetalFX gets the title's depth\n", e.localizedDescription.UTF8String ?: "?");
                return;
            }
        }
        atomic_store_explicit(&made, 2, memory_order_release);
    });
    return 0;
}

// WINMAC_METALFX_DROPS: on unless 0. WINMAC_METALFX_DROPS_BEAT=SECONDS: so long with it, then so long without, in turn; the log says when. Without it the
// pass still runs and changes nothing, so that the scaler goes on with what it has gathered.
static int drop_on(struct drop_args *a)
{
    static int asked = -1, was = -1;
    static long beat;
    static u64 from;
    if (asked < 0) {
        const char *e = getenv("WINMAC_METALFX_DROPS"), *b = getenv("WINMAC_METALFX_DROPS_BEAT");
        asked = !(e && !strcmp(e, "0"));
        beat = b && atol(b) > 0 ? atol(b) : 0;
        from = now_ns();
    }
    if (!asked || !drop_ready()) return 0;
    const int on = !beat || (now_ns() - from) / 1000000000ull / (u64)beat % 2 == 0;
    if (on != was) fprintf(stderr, "winmac_metal: WINMAC_METALFX_DROPS: from here on raindrops %s\n", on ? "speak for themselves only" : "are as MetalFX makes them");
    was = on;
    if (!on) a->far_z = 2.0f;                   // nothing is nearer than 1
    return 1;
}
#endif
