#!/bin/sh
# What the bridge lets go when the graphics chip's memory is nearly full (tools/metal/bridge/tight-memory.h).
# Only its own text with made-up numbers. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-tight-memory.XXXXXX")"
trap 'rm -f "$tmp/check.c" "$tmp/check"; rmdir "$tmp"' EXIT

# The bridge does with the numbers what is checked below.
grep -q '        tm_look(a->target, a->allocated);' "$bridge"
grep -q 'const int drop = tm_drop(m4_pool_n, m4_pool_low, now || atomic_load(&tm_over));' "$bridge"
grep -q 'const u64 after = tm_every(m4_ring_trim_ns());' "$bridge"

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
    // Enough memory: no target. All is as before, however much the device holds.
    tm_look(0, 40 * G);
    assert(!asked() && tm_every(10 * S) == 10 * S && tm_every(0) == 0);
    for (int n = 0; n <= 64; n++) for (int least = 0; least <= n; least++)
        assert(tm_drop(n, least, 0) == (least > 2 ? least - 2 : 0));
    // A target, and the device is under it.
    tm_look(12 * G, 11 * G);
    assert(!asked());
    tm_look(12 * G, 12 * G);
    assert(!asked() && tm_every(10 * S) == 10 * S);
    // Past it: all that rest go at once, then every five seconds.
    tm_look(11 * G, 12 * G);
    assert(asked() && tm_every(10 * S) == 5 * S && tm_every(0) == 5 * S && tm_every(3 * S) == 3 * S);
    tm_look(11 * G, 12 * G);
    assert(!asked() && tm_every(10 * S) == 5 * S);
    assert(tm_drop(10, 0, 1) == 10 && tm_drop(0, 0, 1) == 0);
    // Under it again, and past it once more.
    tm_look(11 * G, 10 * G);
    assert(!asked() && tm_every(10 * S) == 10 * S);
    tm_look(11 * G, 12 * G);
    assert(asked());
    puts("tight memory: nothing changes while there is enough, past the target what rests goes at once and every 5 s");
    return 0;
}
C
/usr/bin/clang -std=gnu11 -Wall -Wextra -Werror -I"$root/tools/metal/bridge" "$tmp/check.c" -o "$tmp/check"
"$tmp/check"
