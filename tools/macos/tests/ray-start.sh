#!/bin/sh
# What a program that traces rays starts behind (WINMAC_M4_RAY_START), and the ways that take turns (WINMAC_M4_TRIAL), tools/metal/bridge/ray-start.h. The bridge's own text with made-up commands, and a
# book of what the chip was told. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-ray-start.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <stdarg.h>
#include <stdatomic.h>
typedef unsigned long long u64;
static u64 now = 1000000000000ull;
static u64 now_ns(void) { return now; }
static _Atomic int hf_ohne_strahlen;
static const char *er_name(long code) { return code == 3 ? "hang" : NULL; }
static id<MTLDevice> device;
static void make_resident(id<MTLAllocation> a) { (void)a; }
static char said[1 << 16];
OBJC
    sed 's/^static int rs_step(/static int real_step(/' "$root/tools/metal/bridge/ray-start.h"
    cat <<'OBJC'
static void hf_sag(const char *form, ...)
{
    va_list l;
    va_start(l, form);
    const size_t at = strlen(said);
    vsnprintf(said + at, sizeof said - at, form, l);
    va_end(l);
}
// ---- an encoder that only writes down what it is told ----
// N a new encoder, F its wait, O a barrier with the option, B one without it, D a program, R one that traces rays, S the small one, s the longer one, E the end
static char book[4096];
static int written;
static void note(char c) { if (written < (int)sizeof book - 1) { book[written++] = c; book[written] = 0; } }
@interface Encoder : NSObject @end
@implementation Encoder
- (void)barrierAfterEncoderStages:(MTLStages)a beforeEncoderStages:(MTLStages)b visibilityOptions:(MTL4VisibilityOptions)v { assert(a && b); note(v & MTL4VisibilityOptionResourceAlias ? 'O' : 'B'); }
- (void)waitForFence:(id)f beforeEncoderStages:(MTLStages)b { (void)f; assert(b); note('F'); }
- (void)updateFence:(id)f afterEncoderStages:(MTLStages)a { (void)f; assert(a & MTLStageDispatch); }
- (void)setArgumentTable:(id)t { (void)t; }
- (void)endEncoding { note('E'); }
@end
@interface Commands : NSObject @end
@implementation Commands - (Encoder *)computeCommandEncoder { note('N'); return [Encoder new]; } @end
static int rs_step(Encoder *e, id table, int large) { (void)e; (void)table; note(large ? 's' : 'S'); return 1; }
static int nb_ohne_strahlen(u64 pipe) { return pipe < 100; }
static MTLStages m4_compute_stages(MTLStages some) { return some; }      // as with WINMAC_METAL4_TBDR_OVERLAP=1; stages.sh looks at 0
enum { VA_RECHNEN, VA_RECHNEN_ANFANG, VA_ZEICHNEN, VA_ZEICHNEN_ANFANG, VA_STELLEN };
static u64 va_n[4][VA_STELLEN][2];
static _Atomic u64 enc_compute;
#define M4_RESET_COMPUTE_CACHE() do { cur_cpipe = 0; } while (0)
OBJC
    sed -n '/^#define VA_ZAEHLE(/,/^#define RS_FRESH(/p' "$bridge"
    sed -n '/^#define M4_RAY_START(/,/^        } while (0)$/p' "$bridge"
    cat <<'OBJC'
// One submission. D a program, R one that traces rays (r: another one), | a barrier of the title's, P a pass that draws: the encoder ends and the next one begins behind a barrier.
static void run(const char *s, unsigned rs_way, int option)
{
    const int rs_on = 1, m4_alias = option ? 1 : 0, use_qbar = 0, nb_enc = 0, nq_im = 0;
    const MTLStages M4_COMP_STAGES = MTLStageDispatch | MTLStageBlit | MTLStageAccelerationStructure;
    const MTL4VisibilityOptions M4_VIS = MTL4VisibilityOptionDevice | (option ? MTL4VisibilityOptionResourceAlias : 0);
    struct { unsigned n_disp, n_ind_c, n_blas, n_tlas, n_rt_dec, n_rt_pos, n_as_cp, n_blit, n_comp_enc; } bb = { 0 };
    Encoder *ce4 = nil;
    Commands *const m4_cb = [Commands new];
    id m4_arg_c = nil, m4_ind_fence = m4_cb;
    MTLStages m4_c_dirty = 0, m4_c_used = 0, va_ohne = 0;
    u64 cur_cpipe = 0, rs_empty = 0, m4_bw_bloom = 0, m4_br_bloom = 0;
    int rs_last = 0, m4_as_seen_n = 0, m4_as_read_n = 0, m4_rt_sz_n = 0, m4_as_blas_dirty = 0, m4_as_tlas_dirty = 0, m4_as_tlas_src_n = 0, m4_bw_n = 0, m4_br_n = 0, m4_rtp_wn = 0, m4_rtp_rn = 0, m4_uav_wn = 0,
        cur_uav_clr_mode = -1;
    enum { M4_WAVE_NONE = 0 } m4_c_wave_kind = M4_WAVE_NONE;
    written = 0; book[0] = 0;
    for (; *s; s++) {
        if (*s == 'P') { if (ce4) [ce4 endEncoding]; ce4 = nil; continue; }
        if (*s == '|') { if (ce4 && m4_c_dirty) { [ce4 barrierAfterEncoderStages:m4_c_dirty beforeEncoderStages:M4_COMP_STAGES visibilityOptions:M4_VIS]; VA_ZAEHLE(VA_RECHNEN, M4_VIS); m4_c_dirty = 0; } continue; }
        if (!ce4) {
            ce4 = [m4_cb computeCommandEncoder];
            bb.n_comp_enc++;
            RS_FRESH();
            [ce4 waitForFence:m4_ind_fence beforeEncoderStages:M4_COMP_STAGES];
            m4_c_dirty = 0; m4_c_used = 0; cur_cpipe = 0;
            if (m4_alias) { [ce4 barrierAfterEncoderStages:M4_COMP_STAGES beforeEncoderStages:M4_COMP_STAGES visibilityOptions:M4_VIS]; VA_ZAEHLE(VA_RECHNEN_ANFANG, M4_VIS); }
        }
        const u64 pipe = *s == 'R' ? 100 : *s == 'r' ? 101 : 1;
        M4_RAY_START(pipe);
        cur_cpipe = pipe;
        bb.n_disp++;
        note(pipe >= 100 ? 'R' : 'D');
        m4_c_dirty |= MTLStageDispatch;
        m4_c_used |= MTLStageDispatch;
    }
    if (ce4) [ce4 endEncoding];
    (void)m4_c_wave_kind; (void)m4_as_seen_n; (void)m4_as_read_n; (void)m4_rt_sz_n; (void)m4_as_blas_dirty; (void)m4_as_tlas_dirty; (void)m4_as_tlas_src_n; (void)m4_bw_n; (void)m4_br_n; (void)m4_bw_bloom; (void)m4_br_bloom;
    (void)m4_rtp_wn; (void)m4_rtp_rn; (void)m4_uav_wn; (void)cur_uav_clr_mode; (void)va_ohne; (void)cur_cpipe;
}
#define IS(commands, way, option, is) do { run(commands, way, option); if (strcmp(book, is)) { printf("line %d: %s with %d is %s, not %s\n", __LINE__, commands, way, book, is); return 1; } } while (0)
// Is a program that traces rays right behind the option, that is, has nothing ended between the two?
static int right_behind(void)
{
    int option = 0, work = 0;
    for (const char *c = book; *c; c++) {
        if (*c == 'N') option = work = 0;
        else if (*c == 'O') { option = 1; work = 0; }
        else if (*c == 'B') { if (work) option = 0; work = 0; }
        else if (*c == 'R') { if (option) return 1; work = 1; }
        else if (*c == 'D' || *c == 'S' || *c == 's') work = 1;
    }
    return 0;
}
static uint32_t dice = 7;
static uint32_t any(uint32_t below) { dice = dice * 1664525 + 1013904223; return (dice >> 8) % below; }

static void submission(u64 number, u64 ms, int rays) { now += ms * 1000000; (void)tr_begin(number); for (int i = 0; i < rays; i++) tr_ray(1, !i); }

int main(int count, char **word)
{
    @autoreleasepool {
        if (count > 1 && !strcmp(word[1], "trial")) {       // asis, start1 and nooption, two seconds each
            u64 n = 0;
            int turns[3] = { 0 }, last = -1, lost_in = 0, orders = 0;       // last: the place in the round, another one with every turn
            char order[8] = "", before[8] = "";
            submission(++n, 0, 0);
            for (int i = 0; i < 40; i++) submission(++n, 16, 0);     // a menu: no rays, no time
            assert(tr_n == 3 && tr_ways[0].ns == 0 && tr_at == 0);
            for (int i = 0; i < 3000; i++) {
                submission(++n, 16, 3);
                if (tr_pos != last) {
                    last = tr_pos;
                    turns[tr_at]++;
                    if (tr_ways[2].lost < 3) {              // every round has each way once, and not always in the same order
                        const size_t k = strlen(order);
                        order[k] = (char)('0' + tr_at); order[k + 1] = 0;
                        if (k == 2) { assert(strchr(order, '0') && strchr(order, '1') && strchr(order, '2')); orders += before[0] && strcmp(order, before); strcpy(before, order); order[0] = 0; }
                    }
                }
                if (tr_at == 0 && i % 400 == 50) { tr_lost(n, 3); tr_lost(n, 5); tr_lost(n - 1, 5); }   // three orders fall together: one loss
                if (tr_at == 2 && lost_in != turns[2]) { lost_in = turns[2]; now += 2100000000ull; tr_lost(n, 3); }        // one a turn
            }
            assert(tr_ways[2].lost == 3 && turns[2] == 3);          // out after the third, and it gets no more turns
            assert(orders > 0);
            assert(tr_ways[1].lost == 0 && turns[1] > 4 && turns[0] > 4);
            assert(tr_ways[0].lost > 1 && tr_ways[0].lost < 9);     // the first one stays, whatever it loses
            const double all = (tr_ways[0].ns + tr_ways[1].ns + tr_ways[2].ns) / 1e9;
            assert(all < 48.1 && all > 48 - 2.1 * (tr_ways[0].lost + 3));   // the two seconds behind a loss do not count
            assert(strstr(said, "nooption") && strstr(said, "| out") && strstr(said, "the way was asis, its number 1 (hang), ") && strstr(said, " s into its turn"));
            tr_lost(n - 5000, 3);
            now += 3000000000ull;
            tr_lost(n - 5000, 3);
            assert(strstr(said, "too long ago"));
            hf_ohne_strahlen = 1;
            submission(++n, 16, 3);
            assert(!tr_n && strstr(said, "the trial ends here"));
            printf("ok: %d and %d turns, %d losses of the first way, the third way is out\n", turns[0], turns[1], tr_ways[0].lost);
            return 0;
        }
        if (count > 1 && !strcmp(word[1], "ways")) {
            submission(1, 0, 0);
            assert(tr_n == 3 && tr_ways[0].bits == 0 && tr_ways[1].bits == (TR_OPTION | TR_START | 5) && tr_ways[2].bits == (TR_START | TR_NO_CHAIN | 1));
            printf("ok: %s\n", getenv("WINMAC_M4_TRIAL"));
            return 0;
        }
        if (count > 1) {                                    // a list nobody can read
            submission(1, 0, 0);
            assert(!tr_n && strstr(said, "cannot be read"));
            printf("ok: %s\n", getenv("WINMAC_M4_TRIAL"));
            return 0;
        }
        // as it was
        IS("R", 0, 1, "NFORE"); IS("RR", 0, 1, "NFORRE"); IS("D|R", 0, 1, "NFODORE"); IS("R", 0, 0, "NFRE");
        // 1 the small program and an ordinary barrier, once for a row
        IS("R", 1, 1, "NFOSBRE"); IS("RrR", 1, 1, "NFOSBRRRE"); IS("D|R", 1, 1, "NFODOSBRE"); IS("DR", 1, 1, "NFODBRE"); IS("DD|DRR|R", 1, 1, "NFODDODBRROSBRE"); IS("RPR", 1, 1, "NFOSBRENFOSBRE");
        // 2 the option on both sides of it, 3 a new encoder, 4 the longer one, also where another program is on its way
        IS("Rr", 2, 1, "NFOSORRE"); IS("D|Rr", 3, 1, "NFODOSENFBRRE"); IS("DR", 3, 1, "NFODENFBRE"); IS("R", 4, 1, "NFOsBRE"); IS("DR", 4, 1, "NFODsBRE");
        // 5 as 1, and never the first of its encoder, whatever its barrier has
        IS("R", 5, 1, "NFOSBRE"); IS("Rr|R", 5, 1, "NFOSBRROSBRE"); IS("DR|R", 5, 1, "NFODBROSBRE"); IS("R|R", 5, 0, "NFSBRBRE"); IS("DR|RPR", 5, 0, "NFDRBRENFSBRE"); IS("D|DPD", 5, 0, "NFDBDENFDE");
        // nothing has the option: nothing to do
        for (unsigned way = 0; way < 5; way++) { IS("D|RrPR|D", way, 0, "NFDBRRENFRBDE"); IS("D|DPD", way, 1, "NFODODENFODE"); }
        int behind = 0;
        for (int round = 0; round < 40000; round++) {
            char s[40], was[4096];
            const int n = 1 + (int)any(sizeof s - 2);
            for (int i = 0; i < n; i++) s[i] = "DDRr||P"[any(7)];
            s[n] = 0;
            run(s, 0, 1);
            behind += right_behind();
            strcpy(was, book);
            run(s, 5, 0);
            for (const char *c = book; *c; c++) if (*c == 'N') { c += strspn(c, "NFB"); assert(*c != 'R'); }
            for (unsigned way = 1; way < 6; way++) {
                run(s, way, 1);
                if (way != 2) assert(!right_behind());
                // everything that was there is still there, in the same order: only the small program, barriers and starts of encoders have come in between
                const char *c = book;
                for (const char *w = was; *w; w++) { while (*c && *c != *w) { assert(strchr("SsBOENF", *c)); c++; } assert(*c == *w); c++; }
            }
        }
        assert(behind > 1000);
        printf("ok: in %d of 40000 made-up streams rays began right behind the option, with 1, 3, 4 and 5 in none\n", behind);
    }
    return 0;
}
OBJC
} > "$tmp/check.m"
xcrun clang -fobjc-arc -Wall -Wextra -Wno-unused-function -Wno-unused-parameter -Wno-objc-method-access -mmacosx-version-min=26.0 -O1 -framework Foundation -framework Metal "$tmp/check.m" -o "$tmp/check"
unset WINMAC_M4_RAY_START WINMAC_M4_TRIAL WINMAC_M4_TRIAL_OUT
"$tmp/check"
WINMAC_M4_TRIAL=2:asis,start1,nooption "$tmp/check" trial
WINMAC_M4_TRIAL=2:asis,option+start5,start1+nochain "$tmp/check" ways
for bad in 5 0:asis 5:asis,nonsense 5:start9 x:asis; do WINMAC_M4_TRIAL=$bad "$tmp/check" bad; done
