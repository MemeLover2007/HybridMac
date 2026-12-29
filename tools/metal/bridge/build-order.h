// build-order.h: ray tracing structures on the older way to the GPU (Metal 3) wait for each other. Included by metal-bridge.sh.
//
// Who goes this way: an M3 or M4 with macOS 15, and any Mac on which Metal 4 cannot be set up. Metal 4 has barriers inside its encoders, and there none of this is needed: a model that runs the bridge's own
// text against a made-up Metal finds no two commands without an order there.
//
// Builds, refits, copies and questions for a size went into one encoder. Its commands may run side by side, it has no barrier, and Metal does not track the heaps that the structures lie in. So a structure could
// be copied, or its size be read, before it was built, and a top level be built from bottom levels that were not there yet. Now a command that reads or overwrites what an earlier one of its encoder has written
// begins the next encoder, and so does another kind of command: a build of the top level behind bottom levels, a size behind builds.
//
// Such an encoder also waited for a fence and updated the same one at its end. Metal allows that order (MTLAccelerationStructureCommandEncoder.h: wait first, update afterwards), and all other encoders here go
// on doing it. It has been blamed for hangs of an M3 and later, without a proof, and none seen with this bridge is known to come from it. It costs little to do without: the encoder updates a fence of its own, and
// a copy encoder of one small fill behind it hands that on to the fence that all others wait for. Nothing waits for less than before.
//
// WINMAC_RT_FENCE_SPLIT=0 (unset: on): as it was. For finding out what stops a GPU.
static id<MTLFence> bo_fence;                        // both only there if it is on
static id<MTLBuffer> bo_word;                        // what the copy encoder fills

static int bo_on(void)
{
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("WINMAC_RT_FENCE_SPLIT");
        on = !(e && e[0] == '0');
        if (!on) fprintf(stderr, "winmac_metal: WINMAC_RT_FENCE_SPLIT=0: without Metal 4, ray tracing structures may be copied and measured before they are built\n");
    }
    return on;
}
static void bo_make(void)
{
    if (!bo_on()) return;
    bo_word = [device newBufferWithLength:16 options:MTLResourceStorageModePrivate | MTLResourceHazardTrackingModeUntracked];
    if (bo_word) bo_fence = [device newFence];
}
// What the open encoder holds: one kind of command, and what it names: structures, and the place a size goes to.
struct bo_enc { u64 kind, name[128]; uint8_t written[128]; int n; };
// Does a command that reads the structure `r` and writes `s` (0: none) go into the next encoder?
static int bo_ends(const struct bo_enc *e, u64 kind, u64 r, u64 s)
{
    if (!e->n) return 0;
    if (e->kind != kind || e->n > 126) return 1;
    for (int i = 0; i < e->n; i++) if ((s && e->name[i] == s) || (r && e->name[i] == r && e->written[i])) return 1;
    return 0;
}
static void bo_note(struct bo_enc *e, u64 kind, u64 r, u64 s)
{
    if (e->n > 126) return;                          // only if Metal has no encoder to give, so that none ends
    e->kind = kind;
    if (r) { e->written[e->n] = 0; e->name[e->n++] = r; }
    if (s) { e->written[e->n] = 1; e->name[e->n++] = s; }
}
// Behind an encoder of structures.
static void bo_hand_on(id<MTLCommandBuffer> commands, const char *label)
{
    id<MTLBlitCommandEncoder> on = [commands blitCommandEncoder];
    if (label) on.label = @(label);
    [on waitForFence:bo_fence];
    [on fillBuffer:bo_word range:NSMakeRange(0, 16) value:0];
    [on updateFence:fence];
    [on endEncoding];
}
