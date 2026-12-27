#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Tests for the rule that jumps over work nobody looks at (optimierer/irsprung.py). All programs are written by hand for these tests.

  /usr/bin/python3 -I -B tools/shader-werkstatt/pruefen/test_sprung.py

A reading may be left out where its result is thrown away, but it must never cross a barrier: behind it, other threads may already have written. On M1 and
M2 Apple's converter puts air.simdgroup.barrier around accesses to threadgroup memory. The rule once took that for one of the commands that only pass
numbers between lanes, because their names begin alike, and put readings behind it."""
import re
import subprocess as sp
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(HERE.parent), str(HERE.parent/'optimierer'), str(HERE)]
import irbau as ib                                                 # noqa: E402
import irexakt3                                                    # noqa: E402
import irsprung                                                    # noqa: E402

HEAD = '''target triple = "air64-apple-macosx15.0.0"
@lds = internal addrspace(3) global [64 x i32] undef, align 4
declare void @air.simdgroup.barrier(i32, i32)
declare void @air.wg.barrier(i32, i32)
declare i32 @air.simd_sum.s.i32(i32)
define void @main(i32 %l, ptr addrspace(1) %out) {
entry:
  %way = icmp ugt i32 %l, 7
'''
READINGS = 8                                                       # dear enough to be worth a jump


def llvm(tool, data):
    r = sp.run([ib.llvm()+tool, '-o', '-', '-'], input=data, capture_output=True)
    if r.returncode:
        raise ValueError('%s: %s' % (tool, r.stderr.decode('utf-8', 'replace')[:400]))
    return r.stdout


def jumps(text):
    """(What the rule counted, the lines of the new program). LLVM has to accept the new program."""
    bc = ib.huelle(llvm('llvm-as', text.encode()))
    m = irexakt3.Modul(bc)
    z = irsprung.sprung(m, 32)
    new = llvm('llvm-dis', irsprung.schreibe3(m, bc))
    llvm('llvm-as', new)
    return z, [q.strip() for q in new.decode().split('define ')[1].splitlines()]


def program(between):
    """Some numbers of the threadgroup's memory, then this, then a number everybody sees: the sum of them, if %way"""
    t = HEAD+'  %s0 = add i32 %l, 0\n'
    for i in range(READINGS):
        t += '''  %a{0} = add i32 %l, {0}
  %p{0} = getelementptr inbounds [64 x i32], ptr addrspace(3) @lds, i32 0, i32 %a{0}
  %x{0} = load i32, ptr addrspace(3) %p{0}, align 4
  %s{1} = add i32 %s{0}, %x{0}
'''.format(i, i+1)
    return t+between+'''  %shown = select i1 %way, i32 %s{0}, i32 0
  store i32 %shown, ptr addrspace(1) %out, align 4
  ret void
}}
'''.format(READINGS)


class Jumps(unittest.TestCase):
    def test_no_reading_crosses_a_barrier(self):
        for barrier in ('air.simdgroup.barrier', 'air.wg.barrier'):
            z, new = jumps(program('  call void @%s(i32 2, i32 1)\n' % barrier))
            at = [i for i, q in enumerate(new) if '@'+barrier+'(' in q]
            reads = [i for i, q in enumerate(new) if 'load i32, ptr addrspace(3)' in q]
            self.assertEqual((len(at), len(reads), z['schranken']), (1, READINGS, 1), barrier)
            self.assertLess(max(reads), at[0], barrier)
            self.assertEqual(z['spruenge'], 1, barrier)                               # the work is still jumped over, in front of the barrier
            self.assertTrue(any(re.match(r'br i1 %\w+, ', q) for q in new[:min(reads)]), barrier)

    def test_a_command_between_lanes_is_no_barrier(self):
        z, new = jumps(program('  %t = call i32 @air.simd_sum.s.i32(i32 %l)\n  %u = getelementptr inbounds i32, ptr addrspace(1) %out, i32 1\n'
                               '  call void @air.wg.barrier(i32 2, i32 1)\n  store i32 %t, ptr addrspace(1) %u, align 4\n'))
        self.assertEqual(z['spruenge'], 1)
        sums = [q for q in new if 'air.simd_sum' in q]
        self.assertEqual(len(sums), 1)                                                # every lane still takes part, so it stands in front of the jump
        self.assertLess(new.index(sums[0]), next(i for i, q in enumerate(new) if 'load i32, ptr addrspace(3)' in q))


if __name__ == '__main__':
    unittest.main(verbosity=2)
