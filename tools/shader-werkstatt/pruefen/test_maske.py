#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Tests for the rule for masks that hold already (optimierer/irmaske.py). All programs are written by hand for these tests or made up by chance.

  /usr/bin/python3 -I -B tools/shader-werkstatt/pruefen/test_maske.py [--chance NUMBER [FIRST]]

A program works with a mask, puts the same mask into every comparison again and shows some numbers where it holds. Old and new program get the same numbers
and everything they show has to be equal. LLVM also knows values that are not defined. The calculator here follows them the strict way: whatever is
calculated from one is not defined either, only a choice may leave it out. No program may show such a value or go one way or the other because of it, and
a rule made wrong on purpose has to be noticed."""
import collections
import random
import sys
import unittest
import unittest.mock
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(HERE.parent), str(HERE.parent/'optimierer'), str(HERE)]
import irmaske                                                     # noqa: E402
import irneed                                                      # noqa: E402
import irsprung                                                    # noqa: E402
import verbessern                                                  # noqa: E402
from irlocker import BR, SEL                                       # noqa: E402
from test_adresse import bitcode, llvm                             # noqa: E402
from test_zeichnen import HERE_BUFFER, Chance, Run, memory, module, steps           # noqa: E402


def program(*lines):
    return '''target triple = "air64-apple-macosx15.0.0"
define void @main(i32 %l, i32 %k, ptr addrspace(2) %t, ptr addrspace(1) %b, ptr addrspace(1) %out) {
entry:
  %o = alloca i32, align 4
'''+''.join((x if x.endswith(':') else '  '+x)+'\n' for part in lines for x in part.strip().splitlines())+'  ret void\n}\ndeclare i32 @llvm.umin.i32(i32, i32)\n'


class Undefined(Exception):
    pass


class Strict(Run):
    """None = a value that is not defined"""

    def get(s, t, v):
        return None if s.m.wt[v][0] == 'konst' and v not in s.m.konst else super().get(t, v)

    def one(s, e, t):
        if e.code == 19:                                           # the only variable of its own; the number of the value may change
            return 900*HERE_BUFFER
        if e.code == SEL:
            c = s.get(t, e.teile[2][1])
            return None if c is None else s.get(t, e.teile[0 if c & 1 else 1][1])
        if any(s.get(t, v) is None for v in e.werte()):
            if e.wert is None:
                raise Undefined('shown')
            return None
        return super().one(e, t)

    def call(s, e, group):
        if any(s.get(t, v) is None for t in group for v in s.m.args(e)):
            return dict.fromkeys(group)
        return super().call(e, group)

    def __init__(s, *more, **kw):
        try:
            super().__init__(*more, **kw)
        except TypeError as e:                                     # a jump asks None & 1
            raise Undefined('jump') from e


def compare(old, new, seed, runs=12, count=4):
    """None or the first input with which a thread shows something else"""
    r = random.Random(seed)
    for _ in range(runs):
        threads = [(r.choice((t, r.getrandbits(32))), r.randrange(4), 3*HERE_BUFFER, HERE_BUFFER, 2*HERE_BUFFER) for t in range(count)]
        word = memory(r.getrandbits(30), lambda a, q: q.choice((0, 1, 2, 3, 5, 8, 0xffffffff, q.getrandbits(32))))
        a = Strict(old, threads, word, most=20000)
        try:
            b = Strict(new, threads, word, most=20000)
        except Undefined as e:
            return 'not defined: %s' % e, threads
        if a.shows != b.shows:
            return threads, a.shows, b.shows


def count(new, *what):
    t = llvm('llvm-dis', new)
    return tuple(t.count(x) for x in what)


MASKED = '''%m = icmp ugt i32 %l, 3
%x = icmp eq i32 %k, 1
%old = mul i32 %l, 7
%new = add i32 %k, 5
{}
br i1 %m, label %yes, label %end
yes:
store i32 %v, ptr %o, align 4
br label %end
end:'''


class Masks(unittest.TestCase):
    def rule(self, text, **z0):
        new, z = steps(text, 'maske=3', 'Compute')
        for k, v in z0.items():
            self.assertEqual(z[k], v, (dict(z), text, llvm('llvm-dis', new).decode()))
        self.assertIsNone(compare(bitcode(text), new, 1), text)
        return new

    def test_the_mask_holds_where_the_number_is_seen(self):
        new = self.rule(program(MASKED.format('%c = and i1 %m, %x\n%v = select i1 %c, i32 %new, i32 %old')), maske_weg=1)
        self.assertEqual(count(new, b'and i1', b'select'), (0, 1))
        for c in ('%c = and i1 %x, %m', '%c = select i1 %m, i1 %x, i1 false', '%c = select i1 %x, i1 %m, i1 false'):
            self.rule(program(MASKED.format(c+'\n%v = select i1 %c, i32 %new, i32 %old')), maske_weg=0 if c.startswith('%c = select i1 %m') else 1)

    def test_the_other_way_round_with_or(self):
        t = MASKED.replace('br i1 %m, label %yes, label %end', 'br i1 %m, label %end, label %yes')
        self.assertEqual(count(self.rule(program(t.format('%c = or i1 %m, %x\n%v = select i1 %c, i32 %new, i32 %old')), maske_weg=1), b'or i1'), (0,))
        self.rule(program(t.format('%c = and i1 %m, %x\n%v = select i1 %c, i32 %new, i32 %old')), maske_weg=0)

    def test_what_stands_before_the_mask_goes_too(self):
        """w is only seen through the mask, so the old value in it is never seen: the comparison may read the new one right away."""
        t = program('''%m = icmp ugt i32 %l, 3
%new = add i32 %k, 5
%w = select i1 %m, i32 %new, i32 9
%x = icmp ugt i32 %w, 6
%c = and i1 %m, %x
%v = zext i1 %c to i32
store i32 %v, ptr %o, align 4''')
        self.rule(t, weg=1)
        self.assertEqual(steps(t, 'need', 'Compute')[1]['weg'], 0)

    def test_the_same_mask_calculated_twice(self):
        t = program(MASKED.format('%m2 = icmp ugt i32 %l, 3\n%c = and i1 %m2, %x\n%v = select i1 %c, i32 %new, i32 %old'))
        self.rule(t, gleich=1, maske_weg=1)
        self.rule(t.replace('%m2 = icmp ugt i32 %l, 3', '%m2 = icmp ugt i32 %l, 4'), gleich=0, maske_weg=0)
        self.rule(t.replace('%m2 = icmp ugt i32 %l, 3', '%m2 = icmp uge i32 %l, 3'), gleich=0, maske_weg=0)

    def test_the_same_calculation_on_another_way_does_not_count(self):
        t = program('''%m = icmp ugt i32 %l, 3
br i1 %m, label %yes, label %no
yes:
%a = mul i32 %k, 7
store i32 %a, ptr %o, align 4
br label %end
no:
%b1 = mul i32 %k, 7
store i32 %b1, ptr %o, align 4
br label %end
end:
%c = mul i32 7, %k
store i32 %c, ptr %o, align 4''')
        self.rule(t, gleich=0)
        self.rule(t.replace('  br i1 %m, label %yes', '  %d = mul i32 7, %k\n  br i1 %m, label %yes'), gleich=3)

    def test_only_the_very_same_calculation_is_made_once(self):
        for one, two, same in (('add i32 %l, %k', 'add i32 %k, %l', 1), ('mul i32 %l, %k', 'mul i32 %l, %k', 1), ('sub i32 %l, %k', 'sub i32 %l, %k', 1),
                               ('sub i32 %l, %k', 'sub i32 %k, %l', 0), ('shl i32 %l, %k', 'shl i32 %k, %l', 0), ('add i32 %l, %k', 'add nsw i32 %l, %k', 0),
                               ('add i32 %l, %k', 'or i32 %l, %k', 0), ('trunc i32 %l to i16', 'trunc i32 %l to i8', 0),
                               ('sitofp i32 %l to float', 'uitofp i32 %l to float', 0), ('freeze i32 %l', 'freeze i32 %l', 0)):
            t = program(MASKED.format('%v = select i1 %m, i32 %new, i32 %old')+'\n'
                        + ''.join('%{0} = {1}\nstore {2} %{0}, ptr %o, align 4\n'.format(n, c, c.split(' to ')[1] if ' to ' in c else 'i32') for n, c in (('one', one), ('two', two))))
            with self.subTest(one+' | '+two):
                self.assertEqual(steps(t, 'maske=3', 'Compute')[1]['gleich'], same)

    def test_reading_twice_is_not_a_calculation(self):
        """Somebody may have written there in between: this thread, or another one behind a barrier. And volatile wants to be read each time."""
        write = 'store i32 %l, ptr addrspace(1) %p, align 4\n'
        t = program(MASKED.format('%c = and i1 %m, %x\n%v = select i1 %c, i32 %new, i32 %old')+'''
%p = getelementptr inbounds i32, ptr addrspace(1) %b, i64 3
%one = load i32, ptr addrspace(1) %p, align 4
'''+write+'''%two = load i32, ptr addrspace(1) %p, align 4
store i32 %one, ptr %o, align 4
store i32 %two, ptr %o, align 4''')
        for text in (t, t.replace('  '+write, ''), t.replace('  '+write, '').replace('= load i32', '= load volatile i32')):
            new, z = steps(text, 'maske=3', 'Compute')
            self.assertEqual((z['gleich'], z['maske_weg'], count(new, b' load ')), (0, 1, (2,)))

    def test_only_one_side_may_lean_on_the_other(self):
        """The mask p stands in both sides. It may go from one of them, not from both: then nobody would ask for it."""
        t = program('''%p = icmp ugt i32 %l, 3
%q = icmp eq i32 %k, 1
%r = icmp ult i32 %k, 3
%a = and i1 %p, %q
%b1 = and i1 %p, %r
%c = and i1 %a, %b1
%v = zext i1 %c to i32
store i32 %v, ptr %o, align 4''')
        self.rule(t, maske_weg=1)
        with WRONG['both sides lean on each other']():
            new, z = steps(t, 'maske=3', 'Compute')
        self.assertEqual(z['maske_weg'], 2)
        self.assertIsNotNone(compare(bitcode(t), new, 1))
        t = program('''%m = icmp ugt i32 %l, 3
%x = select i1 %m, i32 %k, i32 1
%a = icmp eq i32 %x, 1
%y = select i1 %a, i32 %l, i32 0
%b1 = icmp ugt i32 %y, 2
%c = and i1 %b1, %a
%d = and i1 %c, %m
%v = zext i1 %d to i32
store i32 %v, ptr %o, align 4''')
        self.rule(t)

    def test_a_mask_from_the_round_before_is_not_the_mask_of_this_one(self):
        t = program('''br label %head
head:
%i = phi i32 [ 0, %entry ], [ %j, %head ]
%m = phi i1 [ true, %entry ], [ %m2, %head ]
%s = phi i32 [ 0, %entry ], [ %s2, %head ]
%w = add i32 %i, %l
%x = icmp ult i32 %w, 3
%m2 = and i1 %m, %x
%n = add i32 %s, %k
%s2 = select i1 %m2, i32 %n, i32 %s
%j = add i32 %i, 1
%on = icmp ult i32 %j, 5
br i1 %on, label %head, label %end
end:
store i32 %s2, ptr %o, align 4
%v = zext i1 %m to i32
store i32 %v, ptr %o, align 4''')
        self.rule(t, maske_weg=0)

    def test_a_value_that_is_not_defined_is_not_looked_at(self):
        """Behind a jump the other way leaves a comparison undefined. AND would hand that on, a choice does not."""
        t = program('''%m = icmp ugt i32 %l, 3
%q = icmp ne i32 %k, 2
br i1 %m, label %work, label %meet
work:
%y = icmp eq i32 %k, 1
br label %meet
meet:
%x = phi i1 [ %y, %work ], [ undef, %entry ]
%c = select i1 %m, i1 %x, i1 false
%d = and i1 %c, %q
%e = and i1 %d, %m
%v = zext i1 %e to i32
store i32 %v, ptr %o, align 4''')
        new = self.rule(t)
        self.assertEqual(count(new, b'= and i1', b'= or i1'), (0, 0))

    def test_the_mask_stays_the_mask_when_the_other_side_stands_before_it(self):
        """a goes out of b1, so b2 is asked right away. It stands before a, but it is not defined where the mask does not hold: a has to be asked first."""
        t = program('''%c1 = icmp ugt i32 %l, 3
br i1 %c1, label %work, label %meet
work:
%u0 = add i32 %k, 1
br label %meet
meet:
%u = phi i32 [ %u0, %work ], [ undef, %entry ]
%w = select i1 %c1, i32 %u, i32 9
%b2 = icmp eq i32 %w, 2
%c2 = icmp ult i32 %l, 100
%a = and i1 %c1, %c2
%b1 = and i1 %b2, %a
%v1 = and i1 %a, %b1
%v = zext i1 %v1 to i32
store i32 %v, ptr %o, align 4''')
        self.rule(t, weg=1, maske_weg=1, als_auswahl=1)
        with unittest.mock.patch.object(irmaske, 'als_auswahl', asks_the_earlier):
            self.assertIsNotNone(compare(bitcode(t), steps(t, 'maske=3', 'Compute')[0], 1))

    def test_nothing_to_do_changes_nothing(self):
        t = program('%c = icmp ugt i32 %l, 3\n%d = icmp ugt i32 %k, 3\n%e = and i1 %c, %d\n%v = zext i1 %e to i32\nstore i32 %v, ptr %o, align 4')
        new, z = steps(t, 'maske=3', 'Compute')
        m = module(t, 'Compute')
        self.assertEqual(new, irsprung.schreibe3(m, m.bc))
        new, z = steps(program(MASKED.format('%c = and i1 %m, %x\n%v = select i1 %c, i32 %new, i32 %old')), 'maske=3', 'Fragment')
        self.assertEqual(z, {})                                                       # only programs that calculate

    def test_only_what_a_change_reaches_becomes_a_choice(self):
        """d has nothing to do with the mask that goes. Written as a choice it would only make the program longer."""
        t = program(MASKED.format('%c = and i1 %m, %x\n%v = select i1 %c, i32 %new, i32 %old\n%y = icmp ugt i32 %k, 7\n%d = or i1 %x, %y\n%n = zext i1 %d to i32\nstore i32 %n, ptr %o, align 4'))
        self.assertEqual(count(self.rule(t, maske_weg=1, als_auswahl=0), b'= or i1'), (1,))

    def test_the_older_step_does_what_it_did(self):
        t = program(MASKED.format('%c = and i1 %m, %x\n%v = select i1 %c, i32 %new, i32 %old'))
        self.assertEqual(steps(t, 'need', 'Compute')[1]['maske_weg'], 0)

    def test_it_comes_right_behind_the_step_that_jumps(self):
        for kind, recipe in verbessern.REZEPTE['full'].items():
            self.assertEqual('sprung=32,maske=3,' in recipe, kind.startswith('Compute'), kind)

    def test_programs_made_up_by_chance(self):
        z = collections.Counter()
        for seed in range(150):
            with self.subTest(seed=seed):
                bad, c = by_chance(seed)
                self.assertIsNone(bad)
                z.update(c)
        for k in ('maske_weg', 'weg', 'gleich', 'als_auswahl'):
            self.assertGreater(z[k], 30, k)

    def test_a_rule_made_wrong_is_noticed(self):
        for name, wrong in WRONG.items():
            with self.subTest(name):
                self.assertTrue(any(by_chance(seed, wrong)[0] for seed in range(250)), name)


class MaskChance(Chance):
    """Numbers and masks made up by chance. s.c = the masks that can be used at a place, the last ones most often"""

    def __init__(s, seed):
        super().__init__(seed)
        s.c, s.kept, z = [], [], ['%l', '%k']
        s.mask(z)
        s.some(z, s.r.randint(6, 14))
        s.text = program('\n'.join(s.t), ''.join('store i32 %s, ptr %%o, align 4\n' % v for v in s.r.sample(z, min(len(z), 2))))

    def go(s, name):
        super().go(name)
        if name[0] in 'yn':                                        # one way does not see the masks of the other
            s.c = list(s.kept[-1])

    def pick(s):
        return s.r.choice(s.c[-3:] if s.r.random() < .7 else s.c)

    def mask(s, z):
        w = s.r.random()
        if not s.c or w < .3:
            c = s.ask(z)
        elif w < .75:
            a, b = s.pick(), s.ask(z) if s.r.random() < .6 else s.pick()
            c = s.say(s.r.choice(('and i1 {0}, {1}', 'and i1 {1}, {0}', 'or i1 {0}, {1}', 'select i1 {0}, i1 {1}, i1 false', 'select i1 {0}, i1 true, i1 {1}')).format(a, b))
        elif w < .85:
            c = s.say('xor i1 %s, true' % s.pick())
        elif s.t and s.t[-1].count('icmp'):                        # the same once more
            c = s.say(s.t[-1].split(' = ', 1)[1])
        else:
            c = s.ask(z)
        s.c.append(c)
        return c

    def one(s, z):
        w = s.r.random()
        if w < .3:
            s.mask(z)
        elif w < .6:                                               # mask ? new : old
            old = s.r.choice(z)
            s.calculate(z)
            z.append(s.say('select i1 %s, i32 %s, i32 %s' % (s.pick(), z[-1], old)))
        elif w < .7:
            s.calculate(z)
        elif w < .75:
            s.fetch(z, '%b', 1)
        elif w < .86 and s.deep < 2:
            s.seen(z)
        elif w < .92 and s.deep < 2:
            s.undefined(z)
        elif s.deep < 2:
            s.kept.append(list(s.c))
            (s.branch if w < .96 else s.loop)(z)
            s.c = s.kept.pop()
        else:
            s.calculate(z)

    def seen(s, z):
        """A number is shown where a mask holds. Mostly the mask was put into every comparison on the way there again"""
        s.b += 1
        b, c, z, masks = s.b, s.pick(), list(z), []
        for _ in range(s.r.randrange(4)):
            x, how = s.ask(z[-3:]), s.r.random()
            m = s.r.choice([c, *masks[-1:]])
            if how > .85:                                          # two comparisons with the same mask, put together
                a, x = s.say('and i1 %s, %s' % (m, x)), s.say('and i1 %s, %s' % (m, s.ask(z[-3:])))
                m = a
            masks.append(s.say(('and i1 %s, %s' % s.r.choice(((m, x), (x, m)))) if how < .7 or how > .85 else 'or i1 %s, %s' % (s.say('xor i1 %s, true' % m), x) if how < .8 else 'select i1 %s, i1 %s, i1 false' % (m, x)))
            old = s.r.choice(z[-3:])
            s.calculate(z)
            z.append(s.say('select i1 %s, i32 %s, i32 %s' % (masks[-1], z[-1], old)))
        if masks and s.r.random() < .2:                            # one of these masks is used somewhere else too
            s.c.append(s.r.choice(masks))
        if s.r.random() < .2:
            c = s.pick()                                           # another mask holds there
        s.say('br i1 %s, label %%s%d, label %%f%d' % (c, b, b), new=False)
        s.go('s%d' % b)
        for v in z[-2:]:
            s.say('store i32 %s, ptr %%o, align 4' % v, new=False)
        s.say('br label %%f%d' % b, new=False)
        s.go('f%d' % b)

    def undefined(s, z):
        """A comparison and a number are calculated only where a mask holds, and looked at only through it: what the step sprung leaves behind"""
        s.b += 1
        b, c, before = s.b, s.pick(), s.block
        s.say('br i1 %s, label %%u%d, label %%w%d' % (c, b, b), new=False)
        s.go('u%d' % b)
        x, y = s.ask(z), s.say('add i32 %s, 3' % s.r.choice(z))
        s.say('br label %%w%d' % b, new=False)
        s.go('w%d' % b)
        p = s.say('phi i1 [ %s, %%u%d ], [ undef, %%%s ]' % (x, b, before))
        q = s.say('phi i32 [ %s, %%u%d ], [ undef, %%%s ]' % (y, b, before))
        s.c.append(s.say('select i1 %s, i1 %s, i1 false' % (c, p)))
        z.append(s.say('select i1 %s, i32 %s, i32 %s' % (c, q, s.r.choice(z))))


def by_chance(seed, wrong=None):
    """(None or the first difference, what the rule counted)"""
    t = MaskChance(seed).text
    with (wrong or unittest.mock.MagicMock)():
        new, z = steps(t, 'maske=3', 'Compute')
    return compare(bitcode(t), new, seed), z


real_pairs, real_wanted, real_equal = irneed.masken_paare, irneed.bedarf, irmaske.als_auswahl


class Either:
    """A pair (mask, x) in which each side is x and the other one its mask"""

    def __init__(s, a, b):
        s.sides, s.x = (a, b), None

    def __getitem__(s, i):
        return s if i else s.sides[s.x == s.sides[0]]

    def __eq__(s, v):
        s.x = v
        return v in s.sides
    __hash__ = None


def both_lean(m):
    return {u: Either(*p) for u, p in real_pairs(m).items()}


def wrong_way(m, f, masks=False):
    """x counts where the mask does not hold"""
    if not masks:
        return real_wanted(m, f, masks)
    real_follow = f.folge
    f.folge = lambda c, w: real_follow(c, 1-w) if sys._getframe(1).f_code.co_name == 'einer' and sys._getframe(1).f_locals['u'].code != SEL else real_follow(c, w)
    try:
        return real_wanted(m, f, masks)
    finally:
        del f.folge


def without_a_choice(m, Z, changed, side):
    pass


def asks_the_other(m, Z, changed, side):
    """The choice asks x first and not the mask"""
    real_equal(m, Z, changed, {v: 1-k for v, k in side.items()})


def asks_the_earlier(m, Z, changed, side):
    """The choice takes the side that stands first after the change for the mask"""
    nr = {e.wert: i for i, e in enumerate(m.ein) if e.wert is not None}
    real_equal(m, Z, changed, {e.wert: int(nr.get(e.teile[0][1], 0) > nr.get(e.teile[1][1], 0)) for e in m.ein if e.wert in side})


WRONG = {
    'both sides lean on each other': lambda: unittest.mock.patch.object(irneed, 'masken_paare', both_lean),
    'x counts where the mask does not hold': lambda: unittest.mock.patch.object(irneed, 'bedarf', wrong_way),
    'AND stays AND': lambda: unittest.mock.patch.object(irmaske, 'als_auswahl', without_a_choice),
    'x is asked first': lambda: unittest.mock.patch.object(irmaske, 'als_auswahl', asks_the_other),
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
