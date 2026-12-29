#!/bin/sh
# What the bridge lets go when the graphics chip's memory is nearly full, and how it tells winmac.exe that work was lost for want of it (tools/metal/bridge/tight-memory.h).
# Only its own text with made-up numbers. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-tight-memory.XXXXXX")"
trap 'rm -f "$tmp/check.c" "$tmp/check"; rmdir "$tmp"' EXIT

# Both sides have the same mark, and the bridge does with the numbers what is checked below.
grep -q '^#define TM_MARK 0x4c4f5354ull' "$root/tools/metal/bridge/tight-memory.h"
grep -q '^    const MARK: u64 = 0x4c4f_5354;$' "$root/crates/winmac-gpu/src/tight.rs"
grep -q 'if (!e || er_code(e) == 8) atomic_fetch_add(&hf_fehler_voll, 1);' "$bridge"
grep -q '        tm_look(a->target, a->allocated, voll);' "$bridge"
grep -q '            a->detail = tm_answer(voll);' "$bridge"
grep -q 'const int drop = tm_drop(m4_pool_n, m4_pool_low, now || atomic_load(&tm_over));' "$bridge"
grep -q 'const u64 after = tm_every(m4_ring_trim_ns());' "$bridge"
# Every pass over the textures asks for the look at the memory, and sample_heaps alone decides whether anybody goes by it. With a condition of its own before that, a start with
# WINMAC_METAL_TIGHT but without WINMAC_TEX_HEAPS_RECLAIM (play-main-mac.sh) never looked before work was lost.
grep -q '^    super::governor::sample_heaps(frame);$' "$root/crates/winmac-gpu/src/metal/texture.rs"
grep -q '^    if (!tex_heaps_reclaim_on() && !footprint_brake_on() && !super::tight::on()) || frame == 0 {$' "$root/crates/winmac-gpu/src/metal/governor.rs"
# The rules are tested by themselves. Whoever does what they say needs a graphics chip, so here only stands that each of them still asks: the look, the frame after an error, the kept textures,
# the upload buffers and the title's own room.
gpu="$root/crates/winmac-gpu/src"
grep -q '^        super::tight::told(&memory);$' "$gpu/metal/governor.rs"
grep -q '^    let for_target = super::governor::look(frame) | super::tight::frame(frame);$' "$gpu/metal/memory.rs"
grep -q '^                self.limit = crate::tight::kept(self.limit, crate::metal::tight::level());$' "$gpu/mips.rs"
grep -q '^    .chain(crate::tight::chunks(super::tight::level()))$' "$gpu/metal/texture.rs"
grep -q '^    let eased = if share < now.share { crate::pager::ease(share) } else { None };$' "$gpu/metal/tight.rs"

cat > "$tmp/check.c" <<'C'
#include <assert.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include "tight-memory.h"
#define S 1000000000ull
#define G (1ull << 30)
static int asked(void) { return atomic_exchange(&tm_now, 0); }
int main(void)
{
    // Enough memory: no target. All is as before, however much the device holds and whatever was lost.
    tm_look(0, 40 * G, 0);
    assert(!asked() && tm_every(10 * S) == 10 * S && tm_every(0) == 0);
    tm_look(0, 40 * G, 7);
    assert(!asked() && tm_every(10 * S) == 10 * S);
    for (int n = 0; n <= 64; n++) for (int least = 0; least <= n; least++)
        assert(tm_drop(n, least, 0) == (least > 2 ? least - 2 : 0));
    // A target, and the device is under it.
    tm_look(12 * G, 11 * G, 7);
    assert(asked());                                     // the seven are heard of now
    tm_look(12 * G, 12 * G, 7);
    assert(!asked() && tm_every(10 * S) == 10 * S);
    // Past it: all that rest go at once, then every five seconds.
    tm_look(11 * G, 12 * G, 7);
    assert(asked() && tm_every(10 * S) == 5 * S && tm_every(0) == 5 * S && tm_every(3 * S) == 3 * S);
    tm_look(11 * G, 12 * G, 7);
    assert(!asked() && tm_every(10 * S) == 5 * S);
    assert(tm_drop(10, 0, 1) == 10 && tm_drop(0, 0, 1) == 0);
    // One more order lost: at once again.
    tm_look(11 * G, 12 * G, 8);
    assert(asked());
    tm_look(11 * G, 12 * G, 8);
    assert(!asked());
    // Under it again, and past it once more.
    tm_look(11 * G, 10 * G, 8);
    assert(!asked() && tm_every(10 * S) == 10 * S);
    tm_look(11 * G, 12 * G, 8);
    assert(asked());
    const uint64_t mark = 0x4c4f5354ull << 32;
    assert(tm_answer(0) == mark && tm_answer(131) == (mark | 131) && tm_answer(1ull << 40) == (mark | 0xffffffffull));
    puts("tight memory: nothing changes while there is enough, past the target what rests goes at once and every 5 s, a lost order asks for it again");
    return 0;
}
C
/usr/bin/clang -std=gnu11 -Wall -Wextra -Werror -I"$root/tools/metal/bridge" "$tmp/check.c" -o "$tmp/check"
"$tmp/check"
