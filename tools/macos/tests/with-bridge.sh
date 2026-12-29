#!/bin/sh
# Not a test, but what some of them are built with: the Objective-C source inside metal-bridge.sh, and behind it a main of the test's own, which can hand command words to the real submit.
#
#   with-bridge.sh OUTPUT < MAIN
#
# WINMAC_BRIDGE_ARCH=x86_64: as the game runs the bridge, under Rosetta. macOS keeps programs of its own for that, of MetalFX too, so what the chip does for one need not be what it does for the other.
# The linker signs an arm64 program by itself and no other one, and without a signature the bridge leaves MetalFX's temporal scaler alone.
set -eu
arch=${WINMAC_BRIDGE_ARCH:-arm64}
root="$(cd "$(dirname "$0")/../../.." && pwd)"
trap 'rm -f "$1.m" "$1.o"' EXIT
{ sed -n "/<<'OBJC'\$/,/^OBJC\$/p" "$root/tools/macos/metal-bridge.sh" | sed '1d;$d'; cat; } > "$1.m"
xcrun clang++ -arch "$arch" -std=c++20 -O1 -mmacosx-version-min=26.0 -fobjc-arc -w -I"$root/tools/metal/bridge" -x objective-c++ -c "$root/tools/metal/bridge/redstone-glue.h" -o "$1.o"
xcrun clang -arch "$arch" -O1 -mmacosx-version-min=26.0 -fobjc-arc -w -I"$root/tools/metal/bridge" "$1.m" "$root/tools/macos/dualsense.m" "$1.o" -o "$1" \
    -framework Metal -framework MetalFX -framework QuartzCore -framework Foundation -framework AppKit -framework GameController -framework CoreHaptics -framework ImageIO -framework IOKit -lz -lc++
[ "$arch" = arm64 ] || codesign -f -s - "$1" 2> /dev/null
