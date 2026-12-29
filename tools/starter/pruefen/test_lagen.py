# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Seite "Controls" im Fenster: was welcher Knopf des Spiels wo tut, was eine Taste dort drueckt, und was sich dort auch vom Menue unter F10 waehlen laesst. Kein Spiel.
   /usr/bin/python3 -I -B test_lagen.py"""
import json
import re
import sys
import tempfile
import unittest
from pathlib import Path

HIER = Path(__file__).resolve().parent
sys.path.insert(0, str(HIER.parent))
from kern import controller, f10, lagen, optionen as o, tasten      # noqa: E402
from kern.orte import Orte                                  # noqa: E402

REPO = HIER.parents[2]
PROGRAMM = (REPO/'crates/winmac-hle/src/modules/gameinput.rs').read_text(encoding='utf-8')
MENUE = (REPO/'crates/winmac-hle/src/settings/options.rs').read_text(encoding='utf-8')
VK = {'0x1B': 'Escape', '0xA0': 'LeftShift', '0xA1': 'RightShift', '0x20': 'Space', '0x0D': 'Enter', '0xA2': 'LeftControl', '0x08': 'Backspace', '0x09': 'Tab', '0x26': 'ArrowUp', '0x28': 'ArrowDown',
      '0x25': 'ArrowLeft', '0x27': 'ArrowRight'}
# Noch einmal abgeschrieben, vom Steuerungsschema im Spiel (29.12.2026), nicht aus lagen.py: je Zeile ein Knopf in acht Lagen. "/" trennt druecken, halten und zweimal druecken, "-" tut dort nichts.
# Nur aus Anleitungen: Heavy hit, Leave the engine on, Shout und in Classic Rest, sit down
STEHT_IM_SPIEL = """
          foot                              | aim                | fight                 | car                          | air                | bike                | water              | parachute
LeftStick Walk                              | Walk               | Walk                  | Steer                        | Tilt and roll      | Steer, lean         | Swim               | Steer
RightStick Camera                           | Camera             | Camera                | Camera                       | Camera             | Camera              | Camera             | Camera
LS        Run                               | Run                | -                     | Horn, nitro                  | Landing gear       | Bell                | Swim faster        | -
RS        /Look behind                      | Zoom, throw path   | -                     | Shout/Look behind            | /Look behind       | /Look behind        | /Look behind       | /Look behind
LB        Put weapon away/Weapon wheel      | =foot              | -                     | =foot                        | =foot              | =foot               | =foot              | =foot
RB        Cover                             | Cover/Quick throw  | -                     | Shoot                        | Shoot              | Shoot               | Dive               | Shoot
LT        /Aim                              | /Aim               | /Lock on              | Brake, reverse               | Less thrust, sink  | Brake, back up      | /Keep in view      | Brake left
RT        Shoot                             | Shoot              | Grab                  | Gas                          | More thrust, climb | Pedal               | Shoot              | Brake right
A         Jump, climb                       | -                  | Block, dodge          | Handbrake                    | -                  | Sprint              | Come up            | Open
B         Crouch/Rest, sit down             | Crouch             | -                     | Headlights/Duck              | Turn right         | Hop                 | -                  | -
X         Hit                               | Hit                | Punch, kick/Heavy hit | Hit                          | Turn left          | Hit                 | Hit                | -
Y         Get in, interact                  | Other weapon       | -                     | Get out//Leave the engine on | Get out            | Get off             | -                  | Let go of it
Up        Phone/WAiNK app                   | Zoom in            | -                     | Phone/Interact               | Phone              | Phone/Interact      | -                  | =foot
Down      Show the goal/Quick navigation    | Zoom out           | -                     | =foot                        | =foot              | =foot               | =foot              | =foot
Left      Radio/Radio menu                  | Other shoulder     | -                     | Turn signal/Vehicle menu     | Radio/Vehicle menu | -                   | =foot              | =foot
Right     Set off explosives/Partner        | Set off explosives | -                     | Turn signal/Partner          | /Partner           | /Partner            | /Partner           | /Partner
View      Map                               | Map                | Map                   | Map                          | Map                | Map                 | Map                | Map
Menu      Pause                             | Pause              | Pause                 | Pause                        | Pause              | Pause               | Pause              | Pause
"""
# Was in Classic anders ist
IN_CLASSIC = {'foot': dict(A='Run', B='Hit', X='Jump, climb', LS='Crouch/Rest, sit down'), 'aim': dict(A='Run', B='Hit', X='Jump, climb', LS='Crouch'),
              'fight': dict(A='-', X='Block, dodge', B='Punch, kick/Heavy hit'), 'car': dict(X='Headlights/Duck', B='Hit'), 'air': {},
              'bike': dict(LT='Rear brake, back up', RT='Front brake', A='Pedal, sprint', B='Hit', X='Hop'), 'water': dict(A='Swim faster', B='Hit', X='Come up', LS='-'), 'parachute': {}}
KNOPF = {'LEFT_STICK': 'LS', 'RIGHT_STICK': 'RS', 'LEFT_SHOULDER': 'LB', 'RIGHT_SHOULDER': 'RB', 'UP': 'Up', 'DOWN': 'Down', 'LEFT': 'Left', 'RIGHT': 'Right', 'VIEW': 'View', 'MENU': 'Menu'}


def paare(text):
    """{Taste: Knopf} aus "(0x20, A), (b'C', B)" """
    return {VK.get(vk, vk.strip("b'")): KNOPF.get(k, k) for vk, k in re.findall(r"\((0x\w\w|b'\w'), (\w+)\)", text)}


class Lagen(unittest.TestCase):
    def test_jede_lage_kennt_nur_knoepfe_die_es_gibt(self):
        for k, (titel, wo, default, classic) in lagen.LAGEN.items():
            self.assertIn(wo, ('foot', 'car'))
            self.assertLessEqual(set(default) | set(classic), {*controller.SPIEL, 'LeftStick', 'RightStick'}, k)
            for schema in lagen.SCHEMATA:
                was = lagen.knoepfe(k, schema)
                self.assertLessEqual({'LeftStick', 'RightStick', 'View', 'Menu'}, set(was), (k, schema))
                for knopf, x in was.items():
                    self.assertLessEqual(set(x), {'tap', 'hold', 'twice'})
                    # Zwei Zeilen haben neben dem Controller 214 Punkte: mehr ginge nur kleiner hinein
                    self.assertTrue(x and all(0 < len(text) <= 22 for text in x.values()), (k, knopf, x))
                    self.assertFalse(re.search(r'\b(we|us|our)\b', ' '.join(x.values()), re.I), x)
        self.assertEqual(list(lagen.LAGEN)[0], 'foot')          # damit beginnt das Fenster

    def test_knopf_fuer_knopf_wie_im_spiel(self):
        kopf, *zeilen = STEHT_IM_SPIEL.strip('\n').splitlines()
        orte = [x.strip() for x in kopf.split('|')]
        tafel = {ort: {} for ort in orte}
        for zeile in zeilen:
            knopf, rest = zeile.split(None, 1)
            felder = [x.strip() for x in rest.split('|')]
            self.assertEqual(len(felder), len(orte), zeile)
            for ort, feld in zip(orte, felder):
                tafel[ort][knopf] = felder[0] if feld == '=foot' else feld
        lesbar = lambda x: '/'.join(x.get(w, '') for w in ('tap', 'hold', 'twice')).rstrip('/')
        self.assertEqual({*orte, 'phone'}, set(lagen.LAGEN))
        for ort in orte:
            for schema, anders in (('default', {}), ('classic', IN_CLASSIC[ort])):
                soll = {k: x for k, x in dict(tafel[ort], **anders).items() if x != '-'}
                self.assertEqual({k: lesbar(x) for k, x in lagen.knoepfe(ort, schema).items()}, soll, (ort, schema))

    def test_im_schema_classic_geht_zu_fuss_nichts_verloren(self):
        """Dieselben Handlungen, nur auf anderen Knoepfen"""
        alle = lambda schema: sorted(json.dumps(x, sort_keys=True) for x in lagen.knoepfe('foot', schema).values())
        self.assertEqual(alle('default'), alle('classic'))
        for k in ('fight', 'car', 'water'):
            a, b = ({w for x in lagen.knoepfe(k, s).values() for w in x.values()} for s in lagen.SCHEMATA)
            self.assertEqual(a, b, k)
        self.assertEqual({k for k in lagen.LAGEN if lagen.knoepfe(k, 'default') == lagen.knoepfe(k, 'classic')}, {'air', 'parachute', 'phone'})

    def test_was_das_spiel_nicht_zeigt_fehlt(self):
        """Vom Steuerungsschema im Spiel abgelesen: welcher Knopf dort in welcher Lage nichts tut, in Default und in Classic, und wo er etwas anderes tut, wenn man ihn haelt"""
        alle = {*(k for k in controller.SPIEL if k), 'LeftStick', 'RightStick'}
        nahkampf = {'LS', 'RS', 'LB', 'RB', 'B', 'Y', 'Up', 'Down', 'Left', 'Right'}
        for k, (default, classic) in {'foot': (set(), set()), 'aim': ({'A'}, set()), 'fight': (nahkampf, nahkampf-{'B'} | {'A'}), 'car': (set(), set()), 'air': ({'A'}, {'A'}), 'bike': ({'Left'}, {'Left'}),
                                      'water': ({'B', 'Y', 'Up'}, {'Y', 'Up', 'LS'}), 'parachute': ({'LS', 'B', 'X'}, {'LS', 'B', 'X'})}.items():
            self.assertEqual([alle-set(lagen.knoepfe(k, s)) for s in ('default', 'classic')], [default, classic], k)
        nur_halten = lambda k: {n for n, x in lagen.knoepfe(k, 'default').items() if 'tap' not in x}
        self.assertEqual({k: nur_halten(k) for k in lagen.LAGEN if k != 'phone'}, {'foot': {'RS', 'LT'}, 'aim': {'LT'}, 'fight': {'LT'}, 'car': set(), 'air': {'RS', 'Right'}, 'bike': {'RS', 'Right'},
                                                                                   'water': {'RS', 'LT', 'Right'}, 'parachute': {'RS', 'Right'}})
        self.assertEqual([*lagen.LAGEN], ['foot', 'aim', 'fight', 'car', 'air', 'bike', 'water', 'parachute', 'phone'])

    def test_eine_taste_drueckt_was_das_programm_sagt(self):
        """KNOPF in tasten.py ist die Tabelle aus gameinput.rs, in beiden Schemata und auch mit den Fahrtasten"""
        tafel = lambda name: paare(re.search(r'const %s: \[\(u8, u32\); \d+\] = \[(.*?)\n\];' % name, PROGRAMM, re.S)[1])
        immer, classic = tafel('PC_BUTTONS'), tafel('PC_CLASSIC')
        fahren = [paare(re.search(r'\(%s, true\) => &\[(.*?)\]' % c, PROGRAMM)[1]) for c in ('false', 'true')]
        self.assertEqual((len(immer), len(classic), len(fahren[1])), (21, 6, 4))
        for schema in (0, 1):
            zu_fuss, im_auto = dict(immer, **(classic if schema else {})), dict(immer, **fahren[schema])
            for a, h in tasten.HANDLUNGEN.items():
                soll = tasten.KNOPF[a] if isinstance(tasten.KNOPF[a], str) else tasten.KNOPF[a][schema]
                for t in h.tasten:
                    for wo, tafel_ in (('foot', zu_fuss), ('car', im_auto)):
                        # Enter und Backspace druecken in jedem Schema dasselbe, und was hier fehlt (Maus, W, O, U ...), rechnet das Programm anders
                        if t in tafel_ and tasten.bereich(a) in (wo, 'both'):
                            self.assertEqual(tafel_[t], soll, (a, t, schema))
        self.assertEqual(set(tasten.KNOPF), set(tasten.HANDLUNGEN))

    def test_knoepfe_und_tasten_sagen_dasselbe(self):
        """Wo die Seite beides zeigt, steht zu Fuss und im Auto bei der Taste nichts anderes als bei ihrem Knopf"""
        for a, wo, knopf in (('foot.jump', 'foot', 'A'), ('foot.crouch', 'foot', 'B'), ('car.gas', 'car', 'RT'), ('car.horn', 'car', 'LS'), ('car.lights', 'car', 'B')):
            self.assertIn(lagen.knoepfe(wo, 'default')[knopf]['tap'].split(',')[0], tasten.HANDLUNGEN[a].text)


class AuchHier(unittest.TestCase):
    """Das Schema des Menues unter F10 laesst sich auch auf der Seite waehlen"""
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.orte = Orte({}, Path(d.name).resolve())
        (self.orte.ordner/'auswahl.json').write_text(json.dumps(o.STANDARD))

    def test_dieselben_werte_wie_im_menue(self):
        for name, werte in f10.AUCH_HIER.items():
            zeile = re.search(r'key: "%s".*?choices: &\[(.*?)\],\n' % name, MENUE, re.S)[1]
            self.assertEqual({w for w in werte if w != 'default'}, set(re.findall(r'c\("([^"]+)"', zeile)), name)

    def test_waehlen(self):
        f10.waehlen(self.orte, 'control_scheme', 'classic')
        self.assertEqual(f10.gewaehlt(self.orte, 'control_scheme'), 'classic')
        reihen = {r['id']: r['button'] for g in tasten.anzeige(self.orte)['change']['groups'] for r in g['rows']}
        self.assertEqual((reihen['foot.run'], reihen['foot.jump'], reihen['foot.use']), ('A', 'X', 'Y'))
        z = lagen.dazu(self.orte, {'kinds': 7})
        self.assertEqual((z['kinds'], z['scheme'], z['actions']['foot']['A'], [s['id'] for s in z['schemes']]), (7, 'classic', {'tap': 'Run'}, ['default', 'classic']))
        f10.waehlen(self.orte, 'control_scheme', 'default')
        self.assertEqual((f10.gewaehlt(self.orte, 'control_scheme'), lagen.dazu(self.orte, {})['actions']['foot']['A']['tap']), ('', 'Jump, climb'))
        self.assertFalse(f10.datei(self.orte).exists())         # wie wenn nie jemand etwas gewaehlt haette

    def test_was_nicht_geht(self):
        for name, wert in (('mouse_speed', '2x'), ('control_scheme', ''), ('control_scheme', 'left'), ('upscaler', 'spatial'), ('', '')):
            with self.assertRaises(ValueError):
                f10.waehlen(self.orte, name, wert)
        self.assertFalse(f10.datei(self.orte).exists())


if __name__ == '__main__':
    unittest.main()
