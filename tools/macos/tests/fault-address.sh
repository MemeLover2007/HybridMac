#!/bin/sh
# What the log says about the address of a page fault (tools/metal/bridge/fault-address.h): whose place it was, by made-up buffers and made-up reports of macOS. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-fault-address.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
{
    cat <<'OBJC'
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <assert.h>
#include <os/lock.h>
#include <stdatomic.h>
#include <sys/stat.h>
#include <time.h>
#include <utime.h>
typedef unsigned long long u64;
#define WM_X86_ORDER
static u64 last_serial = 99;
// As Metal gives it out: whoever asks has it until the pool around is empty
@interface List : NSObject { @public NSArray *all; } @end
static int removed;
@implementation List - (void)removeAllocation:(id)a { removed++; } - (NSArray *)allAllocations { return (__bridge id)CFAutorelease(CFBridgingRetain([all copy])); } @end
static List *residency, *m4_nursery_set;
static os_unfair_lock residency_lock = OS_UNFAIR_LOCK_INIT, m4_nursery_lock = OS_UNFAIR_LOCK_INIT;
static _Atomic int rounds, ends;                    // how often a thread looked for a report, and how many threads are done
#define sleep(s) (atomic_fetch_add(&rounds, 1), usleep(60000))
#define free(p) (free(p), atomic_fetch_add(&ends, 1))
OBJC
    cat "$root/tools/metal/bridge/error-reason.h" "$root/tools/metal/bridge/fault-address.h"
    cat <<'OBJC'
@interface Buffer : NSObject <MTLBuffer> { @public u64 at, size; } @end
// What the bridge does with memory that leaves the list: its own text, on the way without a list of its own for what is to come and go
static os_unfair_lock pend_lock = OS_UNFAIR_LOCK_INIT;
static NSMutableArray *pend_add, *pend_remove;
static NSMutableSet *m4_bulk_add, *m4_bulk_rem;
static _Atomic int m4_nursery_pending;
static int residency_dirty;
static int res_queue_on(void) { return 0; }
static int m4_nursery_active(void) { return 0; }
static void res_kick(void) { }
static void hw_fest_weg(id a) { (void)a; }
OBJC
    sed -n '/^static void unresident(id<MTLAllocation> allocation)$/,/^}/p' "$bridge"
    cat <<'OBJC'
static _Atomic int freed;
@implementation Buffer - (u64)gpuAddress { return at; } - (NSUInteger)length { return size; } - (void)dealloc { atomic_fetch_add(&freed, 1); } @end
static Buffer *buffer(u64 at, u64 size) { Buffer *const b = [Buffer new]; b->at = at; b->size = size; return b; }
static char said[4096];
static void hf_sag(const char *form, ...) { va_list l; va_start(l, form); vsnprintf(said + strlen(said), sizeof said - strlen(said), form, l); va_end(l); }
static void report(const char *name, const char *text, int seconds_ago)
{
    char path[1024];
    snprintf(path, sizeof path, "%s/%s", fa_reports, name);
    FILE *const f = fopen(path, "w");
    assert(f && fputs(text, f) >= 0 && !fclose(f));
    const time_t t = time(NULL) - seconds_ago;
    assert(!utime(path, &(struct utimbuf){ t, t }));
}
#define WAIT(what) for (int i = 0; i < 20000 && !(what); i++) usleep(1000)
#define SAYS(text) do { if (strcmp(said, text)) { printf("line %d: %snot\n%s", __LINE__, said, text); return 1; } said[0] = 0; } while (0)
#define FAULT_OF(order) "[winmac-hang] order of submission " order ": its page fault was at the address "
#define FAULT FAULT_OF("100")

int main(int count, char **word)
{
    @autoreleasepool {
        assert(count == 2 && er_page_fault == fa_look);
        fa_reports = word[1];
        const struct fa_piece p[] = { { 0x10000, 0x4000, 0 }, { 0x20000, 0x4000, 7 }, { 0x20000, 0x2000, 90 }, { 0, 0, 0 }, { 0x21000, 0x1000, 0 }, { 0x30000, 0x100, 0 } };
        fa_say(100, 0x13fff, p, 6); SAYS(FAULT "0x13fff, says macOS. That is in a buffer of 16384 bytes, 16383 behind its begin, that is on the list of what the GPU may reach\n");
        fa_say(100, 0x14000, p, 6); SAYS(FAULT "0x14000, says macOS. That is in no buffer of its own that is there or was let go lately. It can be in a heap, a picture or a structure for ray tracing. "
                                               "The nearest buffer ahead ends 0 bytes before it\n");
        fa_say(100, 0x20010, p, 6); SAYS(FAULT "0x20010, says macOS. That is in a buffer of 8192 bytes, 16 behind its begin, that was let go when submission 90 came next\n");      // the last one that lay there
        fa_say(100, 0x21010, p, 6); SAYS(FAULT "0x21010, says macOS. That is in a buffer of 4096 bytes, 16 behind its begin, that is on the list of what the GPU may reach\n");
        fa_say(100, 0x23010, p, 6); SAYS(FAULT "0x23010, says macOS. That is in a buffer of 16384 bytes, 12304 behind its begin, that was let go when submission 7 came next\n");
        // The way of an error: what is there, what was let go, and the report of macOS that comes a little later. An old one, one of another kind and one of a program that crashed are not meant
        residency = [List new];
        m4_nursery_set = [List new];
        @autoreleasepool { residency->all = @[ @"a heap", buffer(0x100000, 0x1000) ]; m4_nursery_set->all = @[ buffer(0x200000, 0x1000) ]; }
        unresident(residency->all[1]);
        unresident((id)@"a heap");
        assert(removed == 2 && fa_gone_n == 1 && fa_gone[0].from == 0x100000 && fa_gone[0].size == 0x1000 && fa_gone[0].next == 100);      // buffers only, the title's and the bridge's own
        fa_gone_n = 0;
        for (int i = 0; i < FA_GONE + 5; i++) { last_serial = 100 + (u64)i; fa_let_go(buffer(0x1000000 + 0x1000 * (u64)i, 0x1000)); }
        report("gpuEvent-wine-old.ips", "{}\n{\"analysis\":{\"bif0_fault\":{\"level\":2,\"address\":1048577}}}", 60);
        report("gpuEvent-wine-hang.ips", "{}\n{\"analysis\":{\"restart_reason\":4,\"address\":1048577}}", 0);
        report("wine-crash.ips", "{\"bif0_fault\":{\"address\":1048577}}", 0);
        fa_look(100);
        WAIT(atomic_load(&rounds) > 2);
        SAYS("");
        const int freed_before = atomic_load(&freed);
        @autoreleasepool { residency->all = m4_nursery_set->all = @[]; }
        assert(atomic_load(&freed) == freed_before + 2 && !atomic_load(&ends));      // the thread that waits for the report keeps no memory of the title
        report("gpuEvent-wine-1.ips", "{\"bug_type\":\"284\"}\n{\"analysis\":{\"bif0_fault\" : {\"is_read\":true, \"address\" : 2097160}, \"guilty_dm\":3}}", 0);
        WAIT(strstr(said, "0x200008"));
        // Right behind it a second order ends the same way, and macOS writes a report about that one, too. Each order has its own, and neither is told twice
        fa_look(105);
        WAIT(atomic_load(&ends) == 1);                      // the thread of the first one has stopped
        const int first = atomic_load(&rounds);
        report("gpuEvent-_unknown_-1.ips", "{}\n{\"analysis\":{\"bif0_fault\":{\"address\":33570816}}}", 0);      // 0x2004000: the last but one that was let go
        WAIT(atomic_load(&ends) == 2);
        assert(atomic_load(&rounds) <= first + 5);          // it does not go on looking when it has it
        SAYS(FAULT "0x200008, says macOS. That is in a buffer of 4096 bytes, 8 behind its begin, that is on the list of what the GPU may reach\n"
             FAULT_OF("105") "0x2004000, says macOS. That is in a buffer of 4096 bytes, 0 behind its begin, that was let go when submission 4201 came next\n");
        for (NSString *name in [NSFileManager.defaultManager contentsOfDirectoryAtPath:@(fa_reports) error:nil]) [NSFileManager.defaultManager removeItemAtPath:[@(fa_reports) stringByAppendingPathComponent:name] error:nil];
        const int before = atomic_load(&rounds);
        for (int i = 0; i < 9; i++) fa_look(100);           // two more, the last of them for so many rounds, and no more than that
        WAIT(atomic_load(&ends) > 3);
        usleep(300000);
        assert(atomic_load(&ends) == FA_ORDERS && atomic_load(&rounds) == before + 1 + FA_SECONDS);
        SAYS("");
        printf("ok: the log says what lay where the GPU had its page fault\n");
    }
    return 0;
}
OBJC
} > "$tmp/check.m"
xcrun clang -fobjc-arc -Wall -Wextra -Wno-protocol -Wno-unused-function -Wno-objc-property-implementation -Wno-objc-protocol-property-synthesis -mmacosx-version-min=26.0 -O1 -framework Foundation "$tmp/check.m" -o "$tmp/check"
mkdir "$tmp/reports"
"$tmp/check" "$tmp/reports"
# One that lay in a heap is written down, too. That an error with this reason gets here, and no other one, is in gpu-error.sh
[ "$(grep -c '^        if (is_buffer && from_heap) fa_let_go(object); ' "$bridge")" = 1 ]
