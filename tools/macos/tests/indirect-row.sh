#!/bin/sh
# Work comes before a row of compute calls that memory tells how many groups to run (tools/metal/bridge/indirect-row.h), on both ways to the GPU. The bridge's own
# text with made-up commands, and a book of what could still be running when a call begins. With WINMAC_M4_ROW_WAIT=0 it is as it was. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-indirect-row.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <stdatomic.h>
typedef unsigned long long u64;
enum { K_DISPATCH = 1, K_INDIRECT, K_BARRIER, K_COPY, K_PASS };
OBJC
    cat "$root/tools/metal/bridge/indirect-row.h"
    cat <<'OBJC'
static _Atomic u64 bar_auto, m4_bar_auto_elided_n;
enum { MOST = 60, WORDS = 17 * MOST };
static u64 w[WORDS], words;
static int open_work[MOST], n_open;                     // the commands nothing has been waited for yet
static void barrier(void) { n_open = 0; }
@interface Encoder : NSObject { @public MTLDispatchType dispatchType; } @property (readonly) MTLDispatchType dispatchType; - (void)memoryBarrierWithScope:(MTLBarrierScope)scope; @end
@implementation Encoder @synthesize dispatchType;
- (void)memoryBarrierWithScope:(MTLBarrierScope)scope { (void)scope; barrier(); } @end
struct seen { int waits, first_open, rows_open; };      // what a run came to: rows that waited, first calls with work open ahead of them; and what the book says that should have waited
static const char *kinds = "?DIBCP";
static void show(void) { for (u64 i = 0; i < words; i += w[i] >> 16 & 0xffff) putchar(kinds[w[i] & 0xffff]); putchar('\n'); }
#define M4_COMP_STAGES (MTLStageDispatch | MTLStageBlit | MTLStageAccelerationStructure)
#define M4_RAY_START(pipe) ((void)0)                    // it only adds waiting (ray-start.sh)
#define M4_C_BARRIER(before) do { (void)(before); barrier(); m4_c_dirty = 0; m4_c_last_no_auto = 0; } while (0)
// One run. older: the way without Metal 4. told: WINMAC_METAL_DIRECT_INDIRECT_COMPUTE. serial_compute as there. row_waits: what is tested here, off for the comparison.
static struct seen run(int older, int direct_ind_c, int serial_compute, int row_waits)
{
    struct seen s = { 0 };
    u64 ind_row_end = 0, cur_cpipe = 0, m4_c_dirty = 0;
    int m4_c_last_no_auto = 0, early_comp_opt = 0, compute_dirty = 0, n = 0, in_row = 0, clamped = 0;
    Encoder *const compute = [Encoder new];
    compute->dispatchType = serial_compute == 1 ? MTLDispatchTypeSerial : MTLDispatchTypeConcurrent;
    n_open = 0;
    atomic_store(&ir_waits, 0);
    for (u64 at = 0; at < words; at += w[at] >> 16 & 0xffff, n++) {
        const u64 *o = w + at + 1, kind = w[at] & 0xffff;
        if (kind == K_BARRIER) { barrier(); m4_c_dirty = 0; m4_c_last_no_auto = 0; compute_dirty = 0; }
        if (kind == K_PASS) { barrier(); m4_c_dirty = 0; m4_c_last_no_auto = 0; compute_dirty = 0; cur_cpipe = 0; }       // the encoder ends: the next one waits
        if (kind == K_COPY) { open_work[n_open++] = n; m4_c_dirty |= MTLStageBlit; if (older) { barrier(); compute_dirty = 0; cur_cpipe = 0; } }      // the older way has an encoder of its own for it
        if (kind != K_DISPATCH && kind != K_INDIRECT) { in_row = clamped = 0; continue; }
        if (kind == K_INDIRECT) {
            const int row_first = ir_first(w, words, at, &ind_row_end) && row_waits;
            const int direct = direct_ind_c > 0 && o[5] == 0 && o[4] == 1;
            if (!in_row && n_open && !(serial_compute == 1)) s.rows_open += direct && !(m4_c_dirty & ~(u64)MTLStageDispatch && !older);
            if (!direct && !clamped) { barrier(); m4_c_dirty = 0; compute_dirty = 0; m4_c_last_no_auto = 0; cur_cpipe = 0; clamped = 1; }      // the program that looks at the numbers of the row, in an encoder of its own
            if (older) {
OBJC
    sed -n '/^                    if (row_first && compute_dirty/,/^                    if (cur_cpipe != o\[8\])/p' "$bridge" | sed '$d'
    echo '            } else {'
    sed -n '/^                    const int cur_ind_no_auto = /,/^                    if (cur_cpipe != o\[8\])/p' "$bridge" | sed '$d'
    cat <<'OBJC'
                (void)ind_tz;
            }
            if (!in_row && n_open && serial_compute != 1) s.first_open++;
            in_row = 1;
            cur_cpipe = o[8];
        } else {
            if (older) {
                if (compute_dirty && serial_compute >= 2 && cur_cpipe && cur_cpipe != o[0]) { barrier(); compute_dirty = 0; }
            } else {
OBJC
    sed -n '/^                const int cur_no_auto = /,/^                if (cur_cpipe != o\[0\])/p' "$bridge" | sed '$d'
    cat <<'OBJC'
                (void)disp_tz;
            }
            cur_cpipe = o[0];
        }
        open_work[n_open++] = n;
        m4_c_dirty |= MTLStageDispatch;
        compute_dirty = 1;
    }
    s.waits = (int)atomic_load(&ir_waits);
    return s;
}
static uint32_t dice = 11;
static uint32_t any(uint32_t below) { dice = dice * 1664525 + 1013904223; return (dice >> 8) % below; }
static void command(char c, u64 program)
{
    static const u64 length[] = { ['D'] = 12, ['I'] = 17, ['M'] = 17, ['B'] = 1, ['C'] = 5, ['P'] = 53 };
    const u64 n = length[(int)c];
    if (words + n > WORDS) return;
    memset(w + words, 0, n * sizeof *w);
    w[words] = n << 16 | (c == 'D' ? K_DISPATCH : c == 'B' ? K_BARRIER : c == 'C' ? K_COPY : c == 'P' ? K_PASS : K_INDIRECT);
    if (c == 'D') w[words + 1] = program;
    if (c == 'I' || c == 'M') { w[words + 1] = 2; w[words + 2] = 5; w[words + 5] = c == 'M' ? 3 : 1; w[words + 9] = program; }     // M: with three records, so never straight from memory
    words += n;
}
static void commands(const char *s) { words = 0; for (u64 p = 1; *s; s++) command(*s, p++); }
#define IS(what, is) do { const int _v = (what); if (_v != (is)) { printf("line %d: %s is %d, not %d, in ", __LINE__, #what, _v, (is)); show(); return 1; } } while (0)

int main(void)
{
    const char *const set = getenv("WINMAC_M4_ROW_WAIT");
    if (set && !strcmp(set, "0")) {                                 // turned off: every stream runs as without this file
        int rows = 0;
        for (int round = 0; round < 20000; round++) {
            words = 0;
            for (int n = 1 + (int)any(30); n > 0; n--) command("DDDIIIIMBBCP"[any(12)], 1 + any(4));
            for (int older = 0; older < 2; older++) for (int serial = 0; serial < 4; serial++) for (int told = 0; told < 3; told++) {
                const struct seen s = run(older, told, serial, 1), without = run(older, told, serial, 0);
                IS(s.waits, 0);
                IS(s.first_open, without.first_open);
                rows += s.first_open;
            }
        }
        assert(rows > 1000);
        printf("ok, turned off: %d rows begin with work open ahead of them, as before\n", rows);
        return 0;
    }
    // B a barrier of the title's, D a dispatch, I one told by memory, C a copy, P a pass that draws.
    for (int older = 0; older < 2; older++) {
        commands("DI");     IS(run(older, 1, 0, 1).waits, 1); IS(run(older, 1, 0, 1).first_open, 0); IS(run(older, 1, 0, 0).first_open, 1);
        commands("DBI");    IS(run(older, 1, 0, 1).waits, 0);       // the title has done it
        commands("IIII");   IS(run(older, 1, 0, 1).waits, 0);       // nothing is ahead of them, and they stay side by side
        commands("DIIDI");  IS(run(older, 1, 0, 1).waits, 1);       // one row
        commands("DIBDDI"); IS(run(older, 1, 0, 1).waits, 2);       // two rows
        commands("DIBI");   IS(run(older, 1, 0, 1).waits, 1);
        commands("DPDI");   IS(run(older, 1, 0, 1).waits, 1);
        commands("DPI");    IS(run(older, 1, 0, 1).waits, 0);       // an encoder of its own has waited
        commands("DI");     IS(run(older, 0, 0, 1).waits, 0);       // 0: the program that looks at the numbers comes behind a barrier as it is
        commands("DMI");    IS(run(older, 1, 0, 1).waits, 0);
        commands("DI");     IS(run(older, 1, 1, 1).waits, 0);       // each after the one before it as it is
    }
    commands("CI"); IS(run(0, 1, 0, 1).waits, 0);                   // Metal 4 has copies in the same encoder, and has always waited for them

    int rows = 0, waited = 0;
    for (int round = 0; round < 60000; round++) {
        words = 0;
        for (int n = 1 + (int)any(30); n > 0; n--) command("DDDIIIIMBBCP"[any(12)], 1 + any(4));
        for (int older = 0; older < 2; older++) for (int serial = 0; serial < 4; serial++) for (int told = 0; told < 3; told++) {
            const struct seen s = run(older, told, serial, 1), without = run(older, told, serial, 0);
            IS(s.first_open, 0);                                    // no row begins while something ahead of it may still run
            IS(without.waits, 0);
            if (!told) IS(s.waits, 0);
            if (serial == 0) IS(s.waits, s.rows_open);              // and only those wait that have to
            if (serial == 0) IS(without.first_open, s.waits);
            rows += s.waits;
            waited += without.first_open;
        }
    }
    printf("ok: of the rows in 60000 made-up streams, %d began with work open ahead of them before, none now (%d waits)\n", waited, rows);
    return 0;
}
OBJC
} > "$tmp/check.m"
xcrun clang -fobjc-arc -Wall -Wextra -Werror -Wno-unused-parameter -Wno-objc-property-synthesis -O1 -framework Foundation "$tmp/check.m" -o "$tmp/check"
unset WINMAC_M4_ROW_WAIT
"$tmp/check"
WINMAC_M4_ROW_WAIT=1 "$tmp/check"
WINMAC_M4_ROW_WAIT=0 "$tmp/check"
