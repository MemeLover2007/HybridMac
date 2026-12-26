#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Tests for the rule for lists in a mask (optimierer/irlicht.py). All programs are written by hand for these tests or made up by chance.

  /usr/bin/python3 -I -B tools/shader-werkstatt/pruefen/test_licht.py [--chance NUMBER [FIRST]]

Every thread has a mask of the entries it wants. The old loop goes through the entries of all threads together, the new one lets every thread take its
own next one. Old and new get the same numbers for all threads of a group, and everything the threads show has to be equal. A program with only one
detail that makes the change unsafe has to stay as it is, and a rule made wrong on purpose has to be noticed."""
import collections
import random
import sys
import unittest
import unittest.mock
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(HERE.parent), str(HERE.parent/'optimierer'), str(HERE)]
import irlicht                                                     # noqa: E402
import irspur                                                      # noqa: E402
import irsprung                                                    # noqa: E402
import verbessern                                                  # noqa: E402
from irlocker import CALL                                          # noqa: E402
from test_adresse import bitcode, llvm                             # noqa: E402
from test_zeichnen import HERE_BUFFER, Chance, Run, fetch, memory, module, steps          # noqa: E402

CALLS = '''declare i32 @air.simd_or.u.i32(i32)
declare i32 @air.simd_broadcast_first.u.i32(i32)
declare i32 @air.simd_shuffle.u.i32(i32, i16)
declare i32 @air.ctz.i32(i32, i1)
declare i32 @air.atomic.global.add.u.i32(ptr addrspace(1), i32, i32, i32, i1)
declare { <4 x float>, i8 } @air.sample_texture_2d.v4f32(ptr addrspace(1), ptr addrspace(2), <2 x float>, i1, <2 x i32>, i1, float, float, i32)
'''
FIRST = '  %{0} = call i32 @air.simd_broadcast_first.u.i32(i32 {1})\n'
BODY = fetch('a', '%nr', 1)+FIRST.format('f', '%a')+'''  %odd = and i32 %f, 1
  %is = icmp eq i32 %odd, 0
  br i1 %is, label %even, label %both
even:
  %e = xor i32 %l, %f
  br label %both
both:
  %g = phi i32 [ %e, %even ], [ %f, %body ]
  %x = mul i32 %s, 31
  %s1 = add i32 %x, %g
'''


def program(body=BODY, change=(), behind=''):
    """The loop the way our translator and Apple's converter write it. %l = number of the thread, %b = buffer with the masks and the entries"""
    t = '''target triple = "air64-apple-macosx15.0.0"
define void @main(i32 %l, i32 %k, ptr addrspace(2) %t, ptr addrspace(1) %b, ptr addrspace(1) %out) {
entry:
  %o = alloca i32, align 4
  %at = add i32 %l, 64
'''+fetch('mine', '%at', 1)+fetch('u', 'i64 3')+'''  %rest0 = call i32 @air.simd_or.u.i32(i32 %mine)
  %none = icmp eq i32 %rest0, 0
  br i1 %none, label %end, label %pre
pre:
  br label %head
head:
  %turn = phi i32 [ 0, %pre ], [ %turn1, %latch ]
  %s = phi i32 [ 1, %pre ], [ %s2, %latch ]
  %rest = phi i32 [ %rest0, %pre ], [ %rest1, %latch ]
  %all = call i32 @air.simd_broadcast_first.u.i32(i32 %rest)
  %zero = icmp eq i32 %all, 0
  %low = call i32 @air.ctz.i32(i32 %all, i1 false)
  %nr = select i1 %zero, i32 -1, i32 %low
  %nr31 = and i32 %nr, 31
  %bit = shl i32 1, %nr31
  %hit = and i32 %bit, %mine
  %not = icmp eq i32 %hit, 0
  br i1 %not, label %meet, label %body
body:
'''+body+'''  br label %meet
meet:
  %s2 = phi i32 [ %s1, %both ], [ %s, %head ]
  %last = icmp eq i32 %all, %bit
  br i1 %last, label %end, label %latch
latch:
  %rest1 = xor i32 %bit, %all
  %turn1 = add i32 %turn, 1
  %more = icmp ult i32 %turn1, 16384
  br i1 %more, label %head, label %stop
stop:
  store i32 77, ptr %o, align 4
  ret void
end:
  %r = phi i32 [ 5, %entry ], [ %s2, %meet ]
  store i32 %r, ptr %o, align 4
'''+behind+'  ret void\n}\n'+CALLS
    for a, b in change:
        assert t.count(a) == 1, (a, t.count(a))
        t = t.replace(a, b)
    return t


class Group(Run):
    """rounds[k] = how often the group runs the k-th block in which a thread asks for the lowest bit of a mask"""

    def call(s, e, group):
        name = s.m.ruf(e)
        if name == 'air.ctz.i32':
            s.__dict__.setdefault('rounds', collections.Counter())[e.wert] += 1
        if name.startswith('air.simd_broadcast_first'):
            return dict.fromkeys(group, s.get(min(group), s.m.args(e)[0]))
        return super().call(e, group)


MASKS = ((0, 1, 1 << 31, 1 << 31 | 1, 0xffffffff), (0, 1, 2, 4, 8, 16, 1 << 31), (3, 5, 6, 0x80000001, 0), (0xff00ff00, 0x00ff00ff), (0,), (1 << 31,), (0xffffffff,))


def groups(old, new, seed, runs=10, count=8, most=40000):
    """None or the first input with which the threads of a group show something else"""
    r = random.Random(seed)
    for i in range(runs):
        k, some = r.getrandbits(30), MASKS[i % len(MASKS)] if i % 3 else None
        mine = [r.choice(some) if some else r.getrandbits(32) & r.getrandbits(32) & (r.getrandbits(32) if i % 2 else 0xff) for _ in range(count)]
        threads = [(t, r.randrange(4), 3*HERE_BUFFER, HERE_BUFFER, 2*HERE_BUFFER) for t in range(count)]
        plain = memory(k)

        def read(a, n):
            at = (a-HERE_BUFFER)//4-64
            return mine[at] if 0 <= at < count and a < 2*HERE_BUFFER else plain(a, n)
        a, b = (Group(p, threads, read, most=most) for p in (old, new))
        if a.shows != b.shows:
            return mine, a.shows, b.shows


class Lists(unittest.TestCase):
    def rule(self, text, changed, why=None):
        new, z = steps(text, 'licht', 'Compute')
        self.assertEqual(z['umgebaut'], changed, (dict(z), text))
        if why:
            self.assertIn('nein: '+why, z)
        if changed:
            self.assertIsNone(groups(bitcode(text), new, 1), text)
        else:
            m = module(text, 'Compute')
            self.assertEqual(new, irsprung.schreibe3(m, m.bc))
        return new, z

    def test_every_thread_takes_its_own_next_entry(self):
        t = program()
        new, z = self.rule(t, 1)
        self.assertEqual(z['erste_spur'], 1)
        self.assertEqual(llvm('llvm-dis', new).count(b'call i32 @air.simd_broadcast_first'), 1)            # only the one of the loop itself
        mine = [3, 5, 3 << 3, 0, 3 << 5, 1 << 31, 3 << 7, 1]
        threads = [(i, 0, 3*HERE_BUFFER, HERE_BUFFER, 2*HERE_BUFFER) for i in range(8)]
        a, b = (Group(p, threads, lambda a, n: mine[(a-HERE_BUFFER)//4-64] if 0 <= (a-HERE_BUFFER)//4-64 < 8 else memory(3)(a, n)) for p in (bitcode(t), new))
        self.assertEqual(a.shows, b.shows)
        self.assertEqual((sorted(a.rounds.values()), sorted(b.rounds.values())), ([10], [2, 10]))          # ten entries together, no thread has more than two

    def test_other_ways_to_write_the_same(self):
        for change in ([('%hit = and i32 %bit, %mine', '%hit = and i32 %mine, %bit')], [('xor i32 %bit, %all', 'xor i32 %all, %bit')],
                       [('%not = icmp eq i32 %hit, 0\n  br i1 %not, label %meet, label %body', '%not = icmp ne i32 %hit, 0\n  br i1 %not, label %body, label %meet')],
                       [('%nr = select i1 %zero, i32 -1, i32 %low\n  %nr31 = and i32 %nr, 31\n  %bit = shl i32 1, %nr31',
                         '%nr = select i1 %zero, i32 -1, i32 %low\n  %nr31 = and i32 %low, 31\n  %one = shl i32 1, %nr31\n  %bit = select i1 %zero, i32 -2147483648, i32 %one')],
                       [('%last = icmp eq i32 %all, %bit\n  br i1 %last, label %end, label %latch', '%last = icmp ne i32 %all, %bit\n  br i1 %last, label %latch, label %end')],
                       [('ult i32 %turn1, 16384', 'ult i32 %turn1, 33')]):
            self.rule(program(change=change), 1)

    def test_what_the_way_without_an_entry_must_not_do(self):
        self.rule(program(change=[('[ %s, %head ]', '[ 7, %head ]')]), 0, 'Runde ohne Treffer aendert etwas')
        self.rule(program(change=[('[ %s, %head ]', '[ %turn, %head ]')]), 0, 'Runde ohne Treffer aendert etwas')

    def test_what_the_work_must_not_see(self):
        for v in ('%turn', '%all', '%rest', '%bit'):
            self.rule(program(change=[('%x = mul i32 %s, 31', '%x = mul i32 %s, '+v)]), 0, 'Koerper sieht die gemeinsame Steuerung')
        self.rule(program(change=[('[ %s1, %both ]', '[ %all, %both ]')]), 0, 'Zustand sieht die gemeinsame Steuerung')
        self.rule(program(change=[('[ %s1, %both ]', '[ %nr, %both ]')]), 0)
        self.rule(program(change=[('%x = mul i32 %s, 31', '%x = mul i32 %s, %hit')]), 0, 'Treffer anderswo benutzt')

    def test_what_the_work_must_not_do(self):
        for line, why in (('store i32 %s, ptr addrspace(1) %out, align 4', 'Wirkung im Koerper'), ('store i32 %s, ptr %o, align 4', 'Wirkung im Koerper'),
                          ('%y = call i32 @air.simd_or.u.i32(i32 %f)', 'Ruf simd_or'), ('%y = call i32 @air.simd_shuffle.u.i32(i32 %f, i16 0)', 'Ruf simd_shuffle'),
                          ('%y = load volatile i32, ptr addrspace(1) %out, align 4', 'fluechtige Lesung')):
            self.rule(program(change=[('  %x = mul i32 %s, 31\n', '  '+line+'\n  %x = mul i32 %s, 31\n')]), 0, why)
        self.rule(program(change=[('br label %both\n', 'br i1 %is, label %both, label %stop\n')]), 0, 'Koerper verlaesst die Schleife')

    def test_the_question_for_the_first_thread(self):
        """It goes if all threads with the same entry have the same number anyway, and stops the change if not."""
        self.rule(program(change=[('i32 %a)', 'i32 %u)')]), 1)
        self.rule(program(change=[('i32 %a)', 'i32 %l)')]), 0, 'erste Spur: Wert nicht ueberall gleich')
        self.rule(program(change=[('i32 %a)', 'i32 %s)')]), 0, 'erste Spur: Wert nicht ueberall gleich')
        self.rule(program(change=[('i32 %a)', 'i32 %mine)')]), 0, 'erste Spur: Wert nicht ueberall gleich')
        # a buffer counts as long as the program does not write through the same pointer
        self.rule(program(behind='  store i32 1, ptr addrspace(1) %out, align 4\n'), 1)
        self.rule(program(behind='  store i32 1, ptr addrspace(1) %b, align 4\n'), 0, 'erste Spur: Wert nicht ueberall gleich')
        self.rule(program(behind='  %y = call i32 @air.atomic.global.add.u.i32(ptr addrspace(1) %b, i32 1, i32 0, i32 2, i1 true)\n'), 0, 'erste Spur: Wert nicht ueberall gleich')
        self.rule(program(BODY.replace(FIRST.format('f', '%a'), '  %f = add i32 %a, 0\n'), behind='  store i32 1, ptr addrspace(1) %b, align 4\n'), 1)         # nobody asks

    def test_the_same_handle_read_twice_is_the_same_buffer(self):
        """The buffer comes from a table. Written through one copy of its address, read through another: the program may see its own numbers."""
        handle = '  %{0}.q = getelementptr inbounds i32, ptr addrspace(2) %t, i64 {1}\n  %{0}.r = bitcast ptr addrspace(2) %{0}.q to ptr addrspace(2)\n  %{0} = load ptr addrspace(1), ptr addrspace(2) %{0}.r, align 8\n'
        for nr, changed in ((8, 0), (10, 1)):
            t = program(BODY.replace('ptr addrspace(1) %b', 'ptr addrspace(1) %h'), [('  %none =', handle.format('h', 8)+'  %none =')],
                        handle.format('j', nr)+'  store i32 1, ptr addrspace(1) %j, align 4\n')
            self.rule(t, changed)

    def test_how_the_loop_begins_and_ends(self):
        self.rule(program(change=[('ult i32 %turn1, 16384', 'ult i32 %turn1, 31')]), 0, 'Ende haengt an etwas anderem')          # 32 entries would not fit any more
        self.rule(program(change=[('ult i32 %turn1, 16384', 'ult i32 %s2, 16384')]), 0)
        self.rule(program(change=[('%none = icmp eq i32 %rest0, 0', '%none = icmp eq i32 %rest0, 1')]), 0, 'rest vielleicht 0')
        self.rule(program(change=[('and i32 %nr, 31', 'and i32 %nr, 15')]), 0)
        self.rule(program(change=[('xor i32 %bit, %all', 'xor i32 1, %all')]), 0)
        self.rule(program(change=[('[ %s2, %meet ]', '[ %s, %meet ]')]), 0, 'alter Zustand anderswo benutzt')
        early = [('%last = icmp eq i32 %all, %bit', '%full = icmp ugt i32 %s2, 1000\n  %empty = icmp eq i32 %all, %bit\n  %last = or i1 %full, %empty')]
        self.rule(program(change=early), 0, 'Ende haengt an etwas anderem')
        self.rule(program(change=[('%turn1 = add i32 %turn, 1', '%look = add i32 %s2, 1\n  %turn1 = add i32 %turn, 1')]), 0, 'Zustand hinter dem Koerper benutzt')

    def test_a_loop_that_only_looks_similar(self):
        """Each of these would come out wrong if the rule did not look at this one detail."""
        self.rule(program(change=[('%not = icmp eq i32 %hit, 0', '%not = icmp eq i32 %hit, 4')]), 0, 'Kopf fragt nichts')
        self.rule(program(change=[('%hit = and i32 %bit, %mine', '%hit = or i32 %bit, %mine')]), 0, 'Kopf fragt keine Maske')
        self.rule(program(change=[('%hit = and i32 %bit, %mine', '%now = xor i32 %mine, %turn\n  %hit = and i32 %bit, %now')]), 0, 'eigene Maske nicht fest')
        self.rule(program(change=[('pre:\n  br label %head', 'pre:\n  %way = icmp eq i32 %k, 1\n  br i1 %way, label %head, label %pre2\npre2:\n  br label %head'), ('[ 0, %pre ]', '[ 0, %pre ], [ 0, %pre2 ]'),
                                  ('[ 1, %pre ]', '[ 1, %pre ], [ 2, %pre2 ]'), ('[ %rest0, %pre ]', '[ %rest0, %pre ], [ %u, %pre2 ]')]), 0, 'mehrere Wege in den Kopf')
        self.rule(program(change=[('br i1 %last, label %end, label %latch', 'br i1 %last, label %latch, label %end')]), 0, 'Ende anders als erwartet')      # one round only
        self.rule(program(change=[('[ %s, %head ]', '[ %s, %head ], [ 7, %latch ]'), ('br i1 %more, label %head, label %stop', 'br i1 %more, label %head, label %meet')]), 0, 'Koerper nicht geschlossen')
        write = '  store i32 %turn, ptr addrspace(1) %b, align 4\n'                    # the work of the next round would read it
        self.rule(program(change=[('  %turn1 = add i32 %turn, 1\n', '  %turn1 = add i32 %turn, 1\n'+write)]), 0, 'Arbeit hinter dem Koerper')
        self.rule(program(change=[('  %hit = and', write+'  %hit = and')]), 0, 'Arbeit im Kopf')

    def test_a_mask_that_does_not_hold_every_own_entry(self):
        """rest does not have to be the sum of all masks. What it leaves out nobody gets, before and after."""
        self.rule(program(change=[('%rest0 = call i32 @air.simd_or.u.i32(i32 %mine)', '%rest1x = call i32 @air.simd_or.u.i32(i32 %mine)\n  %rest0 = and i32 %rest1x, -2147483641')]), 1)
        self.rule(program(change=[('%rest0 = call i32 @air.simd_or.u.i32(i32 %mine)', '%rest0 = or i32 %u, 5')]), 1)
        self.rule(program(change=[('%rest0 = call i32 @air.simd_or.u.i32(i32 %mine)', '%rest0 = xor i32 %mine, 5')]), 1)         # not even the same for all threads

    def test_a_picture_needs_an_explicit_level(self):
        sample = '  %tx = bitcast i32 {0} to float\n  %c0 = insertelement <2 x float> zeroinitializer, float %tx, i64 0\n  %px = call {{ <4 x float>, i8 }} @air.sample_texture_2d.v4f32(ptr addrspace(1) %out, ' \
                 'ptr addrspace(2) %t, <2 x float> %c0, i1 true, <2 x i32> zeroinitializer, i1 {1}, float 0.0, float 0.0, i32 0)\n'
        for level, changed in (('true', 1), ('false', 0)):
            t = program(change=[('  %x = mul i32 %s, 31\n', sample.format('%l', level)+'  %x = mul i32 %s, 31\n')])
            self.assertEqual(steps(t, 'licht', 'Compute')[1]['umgebaut'], changed)

    def test_only_programs_that_calculate(self):
        self.assertEqual(steps(program(), 'licht', 'Fragment')[1]['umgebaut'], 0)
        new, _ = steps(program(), 'licht', 'Compute')
        self.assertEqual(steps(new, 'licht', 'Compute')[1]['umgebaut'], 0)                # a second time there is nothing left to do

    def test_it_comes_early_and_only_for_programs_that_calculate(self):
        for kind, recipe in verbessern.REZEPTE['full'].items():
            self.assertEqual(recipe.partition('raute,')[2].split(',')[0] == 'licht', kind.startswith('Compute'), kind)

    def test_programs_made_up_by_chance(self):
        z = collections.Counter()
        for seed in range(60):
            with self.subTest(seed=seed):
                bad, c = by_chance(seed)
                self.assertIsNone(bad)
                z.update(c)
        self.assertGreater(z['umgebaut'], 20)
        self.assertGreater(z['nein: erste Spur: Wert nicht ueberall gleich'], 8)

    def test_a_rule_made_wrong_is_noticed(self):
        for name, wrong in WRONG.items():
            with self.subTest(name):
                self.assertTrue(any(by_chance(seed, wrong)[0] for seed in range(30)), name)


class Work(Chance):
    """The work of one entry, made up by chance. %nr = its number, %s = what the thread has so far, %l = the thread's own number, %u = the same for all"""

    def __init__(s, seed):
        super().__init__(seed)
        s.block, z = 'body', ['%nr', '%s', '%u', '%l']
        s.same = ['%nr', '%u']                                     # numbers that threads with the same entry share for sure
        s.some(z, s.r.randint(3, 7))
        s.t += ['  br label %both', 'both:']
        s.text = program('\n'.join(s.t)+'\n  %%y = mul i32 %s, 31\n  %%s1 = add i32 %%y, %s\n' % (z[-1], '%s'))

    def one(s, z):
        w = s.r.random()
        if w < .3:
            n = len(z)
            s.fetch(z, '%b', 1)
            if s.t[-3].split(' and i32 ')[-1].split(',')[0] in s.same and not s.deep:
                s.same.append(z[n])
        elif w < .5:
            z.append(s.say('call i32 @air.simd_broadcast_first.u.i32(i32 %s)' % s.r.choice(s.same if s.r.random() < .75 else z)))
        elif w < .7:
            s.calculate(z)
        elif w < .75:
            z.append(s.say('select i1 %s, i32 %s, i32 %s' % (s.ask(z), s.r.choice(z), s.r.choice(z))))
        elif s.deep > 1:
            s.calculate(z)
        elif w < .9:
            s.branch(z)
        else:
            s.loop(z)


def by_chance(seed, wrong=None):
    """(None or the first difference, what the rule counted)"""
    t = Work(seed).text
    with (wrong or unittest.mock.MagicMock)():
        new, z = steps(t, 'licht', 'Compute')
    return groups(bitcode(t), new, seed, 7), z


def spoiled(change):
    """The finished change, made wrong afterwards"""
    real_one = irlicht.Schleife.baue

    def baue(s):
        real_one(s)
        w, m = s.w, s.m
        k = next(e for e in w.B[s.ja] if e.code == CALL and m.ruf(e) == 'air.ctz.i32' and m.args(e)[0] == s.t.wert)
        phi = w.B[s.h][0]
        change(s, k, phi, m.d(phi.teile[3][1]))
    return lambda: unittest.mock.patch.object(irlicht.Schleife, 'baue', baue)


def blind(m, *more, **kw):
    D, f, s, LA, anders, helfer = irspur_verschieden(m, *more, **kw)
    return set(), f, s, set(), lambda v, b: False, helfer


irspur_verschieden = irspur.verschieden
WRONG = {
    'takes everything for equal': lambda: unittest.mock.patch.object(irspur, 'verschieden', blind),
    'the number of the group': spoiled(lambda s, k, phi, rest: k.teile.__setitem__(-2, ('v', s.alle))),
    'an entry never goes': spoiled(lambda s, k, phi, rest: rest.teile.__setitem__(1, ('v', s.t.wert))),
    'the entry of the group goes': spoiled(lambda s, k, phi, rest: setattr(rest, 'teile', [('t', phi.wert), ('v', next(v for v, x in s.tafeln.items() if x == s.BITS)), ('x', 12)])),
    'begins with all entries': spoiled(lambda s, k, phi, rest: phi.teile.__setitem__(1, ('s', s.w.konstante(irlicht.ALLE, s.m.wt[s.t.wert][1])))),
}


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
