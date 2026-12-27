#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Tests for the rule that reads numbers at fixed places as constant memory (optimierer/irkonst2.py). All programs are written by hand for these tests.

  /usr/bin/python3 -I -B tools/shader-werkstatt/pruefen/test_konst.py

Constant memory does not change while a program runs. Apple's compiler takes that at its word and reads such a number once, before the first thread, even
if the reading stands in a loop. So the rule may only take buffers the program itself does not write to. The most important program here is the loop
that counts a number in a buffer up: read it, add one, exchange it if nobody else was faster, otherwise once more. With the old number for ever, no
exchange works any more as soon as somebody else was faster."""
import subprocess as sp
import sys
import unittest
import unittest.mock
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(HERE.parent), str(HERE.parent/'optimierer'), str(HERE)]
import irbau as ib                                                 # noqa: E402
import irexakt3                                                    # noqa: E402
import irkonst2                                                    # noqa: E402
import irsprung                                                    # noqa: E402

HEAD = '''target triple = "air64-apple-macosx15.0.0"
declare i32 @air.atomic.global.cmpxchg.weak.i32(ptr addrspace(1), ptr, i32, i32, i32, i32, i1)
declare i32 @air.atomic.global.add.s.i32(ptr addrspace(1), i32, i32, i32, i1)
declare void @air.write_texture_buffer_1d.v4i32(ptr addrspace(1), i32, <4 x i32>, i32)
declare <4 x i32> @air.read_texture_buffer_1d.u.v4i32(ptr addrspace(1), i32, i32)
define void @main(i32 %l, i1 %way, ptr addrspace(2) %t, ptr addrspace(1) %out) {
entry:
  %old = alloca i32, align 4
'''


def llvm(tool, data):
    r = sp.run([ib.llvm()+tool, '-o', '-', '-'], input=data, capture_output=True)
    if r.returncode:
        raise ValueError('%s: %s' % (tool, r.stderr.decode('utf-8', 'replace')[:400]))
    return r.stdout


def constants(text):
    """(What the rule counted, the new program as text). LLVM has to accept the new program."""
    bc = ib.huelle(llvm('llvm-as', text.encode()))
    m = irexakt3.Modul(bc)
    # Apple's converter writes pointers with the type of what they point at, today's LLVM without. The rule knows the first form.
    word = next(i for i, t in enumerate(m.typen) if t[0] == 7 and t[1] == [32])
    m.typen[:] = [(8, [word, *t[1]]) if t[0] == 25 else t for t in m.typen]
    z = irkonst2.umstellen(m, budget=64)
    new = llvm('llvm-dis', irsprung.schreibe3(m, bc))
    llvm('llvm-as', new)
    return z, new


def buffer(name, place):
    """%name = the start of a buffer: a pointer at this place of the table"""
    return '''  %{0}.e = getelementptr inbounds i8, ptr addrspace(2) %t, i64 {1}
  %{0}.f = bitcast ptr addrspace(2) %{0}.e to ptr addrspace(2)
  %{0} = load ptr addrspace(1), ptr addrspace(2) %{0}.f, align 8
'''.format(name, place)


def read(name, number):
    """Show the number at a fixed place of a buffer"""
    return '''  %{0}.p = getelementptr inbounds i32, ptr addrspace(1) %{0}, i64 {1}
  %{0}.q = bitcast ptr addrspace(1) %{0}.p to ptr addrspace(1)
  %{0}.x = load i32, ptr addrspace(1) %{0}.q, align 4
  store i32 %{0}.x, ptr addrspace(1) %out, align 4
'''.format(name, number)


def loop(name, writes=None):
    """Count the first number of the buffer up, at most 9 tries"""
    return '''  br label %again
again:
  %i = phi i32 [ 0, %entry ], [ %j, %next ]
  %x = load i32, ptr addrspace(1) %NAME, align 4
  %y = add i32 %x, 1
  store i32 %x, ptr %old, align 4
  %r = call i32 @air.atomic.global.cmpxchg.weak.i32(ptr addrspace(1) %WRITES, ptr %old, i32 %y, i32 0, i32 0, i32 2, i1 true)
  %z = load i32, ptr %old, align 4
  %done = icmp eq i32 %z, %x
  br i1 %done, label %end, label %next
next:
  %j = add i32 %i, 1
  %more = icmp ult i32 %j, 9
  br i1 %more, label %again, label %end
end:
  store i32 %x, ptr addrspace(1) %out, align 4
'''.replace('NAME', name).replace('WRITES', writes or name)


def program(*parts):
    return HEAD+''.join(parts)+'  ret void\n}\n'


class Constants(unittest.TestCase):
    def rule(self, words, *parts):
        """How many numbers the rule reads as constant memory"""
        z, new = constants(program(*parts))
        self.assertEqual(z['worte'], words, (dict(z), program(*parts)))
        self.assertEqual(new.count(b'load i32, ptr addrspace(2)'), words)
        return z

    def test_a_loop_that_counts_a_number_up(self):
        z = self.rule(0, buffer('a', 24), loop('a'))
        self.assertEqual(z['beschrieben'], 1)
        self.rule(1, buffer('a', 24), buffer('b', 48), loop('a', 'b'))                # another buffer changes, not the one that is read

    def test_whoever_writes_anywhere_in_the_buffer(self):
        for line in ('store i32 %l, ptr addrspace(1) %w, align 4', '%r = call i32 @air.atomic.global.add.s.i32(ptr addrspace(1) %w, i32 1, i32 0, i32 2, i1 true)',
                     '%r = atomicrmw add ptr addrspace(1) %w, i32 1 monotonic', '%r = cmpxchg ptr addrspace(1) %w, i32 1, i32 2 monotonic monotonic'):
            for name, words in (('a', 0), ('b', 1)):
                self.rule(words, buffer('a', 24), buffer('b', 48), read('a', 3), '  %%w = getelementptr inbounds i32, ptr addrspace(1) %%%s, i32 %%l\n  %s\n' % (name, line))

    def test_the_same_buffer_taken_from_the_table_twice(self):
        write = '  store i32 %l, ptr addrspace(1) %b, align 4\n'
        self.rule(0, buffer('a', 24), buffer('b', 24), read('a', 3), write)
        number = '  %n.e = getelementptr inbounds i8, ptr addrspace(2) %t, i64 8\n  %n = load i32, ptr addrspace(2) %n.e, align 4\n'
        entry = '''  %{0}.m = mul i32 %n, {1}
  %{0}.w = zext i32 %{0}.m to i64
  %{0}.e = getelementptr inbounds i8, ptr addrspace(2) %t, i64 %{0}.w
  %{0}.f = bitcast ptr addrspace(2) %{0}.e to ptr addrspace(2)
  %{0} = load ptr addrspace(1), ptr addrspace(2) %{0}.f, align 8
'''
        for other, words in ((24, 0), (48, 1)):                    # the entry is a number from the table itself: two calculations, one entry
            self.assertEqual(constants(program(number, entry.format('a', 24), entry.format('b', other), read('a', 3), write))[0]['worte'], words)

    def test_a_pointer_that_is_one_of_two(self):
        three = buffer('a', 24)+buffer('b', 48)+buffer('c', 72)+read('a', 1)+read('b', 1)+read('c', 1)
        self.rule(1, three, '  %w = select i1 %way, ptr addrspace(1) %a, ptr addrspace(1) %b\n  store i32 %l, ptr addrspace(1) %w, align 4\n')
        self.rule(1, three, '  br i1 %way, label %one, label %two\none:\n  br label %both\ntwo:\n  br label %both\nboth:\n  %w = phi ptr addrspace(1) [ %a, %one ], [ %b, %two ]\n'
                  '  store i32 %l, ptr addrspace(1) %w, align 4\n')

    def test_writing_with_a_number_format(self):
        """The handle for that stands 8 bytes behind the start of the buffer, in the same entry."""
        for place, words in ((24+8, 0), (48+8, 1), (24, 1), (24+16, 1)):
            write = buffer('h', place)+'  call void @air.write_texture_buffer_1d.v4i32(ptr addrspace(1) %h, i32 %l, <4 x i32> zeroinitializer, i32 0)\n'
            self.rule(words, buffer('a', 24), read('a', 3), write)
        look = buffer('h', 24+8)+'  %v = call <4 x i32> @air.read_texture_buffer_1d.u.v4i32(ptr addrspace(1) %h, i32 %l, i32 0)\n'
        self.rule(1, buffer('a', 24), read('a', 3), look)

    def test_pointers_side_by_side(self):
        """A buffer that is bound by itself is only a pointer. The next one stands 8 bytes behind it and is another buffer."""
        self.rule(1, buffer('a', 40), buffer('b', 48), read('a', 3), '  store i32 %l, ptr addrspace(1) %b, align 4\n')

    def test_a_rule_that_does_not_look_is_noticed(self):
        with unittest.mock.patch.object(irkonst2, 'beschrieben', lambda m, form: set()):
            self.assertEqual(constants(program(buffer('a', 24), loop('a')))[0]['worte'], 1)


if __name__ == '__main__':
    unittest.main()
