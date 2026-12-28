#!/bin/sh
# What of the title's own motion the clouds may take the place of (WINMAC_CLOUD_MOTION, tools/metal/bridge/cloud-motion.h): the lines the
# kernels share with this test, and with them the way of a cloud past a camera. No graphics chip is asked for anything.
set -eu
cd "$(dirname "$0")/../../.."
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-clouds.XXXXXX")"
trap 'rm -f "$tmp/check" "$tmp/kernels.metal" "$tmp/kernels.air"; rmdir "$tmp"' EXIT
clang -std=c11 -Wall -Werror -x c -o "$tmp/check" - <<'C'
#include <assert.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "tools/metal/bridge/cloud-motion.h"
CLOUD_MATH

static int near(double a, double b, double by) { return fabs(a - b) <= by; }

int main(int argc, char **argv)
{
    // The light that gets through: the brightest of the three colours counts, and what is no light at all hides nothing.
    assert(cloud_hides(0, 0, 0) == 1 && cloud_hides(1, 1, 1) == 0 && near(cloud_hides(0.1f, 0.4f, 0.2f), 0.6, 1e-6));
    assert(cloud_hides(2, 0, 0) == 0 && cloud_hides(-1, -1, -1) == 0 && cloud_hides(NAN, NAN, NAN) == 0 && cloud_hides(INFINITY, 0, 0) == 0);
    // Depth where 1 is near and 0 endlessly far: 0 stands for the sky.
    assert(cloud_wall(0, 0.05f) == 0 && near(cloud_wall(1, 0.05f), 0.05, 1e-7) && near(cloud_wall(0.0005f, 0.05f), 100, 1e-3) && cloud_wall(NAN, 0.05f) == 0);
    // No cloud, a thin one, one that hides most, one that hides all; before the sky.
    assert(cloud_part(1, 0, 0) == 0 && cloud_part(1, -5, 0) == 0 && cloud_part(1, NAN, 0) == 0 && cloud_part(NAN, 100, 0) == 0);
    assert(cloud_part(0, 100, 0) == 0 && cloud_part(0.5f, 100, 0) == 0 && near(cloud_part(0.7f, 100, 0), 0.5, 1e-5) && cloud_part(0.9f, 100, 0) == 1 && cloud_part(1, 100, 0) == 1);
    // Before a wall: only when next to nothing of the wall is left, and never where the cloud reaches it or lies behind it.
    assert(cloud_part(0.9f, 100, 1000) == 0 && near(cloud_part(0.94f, 100, 1000), 0.5, 1e-4) && cloud_part(0.99f, 100, 1000) == 1);
    assert(cloud_part(1, 100, 100) == 0 && cloud_part(1, 100, 124) == 0 && cloud_part(1, 100, 126) == 1 && cloud_part(1, 100, 5) == 0);
    // Clouds of three sixteenths of the picture, with their height rounded up, of a half and of all of it. Not those of a square view, nor any larger or far smaller.
    assert(cloud_shape(240, 136, 1280, 720) && cloud_shape(276, 156, 1472, 828) && cloud_shape(480, 270, 2560, 1440) && cloud_shape(480, 272, 2560, 1440));
    assert(cloud_shape(640, 360, 1280, 720) && cloud_shape(1280, 720, 1280, 720) && cloud_shape(240, 135, 1280, 720));
    // The sizes below that are not 16:9 to the pixel, and neither are their clouds.
    assert(cloud_shape(180, 104, 960, 544) && cloud_shape(188, 108, 992, 560) && cloud_shape(212, 120, 1120, 624) && !cloud_shape(256, 256, 960, 544));
    assert(!cloud_shape(256, 256, 1280, 720) && !cloud_shape(240, 160, 1280, 720) && !cloud_shape(240, 126, 1280, 720) && !cloud_shape(260, 136, 1280, 720));
    assert(!cloud_shape(0, 0, 1280, 720) && !cloud_shape(1920, 1080, 1280, 720) && !cloud_shape(64, 36, 1280, 720));
    // It never jumps: a little more cloud is a little more of its motion, up to all of it.
    for (int wall = 0; wall <= 1000; wall += 1000) for (float last = 0, h = 0; h <= 1; h += 0.001f) {
        const float part = cloud_part(h, 100, (float)wall);
        assert(part >= last && part <= 1 && part - last < 0.02f);
        last = part;
    }
    // A camera that flies sideways past a cloud: the points of the cloud move by more than the turn of the camera, which is what the title says
    // of the sky. With the part above the upscaler looks where the cloud was. The picture is 1280x720 at an angle of 50 degrees.
    const double f = 360 / tan(25 * M_PI / 180), go = 4, turn = 0.01;
    for (double far = 50; far <= 3200; far *= 4) for (double x = -600; x <= 600; x += 200) {
        // Where a point `far` away at column x was in the picture before: the camera stood `go` to the left and looked `turn` further to the right.
        const double X = x / f * far + go, Z = far, was_x = X * cos(turn) - Z * sin(turn), was_z = X * sin(turn) + Z * cos(turn);
        const double cloud = (was_x / was_z * f - x) / 1280, sky = tan(atan(x / f) - turn) * f - x;
        const float part = cloud_part(0.97f, (float)far, cloud_wall(0, 0.05f));
        const double given = sky * (1 - part) + cloud * 1280 * part;
        assert(near(given, was_x / was_z * f - x, 0.01));
        assert(fabs(sky - given) > (far < 1000 ? 0.9 * f * go / far : 0.5));
    }
    // What the log is told: nothing for three minutes, then in how many pictures there was something, and "none" only once until there is.
    struct cloud_count count = { 0 };
    char line[256] = "";
    const uint64_t second = 1000000000ull;
    uint64_t now = 5 * second;
    for (int i = 0; i < 180; i++, now += second) assert(!cloud_told(&count, now, i % 3 == 0, line, sizeof line) && !line[0]);
    assert(cloud_told(&count, now, 0, line, sizeof line) && strstr(line, "in 60 of the last 181 pictures") && !strstr(line, "not said again"));
    for (int i = 0; i < 179; i++) assert(!cloud_told(&count, now += second, 0, line, sizeof line));
    assert(cloud_told(&count, now += second, 0, line, sizeof line) && strstr(line, "in 0 of the last 180 pictures") && strstr(line, "not said again"));
    for (int i = 0; i < 1000; i++) assert(!cloud_told(&count, now += second, 0, line, sizeof line));
    int told = 0;
    for (int i = 0; i < 360; i++) told += cloud_told(&count, now += second, 1, line, sizeof line);
    assert(told == 2 && strstr(line, "in 180 of the last 180 pictures"));
    if (argc > 1) {
        FILE *to = fopen(argv[1], "w");
        assert(to && fputs(CLOUD_SOURCE, to) >= 0 && !fclose(to));
    }
}
C
"$tmp/check" "$tmp/kernels.metal"
# The kernels are compiled while the game runs. Where Apple's compiler is there, their text is tried here.
if xcrun -sdk macosx -f metal > /dev/null 2>&1; then
    xcrun -sdk macosx metal -Wall -Werror -c -o "$tmp/kernels.air" "$tmp/kernels.metal"
fi
echo 'Cloud motion checks passed'
