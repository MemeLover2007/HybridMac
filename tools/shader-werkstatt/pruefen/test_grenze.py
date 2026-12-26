#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Tests for the rule for the length checks of M3 and M4 (optimierer/irgrenze.py). All programs are written by hand for these tests or made up by chance.

  /usr/bin/python3 -I -B tools/shader-werkstatt/pruefen/test_grenze.py [--chance NUMBER [FIRST]]

Each test calculates a program before and after the rule. With buffers that are long enough everything a thread shows and every place it reads has to be
equal. With buffers that are too short only one thing may be different: a reading at a fixed distance gets what stands there instead of nothing. All
writes go to the same places as before, and a reading at a calculated distance behind the end still gives 0. Whatever is not exactly the known form has
to keep its check, and a rule made wrong on purpose has to be noticed."""
import collections
import json
import random
import sys
import unittest
import unittest.mock
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(HERE.parent), str(HERE.parent/'optimierer'), str(HERE)]
import adrwache                                                    # noqa: E402
import irexakt3                                                    # noqa: E402
import irgrenze                                                    # noqa: E402
import irmarke                                                     # noqa: E402
import irsprung                                                    # noqa: E402
import irzaun3                                                     # noqa: E402
import kette                                                       # noqa: E402
import werkstatt                                                   # noqa: E402
from beweisen import BEWEISE                                       # noqa: E402
from irlocker import CMP, LOAD, STORE                              # noqa: E402
from test_adresse import bitcode, llvm                             # noqa: E402
from test_zeichnen import HERE_BUFFER, Chance, Run, module, steps  # noqa: E402

TABLE, OUT, FIRST, FAR = 2*HERE_BUFFER, 3*HERE_BUFFER, 10, 1 << 16               # the table with the buffers, a buffer without a check, the first buffer of the table
NOWHERE = 'inttoptr (i64 1024 to ptr addrspace(1))'                # that is where the converter sends a write behind the end
HEAD = '''target triple = "air64-apple-macosx15.0.0"
declare i32 @llvm.umin.i32(i32, i32)
declare void @air.set_index_mesh(ptr addrspace(1), i32, i8)
define void @main(i32 %l, i32 %k, ptr addrspace(2) %t, ptr addrspace(1) %out) {
entry:
'''


def entry(name, nr, length=None, space=2, more=''):
    """Start %name.b and length %name.n of a buffer out of the table"""
    return '''  %{0}.e = getelementptr inbounds i8, ptr addrspace(2) %t, i64 {1}
  %{0}.f = bitcast ptr addrspace(2) %{0}.e to ptr addrspace(2)
  %{0}.b = load ptr addrspace(1), ptr addrspace(2) %{0}.f, align 8
  %{0}.q = getelementptr inbounds i8, ptr addrspace({3}) {5}, i64 {2}
  %{0}.n = load {4}i64, ptr addrspace({3}) %{0}.q, align 8
'''.format(name, 24*nr, 16 if length is None else length, space, more, ('%%%s.e' % name) if space == 2 else '%out')


def enough(name, buffer, distance, form):
    """%name.c = "the buffer is long enough", the ways the converter writes it. True when the pointer stands on the left side of the choice."""
    n, k = '%%%s.n' % buffer, int(distance)+3
    text, left = {
        'more': ('  %{0}.i = trunc i64 {1} to i32\n  %{0}.c = icmp ugt i32 %{0}.i, {2}\n', True),
        'at least': ('  %{0}.i = trunc i64 {1} to i32\n  %{0}.c = icmp uge i32 %{0}.i, {3}\n', True),
        'less': ('  %{0}.i = trunc i64 {1} to i32\n  %{0}.c = icmp ult i32 %{0}.i, {3}\n', False),
        'turned': ('  %{0}.i = trunc i64 {1} to i32\n  %{0}.c = icmp ult i32 {2}, %{0}.i\n', True),
        'words': ('  %{0}.i = trunc i64 {1} to i32\n  %{0}.j = lshr i32 %{0}.i, 2\n  %{0}.c = icmp ugt i32 %{0}.j, {4}\n', True),
        'any': ('  %{0}.i = and i64 {1}, 4294967292\n  %{0}.c = icmp eq i64 %{0}.i, 0\n', False),
        'some': ('  %{0}.i = and i64 {1}, 4294967292\n  %{0}.c = icmp ne i64 %{0}.i, 0\n', True)}[form]
    return text.format(name, n, k, k+1, int(distance)//4), left


FORMS = ('more', 'at least', 'less', 'turned', 'words', 'any', 'some')


def choice(name, buffer, left, other='null'):
    p = ('ptr addrspace(1) %%%s.b' % buffer, 'ptr addrspace(1) '+other)
    return '  %{0}.s = select i1 %{0}.c, {1}, {2}\n'.format(name, *(p if left else p[::-1]))


def pointer(name, buffer, distance, form='more', other='null'):
    """%name.p = the address at a fixed distance, checked"""
    text, left = enough(name, buffer, distance, form)
    return text+choice(name, buffer, left, other)+'  %{0}.p = getelementptr inbounds i8, ptr addrspace(1) %{0}.s, i64 {1}\n'.format(name, distance)


def far(name, buffer, number, other='null'):
    """%name.p = the address at a calculated distance, checked. In these programs it never is a multiple of 8, a fixed distance always is."""
    return '''  %{0}.m = shl i32 {2}, 3
  %{0}.o = or i32 %{0}.m, 4
  %{0}.h = lshr i32 %{0}.o, 2
  %{0}.i = trunc i64 %{1}.n to i32
  %{0}.j = lshr i32 %{0}.i, 2
  %{0}.c = icmp ult i32 %{0}.h, %{0}.j
{3}  %{0}.w = zext i32 %{0}.h to i64
  %{0}.p = getelementptr inbounds i32, ptr addrspace(1) %{0}.s, i64 %{0}.w
'''.format(name, buffer, number, choice(name, buffer, True, other))


def load(name, more=''):
    return '  %{0} = load {1}i32, ptr addrspace(1) %{0}.p, align 4\n'.format(name, more)


def show(*values):
    return ''.join('  store i32 %s, ptr addrspace(1) %%out, align 4\n' % v for v in values)


def program(*parts):
    return HEAD+''.join(parts)+'  ret void\n}\n'


class Buffers(Run):
    """Knows the two addresses a check ends at when a buffer is too short"""

    def get(s, t, v):
        return s.value[t][v] if v in s.value[t] else 0 if s.m.null(v) else super().get(t, v) if v in s.m.konst else 1024


def world(seed, lengths):
    """What stands where: the table with starts and lengths, any numbers in the buffers and behind them, nothing below the first one"""
    def read(a, n):
        if a >> 40 == 2:
            nr, at = divmod(a-TABLE, 24)
            return (FIRST+nr)*HERE_BUFFER if at == 0 else lengths[nr] if at == 16 else 0
        return random.Random(seed*1000003+a).getrandbits(n) if a >= HERE_BUFFER else 0
    return read


def threads(r, count=3):
    return [(r.choice((t, 7*t+20, r.randrange(90), 0xffffffff)), r.randrange(90), TABLE, OUT) for t in range(count)]


def places(run):
    """The addresses each thread reads from buffers"""
    return [[a for _, space, a in q if space == 1] for q in run.reads]


def compare(old, new, seed, runs=6, short=False):
    """None or what is different, see above. short: every buffer may end anywhere"""
    r = random.Random(seed)
    for i in range(runs):
        lengths = [r.choice((0, 0, 4, 20, r.randrange(0, 700, 4))) if short else r.randrange(1 << 17, 1 << 18, 4) for _ in range(8)]
        t, read = threads(r), world(seed+i, lengths)
        a, b = (Buffers(p, t, read, most=20000) for p in (old, new))
        if not short:
            if a.shows != b.shows or places(a) != places(b):
                return 'long buffers', lengths, t
            continue
        for q, z in zip(a.shows, b.shows):
            if [x[1] for x in q] != [x[1] for x in z]:
                return 'writes', lengths, t
        for q, z in zip(places(a), places(b)):
            if len(q) != len(z):
                return 'readings', lengths, t
            for x, y in zip(q, z):                                 # only a fixed distance counted from nothing may turn into the same one counted from the buffer
                if x != y and not (x == y & HERE_BUFFER-1 and x <= FAR and x % 8 == 0):
                    return 'readings', lengths, t


def selects(new):
    return llvm('llvm-dis', new).count(b' = select ')


class Lengths(unittest.TestCase):
    def rule(self, text, gone, why=None, kind='Compute', short=True):
        new, z = steps(text, 'grenze', kind)
        self.assertEqual(z['weg'], gone, (dict(z), text))
        if why:
            self.assertGreater(z[why], 0, (dict(z), text))
        if gone:
            self.assertIsNone(compare(bitcode(text), new, 1), text)
            self.assertIsNone(compare(bitcode(text), new, 2, 12, short) if short else None, text)
        else:
            m = module(text, kind)
            self.assertEqual(new, irsprung.schreibe3(m, m.bc))
        return new, z

    def test_every_form_with_a_fixed_distance(self):
        for form in FORMS:
            for kind in ('Compute', 'Fragment', 'Mesh', 'Vertex'):
                new, z = self.rule(program(entry('a', 1), pointer('x', 'a', 0 if form in ('any', 'some') else 40, form), load('x'), show('%x')), 1, kind=kind)
                self.assertEqual(selects(new), 0)
                self.assertNotIn(b'load i64', llvm('llvm-dis', new))                  # nobody needs the length any more
        self.assertEqual(steps(new, 'grenze')[1]['weg'], 0)

    def test_the_length_stays_for_those_who_need_it(self):
        both = program(entry('a', 1), pointer('x', 'a', 40), load('x'), far('y', 'a', '%l'), load('y'), show('%x', '%y'))
        new, z = self.rule(both, 1)
        self.assertEqual((z['gerechnet'], selects(new), llvm('llvm-dis', new).count(b'load i64')), (1, 1, 1))

    def test_a_calculated_distance_behind_the_end_still_gives_nothing(self):
        t = program(entry('a', 1), entry('b', 2), pointer('x', 'a', 40), load('x'), far('y', 'b', '%l'), load('y'), show('%x', '%y'))
        new, _ = self.rule(t, 1)
        for length, l in ((40, 5), (44, 5), (0, 0), (4, 0), (4, 0xffffffff)):
            for p in (bitcode(t), new):
                run = Buffers(p, [(l, 0, TABLE, OUT)], world(5, [0, 400, length]))
                self.assertEqual(run.shows[0][1], ('store', OUT, 0))

    def test_a_number_is_not_a_length(self):
        """A calculated distance compared with a number in the program looks almost the same."""
        for a in ('  %x.c = icmp ult i32 %l, 100\n', '  %x.i = lshr i32 %k, 2\n  %x.c = icmp ugt i32 %x.i, 7\n', '  %x.i = trunc i64 %a.n to i32\n  %x.j = add i32 %x.i, 4\n  %x.c = icmp ugt i32 %x.j, 43\n',
                  '  %x.i = trunc i64 %a.n to i32\n  %x.j = and i32 %x.i, 5\n  %x.c = icmp ugt i32 %x.j, 3\n', '  %x.i = trunc i64 %a.n to i32\n  %x.c = icmp sgt i32 %x.i, 43\n',
                  '  %x.i = trunc i64 %a.n to i32\n  %x.c = icmp ne i32 %x.i, 44\n', '  %x.i = trunc i64 %a.n to i32\n  %x.j = lshr i32 %x.i, %k\n  %x.c = icmp ugt i32 %x.j, 3\n'):
            t = program(entry('a', 1), a, choice('x', 'a', True), '  %x.p = getelementptr inbounds i8, ptr addrspace(1) %x.s, i64 40\n', load('x'), show('%x'))
            self.rule(t, 0, 'gerechnet')

    def test_length_and_start_belong_together(self):
        one = pointer('x', 'a', 40)+load('x')+show('%x')
        self.rule(program(entry('a', 1, length=40), one), 0, 'fremd')                 # the length of the next buffer
        self.rule(program(entry('a', 1, length=8), one), 0, 'fremd')
        self.rule(program(entry('a', 1, more='volatile '), one), 0, 'gerechnet')
        self.rule(program(entry('a', 1, space=1), one), 0, 'gerechnet')              # not constant memory: somebody could write there

    def test_the_choice_has_to_be_the_right_way_round(self):
        for form in FORMS:
            text, left = enough('x', 'a', 0 if form in ('any', 'some') else 40, form)
            self.rule(program(entry('a', 1), text, choice('x', 'a', not left), '  %x.p = getelementptr inbounds i8, ptr addrspace(1) %x.s, i64 40\n', load('x'), show('%x')), 0, 'fremd')

    def test_not_too_far(self):
        for distance, gone in ((FAR-8, 1), (FAR, 0), (1 << 20, 0), (0x7ffffff0, 0)):
            self.rule(program(entry('a', 1), pointer('x', 'a', distance), load('x'), show('%x')), gone, None if gone else 'weit')
        t = program(entry('a', 1), pointer('x', 'a', 40, 'words'), load('x'), show('%x'))
        self.rule(t.replace('%x.j, 10', '%x.j, 17000'), 0, 'weit')
        self.rule(t.replace('%x.j, 10', '%x.j, -2'), 0, 'weit')

    def test_whoever_writes_keeps_the_check(self):
        for form in FORMS:
            for other in ('null', NOWHERE):
                self.rule(program(entry('a', 1), pointer('x', 'a', 0 if form in ('any', 'some') else 40, form, other), '  store i32 %l, ptr addrspace(1) %x.p, align 4\n'), 0)
        for line in ('%y = atomicrmw add ptr addrspace(1) %x.p, i32 1 monotonic', '%y = cmpxchg ptr addrspace(1) %x.p, i32 1, i32 2 monotonic monotonic', 'store ptr addrspace(1) %x.p, ptr addrspace(1) %out, align 8',
                     'call void @air.set_index_mesh(ptr addrspace(1) %x.p, i32 1, i8 0)', '%y = ptrtoint ptr addrspace(1) %x.p to i64', '%y = icmp eq ptr addrspace(1) %x.p, %out',
                     '%y = getelementptr inbounds i8, ptr addrspace(1) %x.p, i64 %a.n\n  %z = load i32, ptr addrspace(1) %y, align 4', 'store i32 1, ptr addrspace(1) %x.s, align 4'):
            self.rule(program(entry('a', 1), pointer('x', 'a', 40), load('x'), show('%x'), '  '+line+'\n'), 0, 'mehr_als_lesen')

    def test_a_write_behind_the_end_goes_where_it_went(self):
        for other in ('null', NOWHERE):
            for place in (pointer('w', 'a', 80, other=other), far('w', 'a', '%k', other)):
                t = program(entry('a', 1), pointer('x', 'a', 40), load('x'), place, '  store i32 %l, ptr addrspace(1) %w.p, align 4\n', show('%x'))
                new, _ = self.rule(t, 1)
                for p in (bitcode(t), new):
                    run = Buffers(p, [(5, 10, TABLE, OUT)], world(5, [0, 60]))
                    self.assertEqual(run.shows[0][0][1:], ((1024 if other != 'null' else 0)+(84 if '.m =' in place else 80), 5))

    def test_every_step_sees_where_a_checked_write_goes(self):
        """The converter calculates the address first and then chooses. An address calculation has no type of its own, so the fixed address has to tell it."""
        for left in (True, False):
            sides = ['ptr addrspace(1) %w.a', 'ptr addrspace(1) '+NOWHERE][::1 if left else -1]
            t = program(entry('a', 1), enough('w', 'a', 40, 'more' if left else 'less')[0], '  %w.a = getelementptr inbounds i8, ptr addrspace(1) %a.b, i64 40\n', '  %w.p = select i1 %w.c, {}, {}\n'.format(*sides),
                        '  store i32 %l, ptr addrspace(1) %w.p, align 4\n')
            m = module(t)
            write = next(e for e in m.ein if e.code == STORE)
            self.assertEqual([look(m, write.teile[0][1]) for look in (irexakt3.raum, adrwache.raum, irmarke.raum, irzaun3._raum)], [1]*4)
            self.rule(t, 0)

    def test_a_pointer_that_goes_on(self):
        two = entry('a', 1)+entry('b', 2)+pointer('x', 'a', 40)+pointer('y', 'b', 8, 'less')
        self.rule(program(two, '  %f = icmp eq i32 %l, 0\n  %z.p = select i1 %f, ptr addrspace(1) %x.p, ptr addrspace(1) %y.p\n', load('z'), show('%z')), 2)
        ways = '  %f = icmp eq i32 %l, 0\n  br i1 %f, label %one, label %two\none:\n  br label %both\ntwo:\n  br label %both\nboth:\n  %z.p = phi ptr addrspace(1) [ %x.p, %one ], [ %y.p, %two ]\n'
        self.rule(program(two, ways, load('z'), show('%z')), 2)
        self.rule(program(two, ways, load('z'), show('%z'), '  store i32 1, ptr addrspace(1) %z.p, align 4\n'), 0, 'mehr_als_lesen')

    def test_what_reads_for_a_good_reason_stays(self):
        """A volatile reading of a buffer is still there afterwards."""
        t = program(entry('a', 1), pointer('x', 'a', 40), load('x', 'volatile '))
        self.assertIn(b'load volatile i32', llvm('llvm-dis', self.rule(t, 1)[0]))

    def test_the_steps_behind_it_find_the_readings(self):
        t = program(entry('a', 1), pointer('x', 'a', 40), load('x'), show('%x'))
        self.assertEqual([steps(t, r)[1]['worte'] for r in ('konst=64', 'grenze,konst=64')], [0, 1])

    def test_only_on_chips_that_have_the_checks(self):
        recipes = json.loads((HERE.parent/'rezepte.json').read_text())
        for recipe in (*recipes['full'].values(), *recipes['careful'].values()):
            self.assertEqual(recipe.split(',')[0], 'grenze')
            self.assertEqual(kette.rezept_fuer(recipe, BEWEISE), recipe[len('grenze,'):])
            self.assertEqual(kette.rezept_fuer(recipe, (*BEWEISE, 'apple9')), recipe)
        run = unittest.mock.Mock(proben=lambda: ())
        for family in (1007, 1008, 1009, 1010):
            run.w.familie = family
            self.assertEqual(werkstatt.Lauf.beweise(run), ('apple9',) if family == 1009 else ())

    def test_programs_made_up_by_chance(self):
        z = collections.Counter()
        for seed in range(150):
            bad, c = by_chance(seed)
            z.update(c)
            self.assertIsNone(bad, (seed, Checks(seed).text))
        for what in ('weg', 'gerechnet', 'mehr_als_lesen', 'fremd', 'weit'):
            self.assertGreater(z[what], 10, dict(z))

    def test_a_wrong_rule_is_noticed(self):
        for name, wrong in WRONG.items():
            self.assertTrue(any(by_chance(seed, wrong)[0] for seed in range(150)), name)


class Checks(Chance):
    """Programs that read and write through checked pointers. What decides about ways and calculated distances never comes out of a fixed reading: with
    short buffers such a number may be another one."""

    def __init__(s, seed):
        super().__init__(seed)
        z = ['%l', '%k']
        s.x = 0
        s.t += [entry('b%d' % i, i, r).rstrip('\n') for i, r in enumerate((None, None, None, 16+24*s.r.randint(1, 2)))]
        s.some(z, s.r.randint(4, 12))
        s.t.append(show(*z[2:][-6:]).rstrip('\n'))
        s.text = HEAD+'\n'.join(s.t)+'\n  ret void\n}\n'

    def ask(s, z):
        return super().ask(['%l', '%k'])

    def one(s, z):
        r, w = s.r, s.r.random()
        if w < .1 and s.deep < 2:
            return s.branch(z)
        if w < .2:
            return s.calculate(z)
        s.x += 1
        n, b, other = 'x%d' % s.x, 'b%d' % r.choice((0, 0, 1, 1, 2, 2, 3)), r.choice(('null', 'null', NOWHERE))
        if w < .7:
            distance, form = r.choice((0, 8, 16, r.randrange(0, 600, 8), 1 << 18 if r.random() < .3 else 64)), r.choice(FORMS)
            s.t.append(pointer(n, b, 0 if form in ('any', 'some') else distance, form, 'null' if w < .5 else other).rstrip('\n'))
        else:
            s.t.append(far(n, b, r.choice(('%l', '%k')), 'null' if w < .88 else other).rstrip('\n'))
        if w < .5 or .7 <= w < .88 or r.random() < .3:
            s.t.append(load(n).rstrip('\n'))
            z.append('%'+n)
        if .5 <= w < .7 or w >= .88:
            s.t.append('  store i32 %s, ptr addrspace(1) %%%s.p, align 4' % (r.choice(z), n))


def by_chance(seed, wrong=None):
    """(None or the first difference, what the rule counted)"""
    t = Checks(seed).text
    with (wrong or unittest.mock.MagicMock)():
        new, z = steps(t, 'grenze', 'Compute')
    return compare(bitcode(t), new, seed, 4) or compare(bitcode(t), new, seed, 8, True), z


real_enough = irgrenze.reicht


def any_number(m, c):
    """The rule takes every comparison with a length for one of a fixed distance."""
    q = real_enough(m, c)
    k = m.d(c)
    if q is None and k.code == CMP:
        place = irgrenze.laenge(m, k.teile[1][1])
        return place and (place[0], True, 0)
    return q


def any_place(m, users, v):
    """The rule sees that nothing is written, but not that the address is calculated."""
    return all(e.code == LOAD or e.code != STORE and any_place(m, users, e.wert) for e in users.get(v, ()))


WRONG = {
    'writes too': lambda: unittest.mock.patch.object(irgrenze, 'nur_gelesen', lambda m, users, v: True),
    'calculated distances too': lambda: unittest.mock.patch.multiple(irgrenze, reicht=any_number, nur_gelesen=any_place),
    'any distance': lambda: unittest.mock.patch.object(irgrenze, 'WEIT', 1 << 30),
    'nothing instead of the buffer': lambda: unittest.mock.patch.object(irgrenze, 'ersetze', to_nothing),
}
real_replace = irgrenze.ersetze


def to_nothing(m, places):
    """The rule keeps the wrong side of the choice."""
    real_replace(m, {w: next(t[1] for t in m.d(w).teile[:2] if t[1] != v) for w, v in places.items()})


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
