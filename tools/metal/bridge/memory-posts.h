// What a process's memory is made of beside the graphics' own, once a minute (WINMAC_METAL_MEMSPLIT). macOS charges the
// process with one number, its footprint, and says how much of that is Metal's; the rest was one sum that grew by a gigabyte
// an hour in players' reports, and nothing said whose it was. Here the map of the process is walked and every page that
// counts (written memory in place, or pressed or swapped out) goes to the one it belongs to:
//   title       memory without a name between 4 GiB and 1 TiB: the game's, and what Wine keeps for it
//   low         the same below 4 GiB: the game's program and Wine's
//   our heap    where winmac.exe's own allocator lies (crates/winmac-gpu/src/heap_arenas.rs, from 7 TiB on)
//   native heap what macOS's own allocator handed out in this process: the bridge, Metal, the drivers
//   translator, stacks, high (Wine's modules), other (with the name that takes the most, as macOS numbers them)
//   rest        what the footprint has beside all of this
// Pages of Metal's that are also shown at the game's addresses are Metal's, not the game's.
//
// Each region is asked for without its pages first (about 5 us). Only what can count is then asked for its pages (0.24 us each,
// both measured on an M5 Pro): not Metal's, not what was never touched, not a large file nobody writes to. While macOS counts the pages of a
// region nobody can change the map, so no more than 128 MiB are asked for at once (2 to 4 ms), with a pause after each: a game
// thread that maps memory just then waits that long at most. All of it on a thread of its own at a low priority. Plain C and
// mach calls, for tools/macos/tests/memory-posts.sh.
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <mach/vm_statistics.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum { MP_TITLE, MP_LOW, MP_OURS, MP_NATIVE, MP_TRANSLATOR, MP_STACKS, MP_HIGH, MP_OTHER, MP_KINDS, MP_GRAPHICS };
static const char *const mp_names[MP_KINDS] = { "title", "low", "our heap", "native heap", "translator", "stacks", "high", "other" };
#define MP_REGIONS (1u << 19)   // more than this are not looked at
#define MP_LARGE 1024           // pages that are followed by a pause
#ifndef MP_ONCE
#define MP_ONCE (128ull << 20)  // bytes asked for at once
#endif

struct mp_region { uint32_t here, pressed, object; uint8_t kind, tag; };    // pages
struct mp_sum { uint64_t bytes[MP_KINDS], pressed, by_tag[256]; uint32_t regions; };

// The processor time of this thread. Not from CLOCK_THREAD_CPUTIME_ID: in a process that Rosetta translates it says a 42nd of it.
static uint64_t mp_cpu_ns(void)
{
    thread_basic_info_data_t t;
    mach_msg_type_number_t n = THREAD_BASIC_INFO_COUNT;
    if (thread_info(pthread_mach_thread_np(pthread_self()), THREAD_BASIC_INFO, (thread_info_t)&t, &n) != KERN_SUCCESS) return 0;
    return ((uint64_t)t.user_time.seconds + t.system_time.seconds) * 1000000000ull + ((uint64_t)t.user_time.microseconds + t.system_time.microseconds) * 1000ull;
}

static int mp_kind(uint64_t at, unsigned tag)
{
    if (tag == VM_MEMORY_IOACCELERATOR || tag == VM_MEMORY_IOSURFACE || tag == VM_MEMORY_IOKIT) return MP_GRAPHICS;
    if (tag && tag <= VM_MEMORY_MALLOC_PROB_GUARD) return MP_NATIVE;
    if (tag == VM_MEMORY_DYLD || tag == VM_MEMORY_DYLD_MALLOC || tag == VM_MEMORY_OBJC_DISPATCHERS || tag == VM_MEMORY_OS_ALLOC_ONCE
        || tag == VM_MEMORY_LIBDISPATCH) return MP_NATIVE;
    if (tag == VM_MEMORY_STACK || tag == VM_MEMORY_GUARD) return MP_STACKS;
    if (tag >= VM_MEMORY_ROSETTA && tag <= VM_MEMORY_ROSETTA_10) return MP_TRANSLATOR;
    if (tag) return MP_OTHER;
    if (at < 1ull << 32) return MP_LOW;
    if (at < 1ull << 40) return MP_TITLE;
    if (at >= 7ull << 40 && at < 8ull << 40) return MP_OURS;
    if (at >= 0x7f0000000000ull) return MP_HIGH;
    return MP_OTHER;
}

static int mp_by_number(const void *a, const void *b)
{
    const uint32_t x = *(const uint32_t *)a, y = *(const uint32_t *)b;
    return x < y ? -1 : x > y;
}

// The pages of [at, at + len) that count, in a region too large to be asked for as one.
static void mp_pages(uint64_t at, uint64_t len, struct mp_region *r, unsigned pause_us)
{
    int *said = malloc(MP_ONCE / vm_page_size * sizeof *said);
    for (uint64_t end = at + len; said && at < end; at += MP_ONCE) {
        const uint64_t part = end - at < MP_ONCE ? end - at : MP_ONCE;
        mach_vm_size_t n = part / vm_page_size;
        if (mach_vm_page_range_query(mach_task_self(), at, part, (uintptr_t)said, &n) != KERN_SUCCESS) continue;   // gone meanwhile
        for (uint64_t i = 0; i < n && i < part / vm_page_size; i++) {
            if (said[i] & VM_PAGE_QUERY_PAGE_PAGED_OUT) r->pressed++;
            else if ((said[i] & VM_PAGE_QUERY_PAGE_PRESENT) && !(said[i] & (VM_PAGE_QUERY_PAGE_EXTERNAL | VM_PAGE_QUERY_PAGE_REUSABLE))) r->here++;
        }
        if (pause_us) usleep(pause_us);
    }
    free(said);
}

// Walks the map, with a pause of `pause_us` after each large region. 0: no memory for the list.
static int mp_walk(struct mp_sum *sum, unsigned pause_us)
{
    memset(sum, 0, sizeof *sum);
    uint32_t n = 0, room = 1u << 14, graphics = 0;
    struct mp_region *all = malloc(room * sizeof *all);
    if (!all) return 0;
    for (mach_vm_address_t at = 0;;) {
        mach_vm_size_t len = 0;
        natural_t depth = 0;    // what all processes share (the system's libraries) is one region then, and none of this one's
        vm_region_submap_short_info_data_64_t is;
        mach_msg_type_number_t count = VM_REGION_SUBMAP_SHORT_INFO_COUNT_64;
        if (mach_vm_region_recurse(mach_task_self(), &at, &len, &depth, (vm_region_recurse_info_t)&is, &count) != KERN_SUCCESS) break;
        sum->regions++;
        struct mp_region r = { 0, 0, (uint32_t)is.object_id, (uint8_t)mp_kind(at, is.user_tag), (uint8_t)is.user_tag };
        if (r.kind != MP_GRAPHICS && !is.is_submap && is.object_id && len > MP_ONCE) {
            // Of a large file only what may hold copies of this process's own.
            if (!is.external_pager || ((is.protection & VM_PROT_WRITE) && is.share_mode != SM_SHARED && is.share_mode != SM_TRUESHARED)) mp_pages(at, len, &r, pause_us);
        } else if (r.kind != MP_GRAPHICS && !is.is_submap && is.object_id) {
            mach_vm_address_t same = at;
            mach_vm_size_t size = 0;
            vm_region_submap_info_data_64_t info;
            depth = 0;
            count = VM_REGION_SUBMAP_INFO_COUNT_64;
            if (mach_vm_region_recurse(mach_task_self(), &same, &size, &depth, (vm_region_recurse_info_t)&info, &count) == KERN_SUCCESS && same == at && !info.is_submap) {
                // A file's pages are the file's, but for the copies this process made by writing to them. Pages marked as free for the taking do not count either.
                const uint32_t free_ones = info.pages_reusable < info.pages_resident ? info.pages_reusable : info.pages_resident;
                r.here = info.external_pager ? info.pages_shared_now_private : info.pages_resident - free_ones;
                r.pressed = info.pages_swapped_out;
                if (pause_us && info.pages_resident >= MP_LARGE) usleep(pause_us);
            }
        }
        if ((r.here || r.pressed || r.kind == MP_GRAPHICS) && n < MP_REGIONS) {
            if (n == room) {
                struct mp_region *more = realloc(all, (room *= 2) * sizeof *all);
                if (!more) { free(all); return 0; }
                all = more;
            }
            all[n++] = r;
            graphics += r.kind == MP_GRAPHICS;
        }
        if (at + len <= at) break;
        at += len;
    }
    uint32_t *metals = malloc((graphics + 1) * sizeof *metals), m = 0;
    if (!metals) { free(all); return 0; }
    for (uint32_t i = 0; i < n; i++) if (all[i].kind == MP_GRAPHICS) metals[m++] = all[i].object;
    qsort(metals, m, sizeof *metals, mp_by_number);
    for (uint32_t i = 0; i < n; i++) {
        if (all[i].kind == MP_GRAPHICS || (all[i].object && bsearch(&all[i].object, metals, m, sizeof *metals, mp_by_number))) continue;
        const uint64_t bytes = ((uint64_t)all[i].here + all[i].pressed) * vm_page_size;
        sum->bytes[all[i].kind] += bytes;
        sum->by_tag[all[i].tag] += bytes;
        sum->pressed += (uint64_t)all[i].pressed * vm_page_size;
    }
    free(metals);
    free(all);
    return 1;
}

// The line. `footprint` and `graphics`: what macOS charges the process with, and how much of it is Metal's.
static int mp_line(char *out, size_t room, const struct mp_sum *sum, uint64_t footprint, uint64_t graphics, unsigned minute, double ms)
{
    const double M = 1048576.0;
    uint64_t known = graphics;
    unsigned most = 0;
    for (unsigned t = 1; t < 256; t++)
        if (mp_kind(0, t) == MP_OTHER && sum->by_tag[t] > (most ? sum->by_tag[most] : 0)) most = t;
    int n = snprintf(out, room, "winmac_metal: memory posts, minute %u: footprint %.0f MiB: graphics %.0f", minute, footprint / M, graphics / M);
    for (int k = 0; k < MP_KINDS; k++) {
        known += sum->bytes[k];
        if (n < (int)room) n += snprintf(out + n, room - n, ", %s %.0f", mp_names[k], sum->bytes[k] / M);
        if (k == MP_OTHER && most && n < (int)room) n += snprintf(out + n, room - n, " (name %u: %.0f)", most, sum->by_tag[most] / M);
    }
    if (n < (int)room)
        n += snprintf(out + n, room - n, ", rest %.0f; of these pressed %.0f; %u regions in %.0f ms", ((double)footprint - (double)known) / M,
                      sum->pressed / M, sum->regions, ms);
    return n;
}
