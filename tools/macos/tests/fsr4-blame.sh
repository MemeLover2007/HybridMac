#!/bin/sh
# Which orders that the GPU lost count against FSR 4 (WINMAC_M4_FSR4_BLAME, tools/metal/bridge/fsr4-blame.h), when it is given up and when it comes back. The bridge's own text with made-up orders, programs and
# time marks. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-fsr4-blame.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <stdatomic.h>
typedef unsigned long long u64;
#define WINMAC_HAVE_FSR4 1
static char the_log[1 << 20];
#define fprintf(where, ...) snprintf(the_log + strlen(the_log), sizeof the_log - strlen(the_log), __VA_ARGS__)
#define hf_sag(...) fprintf(stderr, __VA_ARGS__)
static u64 now = 5000000000000ull;
static u64 now_ns(void) { return now; }
static u64 m4_ph_get(u64 h) { return h; }
static uint32_t m4_ph_marks(u64 h);
static _Atomic int fsr4_failed;
static _Atomic u64 fsr4_presents;
static _Atomic u64 *error_word;
OBJC
    cat "$root/tools/metal/bridge/program-marks.h" "$root/tools/metal/bridge/order-programs.h"
    # how lost orders are counted, the time marks of an order and the places for them, each the bridge's own text
    sed -n '/^#define ERH_FSR4_ERRORS /,/^static _Atomic int erh_fsr4_errors/p; /^static int erh_on(void)/,/^}/p; /^\/\/ A command buffer of submission `serial` had an error/,/^}/p' "$bridge"
    sed -n '/^#define M4_PROF_PASS_MAX_PIPES /p; /^#define M4_PROF_SLOTS /p; /^struct m4_prof_pass {/,/^};/p; /^struct m4_prof_slot {/,/^};/p; /^static struct m4_prof_slot m4_prof_slots/p; /^static inline int m4_marke_da(/p' "$bridge"
    cat <<'OBJC'
static uint32_t m4_ph_marks(u64 h) { return PM_KNOWN | (h >= 0x900000 ? PM_RAYS : 0); }         // made-up programs: the high ones trace rays
@interface Heap : NSObject { @public u64 t[64]; } @end
@implementation Heap - (NSData *)resolveCounterRange:(NSRange)r { return [NSData dataWithBytes:t + r.location length:8 * r.length]; } @end
OBJC
    cat "$root/tools/metal/bridge/fsr4-blame.h"
    cat <<'OBJC'
enum { PLAIN = 0x100000, RAYS = 0x900000, PLACE = 7, SLOT = 1 };
static struct m4_prof_pass passes[16];
static Heap *heap;
// The marks of the next lost order: so many passes, which of them is FSR 4 (-1: none), and when each began and ended in ms from the begin of the order. A mark below 0 was not written.
static int marked;
static void marks(int n, int fsr4, const double *ms)
{
    struct m4_prof_slot *const s = &m4_prof_slots[SLOT];
    if (!heap) heap = [Heap new];
    memset(passes, 0, sizeof passes);
    for (int i = 0; i < n; i++) {
        passes[i] = (struct m4_prof_pass){ .kind = i == fsr4 ? 4 : 1, .s_idx = (uint16_t)(2 * i), .e_idx = (uint16_t)(2 * i + 1), .disp = 1 };
        for (int k = 0; k < 2; k++) heap->t[2 * i + k] = ms[2 * i + k] < 0 ? 0 : (u64)((1000 + ms[2 * i + k] / 1e3) * 24e6);
    }
    s->heap = (id)heap; s->passes = passes; s->n_pass = (uint32_t)n; s->n_ts = (uint32_t)(2 * n); s->ts_dropped = s->pass_dropped = 0;
    marked = 1;
}
// The GPU loses an order that ran so many ms: what the bridge's handler does with it, by its own line.
static u64 serial = 100;
static void lost(int had_fsr4, int rays, long reason, double ran)
{
    struct op_list *const l = &op_orders[PLACE][OP_COMPUTE];
    l->n = l->all = 3;
    l->program[0] = l->program[2] = PLAIN; l->program[1] = rays ? RAYS : PLAIN;
    const u64 teil_von = ++serial;
    const int bb_slot = PLACE, prof_slot = marked ? SLOT : -3;
    const double end = 1000 + ran / 1e3;
    marked = 0;
#define er_code(e) reason
OBJC
    grep 'erh_failed(teil_von, ' "$bridge"
    cat <<'OBJC'
}
static void frames(u64 n) { atomic_fetch_add(&fsr4_presents, n); now += n * 33000000ull; fb_look(); }            // so many pictures later, 30 a second
static int off(void) { return atomic_load(&fsr4_failed); }
#define SAYS(text) do { if (!strstr(the_log, text)) { printf("line %d, missing: %s\nin:\n%s", __LINE__, text, the_log); exit(1); } the_log[0] = 0; } while (0)
#define IS(what) do { if (!(what)) { printf("line %d: not so: %s\nsaid:\n%s", __LINE__, #what, the_log); exit(1); } } while (0)
static void anew(void) { fsr4_failed = 0; erh_fsr4_errors = 0; fb_since = fb_lost = 0; fb_proven = fb_back = fb_row = fb_had = 0; the_log[0] = 0; now += 100000000000ull; frames(4000); }

int main(int count, char **word)
{
    @autoreleasepool {
        setenv("WINMAC_M4_ERHOLUNG", "1", 1);
        const double in_rays[] = { 0, 2, 2, -1, -1, -1, -1, -1 }, in_fsr4[] = { 0, 2, 2, 4, 4, -1, -1, -1 }, behind[] = { 0, 2, 2, 4, 4, 5, 5, -1 };    // four passes, the third is FSR 4
        if (!getenv("WINMAC_M4_FSR4_BLAME")) {              // as on every Mac without the switch, and as it always was: three orders with FSR 4 in them, whatever the GPU stood in, and it is off to the end
            for (int i = 0; i < 2; i++) { lost(1, 1, 3, 100); frames(900); }
            SAYS("(with FSR 4 in it, 2 such so far): FSR 4 goes on with a new history; winmac does not ask for its number\n");
            IS(!off());
            marks(4, 2, in_rays);
            lost(1, 1, 4, 100);
            SAYS("(with FSR 4 in it, 3 such so far): FSR 4 stays off from now on; ");
            IS(off());
            for (int i = 0; i < 100; i++) frames(1800);
            IS(off() && !the_log[0]);
            printf("ok: without the switch it is as it was\n");
            return 0;
        }
        assert(count == 2);                                 // one part in each run: the log has only the first lines of a kind
        const int part = atoi(word[1]);
        if (part == 1) {
        // The dropouts of an M4 Pro in short: one after the other in orders that trace rays, with FSR 4 in many of them, and others fall with them. FSR 4 stays
        for (int i = 0; i < 60; i++) {
            lost(i % 2, 1, 3, 100);
            for (int k = 0; k < 6; k++) { now += 1000000; lost(k % 2, 0, k ? 4 : 3, 2); }
            frames(700);
        }
        IS(!off() && !erh_fsr4_errors && !strstr(the_log, "That counts"));
        IS(strstr(the_log, " had FSR 4 in it. That does not count against FSR 4: macOS never let it run\n") && strstr(the_log, "against FSR 4: it has programs that trace rays, and no time mark says where the GPU stood\n"));
        SAYS("submission 101 had an error (without FSR 4 in it, 0 such so far): FSR 4 goes on with a new history");
        }
        if (part == 2) {
        // 1 is FSR 4. With MetalFX inside the picture's order that number can be 2, and FSR 4 is not to blame for those
        anew();
        for (int i = 0; i < 9; i++) { lost(2, 0, 3, 100); frames(900); }
        IS(!off() && !erh_fsr4_errors && !strstr(the_log, "had FSR 4 in it"));
        // FSR 4 is to blame, and the time marks say so: off at the third, and it does not come back
        anew();
        for (int i = 0; i < 3; i++) { IS(!off()); marks(4, 2, in_fsr4); lost(1, 1, 3, 100); frames(900); }
        IS(strstr(the_log, " had FSR 4 in it. That counts against FSR 4: the time marks say that the GPU stood in it\n"));
        SAYS("(with FSR 4 in it, 3 such so far): FSR 4 stays off from now on");
        for (int i = 0; i < 100; i++) frames(1800);
        IS(off());
        // The first one never has marks. Without rays it counts, and with two more it is the same
        anew();
        lost(1, 0, 3, 100); frames(900);
        for (int i = 0; i < 2; i++) { IS(!off()); marks(4, 2, in_fsr4); lost(1, 0, 3, 100); frames(900); }
        for (int i = 0; i < 100; i++) frames(1800);
        IS(off());
        // They named it once only, or once long before: it comes back
        for (int long_before = 0; long_before < 2; long_before++) {
            anew();
            for (int i = 0; i < 1 + long_before; i++) { marks(4, 2, in_fsr4); lost(1, 0, 3, 100); frames(i < long_before ? 3700 : 900); }
            for (int i = 0; i < 2; i++) { IS(!off()); lost(1, 0, 3, 100); frames(900); }
            IS(off());
            frames(20000);
            IS(!off());
        }
        }
        if (part == 3) {
        // Nobody knows more than that nothing in it traces rays: off at the third as well, but it comes back once
        anew();
        for (int i = 0; i < 3; i++) { IS(!off()); lost(1, 0, 3, 100); frames(900); }
        IS(strstr(the_log, "winmac_metal: MetalFX takes the place of FSR 4 (WINMAC_M4_FSR4_BLAME): FSR 4 is off for ten minutes, and it comes back once"));
        SAYS("(with FSR 4 in it, 3 such so far): FSR 4 is off for ten minutes");
        IS(off());
        frames(17000);                                      // 9 minutes and a bit
        IS(off());
        lost(0, 1, 3, 100);                                 // right before it would come back an order is lost: not in that minute
        frames(1500);                                       // the ten minutes are over
        IS(off() && now > fb_since + FB_AWAY);
        frames(500);
        IS(!off() && erh_fsr4_anew);
        SAYS("FSR 4 is back: it was off for 10 minutes");
        lost(1, 1, 3, 100); frames(900);                    // not its fault
        IS(!off());
        lost(1, 0, 3, 100);                                 // and the next one that counts is the last
        SAYS("(with FSR 4 in it, 1 such so far): FSR 4 stays off from now on");
        for (int i = 0; i < 100; i++) frames(1800);
        IS(off());
        }
        if (part == 4) {
        // Three in a session are not enough if they lie far apart
        anew();
        for (int i = 0; i < 9; i++) { lost(i % 3 != 2, 0, 3, 100); frames(3700); }
        IS(!off());
        // One dropout counts once, however many orders fall with it. Marks that name FSR 4 count always
        anew();
        for (int i = 0; i < 5; i++) { lost(1, 0, 3, 100); now += 100000000; }
        IS(erh_fsr4_errors == 1);
        marks(4, 2, in_fsr4); lost(1, 0, 3, 100);
        IS(erh_fsr4_errors == 2 && fb_proven == 1);
        // It has begun with an order without FSR 4: the same. An order that never ran begins no dropout
        anew(); lost(0, 1, 3, 100); now += 1000000; lost(1, 0, 3, 2); IS(!erh_fsr4_errors);
        anew(); lost(0, 1, 4, 0); now += 1000000; lost(1, 0, 3, 100); IS(erh_fsr4_errors == 1);
        }
        if (part == 6) {
        // Rays in every order and no marks: nobody can say that it is FSR 4. But if every dropout takes an order with FSR 4 in it, the fourth ends it, however far apart they are and whatever falls with it
        const double nothing[] = { -1, -1, -1, -1, -1, -1, -1, -1 };
        anew();
        for (int i = 0; i < 4; i++) { IS(!off()); lost(0, 1, 3, 5); now += 1000000; if (i & 1) marks(4, 2, nothing); lost(1, 1, 3, 100); lost(0, 1, 4, 0); frames(i < 3 ? 9000 : 0); }
        IS(strstr(the_log, " had FSR 4 in it. That counts against FSR 4: every one of the last dropouts took an order with FSR 4 in it\n"));
        SAYS("(with FSR 4 in it, 1 such so far): FSR 4 is off for ten minutes");
        IS(off());
        frames(20000);
        IS(!off());
        lost(1, 1, 3, 100);                                 // none while it was off, and the next one again
        SAYS("(with FSR 4 in it, 1 such so far): FSR 4 stays off from now on");
        for (int i = 0; i < 100; i++) frames(1800);
        IS(off());
        // One without it is enough, also one whose order with FSR 4 never ran, or whose marks say that the GPU stood elsewhere
        for (int other = 0; other < 3; other++) {
            anew();
            for (int i = 0; i < 40; i++) {
                if (i % 4 < 3) lost(1, 1, 3, 100);
                else if (other == 0) lost(0, 1, 3, 100);
                else if (other == 1) { lost(0, 1, 3, 100); lost(1, 1, 4, 0); }
                else { marks(4, 2, in_rays); lost(1, 1, 3, 100); }
                frames(700);
            }
            IS(!off() && !erh_fsr4_errors);
        }
        }
        if (part != 5) return 0;
        // Where the marks say that the GPU stood
        const struct { const char *what; int n, fsr4; double ms[12], ran; int is; } at[] = {
            { "in the pass with rays ahead of FSR 4", 4, 2, { 0, 2, 2, -1, -1, -1, -1, -1 }, 100, 0 },
            { "in FSR 4", 4, 2, { 0, 2, 2, 4, 4, -1, -1, -1 }, 100, 1 },
            { "in FSR 4, and the order came through in the end", 4, 2, { 0, 2, 2, 4, 4, 130, 130, 131 }, 131, 1 },
            { "in the pass ahead of it, and the order came through", 4, 2, { 0, 2, 2, 130, 130, 133, 133, 134 }, 134, 0 },
            { "behind it", 4, 2, { 0, 2, 2, 4, 4, 5, 5, -1 }, 100, 0 },
            { "in FSR 4, and macOS says only when the last pass ended", 4, 2, { 0, 2, 2, 4, 4, -1, -1, -1 }, 4.1, 1 },
            { "every pass had ended", 4, 2, { 0, 2, 2, 4, 4, 5, 5, 6 }, 6.1, 0 },
            { "no mark was written", 4, 2, { -1, -1, -1, -1, -1, -1, -1, -1 }, 100, -1 },
        };
        for (size_t i = 0; i < sizeof at / sizeof *at; i++) {
            marks(at[i].n, at[i].fsr4, at[i].ms);
            const int is = fb_marks(passes, at[i].n, heap->t, 2 * at[i].n, 1000 + at[i].ran / 1e3);
            if (is != at[i].is) { printf("%s: %d, not %d\n", at[i].what, is, at[i].is); return 1; }
        }
        marks(4, 2, in_rays);                               // a pass of nothing but calls that memory may have told nothing: it may be done without a mark at its end
        passes[1].disp = 0; passes[1].ind_disp = 4;
        IS(fb_marks(passes, 4, heap->t, 8, 1000.1) == -1);
        // With marks that do not say it, the programs decide. With places for marks that ran out, too
        anew(); marks(4, 2, at[7].ms); lost(1, 1, 3, 100); IS(!erh_fsr4_errors);
        anew(); marks(4, 2, at[7].ms); lost(1, 0, 3, 100); IS(erh_fsr4_errors == 1);
        anew(); marks(4, 2, in_rays); m4_prof_slots[SLOT].pass_dropped = 3; lost(1, 0, 3, 100); IS(erh_fsr4_errors == 1);
        anew(); marks(4, 2, behind); lost(1, 0, 3, 100); IS(!erh_fsr4_errors);
        anew(); lost(1, 0, 4, 0); IS(!erh_fsr4_errors);     // macOS never let it run
        printf("ok: only what FSR 4 can be to blame for counts against it\n");
    }
    return 0;
}
OBJC
} > "$tmp/check.m"
xcrun clang -fobjc-arc -Wall -Wextra -Wno-unused-function -Wno-unused-parameter -Wno-sign-compare -Wno-objc-method-access -mmacosx-version-min=26.0 -O1 -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
env -u WINMAC_M4_FSR4_BLAME "$tmp/check"
if WINMAC_M4_FSR4_BLAME=0 "$tmp/check" 1 > /dev/null; then echo "the dropouts of the first part do not end FSR 4 without the switch either, so it proves nothing"; exit 1; fi
for part in 1 2 3 4 5 6; do WINMAC_M4_FSR4_BLAME=1 "$tmp/check" $part; done
# It is looked at once for every submission, and only then can it come back
[ "$(grep -c '^        fb_look();' "$bridge")" = 1 ]
