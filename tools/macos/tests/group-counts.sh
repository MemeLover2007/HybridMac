#!/bin/sh
# What the bridge says about the numbers of groups that a failed order had been told by memory (tools/metal/bridge/group-counts.h): its own text
# with made-up orders and made-up memory. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-group-counts.XXXXXX")"
trap 'rm -f "$tmp/check.c" "$tmp/check"; rmdir "$tmp"' EXIT

{
    cat <<'C'
#include <assert.h>
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
typedef unsigned long long u64;
#define P "abc0" "0000" "0000"        // how the made-up programs begin, each with four more digits
static u64 m4_ph_get(u64 h) { return h > 9000 ? 0 : ((u64)0xabc << 52) + h; }     // the pipelines of this library's own programs have no hash
static char said[1 << 16];
static void hf_sag(const char *form, ...)
{
    va_list l;
    va_start(l, form);
    const size_t at = strlen(said);
    vsnprintf(said + at, sizeof said - at, form, l);
    va_end(l);
}
C
    cat "$root/tools/metal/bridge/group-counts.h"
    cat <<'C'
static uint32_t memory[2000][5];                        // one number in 20 bytes, so that it does not begin at a multiple of 16
static void number(int i, uint32_t x, uint32_t y, uint32_t z) { memory[i][1] = x; memory[i][2] = y; memory[i][3] = z; }
static void note(int i, u64 program, u64 widest) { gc_note((const uint8_t *)&memory[i][1], 0x8800000000ull + (u64)i, program, widest); }
static void order(int place, int n)                     // `n` programs, each told a small number
{
    for (int i = 0; i < n; i++) { number(i, (uint32_t)i % 7 + 1, 2, 1); note(i, (u64)i + 1, 65535); }
    gc_close(place);
}
static void say(int place) { said[0] = 0; gc_say(place, 77, "main"); }
#define SAYS(what) do { if (!strstr(said, what)) { printf("line %d: \"%s\" is missing in\n%s", __LINE__, what, said); exit(1); } } while (0)
#define SAYS_NOT(what) do { if (strstr(said, what)) { printf("line %d: \"%s\" should not be in\n%s", __LINE__, what, said); exit(1); } } while (0)
static int count(const char *what)
{
    int n = 0;
    for (const char *p = said; (p = strstr(p, what)); p++) n++;
    return n;
}

int main(void)
{
    // An order without such programs says nothing, and neither does a place that is none.
    say(3);
    say(-1);
    say(GC_ORDERS);
    assert(!said[0]);

    // All is well: 7 numbers from 1 to 7, twice as many groups, 100 times 56 and what is left of 5.
    order(5, 705);
    say(5);
    SAYS("[winmac-hang] order of submission 77 (main queue): memory told 705 of its programs how many groups to run. As it stands there now, that is 5630 groups together, and the most are 7 x 2 x 1 "
         "(program " P "0007, number 7 of these); 0 of the numbers are garbage\n");
    assert(count("\n") == 1);

    // The number is read when it is said. One of them is garbage by then, as it was seen in an M3 Max's memory; one asks for too much together, one has a zero in it and runs nothing.
    number(411, 0xffff0001u, 0xffff0014u, 0xffff0015u);
    number(500, 2048, 1024, 1);
    number(9, 70000, 0, 1);
    say(5);
    SAYS("the most are 4294901761 x 4294901780 x 4294901781 (program " P "019c, number 412 of these); 3 of the numbers are garbage\n");
    SAYS("[winmac-hang]   GARBAGE: 4294901761 x 4294901780 x 4294901781 groups for program " P "019c, number 412 of these, at 0x880000019b\n");
    SAYS("GARBAGE: 2048 x 1024 x 1 groups for program");
    SAYS("GARBAGE: 70000 x 0 x 1 groups (it runs nothing) for program");
    assert(count("\n") == 4);

    // The most that is allowed, together and in one direction, and a program that may be told more.
    for (int i = 0; i < 4; i++) note(i, 9001, i == 2 ? 100000 : 65535);
    gc_close(6);
    number(0, 1024, 1024, 1); number(1, 65535, 16, 1); number(2, 100000, 1, 1); number(3, 65535, 1, 1);
    say(6);
    SAYS("(program pipe:0x2329, number 1 of these); 0 of the numbers are garbage\n");
    number(2, 100001, 1, 1); number(3, 65536, 1, 1);
    say(6);
    SAYS("2 of the numbers are garbage\n");

    // Many: eight lines, and how many more.
    order(7, 40);
    for (int i = 10; i < 30; i++) number(i, 0xdeadbeefu, 1, 1);
    say(7);
    assert(count("GARBAGE") == 8);
    SAYS("20 of the numbers are garbage\n");
    SAYS("and 12 more like that\n");

    // Some of them together, for one pass: 10 to 12 read as garbage above, the first ten are 1 to 7 and 1 to 3, twice.
    double groups;
    assert(gc_told(7, 0, 10, &groups) == 10 && groups == 2 * (28 + 6));
    assert(gc_told(7, 9, 3, &groups) == 3 && groups == 2 * 3 + 2 * (double)0xdeadbeefu);
    assert(gc_told(7, 3, 0, &groups) == 0 && groups == 0);
    assert(gc_told(-1, 0, 10, &groups) == 0 && groups == 0 && gc_told(GC_ORDERS, 0, 10, &groups) == 0);

    // Memory the processor cannot see, memory that was given back and memory that nobody may read: it is said, and nothing falls.
    uint8_t *gone = mmap(NULL, 1 << 16, PROT_READ | PROT_WRITE, MAP_ANON | MAP_PRIVATE, -1, 0), *shut = mmap(NULL, 1 << 16, PROT_NONE, MAP_ANON | MAP_PRIVATE, -1, 0);
    assert(gone != MAP_FAILED && shut != MAP_FAILED);
    number(0, 3, 1, 1);
    note(0, 1, 65535);
    gc_note(NULL, 0x10, 2, 65535);
    gc_note(gone + 64, 0x20, 3, 65535);
    gc_note(shut + 64, 0x30, 4, 65535);
    gc_close(8);
    munmap(gone, 1 << 16);
    say(8);
    SAYS("memory told 4 of its programs how many groups to run. As it stands there now, that is 3 groups together, and the most are 3 x 1 x 1 ");
    SAYS("0 of the numbers are garbage; 3 could not be read\n");
    assert(gc_told(8, 0, 4, &groups) == 1 && groups == 3);
    gc_note(NULL, 0x10, 2, 65535);
    gc_close(9);
    say(9);
    SAYS("memory told 1 of its programs how many groups to run, and none of these numbers can be read now\n");

    // More than there is room for, and the next order begins with an empty list.
    order(10, 1500);
    say(10);
    SAYS("memory told 1500 of its programs");
    SAYS("only the first 1024 of 1500 were noted\n");
    order(11, 2);
    say(11);
    SAYS("memory told 2 of its programs");
    SAYS_NOT("noted");
    say(5);                                             // and the older one is still there
    SAYS("memory told 705 of its programs");

    // Not without end: an order that failed is one of many when it goes wrong.
    for (int i = 0; i < 100; i++) say(11);
    assert(!said[0]);

    // What it costs a frame: 800 such programs in eight orders.
    const u64 from = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    for (int frame = 0; frame < 2000; frame++)
        for (int k = 0; k < 8; k++) {
            for (int i = 0; i < 100; i++) note(i, (u64)i, 65535);
            gc_close((frame * 8 + k) % GC_ORDERS);
        }
    const double us = (clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - from) / 2e6;
    assert(us < 200);
    printf("ok: %.1f us a frame\n", us);
    return 0;
}
C
} > "$tmp/check.c"

clang -Wall -Wno-unused-function -O2 "$tmp/check.c" -o "$tmp/check"
"$tmp/check"
