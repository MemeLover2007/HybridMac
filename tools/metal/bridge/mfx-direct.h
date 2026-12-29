// `WINMAC_METALFX_DIRECT`: MetalFX's temporal scaler works inside the picture's own order, as FSR 4 does, and not as an order of its own on the older queue.
//
// The game's work runs on queues of Metal 4, and MetalFX was handed its part on a queue of the older kind. For that every picture was cut in two: the first half had to be done before the
// scaler might begin, and the scaler before the second half might. Since no queue waits on the GPU for another one (handoff-gate.h), each of these two turns goes over the processor, and macOS
// says late that an order is done. Measured in the game on an M5 Pro, 8,600 pictures at 1280x720: the scaler works for 0.36 ms, and the GPU stood still for 1.1 to 1.2 ms before it and 1.3 to 1.5 ms
// after it, although the work for it was there. FSR 4 never had that.
//
// Apple's scaler for Metal 4 (macOS 26) takes the picture's own command buffer. Measured on ten recorded pictures: what comes out is the same, byte for byte. What it reads and writes is
// guarded by the same fence as every encoder of the order, which it waits for before it begins and updates when it is done.
//
// Where it is not there, or is refused, the scaler works as before. So it does with the other kind that macOS has for an M5 with 20 GPU cores or more (BBR, mfx-kind.h). Its own order waits on
// the GPU for the picture's, and the next picture's would wait on the GPU for that one: just what handoff-gate.h did away with, since now and then queues that wait for one another did not come
// loose again, and the picture stood for four seconds. And after an order with the scaler in it that was lost, or never handed over, the next one would wait for a word that nobody says.
//
// An M1 to M4 has never run it, so there the scaler works as before until somebody asks for this way ("Experimental faster MetalFX" in the window). The starter sets that for each chip (KARTE in
// tools/starter/kern/umgebung.py), and without the starter the bridge does the same by itself.
#include "mfx-kind.h"
#define MFX_DIRECT_KEY 32u                      // in mfx_temporal_key.cfg_flags: one of these cannot stand in for one of the older kind
#define MFX_DIRECT_PASS 0x3ef4                  // its name in the profile and in the log of a lost order, as FSR 4's is 0xf544

// Whether this picture's scaler is one for Metal 4. `can`: the chip and macOS have it. WINMAC_METALFX_DIRECT: 0 is off, anything else is on, and where it says nothing the chip decides: on from
// the M5 on (`family` 1010). WINMAC_METALFX_DIRECT_BEAT=SECONDS: so long with it, then so long without, in turn, to measure it in one run; every change makes a new scaler, which begins without
// what the last one had gathered.
struct mfx_direct { int asked; long beat; uint64_t from; };
static struct mfx_direct mfx_direct_read(const char *on, const char *beat, int family, uint64_t now)
{
    return (struct mfx_direct){ .asked = on && *on ? strcmp(on, "0") != 0 : family >= 1010, .beat = beat && atol(beat) > 0 ? atol(beat) : 0, .from = now };
}
static int mfx_direct_now(const struct mfx_direct *d, int can, uint64_t now)
{
    return d->asked && can && (!d->beat || (now - d->from) / 1000000000ull / (uint64_t)d->beat % 2 == 0);
}
// An order with the scaler in it had an error, whoever made it. At first the scaler only begins without a past (erh_failed). At the third such error, each less than two minutes after the one before, it is an
// order of its own again until the game ends, as FSR 4 is given up then: on a Mac where this kind failed every picture would be lost, and soon the game, although the older kind works there.
// `most`: 3, or 1 without WINMAC_M4_ERHOLUNG. Called on whatever thread macOS reports the order.
static _Atomic int mfx_direct_errors, mfx_direct_given_up;
static _Atomic uint64_t mfx_direct_error_at;
static void mfx_direct_failed(int most, uint64_t now)
{
    if (now - atomic_exchange(&mfx_direct_error_at, now) >= 120000000000ull) atomic_store(&mfx_direct_errors, 0);
    const int n = atomic_fetch_add(&mfx_direct_errors, 1) + 1;
    if (n >= most && !atomic_exchange(&mfx_direct_given_up, 1))
        fprintf(stderr, "winmac_metal: WINMAC_METALFX_DIRECT: off until the game ends, the GPU had an error with the upscaler inside the picture's own order (%d)\n", n);
}

#ifdef __OBJC__
// Below: under submit_lock.
#if defined(__MAC_26_0)
static id<MTL4Compiler> mfx_direct_compiler API_AVAILABLE(macos(26.0));
#endif
static int mfx_direct_refused;
static const char *mfx_direct_other;             // the kind macOS gave, where it is not one that was tried
static int mfx_direct_on(void)
{
    static struct mfx_direct d;
    static int can = -1, was = -1;
    if (can < 0) {
        d = mfx_direct_read(getenv("WINMAC_METALFX_DIRECT"), getenv("WINMAC_METALFX_DIRECT_BEAT"), gpu_family, now_ns());
        can = 0;
#if defined(__MAC_26_0)
        if (@available(macOS 26.0, *)) can = [MTLFXTemporalScalerDescriptor supportsMetal4FX:device] ? 1 : 0;
#endif
    }
    const int on = mfx_direct_now(&d, can && !mfx_direct_refused && !atomic_load(&mfx_direct_given_up), now_ns());
    if (on != was) fprintf(stderr, "winmac_metal: WINMAC_METALFX_DIRECT: from here on MetalFX's upscaler works %s\n", on ? "inside the picture's own order" : "as an order of its own, on the older queue");
    was = on;
    return on;
}
// The scaler for Metal 4, or nil: no compiler, a size that is too much for the chip, which the older kind will say too, or not the kind that was tried.
static id<MTLFXTemporalScaler> mfx_direct_make(MTLFXTemporalScalerDescriptor *md)
{
#if defined(__MAC_26_0)
    if (@available(macOS 26.0, *)) {
        if (!mfx_direct_compiler) mfx_direct_compiler = [device newCompilerWithDescriptor:[MTL4CompilerDescriptor new] error:NULL];
        id<MTLFXTemporalScaler> made = mfx_direct_compiler ? (id<MTLFXTemporalScaler>)[md newTemporalScalerWithDevice:device compiler:mfx_direct_compiler] : nil;
        mfx_direct_other = made && !mfx_kind_tried(object_getClassName(made)) ? object_getClassName(made) : NULL;
        if (mfx_direct_other) made = nil;
        return made;
    }
#endif
    return nil;
}
// The older kind took what this one did not: it does the work until the game ends.
static void mfx_direct_refuse(void)
{
    mfx_direct_refused = 1;
    if (mfx_direct_other) fprintf(stderr, "winmac_metal: WINMAC_METALFX_DIRECT: not with the kind of scaler macOS has for this chip (%s), only with the one that was tried\n", mfx_direct_other);
    else fprintf(stderr, "winmac_metal: WINMAC_METALFX_DIRECT: refused by macOS\n");
}
#if defined(__MAC_26_0)
// No encoder is open. `fence`: what every encoder of the order waits for and updates.
static void mfx_direct_encode(id<MTLFXTemporalScaler> scaler, id<MTL4CommandBuffer> cb, id<MTLFence> fence) API_AVAILABLE(macos(26.0))
{
    scaler.fence = fence;
    [(id<MTL4FXTemporalScaler>)scaler encodeToCommandBuffer:cb];
    scaler.fence = nil;
}
#endif
#endif
