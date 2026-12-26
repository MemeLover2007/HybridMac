#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Tests for the rule for readings from a buffer with a number format (optimierer/irraute.py). All programs are written by hand for these tests or made
up by chance.

  /usr/bin/python3 -I -B tools/shader-werkstatt/pruefen/test_raute.py [--chance NUMBER [FIRST]]

Our translation reads such a buffer in two ways, as whole numbers or as numbers with a point, and asks for the format first. Both ways are one and the
same instruction of the graphics chip. The first test shows that with Apple's compiler for every chip it knows, if that compiler is installed (it only
builds, nothing runs). The others calculate a program before and after the rule: everything a thread shows and every place it reads has to be equal. A
program whose two ways are not the same has to stay as it is, and a rule made wrong on purpose has to be noticed."""
import collections
import json
import random
import subprocess as sp
import sys
import tempfile
import unittest
import unittest.mock
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(HERE.parent), str(HERE.parent/'optimierer'), str(HERE)]
import irraute                                                     # noqa: E402
import irsprung                                                    # noqa: E402
import kette                                                       # noqa: E402
import verbessern                                                  # noqa: E402
from beweisen import BEWEISE                                       # noqa: E402
from irlocker import CALL, CAST, EXE, EXV, PHI                     # noqa: E402
from test_adresse import bitcode, llvm                             # noqa: E402
from test_zeichnen import HERE_BUFFER, Chance, Run, memory, module, steps           # noqa: E402

READ = {'whole': ('s.v4i32', '<4 x i32>'), 'sign': ('u.v4i32', '<4 x i32>'), 'real': ('v4f32', '<4 x float>')}
CALLS = ''.join('declare { %s, i8 } @air.read_texture_buffer_1d.%s(ptr addrspace(1), i32, i32)\n' % (t, n) for n, t in READ.values())+'''declare { <4 x half>, i8 } @air.read_texture_buffer_1d.v4f16(ptr addrspace(1), i32, i32)
declare { <4 x i16>, i8 } @air.read_texture_buffer_1d.s.v4i16(ptr addrspace(1), i32, i32)
declare void @air.write_texture_buffer_1d.s.v4i32(ptr addrspace(1), i32, <4 x i32>, i32)
declare void @air.write_texture_buffer_1d.v4f32(ptr addrspace(1), i32, <4 x float>, i32)
declare void @air.fence_texture_buffer_1d(ptr addrspace(1))
declare i32 @llvm.umin.i32(i32, i32)
'''


def handle(name, nr, space=2, more=''):
    """The address of a buffer out of a table"""
    return '  %{0}.q = getelementptr inbounds i32, ptr addrspace({2}) %{3}, i64 {1}\n  %{0} = load {4}ptr addrspace(1), ptr addrspace({2}) %{0}.q, align 8\n'.format(name, nr, space, ' bt'[space], more)


def reading(name, how, buffer, place, parts=(0,), late=True, access=0):
    """One reading; %name.0, %name.1 ... = its parts as whole numbers. late: the number with a point is seen as a whole one only at the end"""
    fn, vector = READ[how]
    t = '  %{0}.r = call {{ {1}, i8 }} @air.read_texture_buffer_1d.{2}(ptr addrspace(1) %{3}, i32 {4}, i32 {5})\n  %{0}.v = extractvalue {{ {1}, i8 }} %{0}.r, 0\n'.format(name, vector, fn, buffer, place, access)
    if how != 'real':
        return t+''.join('  %{0}.{1} = extractelement <4 x i32> %{0}.v, i64 {2}\n'.format(name, i, p) for i, p in enumerate(parts))
    if late:
        return t+''.join('  %{0}.{1}f = extractelement <4 x float> %{0}.v, i64 {2}\n  %{0}.{1} = bitcast float %{0}.{1}f to i32\n'.format(name, i, p) for i, p in enumerate(parts))
    return t+'  %{0}.c = bitcast <4 x float> %{0}.v to <4 x i32>\n'.format(name)+''.join('  %{0}.{1} = extractelement <4 x i32> %{0}.c, i64 {2}\n'.format(name, i, p) for i, p in enumerate(parts))


def read_write_read(name, place):
    """The same place of a buffer before and after a thread wrote there: %pNAME.0 and %qNAME.0"""
    return (reading('p'+name, 'whole', 'other', place, access=2)+reading('n'+name, 'whole', 'two', place)
            + '  call void @air.write_texture_buffer_1d.s.v4i32(ptr addrspace(1) %other, i32 {1}, <4 x i32> %n{0}.v, i32 2)\n'.format(name, place)
            + reading('q'+name, 'whole', 'other', place, access=2))


def program(whole=None, real=None, n=1, change=(), before='', behind='', ask='icmp sgt i32 %fmt, -1'):
    """A reading in both ways, the way our translator and Apple's converter write it"""
    t = '''target triple = "air64-apple-macosx15.0.0"
define void @main(i32 %l, i32 %k, ptr addrspace(2) %t, ptr addrspace(1) %b, ptr addrspace(1) %out) {
entry:
  %o = alloca i32, align 4
'''+handle('one', 8)+handle('two', 8)+handle('other', 10)+'''  %fmt.p = getelementptr inbounds i32, ptr addrspace(1) %b, i64 5
  %fmt = load i32, ptr addrspace(1) %fmt.p, align 4
  %is = '''+ask+'\n'+before+'''  br i1 %is, label %real, label %whole
real:
'''+(real or reading('r', 'real', 'one', '%l', (1,)))+'''  br label %meet
whole:
'''+(whole or reading('w', 'whole', 'two', '%l', (1,)))+'''  br label %meet
meet:
'''+''.join('  %x{0} = phi i32 [ %w.{0}, %whole ], [ %r.{0}, %real ]\n'.format(i) for i in range(n))+''.join('  store i32 %%x%d, ptr %%o, align 4\n' % i for i in range(n))+behind+'  ret void\n}\n'+CALLS
    for a, b in change:
        assert t.count(a) == 1, (a, t.count(a))
        t = t.replace(a, b)
    return t


class Buffers(Run):
    """Knows readings from a buffer with a format. What is there, how many parts it has, what fills the others up and what is read beside the buffer
    depends only on the buffer and the place, not on how the program reads: that is what the test with Apple's compiler shows. A thread finds what it wrote."""

    def __init__(s, *more, **kw):
        s.places, s.wrote = collections.defaultdict(list), {}
        super().__init__(*more, **kw)

    def card(s, a, place):
        r = random.Random(a)
        whole, parts, size = r.random() < .5, r.choice((1, 2, 4)), r.choice((3, 40, 1 << 20))
        if place >= size:
            return (0, 0, 0, 0) if r.random() < .5 else (0, 0, 0, 1 if whole else 0x3f800000)
        w = random.Random('%d %d' % (a, place))
        full = [w.getrandbits(32) if w.random() < .7 else w.choice((0, 1 << 31, 1, 0x7f800000, 0x7fc00000, 0xffffffff, 0x7f812345)) for _ in range(parts)]
        return tuple(full+[0, 0, 0, 1 if whole else 0x3f800000][parts:])

    def call(s, e, group):
        name = s.m.ruf(e)
        if name.startswith('air.read_texture_buffer_1d.') and '16' not in name:
            a = {t: [s.get(t, v) for v in s.m.args(e)] for t in group}
            for t in group:
                s.places[t].append(tuple(a[t]))
            return {t: (s.wrote.get((t, *a[t][:2])) or s.card(*a[t][:2]), 1) for t in group}
        if name.startswith(('air.write_', 'air.fence_')):
            for t in group:
                s.shows[t].append((name, *(s.get(t, v) for v in s.m.args(e))))
                if name.startswith('air.write_'):
                    s.wrote[(t, *s.shows[t][-1][1:3])] = s.shows[t][-1][3]
            return dict.fromkeys(group)
        return super().call(e, group)

    def one(s, e, t):
        if e.code in (EXV, EXE) or e.code == CAST and isinstance(s.get(t, e.teile[0][1]), tuple):
            x = s.get(t, e.teile[0][1])
            return x if e.code == CAST else x[e.teile[1][1] if e.code == EXV else s.get(t, e.teile[1][1])]
        return super().one(e, t)

    def get(s, t, v):
        return s.value[t][v] if v in s.value[t] else super().get(t, v)


def compare(old, new, seed, runs=8, count=4):
    """None or the first input with which a thread shows something else or reads from other places"""
    r = random.Random(seed)
    for i in range(runs):
        k = r.getrandbits(30)
        threads = [(r.choice((t, t+38, 0xffffffff, r.getrandbits(32))), r.randrange(4), 3*HERE_BUFFER, HERE_BUFFER, 2*HERE_BUFFER) for t in range(count)]
        plain = memory(k)

        def read(a, n):                                            # the word with the format: half of the buffers with whole numbers
            return (k >> 3 & 1) << 31 | 7 if a == HERE_BUFFER+20 else plain(a, n)
        a, b = (Buffers(p, threads, read, most=20000) for p in (old, new))
        if a.shows != b.shows:
            return 'shows', threads, a.shows, b.shows
        if a.places != b.places:
            return 'reads', threads, a.places, b.places


def left(new):
    """(readings as whole numbers, readings with a point, questions) in a program"""
    t = llvm('llvm-dis', new)
    return tuple(t.count(x) for x in (b'4i32(ptr addrspace(1) %', b'v4f32(ptr addrspace(1) %', b'br i1'))


class Readings(unittest.TestCase):
    def rule(self, text, changed, why=None, kind='Compute'):
        new, z = steps(text, 'raute', kind)
        self.assertEqual(z['weg'], changed, (dict(z), text))
        if why:
            self.assertIn('nein: '+why, z)
        if changed:
            self.assertIsNone(compare(bitcode(text), new, 1), text)
        else:
            m = module(text, kind)
            self.assertEqual(new, irsprung.schreibe3(m, m.bc))
        return new, z

    def test_one_reading_is_left_and_nobody_asks_for_the_format(self):
        for kind in ('Compute', 'Fragment', 'Mesh', 'Vertex'):
            new, z = self.rule(program(), 1, kind=kind)
            self.assertEqual((z['verschmolzen'], z['lesungen'], left(new)), (1, 1, (1, 0, 0)))
            self.assertNotIn(b'%b, i64 5', llvm('llvm-dis', new))                    # the word with the format is not read any more either
        self.assertEqual(steps(new, 'raute')[1]['weg'], 0)                            # a second time there is nothing left to do

    def test_other_ways_to_write_the_same(self):
        self.rule(program(whole=reading('w', 'sign', 'two', '%l', (1,))), 1)
        self.rule(program(real=reading('r', 'real', 'one', '%l', (1,), late=False)), 1)
        self.rule(program(change=[('br i1 %is, label %real, label %whole', 'br i1 %is, label %whole, label %real')]), 1)
        self.rule(program(reading('w', 'whole', 'two', '%l', (0, 3, 2)), reading('r', 'real', 'one', '%l', (0, 3, 2)), 3), 1)
        two = [''.join(reading(w+s, how, b, p, late=False) for s, p in (('', '%l'), ('2', '%k'))) for w, how, b in (('w', 'whole', 'two'), ('r', 'real', 'one'))]
        new, z = self.rule(program(*two, change=[('store i32 %x0', '%y = phi i32 [ %w2.0, %whole ], [ %r2.0, %real ]\n  store i32 %y, ptr %o, align 4\n  store i32 %x0')]), 1)
        self.assertEqual(z['lesungen'], 2)
        self.rule(program(reading('w', 'whole', 'two', '%l', access=2), reading('r', 'real', 'one', '%l', access=2)), 1)          # a buffer that can be written
        self.rule(program(reading('w', 'whole', 'two', '-1'), reading('r', 'real', 'one', '-1')), 1)                                # beside every buffer
        self.rule(program(reading('w', 'whole', 'two', '%l', (3,)), reading('r', 'real', 'one', '%l', (3,))), 1)                    # what fills up a missing part

    def test_the_value_goes_on_as_a_number_with_a_point(self):
        t = program(reading('w', 'whole', 'two', '%l')+'  %wf = bitcast i32 %w.0 to float\n', change=[('phi i32 [ %w.0, %whole ], [ %r.0, %real ]', 'phi float [ %wf, %whole ], [ %r.0f, %real ]'),
                    ('store i32 %x0', 'store float %x0')], real=reading('r', 'real', 'one', '%l'))
        self.rule(t, 1)

    def test_a_handle_loaded_in_one_way_only(self):
        late = handle('late', 8)
        self.rule(program(late+reading('w', 'whole', 'late', '%l', (1,))), 1)
        self.rule(program(real=late+reading('r', 'real', 'late', '%l', (1,))), 1)
        self.rule(program(handle('late', 10)+reading('w', 'whole', 'late', '%l', (1,))), 0, 'andere Stelle')
        self.rule(program(handle('late', 12)+reading('w', 'whole', 'two', '%l', (1,))), 0, 'mehr als Lesen')       # a place nobody read before
        self.rule(program(handle('late', 8, more='volatile ')+reading('w', 'whole', 'late', '%l', (1,))), 0, 'mehr als Lesen')
        self.rule(program(handle('late', 8, 1)+reading('w', 'whole', 'late', '%l', (1,))), 0, 'mehr als Lesen')    # not constant memory: somebody could write there

    def test_two_ways_that_are_not_the_same(self):
        self.rule(program(whole=reading('w', 'whole', 'two', '%k', (1,))), 0, 'andere Stelle')
        self.rule(program(whole=reading('w', 'whole', 'other', '%l', (1,))), 0, 'andere Stelle')
        self.rule(program(whole=reading('w', 'whole', 'two', '%l', (1,), access=2)), 0, 'andere Stelle')
        self.rule(program(whole=reading('w', 'whole', 'two', '%l', (2,))), 0, 'andere Komponente')
        self.rule(program(change=[('[ %w.0, %whole ]', '[ 7, %whole ]')]), 0, 'andere Komponente')
        self.rule(program(whole=reading('w', 'whole', 'two', '%l', (1,))+reading('w2', 'whole', 'two', '%k')), 0, 'andere Stelle')
        self.rule(program(whole=reading('w', 'whole', 'two', '%l', (1,)).replace('%w.0', '%w.1')+'  %w.0 = xor i32 %w.1, 1\n'), 0, 'andere Komponente')
        self.rule(program(real=reading('r', 'real', 'one', '%l', (1,)).replace('%r.0f', '%r.1f').replace('  %r.0 =', '  %r.0f = fadd float %r.1f, 0.0\n  %r.0 =', 1).replace('float %r.1f to', 'float %r.0f to')), 0, 'andere Komponente')

    def test_same_numbers_with_another_type_are_not_the_same_calculation(self):
        """In the bitcode an addition of whole numbers and one of numbers with a point have the same number."""
        whole = reading('w', 'whole', 'two', '%l', (1,)).replace('%w.0', '%w.1')+'  %w.0 = add i32 %w.1, 1065353216\n'
        real = reading('r', 'real', 'one', '%l', (1,)).replace('  %r.0 = bitcast float %r.0f to i32\n', '  %r.1f = fadd float %r.0f, 1.0\n  %r.0 = bitcast float %r.1f to i32\n')
        self.rule(program(whole, real), 0, 'andere Komponente')

        both = [reading(n, how, b, '%l', (1, 2), late=late) for n, how, b, late in (('w', 'whole', 'two', True), ('r', 'real', 'one', True))]
        both[0] = both[0].replace('%w.0 =', '%w.2 =')+'  %w.0 = add i32 %w.2, %w.1\n'
        both[1] = both[1].replace('  %r.0 = bitcast float %r.0f to i32\n', '')+'  %r.2f = fadd float %r.0f, %r.1f\n  %r.0 = bitcast float %r.2f to i32\n'
        self.rule(program(*both), 0, 'andere Komponente')

    def test_turning_a_number_into_another_kind_is_a_calculation(self):
        """1.0 as a whole number is 1 or 1065353216: only the second one has the same bits."""
        real = reading('r', 'real', 'one', '%l', (1,))
        self.rule(program(real=real), 1)
        for how in ('fptosi', 'fptoui'):
            self.rule(program(real=real.replace('%r.0 = bitcast float', '%r.0 = '+how+' float')), 0, 'andere Komponente')

    def test_ways_that_somebody_else_uses_too(self):
        """Another branch leads into one way, or the two ways do not go on at the same place."""
        skip = '  %skip = icmp eq i32 %k, 1\n  br i1 %skip, label {}, label %asked\nasked:\n'
        for way in ('%real', '%whole'):
            self.assertEqual(self.rule(program(before=skip.format(way)), 0)[1], {})
        t = program(change=[('  br label %meet\nwhole:', '  br label %apart\nwhole:'), ('meet:\n', 'apart:\n  store i32 %r.0, ptr %o, align 4\n  br label %meet\nmeet:\n'), ('[ %r.0, %real ]', '[ %r.0, %apart ]')])
        self.assertEqual(self.rule(t, 0)[1], {})

    def test_a_volatile_question_stays(self):
        """Nobody needs the word with the format any more, but whoever wrote volatile wants it read."""
        new, _ = self.rule(program(change=[('%fmt = load i32', '%fmt = load volatile i32')]), 1)
        self.assertEqual(llvm('llvm-dis', new).count(b'load volatile i32'), 1)

    def test_a_place_that_was_read_twice_before_is_not_the_same_place(self):
        """Both ways read where a number from a buffer says. One way took that number before somebody wrote there, the other way after it."""
        t = program(reading('w', 'whole', 'two', '%q.0', (1,)), reading('r', 'real', 'one', '%p.0', (1,)), before=read_write_read('', 7))
        self.rule(t, 0, 'andere Stelle')
        write = next(x for x in t.splitlines() if 'call void @air.write' in x)
        self.rule(t.replace(write, '  call void @air.fence_texture_buffer_1d(ptr addrspace(1) %other)'), 0, 'andere Stelle')      # somebody else may have written
        self.rule(t.replace('i32 %p.0', 'i32 %q.0'), 1)                                                                           # the same number for both

    def test_anything_else_in_a_way_keeps_both(self):
        for line in ('store i32 1, ptr %o, align 4', 'store i32 1, ptr addrspace(1) %out, align 4', 'call void @air.fence_texture_buffer_1d(ptr addrspace(1) %two)', '%y = load i32, ptr addrspace(1) %b, align 4',
                     'call void @air.write_texture_buffer_1d.s.v4i32(ptr addrspace(1) %two, i32 %l, <4 x i32> zeroinitializer, i32 1)', '%y = udiv i32 %l, %k'):
            self.rule(program('  '+line+'\n'+reading('w', 'whole', 'two', '%l', (1,))), 0, 'mehr als Lesen')
        self.rule(program(change=[('  br label %meet\nwhole:', '  br i1 %is, label %meet, label %whole\nwhole:'), ('[ %w.0, %whole ]', '[ %w.0, %whole ]')]), 0)

    def test_writing_is_another_instruction(self):
        write = '  call void @air.write_texture_buffer_1d.{}(ptr addrspace(1) %{}, i32 %l, {} zeroinitializer, i32 1)\n'
        t = program(write.format('s.v4i32', 'two', '<4 x i32>')+'  %w.0 = add i32 0, 1\n', write.format('v4f32', 'one', '<4 x float>')+'  %r.0 = add i32 0, 1\n')
        self.assertEqual(self.rule(t, 0)[1], {})

    def test_readings_with_16_bits_stay(self):
        t = program()
        for a, b in (('{ <4 x float>, i8 } @air.read_texture_buffer_1d.v4f32(ptr addrspace(1) %', '{ <4 x half>, i8 } @air.read_texture_buffer_1d.v4f16(ptr addrspace(1) %'),
                     ('extractvalue { <4 x float>, i8 }', 'extractvalue { <4 x half>, i8 }'), ('extractelement <4 x float> %r.v, i64 1', 'extractelement <4 x half> %r.v, i64 1'), ('%r.0 = bitcast float %r.0f to i32', '%r.0h = bitcast half %r.0f to i16\n  %r.0 = zext i16 %r.0h to i32'),
                     ('{ <4 x i32>, i8 } @air.read_texture_buffer_1d.s.v4i32(ptr addrspace(1) %', '{ <4 x i16>, i8 } @air.read_texture_buffer_1d.s.v4i16(ptr addrspace(1) %'),
                     ('extractvalue { <4 x i32>, i8 }', 'extractvalue { <4 x i16>, i8 }'), ('%w.0 = extractelement <4 x i32> %w.v, i64 1', '%w.0h = extractelement <4 x i16> %w.v, i64 1\n  %w.0 = zext i16 %w.0h to i32')):
            self.assertIn(a, t)
            t = t.replace(a, b)
        self.assertEqual(self.rule(t, 0)[1], {})

    def test_more_ways_into_the_place_behind(self):
        """The branch goes, the block behind it stays: another way leads there too."""
        t = program(before='  %skip = icmp eq i32 %k, 1\n  br i1 %skip, label %meet, label %asked\nasked:\n', change=[('[ %w.0, %whole ]', '[ %w.0, %whole ], [ 9, %entry ]')])
        new, z = self.rule(t, 1)
        self.assertEqual((z['verschmolzen'], left(new)), (0, (1, 0, 1)))
        t = t.replace('  store i32 %x0, ptr %o, align 4\n', '  %y0 = phi i32 [ 3, %real ], [ 3, %whole ], [ 4, %entry ]\n  store i32 %x0, ptr %o, align 4\n  store i32 %y0, ptr %o, align 4\n')
        self.rule(t, 1)
        self.rule(t.replace('[ 3, %real ]', '[ 5, %real ]'), 0, 'andere Komponente')                 # the program shows which way it went

    def test_one_behind_the_other_and_in_a_loop(self):
        t = ReadChance(0, wild=0, only=6).text
        new, z = self.rule(t, 6)
        self.assertEqual(left(new)[1], 0)

    def test_it_is_the_first_step_for_every_kind(self):
        """Only the rule for the length checks of M3 and M4 stands before it. On every other chip that one is not in the recipe."""
        for kind, recipe in verbessern.REZEPTE['full'].items():
            self.assertEqual(recipe.split(',')[:2], ['grenze', 'raute'], kind)
            self.assertEqual(kette.rezept_fuer(recipe, BEWEISE).split(',')[0], 'raute', kind)

    def test_programs_made_up_by_chance(self):
        z = collections.Counter()
        for seed in range(80):
            with self.subTest(seed=seed):
                bad, c = by_chance(seed)
                self.assertIsNone(bad)
                z.update(c)
        self.assertGreater(z['weg'], 100)
        for why in ('andere Stelle', 'andere Komponente', 'mehr als Lesen'):
            self.assertGreater(z['nein: '+why], 10)

    def test_a_rule_made_wrong_is_noticed(self):
        for name, wrong in WRONG.items():
            with self.subTest(name):
                self.assertTrue(any(by_chance(seed, wrong)[0] for seed in range(40)), name)


class ReadChance(Chance):
    """A program made up by chance with many readings in two ways. wild: how often a detail of one way is different"""

    def __init__(s, seed, wild=.35, only=0):
        super().__init__(seed)
        s.wild, z = wild, ['%l', '%k']
        if only:
            for _ in range(only//2):
                s.read(z)
            s.loop_with(z, only-only//2)
        else:
            s.some(z, s.r.randint(4, 9))
        s.text = '''target triple = "air64-apple-macosx15.0.0"
define void @main(i32 %l, i32 %k, ptr addrspace(2) %t, ptr addrspace(1) %b, ptr addrspace(1) %out) {
entry:
  %o = alloca i32, align 4
'''+handle('one', 8)+handle('two', 8)+handle('other', 10)+'\n'.join(s.t)+'\n'+''.join('  store i32 %s, ptr %%o, align 4\n' % v for v in z[2:])+'  ret void\n}\n'+CALLS

    def loop_with(s, z, n):
        body, s.one = s.one, lambda own: s.read(own)
        s.r.randint, real_one = lambda a, b: n, s.r.randint
        s.loop(z)
        s.one, s.r.randint = body, real_one

    def read(s, z):
        s.b += 1
        b, r, place, parts = s.b, s.r, s.r.choice(z), [s.r.randrange(4) for _ in range(s.r.randint(1, 3))]
        two, other = parts[:], (r.randrange(1, 6) if r.random() < s.wild else 0)
        if other == 5:
            s.t += read_write_read(str(b), place).splitlines()
            place = '%%p%d.0' % b
        there, buffer, extra = place.replace('p', 'q'), 'two', ''
        if other == 1:
            there = r.choice(z)
        elif other == 2:
            two[r.randrange(len(two))] = r.randrange(4)
        elif other == 3:
            buffer = 'other'
        elif other == 4:
            extra = r.choice(('  store i32 1, ptr %o, align 4\n', '  %w{}.y = load i32, ptr addrspace(1) %b, align 4\n'.format(b)))
        c = s.say(r.choice(('icmp sgt i32 %s, -1', 'icmp eq i32 %s, 0', 'icmp ugt i32 %s, 5')) % r.choice(z))
        a, e = ('real', 'whole') if r.random() < .5 else ('whole', 'real')
        s.say('br i1 %s, label %%%s%d, label %%%s%d' % (c, a, b, e, b), new=False)
        ways = {'real': reading('r%d' % b, 'real', 'one', place, parts, r.random() < .5), 'whole': extra+reading('w%d' % b, r.choice(('whole', 'sign')), buffer, there, two)}
        for w in (a, e):
            s.go('%s%d' % (w, b))
            s.t += (ways[w]+'  br label %%meet%d' % b).splitlines()
        s.go('meet%d' % b)
        for i in range(len(parts)):
            z.append(s.say('phi i32 [ %%w%d.%d, %%whole%d ], [ %%r%d.%d, %%real%d ]' % (b, i, b, b, i, b)))

    def one(s, z):
        w = s.r.random()
        if w < .5:
            s.read(z)
        elif w < .6:
            s.fetch(z, '%b', 1)
        elif w < .75 or s.deep > 1:
            s.calculate(z)
        elif w < .9:
            s.branch(z)
        else:
            s.loop(z)


def by_chance(seed, wrong=None):
    """(None or the first difference, what the rule counted)"""
    t = ReadChance(seed).text
    with (wrong or unittest.mock.MagicMock)():
        new, z = steps(t, 'raute', 'Compute')
    return compare(bitcode(t), new, seed, 6), z


real_shape, real_find, real_start = irraute.Formen.bilde, irraute.finde, irraute.Formen.__init__


def blind_for(what):
    """The rule takes two readings for the same although one detail is different."""
    def shape(s, v, n):
        q = real_shape(s, v, n)
        if q[0] == 'lies':
            return ('lies',)+tuple(0 if i == what else x for i, x in enumerate(q[1:]))
        return ('gleich', q[1]) if q[0] == EXE and what == 'part' else q
    return lambda: unittest.mock.patch.object(irraute.Formen, 'bilde', shape)


def takes_all(m, count):
    """The rule does not look at what else stands in a way."""
    with unittest.mock.patch.object(irraute.nd, 'rein', lambda m, e: True):
        return real_find(m, count)


def other_way(m, count):
    """The values behind the branch come from the wrong part."""
    places, B, before = real_find(m, count)
    for _, g, _, j in places:
        P = [e for e in B[j] if e.code == PHI]
        for e in P[1:]:
            i = next(i for i, t in enumerate(e.teile) if t == ('x', g) and i)
            k = next(i for i, t in enumerate(P[0].teile) if t == ('x', g) and i)
            e.teile[i-1] = P[0].teile[k-1]
    return places, B, before


class Everywhere(dict):
    """Every reading stands in the ways of the same branch"""

    def __init__(s, _):
        pass

    def __contains__(s, _):
        return True

    def __missing__(s, _):
        return 0


def shapes_of_older_readings(s, m, ways):
    real_start(s, m, Everywhere(ways))


WRONG = {
    'another buffer': blind_for(0),
    'another place': blind_for(1),
    'another part': blind_for('part'),
    'more than reading': lambda: unittest.mock.patch.object(irraute, 'finde', takes_all),
    'the first part for all': lambda: unittest.mock.patch.object(irraute, 'finde', other_way),
    'an older reading': lambda: unittest.mock.patch.object(irraute.Formen, '__init__', shapes_of_older_readings),
}

# ---- Apple's compiler: is it really the same instruction?
METAL = '''#include <metal_stdlib>
using namespace metal;
struct E { ulong a; texture_buffer<TYPE> t; ulong b; };
kernel void parts(device uint4 *o [[buffer(0)]], texture_buffer<TYPE> t [[texture(0)]], uint i [[thread_position_in_grid]]) { o[i] = as_type<uint4>(t.read(i)); }
kernel void fourth(device uint4 *o [[buffer(0)]], texture_buffer<TYPE> t [[texture(0)]], uint i [[thread_position_in_grid]]) { o[i].x = as_type<uint4>(t.read(i)).w; }
kernel void beside(device uint4 *o [[buffer(0)]], texture_buffer<TYPE> t [[texture(0)]], uint i [[thread_position_in_grid]]) { o[i] = as_type<uint4>(t.read(0xffffffffu)); }
kernel void table(device uint4 *o [[buffer(0)]], constant E *h [[buffer(1)]], constant uint &k [[buffer(2)]], uint i [[thread_position_in_grid]]) {
    uint4 s = 0; for (uint j = 0; j < k; ++j) s = (s*31) ^ as_type<uint4>(h[j].t.read(i+j)); o[i] = s; }
kernel void both(device uint4 *o [[buffer(0)]], texture_buffer<TYPE, access::read_write> t [[texture(0)]], uint i [[thread_position_in_grid]]) { o[i] = as_type<uint4>(t.read(i)); }
kernel void writes(device uint4 *o [[buffer(0)]], texture_buffer<TYPE, access::read_write> t [[texture(0)]], uint i [[thread_position_in_grid]]) { t.write(as_type<vec<TYPE, 4>>(o[i]), i); }
'''
CHIPS = ('applegpu_g13s', 'applegpu_g14s', 'applegpu_g15s', 'applegpu_g16s', 'applegpu_g17s')                                       # M1 to M5


def tool(name):
    r = sp.run(['/usr/bin/xcrun', '-f', name], capture_output=True, text=True)
    return r.stdout.strip() if not r.returncode else None


def machine_code(path):
    """Every __text of the programs in a file from metal-tt"""
    b, i, out = path.read_bytes(), 0, []
    word = lambda at, n=4: int.from_bytes(b[at:at+n], 'little')
    while (i := b.find(b'\xcf\xfa\xed\xfe', i)) >= 0:
        at = i+32
        for _ in range(word(i+16)):
            if word(at) == 0x19:
                for q in range(at+72, at+72+80*word(at+64), 80):
                    if b[q:q+16].rstrip(b'\0') == b'__text' and word(q+40, 8):
                        out.append(b[i+word(q+48):i+word(q+48)+word(q+40, 8)])
            at += word(at+4)
        i += 4
    return b'|'.join(out)


@unittest.skipUnless(tool('metal-tt') and tool('metal'), 'Apple\'s Metal toolchain is not installed')
class SameInstruction(unittest.TestCase):
    def test_whole_numbers_and_numbers_with_a_point_are_read_by_the_same_instruction(self):
        metal, tt = tool('metal'), tool('metal-tt')
        with tempfile.TemporaryDirectory() as d:
            d, code = Path(d), {}
            for t in ('float', 'int', 'uint'):
                (d/(t+'.metal')).write_text(METAL.replace('TYPE', t))
                sp.run([metal, '-std=metal3.1', '-target', 'air64-apple-macos15.0', '-O2', str(d/(t+'.metal')), '-o', str(d/(t+'.metallib'))], check=True, capture_output=True)
                for f in ('parts', 'fourth', 'beside', 'table', 'both', 'writes'):
                    (d/'p.mtlp-json').write_text(json.dumps({'libraries': {'paths': [{'label': 'l', 'path': str(d/(t+'.metallib'))}]}, 'pipelines': {'compute_pipelines': [{'compute_function': 'alias:l#'+f}]}}))
                    for chip in CHIPS:
                        sp.run([tt, '-arch', chip, '-platform_version', 'macos', '26.0', '26.0', str(d/(t+'.metallib')), str(d/'p.mtlp-json'), '-o', str(d/'out')], check=True, capture_output=True)
                        code[t, f, chip] = machine_code(d/'out')
            for chip in CHIPS:
                for f in ('parts', 'fourth', 'beside', 'table', 'both'):
                    self.assertTrue(code['int', f, chip])
                    self.assertEqual(code['float', f, chip], code['int', f, chip], (chip, f))
                    self.assertEqual(code['uint', f, chip], code['int', f, chip], (chip, f))
                self.assertNotEqual(code['float', 'writes', chip], code['int', 'writes', chip])     # writing is not: places that write stay as they are
                self.assertNotEqual(code['int', 'parts', chip], code['int', 'fourth', chip])


if __name__ == '__main__':
    if '--chance' in sys.argv:                                     # many more of them, by hand
        n, start = [int(x) for x in sys.argv[2:4]+['0'][:4-len(sys.argv)]]
        found, z = [], collections.Counter()
        for seed in range(start, start+n):
            bad, c = by_chance(seed)
            z.update({k: v for k, v in c.items() if v})
            found += [(seed, bad)] if bad else []
        print('%d programs, %s, %d differ: %s' % (n, dict(z), len(found), found[:2]))
        sys.exit(bool(found))
    unittest.main()
