#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# How well AMD Redstone's camera is found (tools/metal/bridge/redstone-camera.h): the graphics chip's own text on the processor, in made-up streets
# whose camera is known, with traffic, one's own car and people in them. No graphics chip, no file of a game. How wide the title sees is what the line in
# redstone-glue.h says.
#   camera-test.sh [ROUNDS [NOISE_IN_PIXELS [WRONG_VIEW_FACTOR]]]
set -e
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -r "$work"' EXIT
wide="$(sed -n 's/^ *const float ty = .*, tx = \(.*\);$/\1/p' "$here/../bridge/redstone-glue.h")"
case "$wide" in *ty*c.*) ;; *) echo "redstone-glue.h: the line with how wide the title sees is another one"; exit 1 ;; esac
cat > "$work/test.cpp" <<'CPP'
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <random>
#include <string>
#include <vector>
#include <algorithm>
#include <array>
using namespace std;
typedef unsigned uint;
#define thread
#define constant static constexpr
#define RS_CODE(...) __VA_ARGS__
#include "redstone-camera.h"
#undef thread
#undef constant

struct V { double x, y, z; };
static V operator+(V a, V b) { return {a.x + b.x, a.y + b.y, a.z + b.z}; }
static V operator-(V a, V b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
static V operator*(V a, double k) { return {a.x * k, a.y * k, a.z * k}; }
static double dot(V a, V b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
struct Cam { V pos; double yaw, pitch, roll, fov; };
struct Axes { V r, u, f; };
static Axes axes(const Cam &c)
{
    const double cy = cos(c.yaw), sy = sin(c.yaw), cp = cos(c.pitch), sp = sin(c.pitch), cr = cos(c.roll), sr = sin(c.roll);
    const V f{sy * cp, sp, cy * cp}, r0{cy, 0, -sy}, u0{-sy * sp, cp, -cy * sp};
    return {r0 * cr + u0 * sr, u0 * cr - r0 * sr, f};
}
static const double NAH = 0.1;
static double SEITEN = 16 / 9.0;                             // what the title sees: how many times as wide as it is high
static bool project(const Cam &c, V p, double &x, double &y, double &d)
{
    const Axes a = axes(c);
    const V q = p - c.pos;
    const double z = dot(q, a.f), t = tan(c.fov / 2);
    if (z < 1e-3) return false;
    x = dot(q, a.r) / (z * t * SEITEN);
    y = dot(q, a.u) / (z * t);
    d = NAH / z;
    return true;
}
struct Kiste { V lo, hi, geht; };     // a box; `geht`: how far it moves by itself until now
struct Szene { vector<Kiste> kisten; bool boden = true, himmel = true; };
// The first hit from c through (x, y): the point, and how far what it belongs to has moved since the picture before.
static bool strahl(const Szene &s, const Cam &c, double x, double y, V &p, V &geht)
{
    const Axes a = axes(c);
    const double t = tan(c.fov / 2);
    const V dir = a.f + a.r * (x * t * SEITEN) + a.u * (y * t);
    double best = 1e30;
    geht = {0, 0, 0};
    if (s.boden && dir.y < -1e-6) best = -c.pos.y / dir.y;
    for (const auto &k : s.kisten) {
        double lo = 0, hi = 1e30;
        const double o[3] = {c.pos.x, c.pos.y, c.pos.z}, v[3] = {dir.x, dir.y, dir.z}, l[3] = {k.lo.x, k.lo.y, k.lo.z}, h[3] = {k.hi.x, k.hi.y, k.hi.z};
        for (int i = 0; i < 3; i++) {
            double p0 = (l[i] - o[i]) / v[i], p1 = (h[i] - o[i]) / v[i];
            if (p0 > p1) swap(p0, p1);
            lo = max(lo, p0); hi = min(hi, p1);
        }
        if (lo < hi && lo > 1e-3 && lo < best) { best = lo; geht = k.geht; }
    }
    if (best > 9000) { if (!s.himmel) return false; best = 9000; geht = {0, 0, 0}; }
    p = c.pos + dir * best;
    return true;
}
static float halb(double v) { return (float)(_Float16)v; }

static int W = 1280, H = 720, OW = 1920, OH = 1080;          // rendered, and the picture it is for
static float weit(float ty)
{
    const struct { unsigned width, height, render_width, render_height; } c = { unsigned(OW), unsigned(OH), unsigned(W), unsigned(H) };
    return WIDE;
}

struct Ergebnis { double anteil, fehler_still, p95, zurueck, p95z; bool gut; };
static Ergebnis lauf(const Szene &s, const Cam &jetzt, const Cam &davor, int runden, double rausch, unsigned saat, double falsch)
{
    mt19937 g(saat);
    normal_distribution<double> n(0, 1);
    // What the title says it sees, `falsch` times what it does.
    const float ty = tan(jetzt.fov / 2) * falsch, Ty = tan(davor.fov / 2) * falsch, tx = weit(ty), Tx = weit(Ty);
    const float pixels = H / 2.0f / Ty;
    vector<RsPoint> pp(RS_POINTS);
    double d2 = 0; int da = 0;
    for (int i = 0; i < RS_POINTS; i++) {
        const int px = (2 * (i % RS_COLUMNS) + 1) * W / (2 * RS_COLUMNS), py = (2 * (i / RS_COLUMNS) + 1) * H / (2 * RS_ROWS);
        const double x = (px + 0.5) / (W / 2) - 1, y = 1 - (py + 0.5) / (H / 2);
        V p, geht; double X, Y, D;
        RsPoint q{float(x) * tx, float(y) * ty, -1, 0, 0};
        if (strahl(s, jetzt, x, y, p, geht) && project(davor, p - geht, X, Y, D)) {
            double x0, y0, d0; project(jetzt, p, x0, y0, d0);
            // Motion as the title writes it: pixels of the render size, half floats.
            const float mx = halb((X - x) * (W / 2) + rausch * n(g)), my = halb((y - Y) * (H / 2) + rausch * n(g));
            if (fabs(mx) < W && fabs(my) < H) { q.d = d0; q.X = (x + mx / (W / 2)) * Tx; q.Y = (y - my / (H / 2)) * Ty; }
        }
        if (q.d >= 0) { d2 += q.d * q.d; da++; }
        pp[i] = q;
    }
    const float ds = 1 / sqrt(max(d2 / max(da, 1), 1e-12));
    for (auto &q : pp) if (q.d >= 0) q.d *= ds;
    // As the kernel does it.
    RsPose c = rs_rest(); float best = -1;
    for (int guess = 0; guess < RS_GUESSES; guess++) {
        RsPoint drei[3]; for (int k = 0; k < 3; k++) drei[k] = pp[rs_pick(guess, k)];
        RsPose v;
        if (!rs_guess(drei, v)) continue;
        float zahl = 0;
        for (int i = 0; i < RS_POINTS / 4; i++) { const RsPoint &q = pp[i * 4 + ((i >> 3) & 3)]; if (q.d >= 0) zahl += rs_agrees(rs_off(v, q, pixels)); }
        if (zahl > best) { best = zahl; c = v; }
    }
    for (int runde = 0; runde < runden; runde++) {
        float sum[RS_SUMS] = {}, z[6];
        for (auto &q : pp) if (q.d >= 0) rs_add(sum, c, q, rs_weight(runde, rs_off(c, q, pixels)));
        if (!rs_solve(sum, z)) break;
        rs_move(c, z);
    }
    int drin = 0;
    for (auto &q : pp) if (q.d >= 0 && rs_off(c, q, pixels) < 1) drin++;
    float hin[16], her[16];
    rs_matrix(c, ds, tx, ty, Tx, Ty, hin);
    const RsPose zur = rs_back(c);
    rs_matrix(zur, ds, Tx, Ty, tx, ty, her);
    Ergebnis e{};
    e.anteil = double(drin) / pp.size();
    e.gut = true;
    // Against the truth, on other points than those looked at: from now to before, and from before to now with the depth of before.
    vector<double> f, fz;
    for (int r = 0; r < 60; r++) for (int cc = 0; cc < 100; cc++) {
        const double x = (cc + 0.5) / 50 - 1, y = 1 - (r + 0.5) / 30;
        V p, geht; double X, Y, D;
        auto mal = [](const float *M, double x, double y, double d, double &X, double &Y) {
            const double w = M[3] * x + M[7] * y + M[11] * d + M[15];
            X = (M[0] * x + M[4] * y + M[8] * d + M[12]) / w; Y = (M[1] * x + M[5] * y + M[9] * d + M[13]) / w;
            return (M[2] * x + M[6] * y + M[10] * d + M[14]) / w;
        };
        if (strahl(s, jetzt, x, y, p, geht) && dot(geht, geht) == 0 && project(davor, p, X, Y, D) && fabs(X) < 1.2 && fabs(Y) < 1.2) {
            double x0, y0, d0, X1, Y1; project(jetzt, p, x0, y0, d0); const double d1 = mal(hin, x, y, d0, X1, Y1);
            f.push_back(hypot((X1 - X) * 960, (Y1 - Y) * 540)); e.gut &= fabs(d1 / D - 1) < 0.03;
        }
        if (strahl(s, davor, x, y, p, geht) && dot(geht, geht) == 0 && project(jetzt, p, X, Y, D) && fabs(X) < 1.2 && fabs(Y) < 1.2) {
            double x0, y0, d0, X1, Y1; project(davor, p, x0, y0, d0); const double d1 = mal(her, x, y, d0, X1, Y1);
            fz.push_back(hypot((X1 - X) * 960, (Y1 - Y) * 540)); e.gut &= fabs(d1 / D - 1) < 0.03;
        }
    }
    sort(f.begin(), f.end()); sort(fz.begin(), fz.end());
    if (!f.empty()) { e.fehler_still = f[f.size() / 2]; e.p95 = f[f.size() * 95 / 100]; }
    if (!fz.empty()) { e.zurueck = fz[fz.size() / 2]; e.p95z = fz[fz.size() * 95 / 100]; }
    return e;
}

int main(int argc, char **argv)
{
    const int runden = argc > 1 ? atoi(argv[1]) : RS_ROUNDS;
    const double rausch = argc > 2 ? atof(argv[2]) : 0.03, falsch = argc > 3 ? atof(argv[3]) : 1;
    const double G = M_PI / 180;
    auto strasse = [](unsigned saat) {
        Szene s; mt19937 g(saat); uniform_real_distribution<double> u(0, 1);
        for (int i = 0; i < 26; i++) for (int seite = -1; seite <= 1; seite += 2) {
            const double z = -40 + i * 14, b = 9 + 4 * u(g), h = 5 + 30 * u(g) * u(g), x = seite * (9 + 3 * u(g));
            s.kisten.push_back({{min(x, x + seite * b), 0, z}, {max(x, x + seite * b), h, z + 10 + 3 * u(g)}, {0, 0, 0}});
        }
        return s;
    };
    int schlecht = 0;
    auto sag = [&](const char *was, const Szene &s, Cam j, Cam d, double grenze) {
        double a = 1, f = 0, p = 0, z = 0, pz = 0; bool gut = true;
        for (unsigned saat = 1; saat <= 5; saat++) {
            const auto e = lauf(s, j, d, runden, rausch, saat, falsch);
            a = min(a, e.anteil); f = max(f, e.fehler_still); p = max(p, e.p95); z = max(z, e.zurueck); pz = max(pz, e.p95z); gut &= e.gut;
        }
        const bool ok = gut && p < grenze && pz < grenze;
        schlecht += !ok;
        printf("%-44s fits %3.0f %%  now->before median %.3f p95 %.3f   before->now median %.3f p95 %.3f px  %s\n", was, a * 100, f, p, z, pz, ok ? "ok" : "BAD");
    };
    Szene s = strasse(7);
    Cam c{{0, 1.7, 0}, 0, -3 * G, 0, 45 * G};
    auto um = [&](Cam v, V schritt, double yaw, double pitch, double roll = 0, double fov = 0) { v.pos = v.pos - schritt; v.yaw -= yaw * G; v.pitch -= pitch * G; v.roll -= roll * G; v.fov -= fov * G; return v; };
    sag("nothing moves", s, c, c, 0.5);
    sag("slow turn, 0.2 degrees", s, c, um(c, {0, 0, 0}, 0.2, 0), 0.5);
    sag("turn of 2 degrees", s, c, um(c, {0, 0, 0}, 2, 0.3), 0.5);
    sag("fast turn of 6 degrees", s, c, um(c, {0, 0, 0}, 6, 0.5), 0.6);
    sag("walk", s, c, um(c, {0, 0, 0.05}, 0.1, 0), 0.5);
    sag("drive, 120 km/h", s, c, um(c, {0, 0, 1.1}, 0.1, 0), 0.6);
    sag("drive and turn", s, c, um(c, {0.05, 0, 0.8}, 1.5, 0.1, 0.2), 0.6);
    sag("zoom", s, c, um(c, {0, 0, 0.3}, 0.1, 0, 0, 1.0), 0.6);
    // The title's own car ahead of the camera, moving with it, and traffic.
    Szene a = s;
    a.kisten.push_back({{-1.0, 0.1, 5}, {1.0, 1.5, 9}, {0, 0, 1.1}});
    a.kisten.push_back({{-4.5, 0.1, 14}, {-2.6, 1.6, 18}, {0, 0, -0.9}});
    a.kisten.push_back({{2.6, 0.1, 20}, {4.6, 2.9, 28}, {0, 0, 0.7}});
    sag("drive behind one's own car, traffic", a, c, um(c, {0, 0, 1.1}, 0.1, 0), 0.6);
    sag("the same in a bend", a, c, um(c, {0.05, 0, 1.0}, 1.8, 0, 0.3), 0.6);
    Szene n = s;
    n.kisten.push_back({{-1.3, 0.1, 3.4}, {1.3, 1.65, 8}, {0, 0, 1.1}});
    sag("the car large before the camera", n, c, um(c, {0, 0, 1.1}, 0.4, 0), 0.6);
    // A person near the camera that turns around them.
    Szene p = s;
    p.kisten.push_back({{-0.75, 0, 2.2}, {0.05, 1.85, 2.6}, {0.08, 0, 0.02}});
    sag("person near, camera circles", p, c, um(c, {0.1, 0, 0.01}, 2.2, 0.2), 0.6);
    Szene w; w.boden = false; w.himmel = false; w.kisten.push_back({{-20, -20, 6}, {20, 20, 8}, {0, 0, 0}});
    sag("a wall alone", w, c, um(c, {0.1, 0, 0}, 1, 0), 0.6);
    Szene h; h.boden = false;
    sag("the sky alone", h, c, um(c, {0, 0, 1.1}, 1, 0.5), 0.6);
    Szene l = s; Cam o = c; o.pos.y = 120; o.pitch = -35 * G;
    sag("from above", l, o, um(o, {0, 0.3, 1.5}, 0.8, 0.2), 0.6);
    // Rendered in tiles of 16 the picture is not quite 16:9, and what the title sees still is.
    for (const auto &[ow, oh] : {pair{1920, 1080}, pair{2560, 1440}}) for (const auto &[w, h] : {pair{960, 544}, pair{992, 560}, pair{1120, 624}}) {
        W = w; H = h; OW = ow; OH = oh;
        const string groesse = to_string(w) + "x" + to_string(h) + " to " + to_string(oh);
        sag((groesse + ", fast turn of 6 degrees").c_str(), s, c, um(c, {0, 0, 0}, 6, 0.5), 0.1);
        sag((groesse + ", drive in a bend, traffic").c_str(), a, c, um(c, {0.05, 0, 1.0}, 1.8, 0, 0.3), 0.1);
    }
    // 16:10 and 21:9: the title sees more, and the picture shown says how much. Nothing may take it for 16:9.
    for (const auto &[ow, oh, w, h] : {array{1920, 1200, 960, 600}, array{1920, 1200, 1280, 800}, array{2560, 1600, 1472, 920}, array{3456, 2160, 1280, 800}, array{3456, 2160, 1664, 1040},
                                       array{2560, 1080, 1288, 544}, array{2560, 1080, 1720, 720},
                                       array{3440, 1440, 1328, 560}, array{3440, 1440, 1720, 720}, array{3840, 1600, 1920, 800}}) {
        W = w; H = h; OW = ow; OH = oh; SEITEN = double(ow) / oh;
        const string groesse = to_string(w) + "x" + to_string(h) + " to " + to_string(ow) + "x" + to_string(oh);
        sag((groesse + ", fast turn").c_str(), s, c, um(c, {0, 0, 0}, 6, 0.5), 0.1);
        sag((groesse + ", bend, traffic").c_str(), a, c, um(c, {0.05, 0, 1.0}, 1.8, 0, 0.3), 0.1);
    }
    printf("%d bad\n", schlecht);
    return schlecht != 0;
}
CPP
c++ -std=c++20 -O2 -Wall -Wno-unused-function -I"$here/../bridge" "-DWIDE=$wide" -o "$work/test" "$work/test.cpp"
"$work/test" "$@"
