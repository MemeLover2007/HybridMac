// tight-memory.h: what the bridge itself lets go when the graphics chip's memory is nearly full, and how it says that work was lost for want of it. When that is decides winmac.exe
// (WINMAC_METAL_TIGHT, crates/winmac-gpu/src/tight.rs): it gives the bridge a target with entry 20, 0 while there is enough memory. Only plain C, for tools/macos/tests/tight-memory.sh.
//
// A command allocator keeps the memory of the largest order it ever held, and after an hour of play every one of them has held a large one: at rest they had 87 MiB on average in a session on an M4 with
// 16 GB, and 193 MiB in the five minutes in which it lost 131 orders. Those at rest go when it gets tight, and from then on every five seconds. The next ones begin small. They rest only
// once the graphics chip is done with their order.

// The answer to entry 20: the word in which the caller asked for details comes back with how many orders were lost with "out of memory" so far, under a mark. A winmac.exe of before does not look at it.
#define TM_MARK 0x4c4f5354ull       // "LOST"
static uint64_t tm_answer(uint64_t lost) { return TM_MARK << 32 | (lost < 0xffffffffull ? lost : 0xffffffffull); }

static _Atomic int tm_over;         // the device holds more than the target
static _Atomic int tm_now;          // the pool of allocators is to be emptied at the next look
static void tm_look(uint64_t target, uint64_t allocated, uint64_t lost)
{
    static _Atomic uint64_t seen;
    const int over = target && allocated > target;
    if (atomic_exchange(&tm_over, over) < over) atomic_store(&tm_now, 1);
    if (target && lost > atomic_load(&seen)) { atomic_store(&seen, lost); atomic_store(&tm_now, 1); }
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
