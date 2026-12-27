#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Tests for the four rules for programs that draw (optimierer/irhalb.py, irspur.py, irnetz.py, irfest.py). All programs are written by hand for
these tests or made up by chance.

  /usr/bin/python3 -I -B tools/shader-werkstatt/pruefen/test_zeichnen.py [--chance NUMBER [FIRST]]

Every rule has a program it must change and programs it must leave alone. Then the old and the new program get the same numbers for all threads
that run together, and everything the threads show has to be equal. A rule made wrong on purpose has to be noticed."""
import collections
import random
import re
import struct
import sys
import unittest
import unittest.mock
from fractions import Fraction
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(HERE.parent), str(HERE.parent/'optimierer'), str(HERE)]
import irexakt3                                                    # noqa: E402
import irfest                                                      # noqa: E402
import irhalb                                                      # noqa: E402
import irnetz                                                      # noqa: E402
import irspur                                                      # noqa: E402
import irsprung                                                    # noqa: E402
import irzahl                                                      # noqa: E402
import kette                                                       # noqa: E402
import verbessern                                                  # noqa: E402
from irlocker import BIN, BR, CALL, CAST, CMP, GEP, LOAD, PHI, RET, SEL, STORE, SWI                   # noqa: E402
from irneed import UNR                                             # noqa: E402
from test_adresse import ASK, STEP, bitcode, llvm, signed          # noqa: E402

HEAD = 'target triple = "air64-apple-macosx15.0.0"\n'
CALLS = '''declare void @air.set_primitive_count_mesh(ptr addrspace(7), i32)
declare void @air.set_index_mesh(ptr addrspace(7), i32, i8)
declare i1 @air.simd_is_helper_thread()
declare i32 @air.simd_ballot.i32(i1)
declare i32 @air.simd_shuffle.u.i32(i32, i16)
declare i32 @air.simd_or.u.i32(i32)
declare i32 @air.ctz.i32(i32, i1)
declare float @air.fast_fabs.f32(float)
declare i32 @llvm.umin.i32(i32, i32)
'''
HERE_BUFFER = 1 << 40                                              # every buffer has addresses of its own; the highest byte of a pointer is 0
KINDS = {3: 32, 10: 16, 8: 64}


def module(text, kind='Fragment'):
    bc = text if isinstance(text, bytes) else bitcode(text)
    m = irexakt3.Modul(bc)
    # Apple's converter writes pointers with the type of what they point at, today's LLVM without. The rules know the first form.
    word = next(i for i, t in enumerate(m.typen) if t[0] == 7 and t[1] == [32])
    m.typen[:] = [(8, [word, *t[1]]) if t[0] == 25 else t for t in m.typen]
    m.art, m.bc, m.rollen = kind, bc, lambda: irzahl.rollen(bc)[0]
    return m


def steps(text, recipe, kind='Mesh'):
    """The program after some steps of the chain: (bitcode, what they counted). LLVM has to accept it."""
    m, z = module(text, kind), collections.Counter()
    for s in recipe.split(','):
        n, _, w = s.partition('=')
        z.update({k: v for k, v in kette.SCHRITTE[n](m, w, []).items() if isinstance(v, int)})
    new = irsprung.schreibe3(m, m.bc)
    llvm('llvm-as', llvm('llvm-dis', new))
    return new, z


# ---- a small calculator for threads that run together
def real(x, bits):
    return struct.unpack('<e' if bits == 16 else '<f', x.to_bytes(bits//8, 'little'))[0]


def raw(x, bits):
    try:
        return int.from_bytes(struct.pack('<e' if bits == 16 else '<f', x), 'little')
    except OverflowError:                                          # rounds to infinity
        return (0x7c00 if bits == 16 else 0x7f800000) | (x < 0) << (bits-1)


class Run:
    """All threads of one group. Those that stand at the same place go on together; where ways meet again, the first ones wait for the others: the
    programs here write down their blocks in an order in which it is enough to always run the first block somebody stands at.
    shows[t] = everything thread t does that can be seen, reads[t] = [(which instruction, kind of memory, address)]"""

    def __init__(s, bc, threads, memory, helpers=(), most=3000):
        m = s.m = module(bc)
        s.memory, s.helpers, n = memory, helpers, len(threads)
        s.shows, s.reads = [[] for _ in threads], [[] for _ in threads]
        args = [i for i, t in enumerate(m.wt) if t[0] == 'arg']
        s.value = [dict(zip(args, t)) for t in threads]
        blocks, at = [[]], {t: (0, None) for t in range(n)}
        for e in m.ein:
            blocks[-1].append(e)
            if e.code in (BR, SWI, RET, UNR):
                blocks.append([])
        while at:
            most -= 1
            if not most:
                raise RuntimeError('a loop without an end')
            now = min(b for b, _ in at.values())
            group = [t for t, (b, _) in at.items() if b == now]
            for t in group:
                s.value[t].update({e.wert: next(s.get(t, e.teile[i][1]) for i in range(1, len(e.teile)-1, 2) if e.teile[i][0] == 's' and e.teile[i+1][1] == at[t][1])
                                   for e in blocks[now] if e.code == PHI})
            for e in blocks[now]:
                if e.code == PHI:
                    continue
                if e.code == RET:
                    for t in group:
                        del at[t]
                elif e.code == BR:
                    x = [q[1] for q in e.teile if q[0] == 'x']
                    for t in group:
                        at[t] = x[0] if len(x) == 1 or s.get(t, e.werte()[0]) & 1 else x[1], now
                else:
                    r = s.call(e, group) if e.code == CALL else {t: s.one(e, t) for t in group}
                    for t in group:
                        s.value[t][e.wert] = r[t]

    def width(s, v):
        t = s.m.typen[s.m.wt[v][1]] if s.m.wt[v][1] >= 0 else (8, 0)
        return t[1][0] if t[0] == 7 else KINDS[t[0]]

    def is_real(s, v):
        return s.m.wt[v][1] >= 0 and s.m.typen[s.m.wt[v][1]][0] in (3, 10)

    def get(s, t, v):
        return s.m.konst[v][1] & (1 << s.width(v))-1 if v in s.m.konst else s.value[t][v]

    def one(s, e, t):
        q, x = e.teile, [s.get(t, v) for v in e.werte()]
        if e.code == 19:                                           # a variable of the thread's own
            return (900+e.wert)*HERE_BUFFER
        n = s.width(e.wert) if e.wert is not None else 0
        if e.code == BIN and s.is_real(e.wert):
            a, b = real(x[0], n), real(x[1], n)
            return raw({0: a+b, 1: a-b, 2: a*b}[q[2][1]], n)
        if e.code == BIN:
            return STEP[q[2][1]](*x, n) & (1 << n)-1
        if e.code == CAST:
            o, w = q[2][1], s.width(q[0][1])
            return raw(real(x[0], w), n) if o in (7, 8) else (signed(x[0], w) if o == 2 else x[0]) & (1 << n)-1
        if e.code == CMP and s.is_real(q[0][1]):
            a, b = (real(v, s.width(q[0][1])) for v in x)
            return int({1: a == b, 2: a > b, 3: a >= b, 4: a < b, 5: a <= b}[q[2][1]])
        if e.code == CMP:
            w = s.width(q[0][1])
            return int(ASK[q[2][1]](*((signed(v, w) for v in x) if q[2][1] >= 38 else x)))
        if e.code == SEL:
            return s.get(t, q[0][1]) if s.get(t, q[2][1]) & 1 else s.get(t, q[1][1])
        if e.code == GEP:
            y = s.m.typen[q[1][1]]
            return x[0]+signed(x[1], s.width(q[3][1]))*((y[1][0] if y[0] == 7 else KINDS[y[0]])//8)
        if e.code == LOAD:
            s.reads[t].append((e.wert, irexakt3.raum(s.m, q[0][1]), x[0]))
            return s.memory(x[0], n)
        if e.code == STORE:
            s.shows[t].append(('store', *x))
            return None
        raise NotImplementedError(e.code)

    def call(s, e, group):
        name, a = s.m.ruf(e), {t: [s.get(t, v) for v in s.m.args(e)] for t in group}
        if name.startswith('air.set_'):
            for t in group:
                s.shows[t].append((name[8:-5], *a[t][1:]))
            return dict.fromkeys(group)
        if name == 'air.simd_is_helper_thread':
            return {t: int(t in s.helpers) for t in group}
        if name.startswith('air.simd_ballot'):
            return dict.fromkeys(group, sum(1 << t for t in group if a[t][0]))
        if name.startswith('air.simd_shuffle'):                    # nobody may rely on what a thread sends that does not stand here
            return {t: a[a[t][1]][0] if a[t][1] in a else 0xdeadbeef ^ t for t in group}
        if name.startswith('air.simd_or'):
            r = 0
            for t in group:
                r |= a[t][0]
            return dict.fromkeys(group, r)
        f = {'air.ctz.i32': lambda x, z: (x & -x).bit_length()-1 if x else 32, 'llvm.umin.i32': min, 'air.fast_fabs.f32': lambda x: x & 0x7fffffff}[name]
        return {t: f(*a[t]) for t in group}


def fetch(name, index, space=2):
    """A number from constant memory (%t) or from a buffer (%b)"""
    wide = '' if index.startswith('i64') else '  %%%s.w = zext i32 %s to i64\n' % (name, index)
    return wide+'  %{0}.p = getelementptr inbounds i32, ptr addrspace({1}) %{2}, {3}\n  %{0} = load i32, ptr addrspace({1}) %{0}.p, align 4\n'.format(
        name, space, ' bt'[space], 'i64 %%%s.w' % name if wide else index)


def memory(seed, numbers=None):
    """Numbers at every address, always the same ones for the same address. A pointer in a table leads to a buffer of its own."""
    def read(a, n):
        r = random.Random(seed*1000003+a)
        return (a >> 3 & 255 | 256)*HERE_BUFFER if n == 64 else numbers(a, r) if numbers else r.getrandbits(n)
    return read


# ---- halb: a number with 32 bits is cut to 16
def cut(text, x):
    """x cut towards zero with whole numbers, the way our translator does it"""
    return text+'''  %v = bitcast float {0} to i32
  %up = lshr i32 %v, 16
  %sign = and i32 %up, 32768
  %a = and i32 %v, 2147483647
  %big = lshr i32 %a, 13
  %b1 = add i32 %big, -114688
  %over = icmp ugt i32 %a, 1199562751
  %b2 = select i1 %over, i32 31743, i32 %b1
  %inf = icmp eq i32 %a, 2139095040
  %b3 = select i1 %inf, i32 31744, i32 %b2
  %e = lshr i32 %a, 23
  %k = sub nsw i32 126, %e
  %k1 = call i32 @llvm.umin.i32(i32 %k, i32 31)
  %m = and i32 %v, 8388607
  %m1 = or i32 %m, 8388608
  %none = icmp ult i32 %a, 8388608
  %m2 = select i1 %none, i32 0, i32 %m1
  %small = lshr i32 %m2, %k1
  %tiny = icmp ult i32 %a, 947912704
  %b4 = select i1 %tiny, i32 %small, i32 %b3
  %no = icmp ugt i32 %a, 2139095040
  %p = and i32 %big, 511
  %p1 = or i32 %p, 32256
  %b5 = select i1 %no, i32 %p1, i32 %b4
  %h = or i32 %b5, %sign
'''.format(x)


def cutting(calculated=True, back=True, **other):
    """A program that cuts a number, read or calculated, and shows it. back: it has the types for numbers with 16 bits, as every program that reads them."""
    s = '  %half = bitcast i16 %lost to half\n  %wide = fpext half %half to float\n' if back else ''
    t = HEAD+'define void @main(float %x, ptr addrspace(2) %t, i16 %lost, ptr %o) {\n'+fetch('u', 'i64 1')+'  store i32 %u, ptr %o, align 4\n'
    t += '  %y = call float @air.fast_fabs.f32(float %x)\n  %z = fmul float %x, 1.500000e+00\n' if calculated else ''
    t = cut(t, '%z' if calculated else '%x')
    for a, b in other.get('change', ()):
        assert t.count(a) == 1, a
        t = t.replace(a, b)
    return t+'  store i32 %h, ptr %o, align 4\n'+s+('  store float %y, ptr %o, align 4\n' if calculated else '')+('  store float %wide, ptr %o, align 4\n' if back else '')+'  ret void\n}\n'+CALLS


class Halves(unittest.TestCase):
    NUMBERS = [s | n+d for s in (0, 1 << 31) for n in (1, 0x33000000, 0x33800000, 0x38000000, 0x38800000, 0x3f800000, 0x477fe000, 0x477ff000, 0x47800000, 0x7f800000) for d in (-1, 0, 1)]
    NUMBERS += [random.Random(3).getrandbits(1) << 31 | e << 23 | random.Random(e).getrandbits(23) for e in range(1, 255)]

    def test_what_cutting_means(self):
        """Against another way to say it: the greatest number with 16 bits that is not further from zero. Exact, with fractions."""
        everything = [Fraction(real(h, 16)) for h in range(0x7c00)]
        for x in self.NUMBERS:
            a, h = x & 0x7fffffff, irhalb.abschneiden(x)
            if a > 0x7f800000:
                self.assertIsNone(h)
                continue
            self.assertEqual(h >> 15, x >> 31)
            if a == 0x7f800000:
                self.assertEqual(h & 0x7fff, 0x7c00)
            elif a >= 0x00800000:                                  # the chip reads smaller ones as zero
                v, low, high = Fraction(real(a, 32)), 0, 0x7bff
                while low < high:
                    mid = (low+high+1)//2
                    low, high = (mid, high) if everything[mid] <= v else (low, mid-1)
                self.assertEqual(h & 0x7fff, low, hex(x))

    def test_the_chips_conversion_and_one_step_back(self):
        for calculated in (True, False):
            t = cutting(calculated)
            new, z = steps(t, 'halb', 'Fragment')
            self.assertEqual((z['umgebaut'], b' fptrunc ' in llvm('llvm-dis', new)), (1, True))
            self.assertLess(len(module(new).ein), len(module(t).ein)-6)
            for x in self.NUMBERS:
                (_, a, *more), (_, b, *also) = ([v for _, _, v in Run(p, [(x, HERE_BUFFER, 0x3555, 0)], memory(1)).shows[0]] for p in (bitcode(t), new))
                self.assertEqual(more, also)
                right = irhalb.abschneiden(raw(real(x, 32)*1.5, 32) if calculated else x)
                if right is None:                                  # no number: it only counts that it stays none
                    self.assertTrue(all(h >> 10 & 31 == 31 and h & 1023 for h in (a, b)), (hex(x), a, b))
                else:
                    self.assertEqual((a, b), (right, right), hex(x))

    def test_almost_the_same_is_something_else(self):
        for change in (('i32 126, %e', 'i32 125, %e'), ('ugt i32 %a, 1199562751', 'ugt i32 %a, 1199570944'), ('i32 31743', 'i32 31744'),
                       ('or i32 %b5, %sign', 'or i32 %b4, %sign'), ('i32 %v, 16', 'i32 %v, 15'), ('or i32 %p, 32256', 'or i32 %p, 31744'), ('and i32 %v, 8388607', 'and i32 %v, 4194303')):
            t = cutting(change=[change])
            m = module(t)
            self.assertEqual(irhalb.halb(m)['umgebaut'], 0, change)

    def test_without_what_it_needs_everything_stays(self):
        self.assertEqual(irhalb.halb(module(cutting(back=False)))['umgebaut'], 0)          # nothing in the program has 16 bits
        self.assertEqual(kette.rezept_fuer(verbessern.REZEPTE['full']['Fragment'], ('zeros', 'short', 'reciprocal')).split(',')[-1][:5], 'knapp')
        self.assertEqual(kette.rezept_fuer(verbessern.REZEPTE['full']['Fragment'], ('halves',)).split(',')[-1], 'halb')


# ---- spur: "the number of the first thread"
def first(name, x):
    """What our translator makes of the console's instruction for it. Pixels that only help with the edges keep their own number."""
    return '''  %{0}.h = call i1 @air.simd_is_helper_thread()
  %{0}.n = xor i1 %{0}.h, true
  %{0}.b = call i32 @air.simd_ballot.i32(i1 %{0}.n)
  %{0}.c = call i32 @air.ctz.i32(i32 %{0}.b, i1 false)
  %{0}.i = trunc i32 %{0}.c to i16
  %{0}.s = call i32 @air.simd_shuffle.u.i32(i32 {1}, i16 %{0}.i)
  %{0}.g = call i1 @air.simd_is_helper_thread()
  %{0} = select i1 %{0}.g, i32 {1}, i32 %{0}.s
'''.format(name, x)


def pixel(body):
    return HEAD+'define void @main(i32 %l, i32 %k, ptr addrspace(2) %t, ptr addrspace(1) %b) {\nentry:\n  %o = alloca i32, align 4\n'+body+'  ret void\n}\n'+CALLS


def show(*values):
    return ''.join('  store i32 %s, ptr %%o, align 4\n' % v for v in values)


def waves(old, new, seed, runs=12, count=8):
    """None or the first input with which the threads of a group show something else"""
    r = random.Random(seed)
    for _ in range(runs):
        k, same = r.getrandbits(30), r.random() < .3
        threads = [(r.randrange(8) if not same else 5, r.randrange(4), HERE_BUFFER, 2*HERE_BUFFER) for _ in range(count)]
        helpers = set(r.sample(range(count), r.randrange(count)))
        a, b = (Run(p, threads, memory(k, lambda a, r: r.randrange(9)), helpers).shows for p in (old, new))
        if a != b:
            return threads, helpers, a, b


class FirstThread(unittest.TestCase):
    def rule(self, body, changed, stays=0):
        t = pixel(body)
        new, z = steps(t, 'spur', 'Fragment')
        self.assertEqual((z['weg'], z['tausch']-z['weg']), (changed, stays), t)
        self.assertEqual(waves(bitcode(t), new, 1), None, t)
        if not stays:
            self.assertNotIn(b'simd', b''.join(x for x in llvm('llvm-dis', new).splitlines() if b'call' in x), t)
        return new

    def test_a_number_from_constant_memory_is_the_same_everywhere(self):
        self.rule(fetch('x', 'i64 3')+first('r', '%x')+show('%r'), 1)
        self.rule(fetch('x', 'i64 3')+fetch('y', '%x')+'  %z = mul i32 %y, %x\n'+first('r', '%z')+show('%r'), 1)

    def test_a_buffer_only_if_the_program_does_not_write(self):
        self.rule(fetch('x', 'i64 3', 1)+first('r', '%x')+show('%r'), 1)
        self.rule(fetch('x', 'i64 3', 1)+first('r', '%x')+show('%r')+'  store i32 %l, ptr addrspace(1) %b, align 4\n', 0, 1)

    def test_a_number_of_the_thread_stays(self):
        self.rule(first('r', '%l')+show('%r'), 0, 1)
        self.rule(fetch('x', '%l')+first('r', '%x')+show('%r'), 0, 1)
        self.rule('  %z = add i32 %l, 3\n'+first('r', '%z')+show('%r'), 0, 1)

    def test_the_first_ones_number_is_the_same_everywhere(self):
        """The first question stays, the second one about its answer goes."""
        self.rule(first('r', '%l')+'  %z = add i32 %r, 3\n'+first('q', '%z')+show('%q'), 1, 1)

    def test_only_the_whole_pattern_counts(self):
        t = first('r', '%x')
        for a, b in (('select i1 %r.g, i32 %x, i32 %r.s', 'select i1 %r.g, i32 7, i32 %r.s'), ('xor i1 %r.h, true', 'xor i1 %r.h, false'), ('i32 %r.b, i1 false', 'i32 6, i1 false')):
            self.assertEqual(t.count(a), 1)
            self.rule(fetch('x', 'i64 3')+t.replace(a, b)+show('%r'), 0, 1)

    def test_where_ways_meet(self):
        """x = c ? 1 : 2 with a real branch. It is the same number for all only if all came the same way."""
        ways = '  %c = icmp ult i32 {0}, 4\n  br i1 %c, label %yes, label %no\nyes:\n  br label %meet\nno:\n  br label %meet\nmeet:\n  %x = phi i32 [ {1}, %yes ], [ 2, %no ]\n'
        rest = first('r', '%x')+show('%r')
        self.rule(ways.format('%l', 1)+rest, 0, 1)
        self.rule(ways.format('%l', 2)+rest, 1)                    # both ways bring the same
        self.rule(fetch('u', 'i64 3')+ways.format('%u', 1)+rest, 1)
        inside = ways.format('%l', 1).replace('no:\n', 'no:\n'+fetch('u', 'i64 5')+first('r', '%u')+show('%r'))
        self.rule(inside, 1)                                       # beside the meeting point nobody has another number

    def test_a_loop_that_threads_leave_at_different_times(self):
        """for (i = 0; ; i++) if (i >= limit) break;  In the loop i is the same for all that still run, behind it is not."""
        loop = '  br label %go\ngo:\n  %i = phi i32 [ 0, %entry ], [ %j, %go ]\n{1}  %j = add i32 %i, 1\n  %c = icmp ult i32 %j, {0}\n  br i1 %c, label %go, label %end\nend:\n{2}'
        inside, behind = first('r', '%i')+show('%r'), first('q', '%j')+show('%q')
        self.rule(loop.format('%l', inside, ''), 1)
        self.rule(loop.format('%l', '', behind), 0, 1)
        self.rule(fetch('u', 'i64 3')+loop.format('%u', inside, behind), 2)

    def test_a_number_that_a_phi_carries_out_of_a_loop(self):
        """Optimizers like to write a phi behind a loop for every number that leaves it. There is only one way in, and still every thread brings its own."""
        loop = '  br label %go\ngo:\n  %i = phi i32 [ 0, %entry ], [ %j, %more ]\n  %j = add i32 %i, 1\n  %c = icmp ult i32 %j, {0}\n  br i1 %c, label %more, label %end\n' \
               'more:\n  %d = icmp ult i32 %j, {1}\n  br i1 %d, label %go, label %end\nend:\n  %x = phi i32 [ {2}, %go ], [ {2}, %more ]\n'+first('r', '%x')+show('%r')
        single = '  br label %go\ngo:\n  %i = phi i32 [ 0, %entry ], [ %j, %go ]\n  %j = add i32 %i, 1\n  %c = icmp ult i32 %j, {0}\n  br i1 %c, label %go, label %end\nend:\n' \
                 '  %x = phi i32 [ {1}, %go ]\n  %y = mul i32 %x, 3\n'+first('r', '%y')+show('%r')
        for t, ways in ((loop, ('%l', '%k')), (single, ('%l',))):
            self.rule(fetch('u', 'i64 3')+fetch('w', 'i64 5')+t.format(*ways, '%j'), 0, 1)
            self.rule(fetch('u', 'i64 3')+fetch('w', 'i64 5')+t.format(*ways, '%u'), 1)                    # this one was there before the loop
            self.rule(fetch('u', 'i64 3')+fetch('w', 'i64 5')+t.format(*('%u', '%w')[:len(ways)], '%j'), 1)          # all leave it together

    def test_programs_made_up_by_chance(self):
        changed = kept = 0
        for seed in range(40):
            with self.subTest(seed=seed):
                bad, a, b = waves_by_chance(seed)
                self.assertIsNone(bad)
                changed, kept = changed+a, kept+b
        self.assertGreater(min(changed, kept), 15)

    def test_a_rule_that_takes_everything_for_equal_is_noticed(self):
        self.assertTrue(any(waves_by_chance(seed, blind=True)[0] for seed in range(20)))


class Chance:
    """What the programs made up by chance have in common: numbers, choices, branches and loops. z = the numbers that can be used at a place."""

    def __init__(s, seed):
        s.r, s.n, s.t, s.b, s.deep, s.block = random.Random(seed), 0, [], 0, 0, 'entry'

    def say(s, x, new=True):
        s.n += new
        s.t.append('  %%v%d = ' % s.n+x if new else '  '+x)
        return '%%v%d' % s.n

    def go(s, name):
        s.t.append(name+':')
        s.block = name

    def some(s, z, n):
        for _ in range(n):
            s.one(z)

    def fetch(s, z, base, space, most=15):
        i = s.say('zext i32 %s to i64' % s.say('and i32 %s, %d' % (s.r.choice(z), most)))
        z.append(s.say('load i32, ptr addrspace(%d) %s, align 4' % (space, s.say('getelementptr inbounds i32, ptr addrspace(%d) %s, i64 %s' % (space, base, i)))))

    def calculate(s, z):
        z.append(s.say('%s i32 %s, %s' % (s.r.choice(('add', 'xor', 'mul', 'and', 'or')), s.r.choice(z), s.r.choice(z+['1', '3', '8']))))

    def ask(s, z):
        return s.say('icmp %s i32 %s, %s' % (s.r.choice(('ult', 'ugt', 'eq', 'ne', 'uge')), s.r.choice(z), s.r.choice(z+['0', '2', '5'])))

    def branch(s, z):
        s.b += 1
        s.deep += 1
        b, c, ends = s.b, s.ask(z), []
        s.say('br i1 %s, label %%y%d, label %%n%d' % (c, b, b), new=False)
        for side in 'yn':
            s.go('%s%d' % (side, b))
            own = list(z)
            s.some(own, s.r.randint(0, 2))
            ends.append((s.r.choice(own+['4']), s.block))
            s.say('br label %%e%d' % b, new=False)
        s.go('e%d' % b)
        z.append(s.say('phi i32 [ %s, %%%s ], [ %s, %%%s ]' % (*ends[0], *ends[1])))
        s.deep -= 1

    def loop(s, z):
        s.b += 1
        s.deep += 1
        b, before, a, limit = s.b, s.block, s.r.choice(z), s.say('and i32 %s, 3' % s.r.choice(z))
        s.say('br label %%k%d' % b, new=False)
        s.go('k%d' % b)
        i, v, at = s.say('?'), s.say('?'), len(s.t)-2
        own = z+[i, v]
        s.some(own, s.r.randint(1, 3))
        j = s.say('add i32 %s, 1' % i)
        c, on = s.say('icmp ule i32 %s, %s' % (j, limit)), s.r.choice(own)
        s.t[at:at+2] = ['  %s = phi i32 [ 0, %%%s ], [ %s, %%%s ]' % (i, before, j, s.block), '  %s = phi i32 [ %s, %%%s ], [ %s, %%%s ]' % (v, a, before, on, s.block)]
        s.say('br i1 %s, label %%k%d, label %%e%d' % (c, b, b), new=False)
        last = s.block
        s.go('e%d' % b)
        z += [j, s.say('phi i32 [ %s, %%%s ]' % (v, last))]        # one leaves it as it is, one through a phi
        s.deep -= 1


class Waves(Chance):
    def __init__(s, seed):
        super().__init__(seed)
        s.some(['%l', '%k'], s.r.randint(4, 8))
        s.text = pixel('\n'.join(s.t)+'\n')

    def one(s, z):
        w = s.r.random()
        if w < .2:
            s.fetch(z, '%t', 2)
        elif w < .28:
            s.fetch(z, '%b', 1)
        elif w < .34:
            z.append(s.say(s.r.choice(('add i32 0, %d', 'or i32 %d, 0')) % s.r.randrange(9)))
        elif w < .4:
            z.append(s.say('call i32 @air.simd_or.u.i32(i32 %s)' % s.r.choice(z)))
        elif w < .48:
            s.calculate(z)
        elif w < .54:
            z.append(s.say('select i1 %s, i32 %s, i32 %s' % (s.ask(z), s.r.choice(z), s.r.choice(z))))
        elif w < .76 or s.deep > 2:
            s.n += 1
            r = 'v%d' % s.n
            s.t += (first(r, s.r.choice(z[-4:]))+show('%'+r)).splitlines()
            z.append('%'+r)
        elif w < .9:
            s.branch(z)
        else:
            s.loop(z)


def waves_by_chance(seed, blind=False):
    """(None or the first difference, places changed, places kept)"""
    t, real_one = Waves(seed).text, irspur.verschieden

    def nothing_differs(m, *more):
        D, f, s, LA, anders, helfer = real_one(m, *more)
        return set(), f, s, set(), lambda v, b: False, helfer
    with unittest.mock.patch.object(irspur, 'verschieden', nothing_differs if blind else real_one):
        new, z = steps(t, 'spur', 'Fragment')
    return waves(bitcode(t), new, seed), z['weg'], z['tausch']-z['weg']


# ---- netz and fest: programs that make up to 128 triangles, one per thread
NAMES = ('air.mesh', 'air.thread_index_in_threadgroup', 'air.threadgroup_position_in_grid', 'air.indirect_buffer')
CORNERS = '  %p0 = mul i32 %lane, 3\n  %p1 = add i32 %p0, 1\n  %p2 = add i32 %p0, 2\n'
EMPTY = ''.join('  call void @air.set_index_mesh(ptr addrspace(7) %%mesh, i32 %%p%d, i8 0)\n' % i for i in range(3))
COUNT = '  call void @air.set_primitive_count_mesh(ptr addrspace(7) %mesh, i32 128)\n'


def mesh(body):
    meta = ['!%d = !{i32 %d, !"%s", !"air.arg_name", !"a%d"}' % (3+i, i, x, i) for i, x in enumerate(NAMES)]
    return '\n'.join([HEAD+'define void @main(ptr addrspace(7) %mesh, i32 %lane, i32 %group, ptr addrspace(2) %table) {\nentry:\n'+body+'  ret void\n}\n'+CALLS,
                      '!air.mesh = !{!0}', '!0 = !{ptr @main, !1, !2}', '!1 = !{}', '!2 = !{%s}' % ', '.join('!%d' % (3+i) for i in range(len(NAMES))), *meta])+'\n'


def buffer(name, nr):
    """A buffer from the table"""
    return '  %{0}.t = getelementptr inbounds ptr addrspace(1), ptr addrspace(2) %table, i64 {1}\n  %{0}.u = bitcast ptr addrspace(2) %{0}.t to ptr addrspace(2)\n' \
        '  %{0} = load ptr addrspace(1), ptr addrspace(2) %{0}.u, align 8\n'.format(name, nr)


def word(name, base, index):
    return '  %{0}.p = getelementptr inbounds i32, ptr addrspace(1) %{1}, i64 {2}\n  %{0} = load i32, ptr addrspace(1) %{0}.p, align 4\n'.format(name, base, index)


def corners(*values):
    """Three numbers a thread has read or calculated become its triangle."""
    return ''.join('  %q{0}{2} = trunc i32 {1} to i8\n  call void @air.set_index_mesh(ptr addrspace(7) %mesh, i32 %p{0}, i8 %q{0}{2})\n'.format(i, v, v.strip('%-').replace('.', '')) for i, v in enumerate(values))


START = COUNT+CORNERS+EMPTY+buffer('head', 0)+word('n', 'head', 5)+buffer('list', 1)
MINE = '  %at = zext i32 %lane to i64\n'+word('i', 'list', '%at')
ASKED = '  %c = icmp ult i32 %lane, %n\n  br i1 %c, label %draw, label %end\ndraw:\n'
END = '  br label %end\nend:\n'


def triangles(run, threads):
    """(how many the program announces, {thread: its three corners}); None where it says nothing"""
    said = {v[1] for s in run.shows for v in s if v[0] == 'primitive_count'}
    assert len(said) == 1, said
    r = {}
    for (_, lane, *_), s in zip(threads, run.shows):
        d = {v[1]: v[2] for v in s if v[0] == 'index'}
        assert all(p//3 == lane for p in d)
        r[lane] = tuple(d.get(3*lane+j) for j in range(3))
    return said.pop(), r


def picture(old, new, seed, runs=6, groups=(0, 3)):
    """None or the first input with which another triangle is drawn: every one below the new count has to be the old one, every other one empty."""
    r = random.Random(seed)
    for i in range(runs):
        n, k = (0, 1, 128, 127, 40, 64, 200)[i] if i < 7 else r.randrange(300), r.getrandbits(30)
        lanes = sorted({x for x in (0, 1, 31, 32, 63, 64, 127, n-1, n, n+1, r.randrange(128)) if 0 <= x < 128})
        for g in groups[:1+(i % 2)]:
            # the fifth number of the first buffer says how many triangles there are; all others are small
            read = memory(k, lambda a, r: n if a == 256*HERE_BUFFER+20 else r.randrange(1, 9) if a//HERE_BUFFER == 257 else r.randrange(9))
            threads = [(0, x, g, 0) for x in lanes]
            (a, A), (b, B) = (triangles(Run(p, threads, read), threads) for p in (old, new))
            for x in lanes:
                if A[x] != B[x] if x < min(a, b) else any((A if a > b else B)[x]) if x < max(a, b) else False:
                    return n, x, a, A[x], b, B[x]


class Triangles(unittest.TestCase):
    def rule(self, body, gone, stay=0, recipe='zahl=2,netz'):
        t = mesh(body)
        new, z = steps(t, recipe)
        self.assertEqual((z['leer_weg'], z['leer_bleibt']), (gone, stay), t)
        self.assertEqual(picture(bitcode(t), new, 1), None, t)
        return new, z

    def test_the_empty_triangle_goes_where_a_real_one_is_sure(self):
        new, z = self.rule(START+MINE+ASKED+corners('%i', '%n', '%i')+END, 3)
        self.assertEqual(llvm('llvm-dis', new).count(b'call void @air.set_index_mesh'), 3)

    def test_without_the_real_count_nothing_goes(self):
        self.assertEqual(steps(mesh(START+MINE+ASKED+corners('%i', '%n', '%i')+END), 'netz')[1]['leer_weg'], 0)

    def test_a_thread_that_may_not_draw_keeps_its_empty_triangle(self):
        doubt = '  %d = icmp ne i32 %i, 3\n  br i1 %d, label %sure, label %end\nsure:\n'
        self.rule(START+MINE+ASKED+doubt+corners('%i', '%n', '%i')+END, 0, 3)
        never = '  %d = icmp ugt i32 %lane, 127\n  br i1 %d, label %end, label %sure\nsure:\n'
        self.rule(START+MINE+ASKED+never+corners('%i', '%n', '%i')+END, 3)
        again = '  %d = icmp ule i32 %n, %lane\n  br i1 %d, label %end, label %sure\nsure:\n'
        self.rule(START+MINE+ASKED+again+corners('%i', '%n', '%i')+END, 3)
        other = '  %d = icmp ult i32 %lane, %i\n  br i1 %d, label %sure, label %end\nsure:\n'
        self.rule(START+MINE+ASKED+other+corners('%i', '%n', '%i')+END, 0, 3)

    def test_only_corners_that_are_written(self):
        two = corners('%i', '%n')
        self.rule(START+MINE+ASKED+two+END, 2, 1)

    def test_an_empty_triangle_behind_a_real_one_is_meant(self):
        """The program draws and then takes the triangle back."""
        back = '  %d = icmp eq i32 %i, 3\n  br i1 %d, label %away, label %end\naway:\n'+EMPTY
        self.rule(START+MINE+ASKED+corners('%i', '%n', '%i')+back+END, 3, 3)

    def test_two_ways_to_draw(self):
        """if (x) draw this; else draw that;  Nobody looks at both ways together, so the empty one stays."""
        two = '  %d = icmp eq i32 %i, 3\n  br i1 %d, label %one, label %other\none:\n'+corners('%i', '%n', '%i')+'  br label %end\nother:\n'+corners('%n', '%i.x', '%n').replace('%q', '%r')
        self.rule(START+MINE+'  %i.x = add i32 %i, 1\n'+ASKED+two+END, 0, 3)

    def test_the_number_of_the_thread_in_a_long_form(self):
        lane = '  %l1 = and i32 %lane, 31\n  %l2 = lshr i32 %lane, 5\n  %l3 = and i32 %l2, 3\n  %l4 = shl i32 %l3, 5\n  %l5 = or i32 %l4, %l1\n'
        body = START+MINE+lane+ASKED.replace('%lane', '%l5')+corners('%i', '%n', '%i')+END
        new, z = self.rule(body, 3)
        self.assertEqual(z['spur'], 1)
        self.assertNotIn(b'lshr', llvm('llvm-dis', new))

    def test_leaving_out_too_much_is_noticed(self):
        """This is what the proof is for. If this test fails, the ones above show nothing."""
        doubt = '  %d = icmp ne i32 %i, 3\n  br i1 %d, label %sure, label %end\nsure:\n'
        body = START+MINE+ASKED+doubt+corners('%i', '%n', '%i')+END
        self.assertIsNotNone(picture(bitcode(mesh(body)), steps(mesh(body.replace(EMPTY, '')), 'zahl=2')[0], 1))

    # ---- fest: what is the same for the whole drawing command is read once before it
    def early(self, body, places, recipe='fest=64'):
        t = mesh(body)
        new, z = steps(t, recipe)
        self.assertEqual(z['lesungen'], places, t)
        self.assertEqual(picture(bitcode(t), new, 1), None, t)
        self.assertEqual(reads_early(bitcode(t), new, 1), None, t)
        return z

    def test_an_address_from_the_commands_own_numbers(self):
        """buffer[root + 3]: konst only knows  buffer[3]"""
        root = '  %r0 = getelementptr inbounds i32, ptr addrspace(2) %table, i64 40\n  %root = load i32, ptr addrspace(2) %r0, align 4\n  %ra = zext i32 %root to i64\n'
        draw = ASKED+corners('%i', '%x', '%i')+END
        self.early(START+MINE+root+word('x', 'head', '%ra')+draw, 2)                      # %n and %x
        self.early(START+MINE+root+word('x', 'head', '%ra')+draw, 1, 'fest=1')            # only room for one
        self.early(START+MINE+'  %ra = zext i32 %n to i64\n'+word('x', 'head', '%ra')+draw, 2)                 # the address is a number that itself is the same for all
        self.early(START+MINE+'  %ra = zext i32 %group to i64\n'+word('x', 'head', '%ra')+draw, 1)             # another one for every group
        self.early(START+MINE+root+ASKED+word('x', 'head', '%ra')+corners('%i', '%x', '%i')+END, 1)            # maybe no thread reads there
        self.early(START+MINE+root+word('x', 'head', '%ra')+draw.replace('ret void', '')+'  store i32 %x, ptr addrspace(1) %head, align 4\n', 0)          # the program writes itself

    def test_behind_a_question_that_the_first_thread_always_passes(self):
        root = '  %r0 = getelementptr inbounds i32, ptr addrspace(2) %table, i64 40\n  %root = load i32, ptr addrspace(2) %r0, align 4\n  %ra = zext i32 %root to i64\n'
        for ask, places in (('icmp ult i32 %lane, 9', 2), ('icmp ult i32 %lane, %root', 1), ('icmp uge i32 %n, %lane', 2), ('icmp ne i32 %lane, 0', 1)):
            self.early(START+MINE+root+'  %%d = %s\n  br i1 %%d, label %%some, label %%rest\nsome:\n' % ask+word('x', 'head', '%ra')+corners('%x', '%i', '%x')+'  br label %rest\nrest:\n', places)

    def test_programs_made_up_by_chance(self):
        gone = stay = early = 0
        for seed in range(40):
            with self.subTest(seed=seed):
                bad, z = mesh_by_chance(seed)
                self.assertIsNone(bad)
                gone, stay, early = gone+z['leer_weg'], stay+z['leer_bleibt'], early+z['lesungen']
        self.assertGreater(min(gone, stay, early), 15)

    def test_a_reading_that_asks_for_the_length_first(self):
        """On M1 to M4 Apple's converter puts "long enough ? buffer : nothing" in front of a reading. On M3 and M4 the question goes along with it."""
        root = '  %r0 = getelementptr inbounds i32, ptr addrspace(2) %table, i64 40\n  %root = load i32, ptr addrspace(2) %r0, align 4\n  %ra = zext i32 %root to i64\n'
        body = START+MINE+root+word('x', 'head', '%ra')+ASKED+corners('%i', '%x', '%i')+END
        for turned in (False, True):
            self.early(lengths(body, turned), 2, 'grenze,fest=64')
            self.early(lengths(body, turned), 0)                   # an M1 or M2: the step before it is not in the recipe, and the reading stays where it is
        self.early(lengths(body).replace('icmp ult i64 %ra,', 'icmp ult i64 %at,'), 1, 'grenze,fest=64')       # the answer is another one for every thread
        z, wrong = collections.Counter(), [0, 0]
        for seed in range(40):
            old = lengths(Mesh(seed).text, seed % 2)
            new, c = steps(old, 'grenze,zahl=2,netz,fest=64')
            self.assertIsNone(picture(bitcode(old), new, seed) or reads_early(bitcode(old), new, seed), seed)
            z.update(c)
            for i, (what, name, blind) in enumerate(((irfest.Immer, '__call__', lambda s, b: True), (irfest.kl.Klasse, 'k', lambda s, v: 0))):
                with unittest.mock.patch.object(what, name, blind):
                    new = steps(old, 'grenze,fest=64')[0]
                wrong[i] += (picture(bitcode(old), new, seed) or reads_early(bitcode(old), new, seed)) is not None
        self.assertGreater(min(z['lesungen'], *wrong), 3, (dict(z), wrong))

    def test_a_rule_that_reads_too_much_early_is_noticed(self):
        with unittest.mock.patch.object(irfest.Immer, '__call__', lambda s, b: True):
            self.assertTrue(any(mesh_by_chance(seed)[0] for seed in range(20)))
        with unittest.mock.patch.object(irfest.kl.Klasse, 'k', lambda s, v: 0):
            self.assertTrue(any(mesh_by_chance(seed)[0] for seed in range(20)))


def lengths(text, turned=False):
    """Every reading from a buffer asks first whether the buffer is long enough. The lengths are small numbers, so some readings end up at address 0."""
    for i, b in enumerate(('head', 'list', 'more')):
        text = text.replace('  %{0} = load ptr addrspace(1), ptr addrspace(2) %{0}.u, align 8\n'.format(b), '''  %{0} = load ptr addrspace(1), ptr addrspace(2) %{0}.u, align 8
  %{0}.g = getelementptr inbounds i64, ptr addrspace(2) %table, i64 {1}
  %{0}.l = load i64, ptr addrspace(2) %{0}.g, align 8
  %{0}.m = lshr i64 %{0}.l, 40
  %{0}.n = and i64 %{0}.m, 15
'''.format(b, 70+3*i))
    ask = r'''  %\1.c = icmp ult i64 \3, %\2.n
  %\1.s = select i1 %\1.c, ptr addrspace(1) %\2, ptr addrspace(1) null
'''
    if turned:
        ask = r'''  %\1.c = icmp uge i64 \3, %\2.n
  %\1.s = select i1 %\1.c, ptr addrspace(1) null, ptr addrspace(1) %\2
'''
    return re.sub(r'  %(\S+) = getelementptr inbounds i32, ptr addrspace\(1\) %(head|list|more), i64 (\S+)\n', ask+r'  %\1 = getelementptr inbounds i32, ptr addrspace(1) %\1.s, i64 \3'+'\n', text)


def reads_early(old, new, seed, runs=6):
    """None or a reason why something may not be read once before the drawing command: a place is read as constant memory now, but not by the first thread
    of every group, or not at the same address by all threads of all groups, or nobody has read there before."""
    r, m, early = random.Random(seed), module(new), set()
    for e in m.ein:
        if e.code == LOAD and irexakt3.raum(m, e.teile[0][1]) == 2 and m.typen[e.typ][0] != 8:
            b = m.d(e.teile[0][1])
            while b is not None and b.code in (GEP, CAST):
                b = m.d(b.teile[2 if b.code == GEP else 0][1])
            early |= {e.wert} if b is not None else set()          # None: a number from the table itself, that was constant memory before
    for i in range(runs):
        n, k, at = r.choice((0, 1, 7, 128)), r.getrandbits(30), {}
        read = memory(k, lambda a, r: n if a == 256*HERE_BUFFER+20 else r.randrange(9))
        for g in (0, 1, 5):
            threads = [(0, x, g, 0) for x in (0, 1, 2, 9, 40, 127)]
            before, after = (Run(p, threads, read) for p in (old, new))
            known = {a for t in before.reads for _, _, a in t}
            if early-{v for v, _, _ in after.reads[0]}:
                return 'the first thread does not read there', n, g
            for t in after.reads:
                for v, _, a in t:
                    if v in early and at.setdefault(v, a) != a:
                        return 'not the same address', n, g
                    if a not in known:
                        return 'nobody has read there', n, g


class Mesh(Chance):
    """Reads how many triangles there are, asks in one of many ways whether this thread has one, and draws it, perhaps behind further questions."""

    def __init__(s, seed):
        super().__init__(seed)
        r = s.r
        s.t += (COUNT+CORNERS+EMPTY+buffer('head', 0)+buffer('list', 1)+buffer('more', 2)).splitlines()
        z = ['%group', '%lane']
        s.root = [s.say('load i32, ptr addrspace(2) %s, align 4' % s.say('getelementptr inbounds i32, ptr addrspace(2) %%table, i64 %d' % i)) for i in (40, 41)]
        z += s.root
        s.some(z, r.randint(0, 2))
        s.lane = r.choice(('%lane', s.say('and i32 %lane, 127'), s.say('or i32 %s, %s' % (s.say('and i32 %lane, 96'), s.say('and i32 %lane, 31')))))
        s.t += word('n', 'head', 5).splitlines()
        s.count = r.choice(('%n', '%n', s.say('call i32 @llvm.umin.i32(i32 %n, i32 128)'), s.say('and i32 %n, 255')))
        s.some(z, r.randint(0, 3))
        for i in range(r.randint(1, 3)):                           # the questions, one inside the other
            sure = i == 0 or r.random() < .6
            c, way = s.mine(z) if sure else (s.ask(z), r.random() < .5)
            s.say('br i1 %s, label %%%s%d, label %%%s%d' % ((c, 'in', i, 'out', 0) if way else (c, 'out', 0, 'in', i)), new=False)
            s.go('in%d' % i)
            s.some(z, r.randint(0, 2))
        for i in range(3):
            s.say('call void @air.set_index_mesh(ptr addrspace(7) %%mesh, i32 %%p%d, i8 %s)' % (i, s.say('trunc i32 %s to i8' % r.choice(z))), new=False)
        s.say('br label %out0', new=False)
        s.go('out0')
        s.text = mesh('\n'.join(s.t)+'\n')

    def mine(s, z):
        """(question, which answer means yes): does this thread have a triangle, asked in one of many ways, sometimes with something beside it"""
        r, yes = s.r, True
        how = r.choice(('ult @ #', 'ugt # @', 'uge @ #', 'ule # @'))
        a, b = (x.replace('@', s.lane).replace('#', s.count) for x in how.split()[1:])
        c, yes = s.say('icmp %s i32 %s, %s' % (how[:3], a, b)), how[:3] in ('ult', 'ugt')
        if r.random() < .3:
            c, yes = s.say('xor i1 %s, true' % c), not yes
        if r.random() < .4:                                        # and / or with something that always holds, never holds, or nobody knows
            d = r.choice((s.say('icmp ugt i32 %s, 127' % s.say('and i32 %lane, 127')), s.ask(z)))
            if r.random() < .3:
                c = s.say('select i1 %s, i1 %s, i1 %s' % ((c, d, 'false') if r.random() < .5 else (c, 'true', d)))
            else:
                c = s.say('%s i1 %s, %s' % (r.choice(('and', 'or')), c, d))
        return c, yes

    def one(s, z):
        w = s.r.random()
        if w < .4:
            s.fetch(z, '%head', 1)
        elif w < .5:
            s.fetch(z, '%list', 1, 127)
        elif w < .6:
            s.fetch(s.root, '%more', 1)
            z.append(s.root[-1])
            if s.deep or s.block != 'entry':                       # what is read behind a question is not there everywhere
                s.root.pop()
        elif w < .8 or s.deep > 1:
            s.calculate(z)
        elif s.block == 'entry' or s.block[0] in 'eyn':
            s.branch(z)
        else:
            s.calculate(z)


def mesh_by_chance(seed, recipe='zahl=2,netz,fest=64'):
    t = Mesh(seed).text
    new, z = steps(t, recipe)
    return picture(bitcode(t), new, seed) or reads_early(bitcode(t), new, seed), z


if __name__ == '__main__':
    if '--chance' in sys.argv:                                     # many more of them, by hand
        n, start = [int(x) for x in sys.argv[2:4]+['0'][:4-len(sys.argv)]]
        found, z = [], collections.Counter()
        for seed in range(start, start+n):
            bad, a, b = waves_by_chance(seed)
            z.update(first_removed=a, first_kept=b)
            bad2, y = mesh_by_chance(seed)
            z.update({k: y[k] for k in ('leer_weg', 'leer_bleibt', 'lesungen')})
            found += [(seed, bad, bad2)] if bad or bad2 else []
        print('%d programs of each kind, %s, %d differ: %s' % (n, dict(z), len(found), found[:3]))
        sys.exit(bool(found))
    unittest.main()
