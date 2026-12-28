#!/bin/sh
# The memory for the counts of indirect calls (tools/metal/bridge/count-memory.h): a submission that takes it over from an earlier one finds nothing to do in it, wherever
# its own calls look. With WINMAC_M4_COUNTS_CLEAR=0 only the first bytes are empty, as it was. The bridge's own text with made-up submissions. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-count-memory.XXXXXX")"
trap 'rm -f "$tmp/check.c" "$tmp/check"; rmdir "$tmp"' EXIT

# Both ways to the GPU (Metal 4 and the older one) take such memory, each in its own place: both have to clear what their submission needs of it.
for head in clamp_head 16; do [ "$(grep -c "cm_clear(scratch.contents, scratch.length, scratch_bytes, $head);" "$bridge")" = 1 ]; done
if grep -n 'memset(scratch.contents' "$bridge"; then echo "this clears only a part of it"; exit 1; fi

{
    cat <<'C'
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
typedef unsigned long long u64;
enum { K_INDIRECT = 1, K_OTHER };
C
    sed -n '/^struct clamp_job {/,/^};/p' "$bridge"
    cat "$root/tools/metal/bridge/count-memory.h"
    # What a submission takes, once from each way.
    n=0
    sed -n 's/^ *\(scratch_bytes += ((w\[i + 5\] \* rec_bytes + 15.*sizeof(struct clamp_job);\)$/\1/p' "$bridge" | while read -r line; do
        n=$((n + 1))
        echo "static u64 needs_$n(const u64 *w, u64 words, u64 head)
{
    u64 scratch_bytes = head;
    for (u64 i = 0; i < words; i += w[i] >> 16 & 0xffff) {
        if ((w[i] & 0xffff) != K_INDIRECT) continue;
        const u64 rec_bytes = (w[i + 1] == 4 || w[i + 1] == 5) ? 32 : 20;
        $line
    }
    return scratch_bytes;
}"
    done
    cat <<'C'
enum { WORDS = 17 * 4000, ROOM = 1 << 20 };
static u64 w[WORDS], at[4000];
static uint32_t dice = 7;
static uint32_t any(uint32_t below) { dice = dice * 1664525 + 1013904223; return (dice >> 8) % below; }
static u64 submission(int calls)                        // some calls of all kinds, with other commands between them
{
    u64 n = 0;
    for (int c = 0; c < calls; c++) {
        if (any(3) == 0) { w[n] = (u64)5 << 16 | K_OTHER; n += 5; }
        w[n] = (u64)17 << 16 | K_INDIRECT;
        w[n + 1] = any(7);
        w[n + 5] = any(9) ? 1 : any(40);                // records
        n += 17;
    }
    assert(n <= WORDS);
    return n;
}
// Where the records of each call are, as submit has it: the jobs of a pass first, then their records.
static u64 places(u64 words, u64 head)
{
    u64 used = head, n = 0, first[4000], kind[4000], records[4000];
    for (u64 i = 0; i < words; i += w[i] >> 16 & 0xffff)
        if ((w[i] & 0xffff) == K_INDIRECT) { kind[n] = w[i + 1]; records[n++] = w[i + 5]; }
    for (u64 a = 0; a < n;) {
        const u64 most = a + 1 + any(20), end = most < n ? most : n;           // the calls of one pass
        used += (end - a) * sizeof(struct clamp_job);
        for (u64 c = a; c < end; c++) { first[c] = used; used += (records[c] * (kind[c] == 4 || kind[c] == 5 ? 32 : 20) + 15) & ~15ull; at[c] = first[c]; }
        a = end;
    }
    return used;
}

int main(void)
{
    uint8_t *const memory = malloc(ROOM);
    const char *const set = getenv("WINMAC_M4_COUNTS_CLEAR");
    if (set && !strcmp(set, "0")) {                     // as it was: the first bytes, and all else stays
        for (u64 head = 16; head <= 128; head += 112) {
            memset(memory, 0xee, ROOM);
            cm_clear(memory, ROOM, 4096, head);
            for (u64 b = 0; b < ROOM; b++) assert(memory[b] == (b < head ? 0 : 0xee));
        }
        cm_clear(NULL, 0, 4096, 16);
        puts("ok, turned off");
        return 0;
    }
    static const u64 heads[2] = { 16, 128 };
    for (int round = 0; round < 4000; round++) {
        const u64 head = heads[round & 1], words = submission(1 + (int)any(round < 3990 ? 60 : 2000));
        const u64 bytes = needs_1(w, words, head), used = places(words, head);
        assert(bytes == needs_2(w, words, head));       // both ways take as much
        assert(used <= bytes && bytes <= ROOM);         // no call looks behind what is cleared
        memset(memory, 0xee, ROOM);                     // as an earlier submission left it: read as a count that is 4 billion
        cm_clear(memory, ROOM, bytes, head);
        u64 c = 0;
        for (u64 i = 0; i < words; i += w[i] >> 16 & 0xffff) {
            if ((w[i] & 0xffff) != K_INDIRECT) continue;
            const u64 size = w[i + 5] * (w[i + 1] == 4 || w[i + 1] == 5 ? 32 : 20);
            for (u64 b = 0; b < size; b++) if (memory[at[c] + b]) { printf("call %llu of round %d finds something at byte %llu\n", c, round, b); return 1; }
            c++;
        }
        for (u64 b = 0; b < head; b++) assert(!memory[b]);
        for (u64 b = bytes; b < ROOM; b++) assert(memory[b] == 0xee);      // and nothing is cleared for nobody
    }
    // No memory (there was none to be had), and less than is needed.
    cm_clear(NULL, 0, 4096, 16);
    memset(memory, 0xee, 200);
    cm_clear(memory, 100, 4096, 16);
    assert(!memory[99] && memory[100] == 0xee);

    struct timespec a, b;
    for (u64 bytes = 4096; bytes <= 262144; bytes *= 8) {
        clock_gettime(CLOCK_MONOTONIC, &a);
        for (int i = 0; i < 20000; i++) { cm_clear(memory, ROOM, bytes, 16); __asm__ volatile("" : : "r"(memory) : "memory"); }
        clock_gettime(CLOCK_MONOTONIC, &b);
        printf("clearing %llu KB takes %.2f us\n", bytes / 1024, ((b.tv_sec - a.tv_sec) * 1e9 + (b.tv_nsec - a.tv_nsec)) / 20000 / 1000);
    }
    free(memory);
    puts("ok");
    return 0;
}
C
} > "$tmp/check.c"
xcrun clang -std=c11 -Wall -Wextra -Werror -Wno-unused-parameter -O1 "$tmp/check.c" -o "$tmp/check"
unset WINMAC_M4_COUNTS_CLEAR
"$tmp/check"
WINMAC_M4_COUNTS_CLEAR=1 "$tmp/check" | tail -1
WINMAC_M4_COUNTS_CLEAR=0 "$tmp/check"
