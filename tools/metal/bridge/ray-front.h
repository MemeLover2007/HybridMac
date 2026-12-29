// ray-front.h: which passes WINMAC_M4_RAY_START=7 parts (ray-start.h). Included by metal-bridge.sh behind few-marks.h.
//
// With 5 an encoder that began with something else goes on when it comes to programs that trace rays, with 6 it is parted there. What the logs of players with an M4 Pro and an M4 Max say about where the GPU
// stood falls into two groups, and what stands in the pass tells them apart without a list of the title's programs:
//   ahead in the picture: the shadows on hair have one program that traces rays, and next to nothing behind it that memory tells how much to run. Reflections have three to eight different ones
//   further back: exactly one such program, and behind it 34 to 222 calls whose size stands in memory
// With 5 the GPU stood in the first group most of the time. Whether 6 only moves some of it to the second is not known. 7 parts the first group and leaves the second as 5 has it.
//
// Unlike 6 it parts behind all barriers that 5 has ahead of the program, and what the bridge knows about barriers stays as it is there. So all of them still come, each at its place, and nothing ever waits less than
// with 5 (group-check-order.sh, command by command). The commands are read on the processor, up to the end of the pass, and only for a program that traces rays in an encoder that began
// with something else.
enum { RF_TOLD = 16 };                                      // from so many calls behind the program on it is the second group: 2 at most there, 34 at least here
// Whether the encoder is parted at `at`, where `program` traces rays. `whole`: up to where this submission has been found to stay whole.
static int rs_front(const u64 *w, u64 at, u64 end, u64 program, u64 *whole)
{
    if (at < *whole) return 0;
    uint32_t told = 0;
    u64 last = program;
    for (; at < end; at += w[at] >> 16 & 0xffff) {
        const u64 kind = w[at] & 0xffff, len = w[at] >> 16 & 0xffff;
        if (!len || len > end - at || kind == K_PASS || kind == K_DRAIN || kind == K_BUILD_TOP || kind == K_BUILD_BOTTOM || kind == K_SPATIAL_UPSCALE || kind == K_TEMPORAL_UPSCALE) break;       // here the encoder ends anyway, or what comes is cut off
        const int is_told = kind == K_INDIRECT && len == 17 && w[at + 1] == 2;
        const u64 one = is_told ? w[at + 9] : kind == K_DISPATCH && len == 12 ? w[at + 1] : last;
        told += is_told;
        if (one != last && one != program && !nb_ohne_strahlen(one)) return 1;
        last = one;
    }
    if (told < RF_TOLD) return 1;
    *whole = at;
    return 0;
}
