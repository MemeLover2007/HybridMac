// old-gaps.h: four gaps in the order of the bridge's own commands. All are on the Metal 4 way, the third is on the older one too. Included by metal-bridge.sh.
//
// A model that runs the bridge's own text against a made-up Metal, without a GPU, finds them. None was ever seen in the game, and none is known to be the cause of a hang: what it could come to is memory that
// is read before it is written, or freed while the GPU still reads it. Closing them only waits for more or holds longer.
//   4  A barrier before one kind of work (M4_C_BARRIER(MTLStageBlit)) let only that kind wait, but the books counted everything ahead of it as waited for. A copy or a build that came next could overtake that
//      work, and a barrier of the title in between was left out as not needed. Now it names every kind. There are no more barriers than before. With WINMAC_METAL4_TBDR_OVERLAP=0, so on an M1 to M4,
//      m4_compute_stages does this anyway.
//   8  A command buffer that is cut in the middle of a command (NQ_ENDE, M4_FLUSH_FOR_M3) took with it what the command had made and holds (cb_retain), an image view for example. The rest of the command
//      still uses that, but it was free as soon as the first part was done. Now the rest holds it too. Only what belongs to the command at hand: everything else goes with the part that uses it, as before.
//      It was there with ray tracing alone, so on an M3 and later: the main queue is cut where a command has to wait for a block of structures. At the other cut, for MetalFX, its own order holds what it uses.
//  16  A submission that is refused half way may have handed parts to the GPU already. Its scratch and argument buffers were free for the next one at once, and so was what it held. Now they are when the next one
//      is done. If that one is lost with an error it counts as done as well, so they do not stay taken. With Metal 4 only if a part was handed over: a row of refused ones would use up all buffers else, and
//      then each new one stays for good.
//  32  In a block of structure builds the title's barriers are left out (WINMAC_M4_RT_KETTE, 8), and the bridge looks by itself at what depends on what. It knows a buffer by its handle, but the same memory can
//      have two. A copy there that touches, by address, what the block has read or written gets the barrier back.
//
// WINMAC_M4_ALTE_LUECKEN=0 (unset: all four): as it was. A sum of the numbers closes these alone. For finding out what stops a GPU.
static u64 og_n[4];                                  // for the line a minute: barriers that name more than before, cuts in a command that held something, buffers of refused submissions, barriers back in a block
static int og_out, og_touched;                       // a barrier of the title's was left out in a block; the copy at hand touches such a place. All here: submit_lock held

static int og_on(void)
{
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("WINMAC_M4_ALTE_LUECKEN");
        const int v = e && e[0] ? atoi(e) : 1;
        on = v <= 0 ? 0 : v & 1 ? 4 | 8 | 16 | 32 : v & (4 | 8 | 16 | 32);
        if (on != (4 | 8 | 16 | 32))
            fprintf(stderr, "winmac_metal: WINMAC_M4_ALTE_LUECKEN=%d: of four old gaps in the order of the bridge's own commands %s%s%s%s closed\n", v, on & 4 ? "4 " : "", on & 8 ? "8 " : "", on & 16 ? "16 " : "",
                    on & 32 ? "32 " : on ? "" : "none ");
    }
    return on;
}
// What a barrier inside a compute encoder names behind it: `narrow`, which is what the work around it needs, or all of it.
static inline MTLStages og_stages(MTLStages narrow, MTLStages all) API_AVAILABLE(macos(26.0))
{
    if (narrow == all || !(og_on() & 4)) return narrow;
    if (m4_compute_stages(narrow) != all) og_n[0]++;     // an M1 to M4 names all of it anyway, and then the log does not count it
    return all;
}
// The open command buffer is handed over in the middle of a command. What the rest of it has to hold: everything in `held` from *own on, which is what this command has put there.
static NSMutableArray *og_rest(NSArray *held, NSUInteger *own)
{
    const NSUInteger from = *own, n = held.count;
    *own = 0;
    if (n <= from || !(og_on() & 8)) return nil;
    og_n[1]++;
    return [[held subarrayWithRange:NSMakeRange(from, n - from)] mutableCopy];
}
// A buffer of a submission that is refused is free once this one is done: `was`, or the next one (0: none has to be).
static u64 og_free_after(u64 was, u64 next)
{
    if (!next || !(og_on() & 16)) return was;
    og_n[2]++;
    return next;
}
// What a refused submission held (`held`) goes with the last part of the next one.
static NSMutableArray *og_refused;
static void og_refuse(NSArray *held)
{
    if (!held.count || !(og_on() & 16)) return;
    if (!og_refused) og_refused = [NSMutableArray new];
    [og_refused addObjectsFromArray:held];
}
static NSMutableArray *og_with_refused(NSMutableArray *held)
{
    if (!og_refused) return held;
    NSMutableArray *const all = og_refused;
    og_refused = nil;
    if (held) [all addObjectsFromArray:held];
    return all;
}
// A copy in a block: does it need the title's barrier back?
static int og_copy(void)
{
    const int needs = og_touched && og_out;
    og_touched = 0;
    if (needs) { og_out = 0; og_n[3]++; }
    return needs;
}
static void og_say(void)
{
    static u64 last;
    const u64 t = now_ns();
    if (t - last < 60000000000ull) return;
    if (last && (og_n[0] | og_n[1] | og_n[2] | og_n[3]))
        fprintf(stderr, "winmac_metal: old gaps closed so far: %llu barriers name every kind of work, %llu cuts in the middle of a command hold on to what it made, %llu buffers of refused submissions, %llu barriers back in a block\n",
                (unsigned long long)og_n[0], (unsigned long long)og_n[1], (unsigned long long)og_n[2], (unsigned long long)og_n[3]);
    last = t;
}
