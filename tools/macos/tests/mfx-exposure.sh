#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# The exposure MetalFX's temporal scaler is told (mfx_exposure in tools/macos/metal-bridge.sh): one that fits the light of a title that has it found, 1 for
# a title that does not, and a player's own instead of both. The bridge's own text; no graphics chip is asked for anything.
set -eu
cd "$(dirname "$0")/../../.."
bridge=tools/macos/metal-bridge.sh
check=$(mktemp "${TMPDIR:-/tmp}/winmac-mfx-exposure.XXXXXX")
trap 'rm -f "$check"' EXIT
{
    printf '#include <stdio.h>\n#include <stdlib.h>\n'
    sed -n '/^static float mfx_exposure(/,/^}/p' "$bridge"
    cat <<'C'
int main(void)
{
    mfx_exposure(1); mfx_exposure(0);           // asked for every picture, told once
    printf("%g %g\n", (double)mfx_exposure(1), (double)mfx_exposure(0));
}
C
} | clang -std=c11 -Wall -Werror -x c -o "$check" -
is() { # value of the switch, the two numbers, how many lines in the log
    said=$(WINMAC_METALFX_EXPOSURE="$1" "$check" 2>&1)
    [ "$(printf '%s\n' "$said" | tail -1)" = "$2" ] && [ "$(printf '%s\n' "$said" | wc -l | tr -d ' ')" = "$(($3 + 1))" ] || { printf 'wrong with "%s": %s\n' "$1" "$said"; exit 1; }
}
[ "$(env -u WINMAC_METALFX_EXPOSURE "$check" 2>&1)" = '0.05 1' ]
is '' '0.05 1' 0
is 1 '1 1' 1
is 0.03 '0.03 0.03' 1
is 100 '100 100' 1
for none in 0 0.001 101 -1 nan bright 0.1x; do is "$none" '0.05 1' 1; done
# Both ways through the bridge tell which kind of title it is, by its flag for an exposure that is found.
[ "$(grep -c '? ensure_mfx_unit_exp((uflags & 0x20ull) != 0) : nil;' "$bridge")" = 2 ]
[ "$(grep -c 'ensure_mfx_unit_exp(' "$bridge")" = 3 ]
[ "$(grep -c '__fp16 value = (__fp16)mfx_exposure(found);' "$bridge")" = 1 ]
# FSR 4 takes a title that has it found at its word, and does not look at this number.
grep -q 'f.exposure = (flags & 0x20u) ? nil : scaler.exposureTexture;' tools/macos/fsr4/build.sh
echo 'MetalFX exposure checks passed'
