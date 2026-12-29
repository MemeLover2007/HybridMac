// tight-memory.h: what the bridge itself lets go when the graphics chip's memory is nearly full. When that is decides winmac.exe
// (WINMAC_METAL_TIGHT, crates/winmac-gpu/src/tight.rs): it gives the bridge a target with entry 20, 0 while there is enough memory. Only plain C, for tools/macos/tests/tight-memory.sh.
//
// A command allocator keeps the memory of the largest order it ever held, and after an hour of play every one of them has held a large one: at rest they had 87 MiB on average in a session on an M4 with
// 16 GB, and 193 MiB in the five minutes in which it lost 131 orders. Those at rest go when it gets tight, and from then on every five seconds. The next ones begin small. They rest only
// once the graphics chip is done with their order.

static _Atomic int tm_over;         // the device holds more than the target
static _Atomic int tm_now;          // the pool of allocators is to be emptied at the next look
static void tm_look(uint64_t target, uint64_t allocated)
{
    const int over = target && allocated > target;
    if (atomic_exchange(&tm_over, over) < over) atomic_store(&tm_now, 1);
}
// How long the pool rests between two looks, in ns. `usual` 0: nobody looks.
static uint64_t tm_every(uint64_t usual)
{
    const uint64_t often = 5000000000ull;
    return !atomic_load(&tm_over) ? usual : usual && usual < often ? usual : often;
}
// How many of the `resting` pairs go at a look. `least`: so many rested all the time since the last one.
static int tm_drop(int resting, int least, int all)
{
    const int drop = all ? resting : least - 2;
    return drop > 0 && drop <= resting ? drop : 0;
}
