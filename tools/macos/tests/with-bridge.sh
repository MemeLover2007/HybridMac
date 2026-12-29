#!/bin/sh
# Not a test, but what some of them are built with: the Objective-C source inside metal-bridge.sh, and behind it a main of the test's own, which can hand command words to the real submit.
#
#   with-bridge.sh OUTPUT < MAIN
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
trap 'rm -f "$1.m" "$1.o"' EXIT
{ sed -n "/<<'OBJC'\$/,/^OBJC\$/p" "$root/tools/macos/metal-bridge.sh" | sed '1d;$d'; cat; } > "$1.m"
xcrun clang++ -arch arm64 -std=c++20 -O1 -mmacosx-version-min=26.0 -fobjc-arc -w -I"$root/tools/metal/bridge" -x objective-c++ -c "$root/tools/metal/bridge/redstone-glue.h" -o "$1.o"
xcrun clang -arch arm64 -O1 -mmacosx-version-min=26.0 -fobjc-arc -w -I"$root/tools/metal/bridge" "$1.m" "$root/tools/macos/dualsense.m" "$1.o" -o "$1" \
    -framework Metal -framework MetalFX -framework QuartzCore -framework Foundation -framework AppKit -framework GameController -framework CoreHaptics -framework ImageIO -framework IOKit -lz -lc++
