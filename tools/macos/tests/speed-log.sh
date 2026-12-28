#!/bin/sh
# The sums the bridge writes for "./Start.command speedlog on" (WINMAC_M4_PROF_TABLE, lines with GPUTIME), and the table the starter makes of them. The bridge's own text with made-up passes and
# made-up time marks. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-speed-log.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check" "$tmp/lines"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#include <assert.h>
#include <math.h>
#include <os/lock.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
typedef uint64_t u64;
static _Atomic u64 tm_bild;
static struct { int fein; } m4_prof_slots[2];
static u64 m4_ph_get(u64 h) { return h && h < 9000 ? ((u64)0xabc << 52) + (h << 32) + 7 : 0; }   // the pipelines of this library's own programs have no hash
OBJC
    sed -n '/^static int m4_pass_profile_on(void)/,/^}/p; /^static int pt_jedes(void)/,/^}/p; /^static int pt_fein;/,/^}/p' "$bridge"
    sed -n '/^static double m4_slow_cb_ms(void)/,/^}/p; /^static double pt_langsam_ms(int slot)/p' "$bridge"
    sed -n '/^static void hf_sag(.*)  *\/\/ past/,/^}/p' "$bridge"
    sed -n '/^#define M4_PROF_PASS_MAX_PIPES/p; /^struct m4_prof_pass {/,/^};/p' "$bridge"
    sed -n '/^\/\/ ---- begin tafel/,/^\/\/ ---- end tafel/p' "$bridge"
    cat <<'OBJC'
enum { DRAW, COMPUTE, STRUCTURES, COPY, UPSCALING };
struct order { struct m4_prof_pass pass[2048]; u64 ts[4096]; int passes; u64 ticks; };
static void add(struct order *o, uint8_t kind, u64 first, int programs, double ms)     // marks 1000 ticks apart between two passes
{
    struct m4_prof_pass *p = &o->pass[o->passes];
    memset(p, 0, sizeof *p);
    p->kind = kind;
    p->pipe_h = first;
    p->n_pipes = (uint8_t)(programs > 64 ? 64 : programs);
    p->pipes_overflow = (uint16_t)(programs > 64 ? programs - 64 : 0);
    p->s_idx = (uint16_t)(2 * o->passes);
    p->e_idx = (uint16_t)(2 * o->passes + 1);
    o->ts[p->s_idx] = o->ticks += 1000;
    o->ts[p->e_idx] = o->ticks += (u64)(ms * 24000);
    o->passes++;
}
static double now = 5000;                                   // seconds, as Metal says when an order ran
static void done(struct order *o, double gap)
{
    const double ms = (double)(o->ticks - o->ts[0]) / 24000;
    pt_auftrag(o->pass, o->passes, o->ts, 2 * o->passes, 0, now, now + ms / 1000, pt_fein, pt_bild);
    now += (ms + gap) / 1000;
    o->passes = 0;
}
static void *many(void *arg)
{
    struct order *o = calloc(1, sizeof *o);
    for (int i = 0; i < 2000; i++) {
        o->ticks = 1000000; o->passes = 0;
        for (int k = 0; k < 4; k++) add(o, COMPUTE, 1 + (u64)k, 1, 1);
        pt_auftrag(o->pass, 4, o->ts, 8, 0, 9000 + i * .001, 9000 + i * .001 + .004, 0, 100000);
    }
    free(o);
    return arg;
}

int main(int count, char **what)
{
    (void)what;
    if (count > 1) {                                        // off: nothing is done, and nothing is said
        for (int i = 0; i < 100; i++) { atomic_store(&tm_bild, i); for (int art = 0; art < 4; art++) assert(pt_modus(art) == art); }
        assert(!pt_jedes() && !pt_fein && !pt_bild);
        return 0;
    }
    assert(pt_jedes() == 31);
    struct order *o = calloc(1, sizeof *o);
    int alone = 0;
    for (u64 n = 1; n <= 1000; n++) {                       // 1000 pictures of 40 ms: four windows and a bit
        atomic_store(&tm_bild, n);
        o->ticks = 1000000 + n * 960000;
        assert(pt_modus(1) == (n % 31 ? 1 : 2));
        if (pt_fein) {                                      // each program on its own
            alone++;
            for (int i = 0; i < 300; i++) add(o, COMPUTE, 1 + (u64)i, 1, i ? .05 : 2);
        } else {
            add(o, COMPUTE, 1, 300, 6);
        }
        add(o, COMPUTE, 9999, 1, .25);                      // a program of our own
        add(o, DRAW, 500 + n % 7, 40, 3);                   // the main picture: another program is the first to draw each time
        o->pass[o->passes - 1].ziele = pt_ziele(1280, 720, 0x11f);
        o->pass[o->passes - 1].drawn = 500;
        o->pass[o->passes - 1].meshes = 450;
        add(o, DRAW, 400, 1, .5);                           // an effect over the whole picture
        o->pass[o->passes - 1].ziele = pt_ziele(1280, 720, 1);
        o->pass[o->passes - 1].direct_draws = 1;
        o->pass[o->passes - 1].direct_verts = 3;
        o->pass[o->passes - 1].drawn = 1;
        add(o, DRAW, 401, 1, n % 2 ? 1 : 0);                // shadow maps with one program: by the target all the same, and none of it every other time
        o->pass[o->passes - 1].ziele = pt_ziele(2048, 2048, 0x100);
        o->pass[o->passes - 1].ind_draws = 12;
        o->pass[o->passes - 1].drawn = o->pass[o->passes - 1].meshes = 24;
        done(o, .1);
        add(o, STRUCTURES, 0, 0, 1);
        add(o, COPY, 0, 0, .125);
        add(o, UPSCALING, 0xf544, 1, 1.5);
        if (n == 100) o->ts[1] = 0;                         // a mark that is missing
        if (n == 200) atomic_fetch_add(&pt_ohne, 1);        // an order that got none
        done(o, 40 - 13.5);
    }
    assert(alone == 32);
    // An order of a picture measured program by program is not slow for that alone, and one without marks has no place to look at
    m4_prof_slots[1].fein = 1;
    assert(pt_langsam_ms(-1) == 100 && pt_langsam_ms(0) == 100 && pt_langsam_ms(1) == 500);
    // Four threads that end orders at once: nothing is lost
    pthread_t t[4];
    memset(pt, 0, sizeof pt); pt_ab = 0;
    for (int i = 0; i < 4; i++) pthread_create(&t[i], NULL, many, NULL);
    for (int i = 0; i < 4; i++) pthread_join(t[i], NULL);
    assert(pt[0].auftraege == 8000 && pt[0].bilder == 1 && pt[0].zeilen == 4 && pt[0].takte == 8000ull * 4 * 24000);
    // More rows than there is room for: counted, and nothing hangs
    for (u64 i = 0; i < PT_ZEILEN + 10; i++) pt_dazu(&pt[0], COMPUTE, 1 + (i << 20), 1, 1);
    assert(pt[0].zeilen == PT_ZEILEN && pt[0].voll == 14);
    free(o);
    return 0;
}
OBJC
} > "$tmp/check.m"

clang -Wall -Wextra -Wno-unused-function -fobjc-arc -fsanitize=address,undefined -framework Foundation "$tmp/check.m" -o "$tmp/check"
test -z "$("$tmp/check" off 2>&1)"
test -z "$(WINMAC_M4_PROF_TABLE=31 "$tmp/check" off 2>&1)"
test -z "$(WINMAC_M4_PASS_PROFILE=2 WINMAC_M4_PROF_TABLE=31 "$tmp/check" off 2>&1)"
test "$(grep -c 'm4_slow_cb_ms()' "$bridge")" = 2          # in pt_langsam_ms and the comment above it: whoever asks if an order was slow asks there
WINMAC_M4_SLOW_CB_MS=100 WINMAC_M4_PASS_PROFILE=1 WINMAC_M4_PROF_TABLE=31 "$tmp/check" 2> "$tmp/lines" || { grep -v "^GPUTIME" "$tmp/lines"; exit 1; }

/usr/bin/python3 -I -B - "$root/tools/starter" "$tmp/lines" <<'PY'
import sys
sys.path.insert(0, sys.argv[1])
from kern import zeittafel as z
sammler, zeilen = z.Sammler(), open(sys.argv[2], 'rb').read().splitlines(keepends=True)
assert all(x.startswith(b'GPUTIME ') and len(x) < 4096 for x in zeilen), zeilen[:3]
for x in zeilen:
    sammler.zeile(x)
f = [z.lesen(x) for x in sammler.fenster]
assert len(f) == 4 and all(f), len(f)                 # what came behind them was not finished
assert [x['jedes'] for x in f] == [31]*4 and sum(x['fehlen'] for x in f) == 1 and sum(x['ohne'] for x in f) == 1
assert all(9.9e9 < x['bis']-x['ab'] < 10.1e9 and 240 <= x['p']['bilder']+x['e']['bilder'] <= 260 for x in f), [(x['bis']-x['ab'], x['p']['bilder']) for x in f]
t = z.rechnen(sammler, [])
programm = lambda n: 'abc%05x' % n
soll = {('c', programm(1)): (6, 1, 300), ('c', '-'): (.25, 1, 1), ('d', programm(400)): (.5, 1, 1), ('s', '-'): (1, 1, 0), ('k', '-'): (.125, 1, 0), ('u', '-'): (1.5, 1, 1)}
ist = {(a, z.kurz(w)): (ms, mal, n) for a, w, ms, mal, n in t['durchgaenge']}
for k, (ms, mal, n) in soll.items():
    assert abs(ist[k][0]-ms) < .02 and abs(ist[k][1]-mal) < .02 and ist[k][2] == n, (k, ist.get(k))
rest = sorted(v for k, v in ist.items() if k not in soll)
assert len(rest) == 2 and abs(rest[1][0]-3) < .01 and abs(rest[0][0]-.5) < .01 and rest[1][2] == 40, rest      # both go by their targets, whatever drew first
assert abs(t['summe_ms']-12.875) < .05 and t['uhr'] == 0, t['summe_ms']
oft = {z.kurz(k) if k else k: v for k, v in t['gezeichnet'].items()}
assert oft.pop(None) == (525, 474) and oft.pop(programm(400)) == (1, 0) and sorted(oft.values()) == [(24, 24), (500, 450)], t['gezeichnet']
assert len(t['programme']) == 301 and abs(t['programme'][0][2]-2) < .001 and abs(t['summe_einzeln_ms']-(2+299*.05+.25)) < .01, (t['programme'][:2], t['summe_einzeln_ms'])
PY
echo ok
