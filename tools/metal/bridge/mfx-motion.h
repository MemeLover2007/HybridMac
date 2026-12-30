// `WINMAC_METALFX_MOTION_SHARP`: MetalFX's picture is nearly as sharp while it moves as when it stands still.
//
// MetalFX's temporal scaler gathers a picture over time. What moves is fetched from where it was, as a rule from between four points of the last
// picture, so it is mixed a little anew with every picture. What stands still is not. Measured on a walk, against FSR 4 on the same way: as much fine
// detail as FSR 4 where nothing moves, a fifth to a quarter less where something does, and nearly all of that from a quarter of a point per picture on.
// So the pass that brings MetalFX's picture into the title's target sharpens what moves, by the motion the scaler itself got, and leaves alone what
// stands, and what has no past to be fetched: rims, hair, leaves. It goes by the light of the points: never lighter than the lightest or darker than the
// darkest of those next to it, so no rims of its own, and the color stays what it is. Only behind MetalFX's temporal scaler; FSR 4 and the spatial scaler
// never get it.
#include "mfx-kind.h"

// What decides, written once: these lines are part of the kernels below, and tools/macos/tests/mfx-motion.sh runs them on the processor.
// The names of functions stand in brackets for the reason in cloud-motion.h.
#define MFX_MOTION_MATH \
    /* How much of the sharpening a point gets, from the four points of the motion picture around it, in points of the screen per picture: `all` is the sum */ \
    /* of the squares of their ways, `apart` how far they differ along one side. None up to 0.03 points a picture, all of it from 0.3 on. But where the four */ \
    /* go different ways lies a rim, or hair, leaves, a wire: MetalFX is not soft there, it finds no past and shows raw points, which would only flicker */ \
    /* more. So all of it while they differ by a twentieth of their way, none from a quarter on. Where a title knows no motion it writes something that is */ \
    /* no number or lies far outside the picture: that counts as standing still, as does more than half of `reach`, the width of the picture. */ \
    static float mfx_share(float all, float apart, float reach) \
    { \
        if (!(all < reach * reach)) return 0.0f; \
        const float went = (sqrt)(all) * 0.5f, x = (fmin)((fmax)((went - 0.03f) / 0.27f, 0.0f), 1.0f); \
        const float y = (fmin)((fmax)(1.25f - 5.0f * apart / (went + 0.3f), 0.0f), 1.0f); \
        return x * x * (3.0f - 2.0f * x) * (y * y * (3.0f - 2.0f * y)); \
    } \
    /* By what a point's light is to be multiplied: its own light, that of the four next to it, and `much`, 0 to 1. All of it is times the exposure, so that */ \
    /* it lies around one and below by day and by night: light / (1 + light) then keeps a lamp from pulling at what is beside it, and a wall in the sun gets */ \
    /* as much as one in the shade. One number for all three colors, and never past the lightest or darkest of the five: with a number for each color the */ \
    /* way back out of light / (1 + light) runs away where a lamp has a strong color, up to a thousandfold. Black stays black, and beside a light without */ \
    /* an end, or one that is no number, everything stays what it is. */ \
    static float mfx_gain(float c, float n, float s, float w, float e, float much) \
    { \
        if (!(c > 0.0f) || !(c + (fabs)(n) + (fabs)(s) + (fabs)(w) + (fabs)(e) < 1e30f)) return 1.0f; \
        n = (fmax)(n, 0.0f); s = (fmax)(s, 0.0f); w = (fmax)(w, 0.0f); e = (fmax)(e, 0.0f); \
        const float tc = c / (1.0f + c), tn = n / (1.0f + n), ts = s / (1.0f + s), tw = w / (1.0f + w), te = e / (1.0f + e); \
        const float low = (fmin)(tc, (fmin)((fmin)(tn, ts), (fmin)(tw, te))), high = (fmax)(tc, (fmax)((fmax)(tn, ts), (fmax)(tw, te))); \
        const float by = (sqrt)((fmin)(low, 1.0f - high) / high) * -0.125f * much; \
        const float t = (fmin)((fmax)((tc + (tn + ts + tw + te) * by) / (1.0f + 4.0f * by), low), high); \
        return t / ((1.0f - t) * c); \
    }

#define MFX_MOTION_TEXT2(...) #__VA_ARGS__
#define MFX_MOTION_TEXT(...) MFX_MOTION_TEXT2(__VA_ARGS__)
// The size of the output; from its points to those of the motion picture; from the motion's numbers to points of the output; the sharpening everywhere and
// that of what moves; the exposure, by which the light of the picture comes to lie around one.
struct mfx_motion_args { uint32_t w, h; float step_x, step_y, scale_x, scale_y, base, most, exposure, none; };

static const char *MFX_MOTION_SOURCE =
    "#include <metal_stdlib>\n"
    "using namespace metal;\n"
    MFX_MOTION_TEXT(MFX_MOTION_MATH) "\n"
    "struct Args { uint2 size; float2 step; float2 scale; float base; float most; float exposure; };\n"
    "typedef texture2d<float, access::read> Picture;\n"
    "typedef texture2d<float, access::sample> Motion;\n"
    // The four points of the motion picture around this one. Never beside the part of it that is in use.
    "static float wanted(Motion motion, uint2 p, constant Args &a)\n"
    "{\n"
    "    if (a.most <= a.base) return a.base;\n"
    "    constexpr sampler four(coord::pixel, address::clamp_to_edge, filter::nearest);\n"
    "    const float2 at = clamp((float2(p) + 0.5f) * a.step, float2(1.0f), float2(a.size) * a.step - 1.0f);\n"
    "    const float4 x = motion.gather(four, at, int2(0), component::x) * a.scale.x, y = motion.gather(four, at, int2(0), component::y) * a.scale.y;\n"
    "    const float4 way = x * x + y * y;\n"
    "    const float across = max(max(x.x, x.y), max(x.z, x.w)) - min(min(x.x, x.y), min(x.z, x.w)), down = max(max(y.x, y.y), max(y.z, y.w)) - min(min(y.x, y.y), min(y.z, y.w));\n"
    "    return max(a.base, a.most * mfx_share(way.x + way.y + way.z + way.w, max(across, down), float(a.size.x)));\n"
    "}\n"
    "static float light(float4 v, constant Args &a) { return dot(v.rgb, float3(0.2126f, 0.7152f, 0.0722f)) * a.exposure; }\n"
    // The brightest a half can hold is the most: a strong color may lie above the light it is measured by.
    "static float4 finished(Picture from, Motion motion, uint2 p, constant Args &a)\n"
    "{\n"
    "    const float4 own = from.read(p);\n"
    "    const float much = wanted(motion, p, a);\n"
    "    if (much <= 0.001f) return own;\n"
    "    const uint2 last = a.size - 1u;\n"
    "    const float n = light(from.read(uint2(p.x, p.y > 0u ? p.y - 1u : 0u)), a), s = light(from.read(uint2(p.x, min(p.y + 1u, last.y))), a);\n"
    "    const float w = light(from.read(uint2(p.x > 0u ? p.x - 1u : 0u, p.y)), a), e = light(from.read(uint2(min(p.x + 1u, last.x), p.y)), a);\n"
    "    const float gain = mfx_gain(light(own, a), n, s, w, e, much);\n"
    "    return gain == 1.0f ? own : float4(min(own.rgb * gain, float3(65504.0f)), own.a);\n"
    "}\n"
    "static uint packed(float3 v)\n"
    "{\n"
    "    const float3 c = clamp(select(float3(0.0f), v, isfinite(v)), float3(0.0f), float3(65408.0f));\n"
    "    const float most = max(c.x, max(c.y, c.z));\n"
    "    int up = max(-16, int((as_type<uint>(most) >> 23u) & 255u) - 127) + 16;\n"
    "    float unit = as_type<float>(uint(127 + 24 - up) << 23u);\n"
    "    if (int(floor(most * unit + 0.5f)) == 512) { unit *= 0.5f; up += 1; }\n"
    "    const uint3 m = min(uint3(floor(c * unit + 0.5f)), uint3(511u));\n"
    "    return m.x | (m.y << 9u) | (m.z << 18u) | (uint(clamp(up, 0, 31)) << 27u);\n"
    "}\n"
    "kernel void mfx_motion(Picture from [[texture(0)]], texture2d<float, access::write> to [[texture(1)]], Motion motion [[texture(2)]],\n"
    "                       constant Args &a [[buffer(0)]], uint2 p [[thread_position_in_grid]])\n"
    "{\n"
    "    if (any(p >= a.size)) return;\n"
    "    to.write(finished(from, motion, p, a), p);\n"
    "}\n"
    "kernel void mfx_motion_rgb9e5(Picture from [[texture(0)]], texture2d<uint, access::write> to [[texture(1)]], Motion motion [[texture(2)]],\n"
    "                              constant Args &a [[buffer(0)]], uint2 p [[thread_position_in_grid]])\n"
    "{\n"
    "    if (any(p >= a.size)) return;\n"
    "    to.write(uint4(packed(finished(from, motion, p, a).rgb), 0u, 0u, 0u), p);\n"
    "}\n";

// WINMAC_METALFX_MOTION_SHARP: a number up to 1 is the most a moving point gets, 0 is off. Below 0: not set, and what cannot be read counts as that.
static float mfx_motion_asked(const char *e)
{
    char *end;
    const float v = e && *e ? strtof(e, &end) : -1.0f;
    if (!e || !*e || end == e || *end || !isfinite(v)) return -1.0f;
    return v < 0.0f ? 0.0f : v > 1.0f ? 1.0f : v;
}

// The most a moving point gets behind a scaler of this kind (mfx-kind.h). What stands at the top was measured with the kind that was tried, and the strength
// was fitted to that. How soft another one gets in motion nobody has seen, so its picture stays as it comes unless a player sets a number. Asked for every
// picture: with 20 GPU cores the kind changes with the size.
static float mfx_motion_most(const char *kind)
{
    static float asked = -2.0f;
    static int said;
    if (asked < -1.0f) asked = mfx_motion_asked(getenv("WINMAC_METALFX_MOTION_SHARP"));
    if (asked >= 0.0f) return asked;
    if (mfx_kind_tried(kind)) return 1.0f;
    if (!said++)
        fprintf(stderr, "winmac_metal: WINMAC_METALFX_MOTION_SHARP: off, nobody has seen yet how soft the scaler macOS has for this chip (%s) gets in motion; a number from 0.1 to 1 switches it on\n", kind ? kind : "?");
    return 0.0f;
}

// What the pass is told; 0: this picture goes the way it went without it. `base`: the sharpening everywhere, the title's or the player's. `own`: the
// player's, below 0 where there is none. The larger one counts at every point: who wants the picture sharper does not want it softer as soon as it
// moves. Only a player's 0 is none at all. Where the motion tells nothing the sharpening everywhere is all there is: when the scaler begins without a past
// (`anew`), as behind a cut, it tells of a place that is not on the screen any more, and in a title's motion that holds the shift of its camera from
// picture to picture nothing ever stands still. `exposure`: by which the light of the picture comes to lie around one.
static int mfx_motion_fit(struct mfx_motion_args *a, float most, float own, float base, uint64_t flags, int anew, float exposure, uint32_t in_w, uint32_t in_h,
                          uint32_t out_w, uint32_t out_h, uint64_t have_w, uint64_t have_h, float scale_x, float scale_y)
{
    const int at_output_size = (flags & 0x2ull) != 0, shifted = (flags & 0x4ull) != 0;
    if ((own >= 0.0f && own <= 0.001f) || !in_w || !in_h || !out_w || !out_h || !(exposure > 0.0f) || !isfinite(exposure)) return 0;
    if (anew || shifted || most < base || !isfinite(scale_x) || !isfinite(scale_y)) most = base;
    if (most <= 0.001f) return 0;
    // The title's factors make points of the inner picture out of its numbers, also where the motion lies in a picture of the output's size.
    const uint32_t w = at_output_size ? out_w : in_w, h = at_output_size ? out_h : in_h;
    *a = (struct mfx_motion_args){ out_w, out_h, (float)w / (float)out_w, (float)h / (float)out_h, scale_x * (float)out_w / (float)in_w, scale_y * (float)out_h / (float)in_h,
                                   base, most, exposure, 0 };
    return w > 1 && h > 1 && have_w >= w && have_h >= h;
}

#ifdef __OBJC__
// Below: under submit_lock.
// Made beside the game, as cloud-motion.h's: 0 until then and when they were refused (said), and then every picture is as without them.
static id<MTLComputePipelineState> mfx_motion_pso[2];           // the second packs into RGB9E5
static int mfx_motion_ready(void)
{
    static _Atomic int made;                    // 1: on the way, 2: there
    const int now = atomic_load_explicit(&made, memory_order_acquire);
    if (now || !device) return now == 2;
    atomic_store(&made, 1);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{ WM_X86_ORDER
        NSError *e = nil;
        MTLCompileOptions *options = [MTLCompileOptions new];
        // It asks for numbers that are none. The fast rules drop such questions; these keep them, and make a program two and a half times shorter than the safe ones.
        options.mathMode = MTLMathModeRelaxed;
        id<MTLLibrary> lib = [device newLibraryWithSource:@(MFX_MOTION_SOURCE) options:options error:&e];
        NSString *names[2] = { @"mfx_motion", @"mfx_motion_rgb9e5" };
        for (int i = 0; i < 2; i++) {
            id<MTLFunction> f = [lib newFunctionWithName:names[i]];
            mfx_motion_pso[i] = f ? [device newComputePipelineStateWithFunction:f error:&e] : nil;
            if (!mfx_motion_pso[i]) {
                fprintf(stderr, "winmac_metal: WINMAC_METALFX_MOTION_SHARP: no kernel (%s), what moves is not sharpened\n", e.localizedDescription.UTF8String ?: "?");
                return;
            }
        }
        atomic_store_explicit(&made, 2, memory_order_release);
    });
    return 0;
}

// WINMAC_METALFX_MOTION_SHARP_BEAT=SECONDS, for one walk that shows both: so long with it, then so long without, in turn. The log says when.
static int mfx_motion_now(void)
{
    static long beat = -1;
    static u64 from;
    static int was = -1;
    if (beat < 0) {
        const char *e = getenv("WINMAC_METALFX_MOTION_SHARP_BEAT");
        beat = e && atol(e) > 0 ? atol(e) : 0;
        from = now_ns();
    }
    const int on = !beat || (now_ns() - from) / 1000000000ull / (u64)beat % 2 == 0;
    if (beat && on != was) fprintf(stderr, "winmac_metal: WINMAC_METALFX_MOTION_SHARP: from here on what moves is %s\n", on ? "sharpened" : "as MetalFX makes it");
    was = on;
    return on;
}

// Whether this picture is sharpened here, and with what. `motion`: the picture the scaler gets. `extra`: without this the scaler would write into the
// title's target itself.
static int mfx_motion_on(struct mfx_motion_args *a, id<MTLFXTemporalScaler> scaler, id<MTLTexture> motion, id<MTLTexture> target, float own, float base, u64 flags, int anew, float exposure,
                         uint32_t in_w, uint32_t in_h, uint32_t out_w, uint32_t out_h, float scale_x, float scale_y, int extra)
{
    static int said;
    const float most = mfx_motion_most(object_getClassName(scaler));
    if (most <= 0.001f || motion.textureType != MTLTextureType2D || (motion.usage & MTLTextureUsageShaderRead) == 0) return 0;
    if (!mfx_motion_fit(a, most, own, base, flags, anew, exposure, in_w, in_h, out_w, out_h, motion.width, motion.height, scale_x, scale_y) || !mfx_motion_ready() || !mfx_motion_now()) return 0;
    if (!anew && !said++)
        fprintf(stderr, "winmac_metal: WINMAC_METALFX_MOTION_SHARP: what moves is sharpened by up to %.2f, the rest by %.2f (%ux%u -> %ux%u, motion %lux%lu format %lu by %g %g, exposure %g, target format %lu, %s)\n",
                (double)a->most, (double)base, in_w, in_h, out_w, out_h, (unsigned long)motion.width, (unsigned long)motion.height, (unsigned long)motion.pixelFormat,
                (double)scale_x, (double)scale_y, (double)exposure, (unsigned long)target.pixelFormat, extra ? "a pass more" : "in the pass that was there");
    return 1;
}
#endif
