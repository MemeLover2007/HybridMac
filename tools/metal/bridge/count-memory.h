// count-memory.h: the memory for the counts of indirect calls begins empty. Included by metal-bridge.sh.
//
// What the title's memory tells a call to do is checked by a program on the GPU, which writes it, cut to what is allowed, into memory of this library's own (CLAMP_SOURCE). The calls read it there.
// That memory is used again as soon as the submission that had it is done, and only its first bytes were cleared. The rest still held what that one had there: counts, but also addresses and sizes,
// and the next one has its records in other places. If the GPU loses the command buffer with that program, the calls in the next buffer of the same submission still run. Then they must find nothing to
// do, and not an address as a number of vertices.
// `bytes`: what this submission takes, `room`: what there is.
static void cm_clear(void *memory, u64 room, u64 bytes)
{
    if (memory) memset(memory, 0, bytes < room ? bytes : room);
}
