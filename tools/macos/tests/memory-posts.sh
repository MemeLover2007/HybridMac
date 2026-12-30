#!/bin/sh
# What a process's memory is made of (tools/metal/bridge/memory-posts.h): memory of known sizes at known places is found where it belongs, once, and nothing else is.
# A process of its own is looked at. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-memory-posts.XXXXXX")"
trap 'rm -f "$tmp/check.c" "$tmp/check" "$tmp/file"; rmdir "$tmp"' EXIT

# The allocator of winmac.exe lies where the walk looks for it.
grep -q '^const PLACES: std::ops::Range<usize> = 7 << 40\.\.8 << 40;$' "$root/crates/winmac-gpu/src/heap_arenas.rs"
[ "$(grep -c 'mp_tick(' "$bridge")" = 2 ]

cat > "$tmp/check.c" <<'C'
#include "memory-posts.h"
#include <assert.h>
#include <fcntl.h>
#include <sys/mman.h>
#include <time.h>
#define MIB (1ull << 20)
static struct mp_sum before, after;
static long long grown(int kind) { return (long long)(after.bytes[kind] - before.bytes[kind]); }
static void only(int kind, uint64_t bytes, const char *what)
{
    assert(mp_walk(&after, 0));
    for (int k = 0; k < MP_KINDS; k++) {
        const long long off = grown(k) - (k == kind ? (long long)bytes : 0);
        if (off < -(long long)MIB || off > (long long)MIB) { printf("%s: %s is off by %lld KiB\n", what, mp_names[k], off / 1024); exit(1); }
    }
    before = after;
}
static char *there(uint64_t at, uint64_t len, int name)
{
    char *p = mmap((void *)at, len, PROT_READ | PROT_WRITE, MAP_ANON | MAP_PRIVATE | (at ? MAP_FIXED : 0), name ? VM_MAKE_TAG(name) : -1, 0);
    assert(p != MAP_FAILED);
    return p;
}
int main(int argc, char **argv)
{
    (void)argc;
    assert(mp_walk(&before, 0));
    memset(there(7ull << 40, 24 * MIB, 0), 1, 16 * MIB);                 // a third of it was never written
    only(MP_OURS, 16 * MIB, "our heap");
    memset(there(0x8800000000ull, 8 * MIB, 0), 1, 8 * MIB);
    only(MP_TITLE, 8 * MIB, "the game's memory");
    char *m = malloc(12 * MIB);
    memset(m, 1, 12 * MIB);
    only(MP_NATIVE, 12 * MIB, "malloc");
    memset(there(0, 4 * MIB, VM_MEMORY_STACK), 1, 4 * MIB);
    only(MP_STACKS, 4 * MIB, "a stack");
    memset(there(0, 4 * MIB, VM_MEMORY_ROSETTA_ARENA), 1, 4 * MIB);
    only(MP_TRANSLATOR, 4 * MIB, "the translator");
    memset(there(0, 4 * MIB, VM_MEMORY_COLORSYNC), 1, 4 * MIB);
    only(MP_OTHER, 4 * MIB, "another name");
    assert(after.by_tag[VM_MEMORY_COLORSYNC] == 4 * MIB);

    // Metal's own, and the same pages shown at an address of the game's.
    char *metal = there(0, 8 * MIB, VM_MEMORY_IOACCELERATOR);
    memset(metal, 1, 8 * MIB);
    mach_vm_address_t shown = 0x8900000000ull;
    vm_prot_t now, most;
    assert(mach_vm_remap(mach_task_self(), &shown, 8 * MIB, 0, VM_FLAGS_FIXED | VM_FLAGS_OVERWRITE, mach_task_self(), (uintptr_t)metal, FALSE, &now, &most, VM_INHERIT_NONE) == KERN_SUCCESS);
    assert(*(char *)shown == 1);
    only(MP_KINDS, 0, "Metal's memory at the game's addresses");

    // A file's pages are the file's until they are written.
    const int fd = open(argv[1], O_RDWR | O_CREAT, 0600);
    assert(fd >= 0 && write(fd, m, 8 * MIB) == (ssize_t)(8 * MIB));
    char *file = mmap((void *)0x8a00000000ull, 8 * MIB, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_FIXED, fd, 0);
    long long sum = 0;
    for (uint64_t i = 0; i < 8 * MIB; i += 4096) sum += file[i];
    assert(sum == 2048);
    only(MP_KINDS, 0, "a file's pages");
    memset(file, 2, 4 * MIB);
    only(MP_TITLE, 4 * MIB, "a file's pages, written to");

    munmap((void *)0x8800000000ull, 8 * MIB);
    assert(mp_walk(&after, 0) && grown(MP_TITLE) < -(long long)(7 * MIB));

    // How long a walk takes decides how often there is one: this thread's time, under Rosetta too.
    const clock_t busy = clock();
    const uint64_t cpu = mp_cpu_ns();
    volatile unsigned x = 0;
    while (clock() - busy < CLOCKS_PER_SEC / 10) x++;
    const double said = (mp_cpu_ns() - cpu) / 1e6;
    if (said < 50 || said > 200) { printf("100 ms of work are %.1f ms on the clock of the walk\n", said); exit(1); }

    // All of it together is what macOS charges the process with.
    struct timespec a, b;
    clock_gettime(CLOCK_MONOTONIC, &a);
    assert(mp_walk(&after, 0));
    clock_gettime(CLOCK_MONOTONIC, &b);
    const double ms = (b.tv_sec - a.tv_sec) * 1e3 + (b.tv_nsec - a.tv_nsec) / 1e6;
    task_vm_info_data_t vm;
    mach_msg_type_number_t n = TASK_VM_INFO_COUNT;
    assert(task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&vm, &n) == KERN_SUCCESS);
    uint64_t all = 8 * MIB;    // Metal's, which here only has the name
    for (int k = 0; k < MP_KINDS; k++) all += after.bytes[k];
    const long long rest = (long long)vm.phys_footprint - (long long)all;
    char line[640];
    assert(mp_line(line, sizeof line, &after, vm.phys_footprint, 8 * MIB, 3, ms) < (int)sizeof line);
    puts(line);
    assert(strstr(line, "minute 3: footprint ") && strstr(line, ": graphics 8, title ") && strstr(line, "other ") && strstr(line, "(name 104: 4)"));
    assert(rest > -(long long)(4 * MIB) && rest < (long long)(8 * MIB));
    return 0;
}
C
# A second time with every region over 1 MiB as one that is too large to be asked for at once.
for arch in arm64 ${WINMAC_TEST_X86:+x86_64}; do
    for once in '128ull << 20' '1ull << 20'; do
        /usr/bin/clang -arch "$arch" -O1 -Wall -Wno-unused-function "-DMP_ONCE=($once)" -I"$root/tools/metal/bridge" "$tmp/check.c" -o "$tmp/check"
        "$tmp/check" "$tmp/file"
    done
done
echo "memory posts: every kind found once, Metal's not taken for the game's, the sum is the footprint"
