#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Tests for the address rule (optimierer/iradr.py) and for what keeps it away from a place (optimierer/adrwache.py). All programs are
written by hand for these tests or made up by chance.

  /usr/bin/python3 -I -B tools/shader-werkstatt/pruefen/test_adresse.py [--chance NUMBER [FIRST]]

The rule turns ((x + K) >> s) into (x >> s) + (K >> s). That is the same address for every access inside a buffer, but not for a number that
means "nothing" (-1). So every program here is also calculated with such numbers: a place that stays has to give the old address for all of them,
a place that changes has to give it for every address there is."""
import collections
import functools
import random
import subprocess as sp
import sys
import unittest
import unittest.mock
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(HERE.parent), str(HERE.parent/'optimierer')]
import adrwache                                                    # noqa: E402
import irbau as ib                                                 # noqa: E402
import irexakt3                                                    # noqa: E402
import irsprung                                                    # noqa: E402
import kette                                                       # noqa: E402
import verbessern                                                  # noqa: E402
from irlocker import BIN, BR, CALL, CAST, CMP, GEP, LOAD, PHI, RET, SEL, STORE, SWI                   # noqa: E402
from irneed import UNR                                             # noqa: E402

ALLOCA = 19
FULL = ('reads', 'zeros', 'short', 'reciprocal', 'halves', *kette.CHIP.values())                       # a chip that may run every step
FAR = 1 << 32                                                      # the original calculates with 32 bits: below the buffer is 4 GB above it


def program(body, end='  ret void\n'):
    return '''target triple = "air64-apple-macosx15.0.0"
define void @main(ptr addrspace(1) %%b, i32 %%n, i32 %%m, i1 %%c, ptr addrspace(1) %%out, ptr addrspace(3) %%g) {
entry:
%s%s}
declare i32 @air.atomic.global.add.u.i32(ptr addrspace(1), i32, i32, i32, i1)
declare i32 @air.ctz.i32(i32, i1)
declare i32 @air.simd_broadcast.u.i32(i32, i16)
declare i32 @air.simd_broadcast_first.u.i32(i32)
declare i32 @air.simd_ballot.i32(i1)
declare i32 @air.simd_min.s.i32(i32)
declare i32 @air.min.u.i32(i32, i32)
declare i32 @llvm.smax.i32(i32, i32)
declare i32 @llvm.smin.i32(i32, i32)
declare i32 @llvm.umax.i32(i32, i32)
''' % (body, end)


def place(name, number, k=4, s=2, wide='zext', stride=16, space=1):
    """The way our translator writes  buffer[number*stride + k]"""
    return '''  %{0}.x = mul i32 {1}, {5}
  %{0}.a = add i32 %{0}.x, {2}
  %{0}.s = lshr i32 %{0}.a, {3}
  %{0}.w = {4} i32 %{0}.s to i64
  %{0}.p = getelementptr inbounds i32, ptr addrspace({6}) %{7}, i64 %{0}.w
'''.format(name, number, k, s, wide, stride, space, 'g' if space == 3 else 'b')


def read(name, *more, space=1, **kw):
    return place(name, *more, space=space, **kw)+'  %{0} = load i32, ptr addrspace({1}) %{0}.p, align 4\n'.format(name, space)


def write(name, *more, space=1, **kw):
    return place(name, *more, space=space, **kw)+'  store i32 7, ptr addrspace(%d) %%%s.p, align 4\n' % (space, name)


def show(*values):
    s = ''
    for i, v in enumerate(values):
        s += '  %%o%d = getelementptr inbounds i32, ptr addrspace(1) %%out, i64 %d\n  store i32 %s, ptr addrspace(1) %%o%d, align 4\n' % (i, i, v, i)
    return s


def llvm(tool, data):
    r = sp.run([ib.llvm()+tool, '-o', '-', '-'], input=data, capture_output=True)
    if r.returncode:
        raise ValueError('%s: %s' % (tool, r.stderr.decode('utf-8', 'replace')[:400]))
    return r.stdout


@functools.lru_cache(None)
def parsed(bc):
    return irexakt3.Modul(bc)


@functools.lru_cache(None)
def bitcode(text):
    return ib.huelle(llvm('llvm-as', text.encode()))


def module(text, art='Compute'):
    bc = bitcode(text)
    m = irexakt3.Modul(bc)
    m.art = art
    m.vorher = adrwache.geprueft(m), adrwache.fragliche(m)
    return m, bc


def signed(v, bits=32):
    return v-(1 << bits) if v >> (bits-1) & 1 else v


STEP = {0: lambda a, b, n: a+b, 1: lambda a, b, n: a-b, 2: lambda a, b, n: a*b, 7: lambda a, b, n: a << (b & n-1), 8: lambda a, b, n: a >> (b & n-1),
        9: lambda a, b, n: signed(a, n) >> (b & n-1), 10: lambda a, b, n: a & b, 11: lambda a, b, n: a | b, 12: lambda a, b, n: a ^ b,
        3: lambda a, b, n: a//b, 5: lambda a, b, n: a % b}
ASK = {32: lambda a, b: a == b, 33: lambda a, b: a != b, 34: lambda a, b: a > b, 35: lambda a, b: a >= b, 36: lambda a, b: a < b, 37: lambda a, b: a <= b}
ASK.update({k+4: ASK[k] for k in (34, 35, 36, 37)})


def addresses(text, numbers, memory=lambda a: 7, most=400):
    """[(what, which buffer, address in bytes)] of the first accesses in the order in which they happen, calculated from the finished bitcode with the given
    inputs. OverflowError: an addition overflowed that promised not to."""
    m = parsed(text if isinstance(text, bytes) else bitcode(text))
    blocks, args = [[]], [i for i, t in enumerate(m.wt) if t[0] == 'arg']
    for e in m.ein:
        blocks[-1].append(e)
        if e.code in (BR, SWI, RET, UNR):
            blocks.append([])
    bits = lambda v: m.typen[m.wt[v][1]][1][0] if m.typen[m.wt[v][1]][0] == 7 else 64
    value = dict(zip(args, (('b', 0), numbers[0] & FAR-1, numbers[1] & FAR-1, numbers[2] & 1, ('out', 0), ('g', 0))))
    get = lambda v: m.konst[v][1] & (1 << bits(v))-1 if v in m.konst else value[v]
    out, now, before, own = [], 0, None, {}                        # own = what the program has stored in memory of the thread or the group
    while True:
        value.update({e.wert: next(get(e.teile[i][1]) for i in range(1, len(e.teile)-1, 2) if e.teile[i][0] == 's' and e.teile[i+1][1] == before)
                      for e in blocks[now] if e.code == PHI})
        for e in blocks[now]:
            if len(out) == most:                                   # counted in accesses, because the rule changes the number of steps
                return out
            t, x = e.teile, None if e.code in (PHI, BR, RET, CALL) else [get(v) for v in e.werte()]
            if e.code == BIN:
                o, n = t[2][1], bits(e.wert)
                r = STEP[o](*x, n)
                if o == 0 and len(t) > 3 and t[3][1] & 2 and not -(1 << n-1) <= signed(x[0], n)+signed(x[1], n) < 1 << n-1:
                    raise OverflowError
                value[e.wert] = r & (1 << n)-1
            elif e.code == CAST:
                value[e.wert] = (signed(x[0], bits(t[0][1])) if t[2][1] == 2 else x[0]) & (1 << bits(e.wert))-1
            elif e.code == CMP:
                a, b = (signed(v, bits(t[0][1])) for v in x[:2]) if t[2][1] >= 38 else x[:2]
                value[e.wert] = int(ASK[t[2][1]](a, b))
            elif e.code == SEL:
                value[e.wert] = get(t[0][1]) if get(t[2][1]) & 1 else get(t[1][1])
            elif e.code == GEP:
                value[e.wert] = x[0][0], x[0][1]+4*signed(x[1], 64)
            elif e.code == ALLOCA:
                value[e.wert] = 'own', 0
            elif e.code in (LOAD, STORE):
                out.append((e.code, *x[0]))
                if e.code == LOAD:
                    value[e.wert] = own[x[0]] if x[0] in own else memory(x[0][1]) & FAR-1
                elif x[0][0] in ('g', 'own'):
                    own[x[0]] = x[1]
            elif e.code == CALL:
                a, name = [get(v) for v in m.args(e)], m.ruf(e)
                if 'atomic' in name:
                    out.append((STORE, *a[0]))
                value[e.wert] = 7 if 'atomic' in name else min(a) if '.min.u' in name else max(a) if 'umax' in name else max(a, key=signed) if 'smax' in name \
                    else min(a, key=signed) if 'smin' in name else a[0] if 'simd' in name else (a[0] & -a[0]).bit_length()-1 if a[0] else 32
            elif e.code == RET:
                return out
            elif e.code == BR:
                before, x = now, [q[1] for q in t if q[0] == 'x']
                now = x[0] if len(x) == 1 or get(e.werte()[0]) & 1 else x[1]


def lowest(mask):
    """firstbitlow, the way our translator writes it: -1 if there is no bit"""
    return '''  %i0 = call i32 @air.ctz.i32(i32 {0}, i1 false)
  %no = icmp eq i32 {0}, 0
  %i = select i1 %no, i32 -1, i32 %i0
'''.format(mask)


def in_b(accesses):
    return [(what, a) for what, buffer, a in accesses if buffer == 'b']


def after(text, guard=True, art='Compute'):
    m, bc = module(text, art)
    if not guard:
        m.vorher = {}, {}
    with unittest.mock.patch.object(adrwache, 'fragliche', adrwache.fragliche if guard else lambda m, f=None: {}):
        z = kette.adresse(m, 'sext', ['schieb'])
    return irsprung.schreibe3(m, bc), z


NUMBERS = [(-1, -1, 1), (-1, 5, 0), (0, 0, 1), (1, 2, 0), (3, -1, 1), (-5, 9, 1), (1 << 27, 1, 1), (-(1 << 27), 1, 1), (1 << 28, 3, 0)]
NUMBERS += [(random.Random(5+i).getrandbits(32), random.Random(99+i).getrandbits(32), i & 1) for i in range(150)]


class Places(unittest.TestCase):
    def same(self, text, only_real=False, changed=None):
        """The addresses before and after the rule. only_real: just for inputs with which the original stays below 2 GB.
        changed: how many places the rule has to change and how many it has to leave"""
        new, z = after(text)
        for n in NUMBERS:
            a = addresses(text, n)
            if not only_real or all(0 <= x[2] < 1 << 31 for x in a):
                self.assertEqual(a, addresses(new, n), (n, text))
        llvm('llvm-dis', new)
        if changed:
            self.assertEqual((z['schieb'], z['fraglich']), changed, text)
        return z

    def test_a_number_nobody_asks_about_changes(self):
        self.same(program(read('v', '%n')+show('%v')), only_real=True, changed=(1, 0))

    def test_only_the_place_in_question_stays(self):
        """Two reads, one with a number that is compared with -1. In between, everything they need is calculated separately."""
        t = program(read('v', '%n')+read('u', '%m')+'  %none = icmp eq i32 %n, -1\n  %r = select i1 %none, i32 0, i32 %v\n'+show('%r', '%u'))
        self.assertEqual(list(adrwache.fragliche(module(t)[0]).values()), ['tests'])
        self.same(t, only_real=True, changed=(1, 1))
        new, _ = after(t)
        for n in NUMBERS:                                          # the one in question: the old address for every number at all
            self.assertEqual(addresses(t, n)[0], addresses(new, n)[0])

    def test_without_the_guard_minus_one_ends_up_elsewhere(self):
        """This is what the guard is for. If this test fails, the tests above show nothing."""
        t = program(read('v', '%n')+'  %none = icmp slt i32 %n, 0\n  %r = select i1 %none, i32 0, i32 %v\n'+show('%r'))
        self.assertEqual(in_b(addresses(t, (-1, 0, 0))), [(LOAD, FAR-12)])
        self.assertEqual(in_b(addresses(after(t, guard=False)[0], (-1, 0, 0))), [(LOAD, -12)])
        self.assertEqual(in_b(addresses(after(t)[0], (-1, 0, 0))), [(LOAD, FAR-12)])

    def test_the_sign_counts_in_every_spelling(self):
        for test in ('icmp eq i32 %n, -1', 'icmp slt i32 %n, 0', 'icmp sgt i32 %n, -1', 'icmp sge i32 %n, 0', 'icmp sgt i32 0, %n', 'icmp ne i32 -1, %n',
                     'icmp eq i32 %n, 2147483647'):                # multiplied by 16 this one is negative as well
            self.same(program(read('v', '%n')+'  %%none = %s\n  %%r = select i1 %%none, i32 0, i32 %%v\n' % test+show('%r')), changed=(0, 1))

    def test_a_place_that_writes_stays(self):
        for how in ('  store i32 7, ptr addrspace(1) %v.p, align 4\n', '  %q = getelementptr inbounds i32, ptr addrspace(1) %v.p, i64 1\n  store i32 7, ptr addrspace(1) %q, align 4\n',
                    '  %q = select i1 %c, ptr addrspace(1) %v.p, ptr addrspace(1) %b\n  store i32 7, ptr addrspace(1) %q, align 4\n',
                    '  %q = call i32 @air.atomic.global.add.u.i32(ptr addrspace(1) %v.p, i32 1, i32 0, i32 2, i1 true)\n'):
            t = program(place('v', '%n')+how+read('u', '%m')+show('%u'))
            self.assertEqual(list(adrwache.fragliche(module(t)[0]).values()), ['writes'], how)
            new, z = after(t)
            self.assertEqual((z['schieb'], z['fraglich']), (1, 1), how)
            for n in NUMBERS:
                self.assertEqual(addresses(t, n)[0], addresses(new, n)[0], how)

    def test_shared_steps_do_not_drag_a_place_along(self):
        """Read and write share addition and shift, each has a conversion of its own: The read changes, the write keeps the old steps."""
        t = program(place('v', '%n')+'  store i32 7, ptr addrspace(1) %v.p, align 4\n  %w = sext i32 %v.s to i64\n'
                    '  %p = getelementptr inbounds i32, ptr addrspace(1) %b, i64 %w\n  %u = load i32, ptr addrspace(1) %p, align 4\n'+show('%u'))
        self.same(t, only_real=True, changed=(1, 1))
        for n in NUMBERS:
            self.assertEqual(addresses(t, n)[0], addresses(after(t)[0], n)[0])

    def test_one_conversion_for_two_pointers_stays_for_both(self):
        self.same(program(read('v', '%n')+'  %p = getelementptr inbounds i32, ptr addrspace(1) %b, i64 %v.w\n  store i32 7, ptr addrspace(1) %p, align 4\n'+show('%v')),
                  changed=(0, 2))

    def test_the_same_number_read_again_is_the_same_number(self):
        """The program reads a number, compares it with -1 and later reads it once more, or the same field of another element, without asking
        again. Another field is another kind of number."""
        ask = '  %none = icmp eq i32 %x, -1\n  %r = select i1 %none, i32 0, i32 %v\n'
        for again, kept in ((dict(number='%n', k=8), 2), (dict(number='%m', k=8), 2), (dict(number='%m', k=8+3*16), 2), (dict(number='%n', k=12), 1),
                            (dict(number='%n', k=8, stride=32), 1)):
            t = program(read('x', '%n', k=8)+read('v', '%x')+ask+read('y', again.pop('number'), **again)+read('u', '%y')+show('%r', '%u'))
            self.same(t, only_real=True, changed=(4-kept, kept))

    def test_a_question_about_a_shifted_number_is_one_about_the_number(self):
        for ask in ('add i32 %n, 7', 'mul i32 %n, 24', 'shl i32 %n, 3'):
            self.same(program('  %%q = %s\n  %%none = icmp slt i32 %%q, 0\n' % ask+read('v', '%n')+'  %r = select i1 %none, i32 0, i32 %v\n'+show('%r')), changed=(0, 1))

    def test_what_the_original_asked_counts_to_the_end(self):
        """A step before the rule may drop the comparison. The number is still one that can be -1."""
        t = program(read('v', '%n')+'  %none = icmp eq i32 %n, -1\n  %r = select i1 %none, i32 0, i32 %v\n'+show('%r'))
        m, bc = module(t)
        m.ein = [e for e in m.ein if e.code not in (CMP, SEL)]
        for e in m.ein:
            e.teile = [('v', m.ein[5].wert) if e.code == STORE and i == 1 else x for i, x in enumerate(e.teile)]
        self.assertEqual(adrwache.fragliche(m), {})
        self.assertEqual(kette.adresse(m, 'sext', ['schieb'])['fraglich'], 1)

    # ---- what frees a place that would stay otherwise. Everything here has to give the old address for every number at all.
    def test_group_memory_changes(self):
        """Nobody may read or write beside group memory, so no program can rely on where that ends up. The same number beside a buffer stays."""
        ask = '  %none = icmp eq i32 %n, -1\n  %r = select i1 %none, i32 0, i32 7\n'
        self.same(program(ask+read('v', '%n', space=3)+write('u', '%m', space=3)+show('%r', '%v')), only_real=True, changed=(2, 0))
        self.same(program(ask+read('v', '%n', space=3)+read('u', '%n')+show('%r', '%v')), only_real=True, changed=(1, 1))

    def test_a_number_that_is_never_negative_changes_even_if_it_writes(self):
        for number, changed in (('and i32 %n, 1023', (1, 0)), ('lshr i32 %n, 9', (1, 0)), ('call i32 @air.ctz.i32(i32 %n, i1 false)', (1, 0)),
                                ('call i32 @air.min.u.i32(i32 %n, i32 99)', (1, 0)), ('call i32 @llvm.umax.i32(i32 %n, i32 99)', (0, 1)), ('call i32 @llvm.smax.i32(i32 %n, i32 0)', (0, 1)),
                                ('and i32 %n, -4', (0, 1)), ('lshr i32 %n, 1', (0, 1)), ('and i32 %n, 268435455', (0, 1)), ('add i32 %n, 1', (0, 1))):
            self.same(program('  %%i = %s\n' % number+write('v', '%i')), changed=changed)
        self.same(program('  %i = and i32 %n, 1023\n  %j = sub i32 %i, 1\n'+write('v', '%j')), changed=(0, 1))
        self.same(program('  %i = and i32 %n, 1023\n  %j = sub i32 %i, 1\n  %k = call i32 @llvm.smax.i32(i32 %j, i32 0)\n'+write('v', '%k')), changed=(1, 0))

    def test_a_number_that_is_called_never_negative_never_is(self):
        """Every step with every mix of a number nobody knows, small ones and fixed ones, and every question about a number, before a jump and in a choice. A write
        takes the new address only where the check says that its number is never negative, so all addresses have to stay the same for all inputs."""
        two = ['%s i32 {0}, {1}' % s for s in ('add', 'sub', 'mul', 'and', 'or', 'xor')]+['select i1 %c, i32 {0}, i32 {1}']
        two += ['call i32 @%s.i32(i32 {0}, i32 {1})' % s for s in ('llvm.smin', 'llvm.smax', 'air.min.u', 'llvm.umax')]
        one = ['%s i32 {0}, %d' % x for x in (('shl', 1), ('shl', 20), ('lshr', 1), ('lshr', 4), ('ashr', 1), ('ashr', 4), ('udiv', 3), ('urem', 100))]
        known, fixed = ('%n', '%low', '%few'), ('5', '-3', '1073741824')
        steps = [s.format(a, b) for s in two for a in known+fixed for b in known+fixed if a in known or b in known]+[s.format(a) for s in one for a in known]
        t = '  %low = and i32 %n, 1023\n  %few = lshr i32 %m, 27\n'
        t += ''.join('  %%s%d = %s\n%s' % (i, s, write('v%d' % i, '%%s%d' % i)) for i, s in enumerate(steps))
        self.assertGreater(self.same(program(t))['schieb'], 100)
        t = ''
        for i, (ask, k) in enumerate((ask, k) for ask in 'eq ne ugt uge ult ule sgt sge slt sle'.split() for k in (-5, 0, 7)):
            t += '  %%q%d = icmp %s i32 %%n, %d\n' % (i, ask, k)
            for side, (a, b) in dict(yes=('%n', 5), no=(5, '%n')).items():
                x = '%d.%s' % (i, side)
                t += '  %%c%s = select i1 %%q%d, i32 %s, i32 %s\n%s' % (x, i, a, b, write('w'+x, '%c'+x))
                t += '  br i1 %%q%d, label %%%s, label %%%s\nin%s:\n' % (i, *(('in'+x, 'on'+x) if side == 'yes' else ('on'+x, 'in'+x)), x)
                t += '%s  %%t%s = add i32 %%n, -3\n%s  br label %%on%s\non%s:\n' % (write('n'+x, '%n'), x, write('m'+x, '%t'+x), x, x)
        self.assertGreater(self.same(program(t))['schieb'], 20)

    def test_a_counter_is_never_negative(self):
        """for (i = 0; i < 8; i++) b[i] = 7;  and the same with a limit nobody knows"""
        for limit, changed in (('icmp ult i32 %j, 8', (1, 0)), ('icmp ult i32 %j, %m', (0, 1))):
            self.same(program('  br label %loop\nloop:\n  %i = phi i32 [ 0, %entry ], [ %j, %loop ]\n'+write('v', '%i') +
                              '  %%j = add i32 %%i, 1\n  %%go = %s\n  br i1 %%go, label %%loop, label %%end\nend:\n' % limit), only_real=True, changed=changed)

    def test_behind_the_question_a_read_changes_and_a_write_stays(self):
        ask = '  %none = icmp eq i32 %n, -1\n  br i1 %none, label %end, label %go\ngo:\n'
        end = '  br label %end\nend:\n'
        only = lambda t: [n for n in NUMBERS if n[0] == -1 or 0 <= n[0] < 1 << 26]                      # -1 or a real number, that is what the program expects
        for body, changed in ((ask+read('v', '%n')+end, (1, 0)), (ask+write('v', '%n')+end, (0, 1)), (read('v', '%n')+ask+end, (0, 1)),
                              (ask+read('v', '%m')+end, (1, 0)), (ask+end+read('v', '%n'), (0, 1))):
            t = program(body)
            new, z = after(t)
            self.assertEqual((z['schieb'], z['fraglich']), changed, t)
            for n in only(t):
                if 0 <= n[1] < 1 << 26 or '%m, 16' not in t:
                    self.assertEqual(addresses(t, n), addresses(new, n), t)

    def test_the_question_has_to_fit_the_mark(self):
        """-2 is another "nothing" than -1. Whoever asks for both has to exclude both."""
        for asks, changed in ((('ne i32 %n, -1',), (0, 1)), (('ne i32 %n, -2',), (0, 1)), (('ne i32 %n, -1', 'ne i32 %n, -2'), (1, 0)), (('sgt i32 %n, -1',), (1, 0)),
                              (('ne i32 %n, 2147483647',), (0, 1)), (('ult i32 %n, 99',), (1, 0)), (('ult i32 %n, %m',), (0, 1)), (('slt i32 %n, 99',), (0, 1)),
                              (('ugt i32 %n, 5',), (0, 1)), (('uge i32 %n, 5',), (0, 1))):
            t = '  %e1 = icmp eq i32 %n, -1\n  %e2 = icmp eq i32 %n, -2\n  %e = or i1 %e1, %e2\n  %r = select i1 %e, i32 1, i32 2\n'+show('%r')
            for i, a in enumerate(asks):
                t += '  %%a%d = icmp %s\n  br i1 %%a%d, label %%g%d, label %%end\ng%d:\n' % (i, a, i, i, i)
            _, z = after(program(t+read('v', '%n')+'  br label %end\nend:\n'))
            self.assertEqual((z['schieb'], z['fraglich']), changed, asks)

    def test_a_number_calculated_from_nothing_is_not_always_minus_one(self):
        """-1 * 5 is not -1: asking the product is not enough, the program has to rule "nothing" out for what it multiplied. That also holds for a copy of it."""
        def ask(number, nr):
            return '  %%no%d = icmp eq i32 %s, -1\n  br i1 %%no%d, label %%end, label %%go%d\ngo%d:\n' % (nr, number, nr, nr, nr)

        end = '  br label %end\nend:\n  %q = icmp eq i32 %n, -1\n  %r = select i1 %q, i32 1, i32 2\n'+show('%r')
        copies = ('  %i = select i1 %c, i32 %p, i32 7\n', '  %i = call i32 @air.simd_broadcast_first.u.i32(i32 %p)\n',
                  '  store i32 %p, ptr addrspace(3) %g, align 4\n  %i = load i32, ptr addrspace(3) %g, align 4\n')
        for step in ('mul', 'add', 'sub'):
            for copy in ('', *copies):
                i = '%i' if copy else '%p'
                t = '  %%p = %s i32 %%n, %%m\n' % step+copy+ask(i, 1)+read('v', i)+end
                for before, changed in (('', (0, 1)), (ask('%n', 2), (1, 0))):
                    self.same(program(before+t), only_real=changed[0], changed=changed)

    def test_a_choice_can_take_the_mark_away(self):
        """Behind  n == -1 ? 0 : n  there is no -1 any more. The other way round it is there on purpose."""
        ask = '  %none = icmp eq i32 %n, -1\n'
        for choice, changed in (('select i1 %none, i32 0, i32 %n', (1, 0)), ('select i1 %none, i32 %n, i32 0', (0, 1)), ('select i1 %c, i32 0, i32 %n', (0, 1)),
                                ('select i1 %c, i32 -1, i32 5', (0, 1))):
            _, z = after(program(ask+'  %%i = %s\n' % choice+read('v', '%i')))
            self.assertEqual((z['schieb'], z['fraglich']), changed, choice)
        t = program('  %z = icmp eq i32 %n, 5\n  %i = select i1 %z, i32 -1, i32 %m\n  br i1 %z, label %end, label %go\ngo:\n'+read('v', '%i')+'  br label %end\nend:\n')
        self.assertEqual(after(t)[1]['fraglich'], 0)

    def test_the_lowest_bit_of_a_mask(self):
        """while (mask) { i = firstbitlow(mask); mask &= mask-1; b[i]; }  Without the question whether there is a bit at all, i can be -1."""
        body = lowest('%w')+read('v', '%i')+'  %w1 = add i32 %w, -1\n  %w2 = and i32 %w, %w1\n'
        head = '  %some = icmp ne i32 %n, 0\n  br i1 %some, label %loop, label %end\nloop:\n  %w = phi i32 [ %n, %entry ], [ %w2, %loop ]\n'
        self.same(program(head+body+'  %go = icmp ne i32 %w2, 0\n  br i1 %go, label %loop, label %end\nend:\n'), changed=(1, 0))
        self.same(program(head.replace('br i1 %some, label %loop, label %end', 'br label %loop')+body+'  %go = icmp ne i32 %w2, 0\n  br i1 %go, label %loop, label %end\nend:\n'), changed=(0, 1))
        self.same(program(head+body+'  %go = icmp ugt i32 %w, 9\n  br i1 %go, label %loop, label %end\nend:\n'), changed=(0, 1))

    def test_a_mask_loses_one_bit_after_the_other(self):
        """while (mask) { w = WaveReadLaneFirst(mask); i = firstbitlow(w); mask = w ^ (1 << i); b[i]; }  The first thread stands in the loop itself, so its mask
        is not empty either. LLVM asks  w != 1 << i  instead of  mask != 0.  Without the right question before the loop or at its end, i can be -1."""
        first, ask = '  %w = call i32 @air.simd_broadcast_first.u.i32(i32 %mask)\n', '  %some = icmp ne i32 %n, 0\n  br i1 %some, label %loop, label %end\n'
        for start, less, go, changed in (
                (ask, 'xor i32 %w, %bit', 'ne i32 %w, %bit', (1, 0)), (ask, 'xor i32 %bit, %w', 'ne i32 %w, %bit', (1, 0)),
                (ask, 'sub i32 %w, %bit', 'ne i32 %bit, %w', (1, 0)), (ask, 'xor i32 %w, %bit', 'ne i32 %rest, 0', (1, 0)),
                (ask, 'xor i32 %w, %bit', 'ne i32 %w, %n', (0, 1)), (ask, 'xor i32 %w, %bit', 'ugt i32 %w, 9', (0, 1)),
                (ask, 'or i32 %w, %bit', 'ne i32 %w, %bit', (0, 1)), (ask, 'xor i32 %w, %m', 'ne i32 %w, %bit', (0, 1)),
                (ask, 'and i32 %w, %bit', 'ne i32 %w, %bit', (0, 1)), (ask, 'add i32 %w, %bit', 'ne i32 %w, %bit', (0, 1)),
                ('  br label %loop\n', 'xor i32 %w, %bit', 'ne i32 %w, %bit', (0, 1))):
            for access, alone in ((read, False), (write, True)):   # with and without the first thread. Never negative is enough for a place that writes, too
                t = start+'''loop:
  %mask = phi i32 [ %n, %entry ], [ %rest, %loop ]
  %round = phi i32 [ 0, %entry ], [ %next, %loop ]
'''+first+lowest('%w')+access('v', '%i')+'''  %k = and i32 %i, 31
  %bit = shl i32 1, %k
  %rest = {}
  %next = add i32 %round, 1
  %go = icmp {}
  %few = icmp ult i32 %next, 40
  %on = and i1 %go, %few
  br i1 %on, label %loop, label %end
end:
'''.format(less, go)
                self.same(program(t.replace(first, '').replace('%w', '%mask') if alone else t), changed=changed)

    def test_a_question_says_nothing_about_a_pointer_of_the_round_before(self):
        self.same(program('''  br label %loop
loop:
  %i = phi i32 [ %n, %entry ], [ %m, %next ]
  %old = phi ptr addrspace(1) [ %b, %entry ], [ %v.p, %next ]
  %round = phi i32 [ 0, %entry ], [ %more, %next ]
'''+place('v', '%i')+'''  %none = icmp eq i32 %i, -1
  br i1 %none, label %next, label %go
go:
  %x = load i32, ptr addrspace(1) %old, align 4
  br label %next
next:
  %more = add i32 %round, 1
  %on = icmp ult i32 %more, 3
  br i1 %on, label %loop, label %end
end:
'''), changed=(0, 1))

    def test_who_calculates_stands_in_the_mask_of_all_who_do(self):
        """firstbitlow(WaveActiveBallot(true)) is never -1. Of those for whom something is true there may be none, and in a program that paints, this thread may be
        a helper that does not count."""
        for what, art, changed in (('true', 'Compute', (1, 0)), ('false', 'Compute', (0, 1)), ('%c', 'Compute', (0, 1)), ('true', 'Fragment', (0, 1))):
            t = program('  %%w = call i32 @air.simd_ballot.i32(i1 %s)\n' % what+lowest('%w')+read('v', '%i')+show('%v'))
            new, z = after(t, art=art)
            self.assertEqual((z['schieb'], z['fraglich']), changed, (what, art))
            for n in NUMBERS:
                self.assertEqual(addresses(t, n), addresses(new, n), (what, art))

    def test_a_number_from_another_thread(self):
        """What this thread has asked says nothing about the number of another one, unless both stand behind the same question."""
        ask = '  %none = icmp eq i32 %n, -1\n  br i1 %none, label %end, label %go\ngo:\n'
        for call in ('broadcast.u.i32(i32 %n, i16 0)', 'min.s.i32(i32 %n)'):
            other = '  %%o = call i32 @air.simd_%s\n' % call
            for t, kept in ((ask+other, 0), (other+ask, 1)):
                self.assertEqual(after(program(t+read('v', '%o')+'  br label %end\nend:\n'))[1]['fraglich'], kept, t)
        ask = '  %some = icmp ne i32 %n, 0\n  br i1 %some, label %go, label %end\ngo:\n'
        first = '  %o = call i32 @air.simd_broadcast_first.u.i32(i32 %n)\n'
        for t, kept in ((ask+first, 0), (first+ask, 1)):
            self.assertEqual(after(program(t+lowest('%o')+write('v', '%i')+'  br label %end\nend:\n'))[1]['fraglich'], kept, t)

    def test_a_number_that_went_through_own_memory(self):
        """Our translator lets the two halves of a wide wave exchange numbers in group memory. Whatever a program puts there after asking about it may come out again,
        also as the number of another thread: free only where everybody who puts one in has excluded -1."""
        ask, end = '  %none = icmp eq i32 %n, -1\n  br i1 %none, label %end, label %go\ngo:\n', '  br label %end\nend:\n'
        for own, space in (('', 'addrspace(3) %g'), ('  %s = alloca i32, align 4\n', '%s')):
            put, get = ('  %s, align 4\n' % (x % space) for x in ('store i32 %%n, ptr %s', '%%o = load i32, ptr %s'))
            for body, changed in ((ask+put+get+read('v', '%o')+end, (1, 0)), (put+ask+get+read('v', '%o')+end, (0, 1)), (put.replace('%n', '%m')+get+ask+read('v', '%o')+end, (1, 0)),
                                  (put.replace('%n', '%m')+put+get+read('v', '%o')+ask+end, (0, 1)), (put+get+'  %i = and i32 %o, 1023\n'+write('v', '%i')+ask+end, (1, 0))):
                t = program(own+body)
                self.same(t, only_real='%m' in t or changed[0], changed=changed)
            # -1 that the program puts there itself, and any other number
            for number, asks, changed in ((-1, '', (0, 1)), (7, '', (1, 0)), (-1, ask.replace('%n', '%o'), (1, 0)), (-1, ask, (0, 1))):
                t = program(own+put.replace('%n', '%m')+put.replace('%n', str(number))+get+asks+read('v', '%o')+(end if asks else ''))
                self.same(t, only_real=changed[0], changed=changed)
        t = put+get+read('v', '%o')+'  %none = icmp slt i32 %n, 0\n  %r = select i1 %none, i32 0, i32 %v\n'+show('%r')
        self.assertEqual([in_b(addresses(x, (-1, 0, 0))) for x in (program(own+t), after(program(own+t))[0], after(program(own+t), guard=False)[0])],
                         [[(LOAD, FAR-12)], [(LOAD, FAR-12)], [(LOAD, -12)]])

    def test_a_question_about_a_copy_is_one_about_the_number(self):
        """A copy comes from another thread or out of the memory of the thread or the group. If it can be "nothing", so can the number that went there, and
        whatever else the program asks about that number holds for the copy."""
        ask, end = '  %none = icmp eq i32 %o, -1\n  br i1 %none, label %end, label %go\ngo:\n', '  br label %end\nend:\n'
        sign = '  %low = icmp slt i32 %n, 0\n  %r = select i1 %low, i32 0, i32 %n\n'+show('%r')
        copies = ['  %%o = call i32 @air.simd_%s\n' % call for call in ('broadcast.u.i32(i32 %n, i16 0)', 'min.s.i32(i32 %n)', 'broadcast_first.u.i32(i32 %n)')]
        copies += ['%s  store i32 %%n, ptr %s, align 4\n  %%o = load i32, ptr %s, align 4\n' % x for x in (('  %s = alloca i32, align 4\n', '%s', '%s'), ('', *2*('addrspace(3) %g',)))]
        for copy in copies:
            for body, kept in ((copy+read('v', '%n')+ask+end, 1), (copy+ask+read('v', '%o')+end, 0), (copy+sign+ask+read('v', '%o')+end, 1), (copy+read('v', '%n'), 0)):
                self.assertEqual(after(program(body))[1]['fraglich'], kept, body)

    def test_programs_made_up_by_chance(self):
        for seed in range(40):
            with self.subTest(seed=seed):
                self.assertIsNone(chance(seed)[0])


# ---- programs made up by chance
class Chance:
    """A program that reads numbers from a buffer (four fields per element), asks about some of them in changing spellings and uses them as numbers again,
    protected or not: branches, choices, loops, masks. asked[field] = the marks it asks for, which the buffer then contains."""

    def __init__(s, seed):
        s.r, s.n, s.t, s.b, s.asked, s.of, s.deep, s.block = random.Random(seed), 0, [], 0, collections.defaultdict(set), collections.defaultdict(set), 0, 'entry'
        s.some([('%n', {'n'}), ('%m', {'m'})], s.r.randint(3, 7))
        s.text = program('\n'.join(s.t)+'\n')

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

    def mark(s, fields, what):
        for a in fields:
            s.asked[a].add(what)

    def read(s, z):
        r, (v, a), k = s.r, s.r.choice(z), s.r.randrange(4)
        w = r.random()
        if w < .12:
            v = s.say('and i32 %s, %d' % (v, r.choice((255, 65535))))
        elif w < .25:
            v = s.say('add i32 %s, %d' % (v, r.choice((1, 2, 3))))
        elif w < .32:
            u, b = r.choice(z)
            v, a = s.say('add i32 %s, %s' % (v, u)), a | b
        elif w < .4:                                               # the number takes a detour through group memory, where others lie, too
            p = s.say('getelementptr inbounds i32, ptr addrspace(3) %%g, i64 %d' % r.randrange(2))
            s.say('store i32 %s, ptr addrspace(3) %s, align 4' % (v, p), new=False)
            v = s.say('load i32, ptr addrspace(3) %s, align 4' % p)
        more = 16*r.randrange(3)                                   # from 16 on, -1 gives an address in the buffer again
        x = s.say('add i32 %s, %d' % (s.say(r.choice(('mul i32 %s, 16', 'shl i32 %s, 4')) % v), 4*k+more))
        p = s.say('getelementptr inbounds i32, ptr addrspace(1) %%b, i64 %s' % s.say('%s i32 %s to i64' % (r.choice(('zext', 'sext')), s.say('lshr i32 %s, 2' % x))))
        if r.random() < .08:
            s.say('store i32 7, ptr addrspace(1) %s, align 4' % p, new=False)
        else:
            z.append((s.say('load i32, ptr addrspace(1) %s, align 4' % p), {k}))

    def ask(s, z):
        r, (v, a), u = s.r, s.r.choice(z), s.r.choice(z)[0]
        how, what = r.choice((('eq i32 @, -1', -1), ('ne i32 @, -1', -1), ('eq i32 -1, @', -1), ('ne i32 @, -1', -1), ('eq i32 @, -2', -2), ('slt i32 @, 0', 'V'),
                              ('sgt i32 @, -1', 'V'), ('ult i32 @, '+u, None), ('eq i32 @, 3', None), ('eq i32 @, -8', -1)))
        if what:
            s.mark(a, what)
            s.of[v].add(what)
        if how.endswith('-8'):
            v = s.say('shl i32 %s, 3' % v)
        c = s.say('icmp '+how.replace('@', v))
        if r.random() < .2:
            c = s.say('xor i1 %s, true' % c)
        if r.random() < .25 and s.deep < 3:
            s.deep += 1
            c = s.say('%s i1 %s, %s' % (r.choice(('and', 'or')), c, s.ask(z)))
            s.deep -= 1
        return c

    def one(s, z):
        r, w = s.r, s.r.random()
        if w < .42 or s.deep > 2:
            return s.read(z)
        if w < .55:                                                # a choice, half of the time against 0 or -1
            c, (a, x), (b, y) = s.ask(z), r.choice(z), r.choice(z)
            if r.random() < .5:
                b, y = r.choice(('0', '-1')), set()
            if r.random() < .5:
                a, x, b, y = b, y, a, x
            z.append((s.say('select i1 %s, i32 %s, i32 %s' % (c, a, b)), x | y))
            return
        s.deep += 1
        s.b += 1
        if w < .85:                                                # if and else
            c, ends = s.ask(z), []
            s.say('br i1 %s, label %%y%d, label %%n%d' % (c, s.b, s.b), new=False)
            b = s.b
            for side in 'yn':
                s.go('%s%d' % (side, b))
                own = list(z)
                s.some(own, r.randint(0, 2))
                ends.append((*(r.choice(own) if r.random() < .8 else ('-1', set())), s.block))
                s.say('br label %%e%d' % b, new=False)
            s.go('e%d' % b)
            z.append((s.say('phi i32 [ %s, %%%s ], [ %s, %%%s ]' % (ends[0][0], ends[0][2], ends[1][0], ends[1][2])), ends[0][1] | ends[1][1]))
        elif w < .92:                                              # a loop, one number goes on into the next round
            b, before, (a, x) = s.b, s.block, r.choice(z)
            s.say('br label %%k%d' % b, new=False)
            s.go('k%d' % b)
            i, v, at = s.say('?'), s.say('?'), len(s.t)-2
            own = z+[(v, x)]
            s.some(own, r.randint(1, 3))
            on, y = r.choice(own)
            j = s.say('add i32 %s, 1' % i)
            s.t[at:at+2] = ['  %s = phi i32 [ 0, %%%s ], [ %s, %%%s ]' % (i, before, j, s.block), '  %s = phi i32 [ %s, %%%s ], [ %s, %%%s ]' % (v, a, before, on, s.block)]
            for what in s.of.get(v, ()):
                s.mark(y, what)
            c = s.say('icmp ult i32 %s, %d' % (j, r.randint(1, 3)))
            s.say('br i1 %s, label %%k%d, label %%e%d' % (c, b, b), new=False)
            s.go('e%d' % b)
            z.append((v, x | y))
        else:                                                      # a loop over the bits of a mask, often without the right question before it or at its end
            b, before, a = s.b, s.block, r.choice(z)[0]
            s.say('br i1 %s, label %%k%d, label %%e%d' % (s.say('icmp ne i32 %s, 0' % a), b, b) if r.random() < .8 else 'br label %%k%d' % b, new=False)
            s.go('k%d' % b)
            j, m, at = s.say('?'), s.say('?'), len(s.t)-2
            f = s.say('call i32 @air.simd_broadcast_first.u.i32(i32 %s)' % m) if r.random() < .6 else m
            i = s.say('select i1 %s, i32 -1, i32 %s' % (s.say('icmp eq i32 %s, 0' % f), s.say('call i32 @air.ctz.i32(i32 %s, i1 false)' % f)))
            s.some([*z, (i, set()), (i, set()), (i, set())], r.randint(1, 3))
            bit = s.say('shl i32 1, %s' % s.say('and i32 %s, 31' % i))
            rest = s.say('%s i32 %s, %s' % (r.choice(('xor', 'xor', 'sub')), f, bit))
            go = s.say('icmp ne i32 %s, %s' % r.choice(((f, bit), (bit, f), (f, bit), (rest, 0), (f, a), (rest, 1))))
            go = s.say('and i1 %s, %s' % (go, s.say('icmp ult i32 %s, %d' % (s.say('add i32 %s, 1' % j), r.randint(2, 6)))))
            s.t[at:at+2] = ['  %s = phi i32 [ 0, %%%s ], [ %%v%d, %%%s ]' % (j, before, s.n-2, s.block),
                            '  %s = phi i32 [ %s, %%%s ], [ %s, %%%s ]' % (m, a, before, rest, s.block)]
            s.say('br i1 %s, label %%k%d, label %%e%d' % (go, b, b), new=False)
            s.go('e%d' % b)
        s.deep -= 1


def chance(seed, guard=True, runs=24):
    """(None or the first difference, places changed, places kept)"""
    p, r = Chance(seed), random.Random(seed*7+1)
    new, z = after(p.text, guard)

    def number(field, r):
        marks = sorted(p.asked.get(field, ()), key=str)
        if marks and r.random() < .35:
            k = r.choice(marks)
            return r.choice((-1, -2, -3, -9, -1000)) if k == 'V' else k
        return r.randrange(40)
    for _ in range(runs):
        k = r.getrandbits(30)
        memory = lambda a: number((a-16) >> 2 & 3, random.Random(k*1000003+a))
        inputs = number('n', random.Random(k)), number('m', random.Random(k+1)), 0
        a, b = addresses(p.text, inputs, memory), addresses(new, inputs, memory)
        if a != b:
            return (seed, inputs, next((x, y) for x, y in zip(a, b) if x != y), p.text), z['schieb'], z['fraglich']
    return None, z['schieb'], z['fraglich']


class Ladder(unittest.TestCase):
    def test_step_by_step_down_to_the_older_chain(self):
        """Whatever LLVM refuses is not used: first the new chain, then without its address rule, then the older one, then the original."""
        r = verbessern.REZEPTE
        for refused, name in ((0, 'full'), (2, 'full without addresses'), (4, 'careful'), (6, None)):
            asked = []

            def change(q, recipe, *more):
                asked.append(recipe)
                return b'new', dict(adr_fraglich=3*('adr+' in recipe))
            with unittest.mock.patch.multiple(verbessern, huelle_ok=lambda b: None), \
                    unittest.mock.patch.multiple(kette, wandle=change, art_von=lambda q: 'Compute', formal=lambda b: 'no' if len(asked) <= refused else None):
                new, what = verbessern.verbessere(b'old', FULL)
            if name is None:
                self.assertEqual((new, what), (None, 'kept: no'))
            else:
                self.assertEqual((new, what), (b'new', name+', 3 addresses kept'*(name == 'full')))
            full = r['full']['Compute']
            ladder = [full, ','.join(x for x in full.split(',') if not x.startswith('adr')), r['careful']['Compute']]
            self.assertEqual(asked, [z+x for x in ladder for z in ('', 'ordnung,')][:refused+1])
            self.assertIn('adr+', ladder[0])

    def test_a_program_the_check_cannot_cope_with_loses_only_the_address_rule(self):
        """The check belongs to one rule. If it fails, the recipes without that rule still have their turn."""
        def take_apart(q):
            m = irexakt3.Modul(bc)
            m.art = 'Compute'
            return b'', b'', bc, m
        bc = bitcode(program(read('v', '%n')+show('%v')))
        for error, name in ((None, 'full'), (RecursionError, 'full without addresses')):
            with unittest.mock.patch.multiple(kette, modul=take_apart, art_von=lambda q: 'Compute', formal=lambda b: None), \
                    unittest.mock.patch.object(ib, 'setze', lambda head, library, new: new), unittest.mock.patch.object(verbessern, 'huelle_ok', lambda b: None), \
                    unittest.mock.patch.object(adrwache, 'fragliche', side_effect=error, return_value={}):
                new, what = verbessern.verbessere(b'old', FULL)
            self.assertEqual((what, new is not None), (name, True))

    def test_the_rule_is_the_last_step_that_looks_at_addresses(self):
        """After it only short forms for numbers come, nothing that could rely on how an address is calculated, and the step that reads some of them
        earlier, at whatever address it finds (irfest)."""
        for kind, recipe in verbessern.REZEPTE['full'].items():
            steps = [s.split('=')[0].split('+')[0] for s in recipe.split(',')]
            self.assertEqual(steps[steps.index('adr')+1:], ['teile', 'knapp', *dict(Mesh=['fest'], Fragment=['halb']).get(kind, [])], kind)


if __name__ == '__main__':
    if '--chance' in sys.argv:                                     # many more of them, by hand
        n, first = [int(x) for x in sys.argv[2:4]+['0'][:4-len(sys.argv)]]
        found, changed, kept = [], 0, 0
        for seed in range(first, first+n):
            bad, a, b = chance(seed)
            found += [bad] if bad else []
            changed, kept = changed+a, kept+b
        print(*(found[0] if found else ()), sep='\n')
        print('%d programs, %d places changed, %d kept, %d programs differ: %s' % (n, changed, kept, len(found), [x[0] for x in found][:20]))
        sys.exit(bool(found))
    unittest.main()
