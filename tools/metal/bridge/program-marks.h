// program-marks.h: what the programs of a pipeline do that matters when the GPU stands still. Included by metal-bridge.sh ahead of what makes the pipelines.
//
// When the GPU loses an order, the log lists its programs by their hash, and a hash does not say what a program does. Do some of them hold locks for hair and leaves? How many trace rays? Nobody could tell
// from a log. So a pipeline gets its marks when it is made, and the lines about a lost order have them behind each program, and once in words (order-programs.h).
// What a program needs of a GPU stands in its container (the part SFI0). Only our locks do not, for a GPU they are plain memory: the program file says so in the kind of the pipeline (HOLDS_LOCKS).
// While a game runs it costs nothing: a few words are read when a pipeline is made, and that takes milliseconds.
enum {
    PM_KNOWN = 1,
    PM_LOCKS = 2,           // one lock for each point of an image, for a 64-bit maximum: hair, leaves and fences
    PM_ORDER = 4,           // in the order of the GPU's rasterizer (WINMAC_HAIR_ORDER, and a few of the title's own)
    PM_OWN64 = 8,           // the GPU's own 64-bit maximum on an image (WINMAC_HAIR_ATOMIC64)
    PM_RAYS = 16,           // asks the GPU to trace rays
    PM_MESH = 32,
    PM_GEOMETRY = 64,
};
#define HOLDS_LOCKS (1ull << 36)                    // crates/winmac-gpu/src/metal/bridge.rs has the same

static uint32_t pm_container(u64 at, u64 len)       // the marks of one program, 0: this is no container
{
    const uint8_t *const c = (const uint8_t *)(uintptr_t)at;
    uint32_t parts, from;
    u64 needs;
    if (!c || len < 32 || memcmp(c, "DXBC", 4)) return 0;
    memcpy(&parts, c + 28, 4);
    for (u64 i = 0; i < parts && 36 + 4 * i <= len; i++) {
        memcpy(&from, c + 32 + 4 * i, 4);
        if ((u64)from + 16 > len || memcmp(c + from, "SFI0", 4)) continue;
        memcpy(&needs, c + from + 8, 8);
        return PM_KNOWN | (needs & 0x1000 ? PM_ORDER : 0) | (needs & 0x10400000 ? PM_OWN64 : 0) | (needs & 0x100000 ? PM_RAYS : 0);
    }
    return PM_KNOWN;
}
