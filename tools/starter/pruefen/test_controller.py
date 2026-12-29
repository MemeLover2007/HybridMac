# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Eigene Einstellungen fuer Controller: gespeichert, geprueft, dem Spiel gesagt. Kein Controller und kein Spiel sind beteiligt.
   /usr/bin/python3 -I -B test_controller.py"""
import contextlib
import io
import itertools
import json
import random
import re
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HIER = Path(__file__).resolve().parent
sys.path.insert(0, str(HIER.parent))
import starter                                              # noqa: E402
from kern import controller, optionen as o, protokoll, tasten, umgebung, zaun      # noqa: E402
from kern.lage import Lage                                  # noqa: E402
from kern.orte import AELTER, Fassung, Orte                 # noqa: E402

REPO = HIER.parents[2]
PROGRAMM = (REPO/'crates/winmac-hle/src/modules/gameinput_padmap.rs').read_text(encoding='utf-8')
EXE = b'MZ WINMAC_CONTROLLER WINMAC_NATIVE_PADS WINMAC_PAD_SETTINGS'


class Mac(unittest.TestCase):
    """Ein Ordner mit Einstellungen und einem Programm, das die Einstellungen kennt"""
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.d = Path(d.name)
        exe = self.d/'probe.exe'
        exe.write_bytes(EXE)
        self.lage = Lage(Orte(dict(hybrid=dict(exe=str(exe))), self.d), dict(geraet=dict(chip='Apple M5', familie=1010, klasse='base', ram_gib=24, macos='27.2.1'), optionen={}))
        self.orte = self.lage.orte
        self.json = self.d/'controller.json'

    def stand(self):
        return controller.lesen(self.orte)[0]

    def stellen(self, *neu):
        controller.umstellen(self.orte, neu)
        return self.stand()

    def starter(self, *worte):
        aus, fehler = io.StringIO(), io.StringIO()
        with mock.patch.object(starter.Lage, 'lesen', return_value=self.lage), contextlib.redirect_stdout(aus), contextlib.redirect_stderr(fehler):
            r = starter.main(list(worte))
        return r, aus.getvalue()+fehler.getvalue()

    def lauf(self, name='20261229-130000-000001_Hybrid_1'):
        """Ein Spiel, das gerade laeuft"""
        run = self.orte.laeufe/name
        run.mkdir(parents=True)
        (run/'Start.json').write_text(json.dumps(dict(starter='WinMac Hybrid')))
        (run/'env.json').write_text('{}')
        return run


class Programm(unittest.TestCase):
    """Beide Seiten nennen alles gleich: Sonst taete ein Knopf im Fenster nichts im Spiel"""
    def liste(self, muster):
        return re.findall(r'"(.*?)"', re.search(muster, PROGRAMM, re.S)[1])

    def test_namen(self):
        self.assertEqual(self.liste(r'const WORDS: \[&str; INPUTS\] = \[(.*?)\];'), list(controller.KNOEPFE))
        self.assertEqual(self.liste(r'const WORDS: \[&str; 5\] = \[(.*?)\];'), list(controller.ARTEN))
        spiel = re.findall(r'^    \("(\w+)", "\w+", ', re.search(r'const BUTTONS: .*?= \[(.*?)\n\];', PROGRAMM, re.S)[1], re.M)
        self.assertEqual(sorted(spiel), sorted(controller.SPIEL))
        werk = re.search(r'const FACTORY: Map = \[(.*?)\];', PROGRAMM)[1].replace('LT', '6').replace('RT', '7').split(', ')
        self.assertEqual(['' if w == 'NOTHING' else spiel[int(w)] for w in werk], list(controller.KNOEPFE.values()))

    def test_regler(self):
        """Jeder Schluessel aus controller.txt kommt im Programm vor, mit denselben Grenzen"""
        self.assertEqual(set(re.findall(r'^                "(\w+)" =>', PROGRAMM, re.M)), {s for s in controller.REGLER if '.' not in s})
        self.assertEqual(set(re.findall(r'Some\(\("(\w+)", side\)\)', PROGRAMM)), {s.partition('.')[0] for s in controller.REGLER if '.' in s})
        for text in ('number(value, 0.0, 0.4)', 'number(v, -0.3, 0.3)', 'number(v, 0.5, 1.0)', 'number(value, 0.0, 100.0)', 'env::var_os("WINMAC_PAD_SETTINGS")'):
            self.assertIn(text, PROGRAMM)

    def test_bruecke(self):
        """Die Bruecke zaehlt die Arten so, wie das Programm sie liest"""
        m = (REPO/'tools/macos/dualsense.m').read_text(encoding='utf-8')
        self.assertIn('enum { DS_KIND_DUALSENSE = 1, DS_KIND_DUALSHOCK4, DS_KIND_XBOX, DS_KIND_NINTENDO, DS_KIND_OTHER };', m)

    def test_handlungen(self):
        """Ein Text je Knopf des Spiels, der kurze passt in die schmale Leiste. Kennt tasten.py die Handlungen, stehen hier dieselben Texte"""
        alle = controller.handlungen()
        self.assertEqual(set(alle), {*controller.SPIEL, 'LeftStick', 'RightStick'})
        self.assertEqual([(k, w) for k, z in alle.items() for n, w in z.items() if not w or n.endswith('short') and len(w) > 12], [])
        self.assertEqual((alle['LT']['car_short'], alle['RT']['car'], alle['LT']['foot'], alle['RT']['foot']), ('Brake', 'Gas', 'Aim', 'Shoot'))
        self.assertEqual({x for paar in controller.TUT.values() for x in paar}, set(controller.TEXTE))
        for kennung in controller.TEXTE if hasattr(tasten, 'HANDLUNGEN') else ():
            self.assertEqual((controller.TEXTE[kennung][0], controller.TEXTE[kennung][-1]), (tasten.text_von(kennung), tasten.kurztext(kennung)))


class Speichern(Mac):
    def test_nichts_umgestellt(self):
        """Ohne eigene Einstellungen gibt es keine Datei, und dem Spiel wird nichts gesagt"""
        self.assertEqual((controller.lesen(self.orte), controller.fuers_spiel({})), (({}, False), ''))
        for art in controller.ARTEN:
            self.assertEqual(controller.knapp({s: w[1] for s, w in controller.REGLER.items()}), {})
        self.assertEqual(self.stellen('dualsense.both.South=A', 'dualsense.vibration=100', 'xbox.light=auto', 'xbox.dead.left='), {})
        self.assertFalse(self.json.exists())

    def test_umstellen_und_zurueck(self):
        self.assertEqual(self.stellen('dualsense.both.R1=RT', 'dualsense.R2=RB', 'dualsense.vibration=80', 'dualsense.light=#00a0ff'),
                         dict(dualsense={'both.R1': 'RT', 'both.R2': 'RB', 'vibration': 80, 'light': '#00A0FF'}))
        self.assertEqual(json.loads(self.json.read_text()), dict(format=1, kinds=dict(dualsense=dict(buttons=dict(both=dict(R1='RT', R2='RB')), vibration=80, light='#00A0FF'))))
        self.assertEqual(self.stellen('xbox.car.South='), dict(dualsense={'both.R1': 'RT', 'both.R2': 'RB', 'vibration': 80, 'light': '#00A0FF'}, xbox={'car.South': ''}))
        self.assertEqual(self.stellen('dualsense.both.R1=factory', 'dualsense.light=factory'), dict(dualsense={'both.R2': 'RB', 'vibration': 80}, xbox={'car.South': ''}))
        controller.zuruecksetzen(self.orte, 'dualsense')
        self.assertEqual(self.stand(), dict(xbox={'car.South': ''}))
        controller.zuruecksetzen(self.orte)
        self.assertEqual((self.stand(), self.json.exists()), ({}, False))

    def test_ueberall_gilt_ueberall(self):
        """Was ein Knopf ueberall tun soll, nimmt weg, was er zu Fuss oder im Auto Eigenes tat, ausser es steht in demselben Zug"""
        self.stellen('dualsense.foot.R1=A', 'dualsense.car.R1=B', 'dualsense.car.L1=B')
        self.assertEqual(self.stellen('dualsense.both.R1=X')['dualsense'], {'both.R1': 'X', 'car.L1': 'B'})
        self.assertEqual(self.stellen('dualsense.car.R1=Y', 'dualsense.both.R1=RT')['dualsense'], {'both.R1': 'RT', 'car.R1': 'Y', 'car.L1': 'B'})
        # Ab Werk nur zu Fuss: Das ist anders als ueberall, also steht es da
        self.assertEqual(self.stellen('dualsense.foot.R1=RB')['dualsense'], {'both.R1': 'RT', 'foot.R1': 'RB', 'car.R1': 'Y', 'car.L1': 'B'})
        self.assertEqual(self.stellen('dualsense.both.R1=factory')['dualsense'], {'car.L1': 'B'})

    def test_was_nicht_geht_aendert_nichts(self):
        self.stellen('dualsense.both.R1=RT')
        vorher = self.json.read_bytes()
        for falsch in ('dualsense.both.R1=RQ', 'dualsense.both.R9=A', 'gamecube.both.R1=A', 'dualsense.both.R1', 'dualsense', '', 'dualsense.=1', 'dualsense.all.R1=A', 'dualsense.vibration=101',
                       'dualsense.vibration=-1', 'dualsense.vibration=laut', 'dualsense.vibration=nan', 'dualsense.vibration=inf', 'dualsense.vibration=', 'dualsense.light=blue', 'dualsense.light=#12345',
                       'dualsense.light=#1234567', 'dualsense.light=#12345\n', 'dualsense.rest=0,0,0', 'dualsense.rest=0,0,0,0.5', 'dualsense.reach=0.4,1', 'dualsense.dead.left=0.5', 'dualsense.swap=maybe',
                       'dualsense.laser=factory'):
            with self.subTest(falsch), self.assertRaises(ValueError) as e:
                self.stellen('dualsense.both.L1=A', falsch)
            self.assertRegex(str(e.exception), r'^[A-Z"].*\.$')
            self.assertEqual(self.json.read_bytes(), vorher, falsch)

    def test_kaputt_oder_von_spaeter(self):
        """Nie ein Absturz: Was nicht zu lesen ist, gilt wie ab Werk, und was hier niemand kennt, stoert den Rest nicht"""
        for text in ('', '{', '[]', '7', 'null', '{"format": 2, "kinds": {}}', '{"kinds": {}}', '{"format": 1}', '{"format": 1, "kinds": []}', '{"format": 1, "kinds": 3}', '['*20000, '\ufeff{}'):
            self.json.write_text(text, encoding='utf-8')
            self.assertEqual(controller.lesen(self.orte), ({}, True), text[:40])
            self.assertEqual(controller.anzeige(self.lage, o.STANDARD)['note'], controller.UNLESBAR)
        self.json.write_bytes(b'\xff\xfe\x00')
        self.assertEqual(controller.lesen(self.orte), ({}, True))
        gut = dict(buttons=dict(both=dict(R1='RT', R9='A', L1='Laser', L2=7, R2=['A'], L3=None), foot=[], air=dict(R1='A')), sticks=dict(swap='yes', invert=True, dead=[0.1], rest=[0, 0, 0], reach=[1, 0.9], glide=1),
                   vibration=True, triggers=dict(resist=dict(left=30, right='hart', up=1), buzz=50, up=1), light=7, smell='rose')
        self.json.write_text(json.dumps(dict(format=1, new=1, kinds=dict(dualsense=gut, gamecube=gut, xbox=[], other=None))))
        self.assertEqual(controller.lesen(self.orte), (dict(dualsense={'both.R1': 'RT', 'both.L3': '', 'invert': True, 'reach': [1, 0.9], 'resist.left': 30, 'buzz': 50}), False))
        self.json.unlink()
        self.json.mkdir()
        self.assertEqual(controller.lesen(self.orte), ({}, True))

    def test_viele_zufaellige(self):
        """Was gespeichert wird, kommt genauso zurueck, und das Spiel bekommt dasselbe gesagt"""
        r = random.Random(7)
        for _ in range(300):
            neu = ['%s.%s.%s=%s' % (r.choice(list(controller.ARTEN)), r.choice(controller.WO), r.choice(list(controller.KNOEPFE)), r.choice(('', *controller.SPIEL))) for _ in range(r.randrange(8))]
            neu += ['%s.%s' % (r.choice(list(controller.ARTEN)), r.choice(('swap=1', 'invert=0', 'dead.left=0.123456', 'dead.right=0', 'rest=0.01,-0.02,0,0.3', 'reach=0.9,1', 'vibration=33', 'buzz=0',
                                                                          'resist.left=1', 'trigger=0', 'trigger=on', 'rumble=off', 'light=off', 'light=#ABCDEF'))) for _ in range(r.randrange(5))]
            stand = self.stellen(*neu)
            self.assertEqual(stand, {a: controller.knapp(e) for a, e in stand.items()})
            wieder = {}
            for zeile in controller.fuers_spiel(stand).splitlines():
                art, s, wert = controller.zerlegen(zeile)
                wieder.setdefault(art, {})[s] = controller.pruefen(s, wert)
            self.assertEqual(wieder, stand)

    def test_fuers_spiel(self):
        stand = self.stellen('dualsense.both.R1=RT', 'dualsense.foot.South=none', 'dualsense.dead.left=0.12', 'dualsense.dead.right=0', 'dualsense.rest=0.01,0,-0.02,0', 'dualsense.swap=on',
                             'dualsense.resist.left=30', 'dualsense.light=#0040FF', 'nintendo.vibration=0')
        self.assertEqual(controller.fuers_spiel(stand).splitlines(), [
            'dualsense.both.R1=RT', 'dualsense.foot.South=', 'dualsense.swap=1', 'dualsense.dead.left=0.12', 'dualsense.dead.right=0', 'dualsense.rest=0.01,0,-0.02,0', 'dualsense.resist.left=30',
            'dualsense.light=#0040FF', 'nintendo.vibration=0'])
        # Vier Stellen, und das Spiel bekommt dieselben, die gemerkt sind
        stand = self.stellen('xbox.rest=0.012345,-0.00004,0,0', 'xbox.dead.left=0.123456', 'dualsense.R1=RT')
        self.assertEqual(stand['xbox'], {'dead.left': 0.1235, 'rest': [0.0123, 0, 0, 0]})
        self.assertIn('xbox.dead.left=0.1235\nxbox.rest=0.0123,0,0,0\n', controller.fuers_spiel(stand))

    def test_vibration_und_trigger_abschalten(self):
        """Zwei Schalter je Art. Wie stark es war, bleibt gemerkt, und ab Werk sind die Trigger sanft: so stark wie im Programm"""
        werk = {s: w[1] for s, w in controller.REGLER.items()}
        self.assertEqual([werk[s] for s in ('rumble', 'vibration', 'trigger')], [True, 100, True])
        self.assertIn('Out { vibration: 1.0, buzz: BUZZ, resist: [RESIST; 2], light: Light::Auto, rumbles: true, triggers: true }', PROGRAMM)
        # Wie stark die Trigger ab Werk sind, steht an einer Stelle, und Programm und Starter lesen dieselbe Datei
        self.assertIn('include_str!("../../../../tools/starter/kern/trigger.json")', PROGRAMM)
        stark = json.loads((REPO/'tools/starter/kern/trigger.json').read_text(encoding='utf-8'))
        self.assertEqual((werk['resist.left'], werk['resist.right'], werk['buzz']), (stark['resist'], stark['resist'], stark['buzz']))
        self.assertEqual({type(z) for z in stark.values()}, {int})
        self.stellen('dualsense.resist.left=60', 'dualsense.vibration=80')
        aus = self.stellen('dualsense.trigger=off', 'dualsense.rumble=off')
        self.assertEqual(aus, dict(dualsense={'rumble': False, 'vibration': 80, 'trigger': False, 'resist.left': 60}))
        self.assertEqual(json.loads(self.json.read_text())['kinds'], dict(dualsense=dict(rumble=False, vibration=80, triggers=dict(on=False, resist=dict(left=60)))))
        self.assertEqual(controller.fuers_spiel(aus), 'dualsense.rumble=0\ndualsense.vibration=80\ndualsense.trigger=0\ndualsense.resist.left=60\n')
        self.assertEqual(self.stellen('dualsense.trigger=on', 'dualsense.rumble=1'), dict(dualsense={'vibration': 80, 'resist.left': 60}))
        for falsch in ('dualsense.trigger=', 'dualsense.rumble=2', 'dualsense.trigger=true'):
            with self.subTest(falsch), self.assertRaises(ValueError):
                self.stellen(falsch)


    def test_was_frueher_dauernd_war(self):
        """Unter triggers/left und right stand einmal, wie fest die Trigger dauernd sind. Das ist kein Wunsch fuer das, was im Spiel passiert; alles andere daneben gilt weiter"""
        for links, rechts in ((20, 20), (60, 0)):
            self.json.write_text(json.dumps(dict(format=1, kinds=dict(dualsense=dict(vibration=80, triggers=dict(left=links, right=rechts, on=False)), xbox=dict(triggers=dict(left=links))))))
            self.assertEqual(controller.lesen(self.orte), (dict(dualsense={'vibration': 80, 'trigger': False}), False))
        self.stellen('dualsense.trigger=on')
        self.assertEqual(json.loads(self.json.read_text())['kinds'], dict(dualsense=dict(vibration=80)))        # und mit der naechsten Aenderung ist es weg


class ImSpiel(Mac):
    def umgebung(self, **wahl):
        return umgebung.bauen(dict(o.STANDARD, console='s', fsr4='off', **wahl), self.lage, self.d/'lauf')

    def test_umgebung(self):
        """Der Schalter steht da, sobald ein Controller gewaehlt ist und das Programm ihn kennt, auch wenn nichts umgestellt ist. Sonst aendert sich an der Umgebung nichts"""
        soll = umgebung.win(self.d/'lauf/controller.txt')
        self.assertEqual([self.umgebung(controller=c)[0].get('WINMAC_PAD_SETTINGS') for c in ('dualsense', 'xbox', 'keyboard')], [soll, soll, None])
        self.assertNotIn('WINMAC_PAD_SETTINGS', umgebung.bauen(o.STANDARD, self.lage)[0])      # die Werkstatt fragt ohne einen Lauf
        ohne = self.umgebung()
        self.stellen('dualsense.both.R1=RT', 'dualsense.vibration=80')
        mit = self.umgebung()
        self.assertEqual((mit[0], ohne[1]['pad'], mit[1]['pad']), (ohne[0], '', 'DualSense: 1 button of your own, vibration 80 %'))
        self.assertEqual(self.umgebung(controller='keyboard')[1]['pad'], '')
        self.orte.hybrid.exe.write_bytes(EXE.replace(b'WINMAC_PAD_SETTINGS', b''))
        self.lage = Lage(self.orte, dict(geraet=self.lage.geraet, optionen={}))
        alt = self.umgebung()
        self.assertEqual({n: w for n, w in mit[0].items() if alt[0].get(n) != w}, {'WINMAC_PAD_SETTINGS': soll})
        self.assertEqual(alt[1]['pad'], '')

    def test_fassung(self):
        for inhalt, soll in ((b'..', AELTER), (EXE, '')):
            self.orte.hybrid.exe.write_bytes(inhalt)
            self.assertEqual(self.orte.hybrid.ohne_controller(), soll)
        self.assertEqual(Fassung({}).ohne_controller(), '')

    def test_laufendes_spiel(self):
        """Eine Aenderung geht auch in das Spiel, das gerade laeuft, in einem Zug. In einen Lauf, der zu Ende ist oder ohne das begann, wird nichts geschrieben"""
        run = self.lauf()
        self.stellen('dualsense.both.R1=RT')
        controller.mitgeben(self.orte, run)
        text = run/'controller.txt'
        self.assertEqual(text.read_text(), 'dualsense.both.R1=RT\n')
        self.stellen('dualsense.both.R1=LT')
        self.assertEqual(text.read_text(), 'dualsense.both.R1=RT\n')          # es laeuft keins
        with mock.patch('kern.lauf.belegt', return_value=True):
            self.stellen('dualsense.both.R1=LB')
            self.assertEqual(text.read_text(), 'dualsense.both.R1=LB\n')
            self.assertEqual(controller.anzeige(self.lage, o.STANDARD)['note'], controller.SOFORT)
            controller.zuruecksetzen(self.orte)
            self.assertEqual(text.read_text(), '')
            text.unlink()
            self.stellen('dualsense.both.R1=LB')
            self.assertFalse(text.exists())
            self.assertEqual(controller.anzeige(self.lage, o.STANDARD)['note'], controller.ERST_DANN)
            text.touch()
            (run/'Ende.json').write_text('{}')
            self.stellen('dualsense.both.R1=LT')
            self.assertEqual(text.read_text(), '')
        self.assertEqual(sorted(p.name for p in run.iterdir()), ['Ende.json', 'Start.json', 'controller.txt', 'env.json'])

    def test_welches_spiel(self):
        """Von mehreren Laeufen ist es der neueste. Einem, der gerade erst anfaengt, sagt niemand nach, er kenne die Einstellungen nicht"""
        alt, neu = self.lauf(), self.lauf('20261229-140000-000001_Hybrid_1')
        for run in (alt, neu):
            controller.mitgeben(self.orte, run)
        with mock.patch('kern.lauf.belegt', return_value=True):
            self.stellen('dualsense.both.R1=LB')
            self.assertEqual([(run/'controller.txt').read_text() for run in (alt, neu)], ['', 'dualsense.both.R1=LB\n'])
            (neu/'controller.txt').unlink()
            self.assertEqual(controller.anzeige(self.lage, o.STANDARD)['note'], controller.ERST_DANN)
            (neu/'env.json').unlink()
            self.assertNotEqual(controller.anzeige(self.lage, o.STANDARD)['note'], controller.ERST_DANN)

    def test_in_einem_zug(self):
        """Das Spiel liest nie eine halbe Datei: Wer die alte offen hat, liest sie zu Ende. Geht das Schreiben nicht, bleibt die alte, und nichts liegt herum"""
        datei = self.d/'x.txt'
        controller.in_einem_zug(datei, 'alt\n')
        with datei.open() as offen:
            controller.in_einem_zug(datei, 'neu\n')
            self.assertEqual((offen.read(), datei.read_text()), ('alt\n', 'neu\n'))
        with mock.patch('os.replace', side_effect=OSError), self.assertRaises(OSError):
            controller.in_einem_zug(datei, 'halb')
        self.assertEqual((datei.read_text(), [p.name for p in self.d.glob('x.txt*')]), ('neu\n', ['x.txt']))

    def test_zaun(self):
        """Das Spiel darf in seinem Laufordner genau diese Datei lesen"""
        self.assertIn('(*dateien, pts, run/controller.FUERS_SPIEL)', Path(zaun.__file__).read_text(encoding='utf-8'))

    def test_im_log(self):
        """Das Protokoll sagt, wie viele Knoepfe eigene sind, und die Regler"""
        stand = self.stellen('dualsense.both.R1=RT', 'dualsense.car.R1=A', 'dualsense.car.L1=', 'dualsense.invert=1', 'dualsense.rest=0.1,0,0,0', 'dualsense.dead.left=0.1', 'dualsense.resist.right=60',
                             'dualsense.buzz=0', 'dualsense.light=#112233', 'xbox.light=off', 'xbox.swap=1')
        satz = ('DualSense: 2 buttons of your own, camera turned over, sticks calibrated, dead zones of your own, trigger vibration 0 %%, triggers %d %% and 60 %% strong, light of your own; '
                'Xbox controller: sticks swapped, light off') % controller.STARK['resist']
        self.assertEqual((controller.zusammen(stand), controller.zusammen({})), (satz, ''))
        aus = self.stellen('xbox.rumble=off', 'xbox.vibration=50', 'dualsense.trigger=off', 'dualsense.vibration=70')
        self.assertRegex(controller.zusammen(aus), r'^DualSense: .*, vibration 70 %, triggers off, light of your own; Xbox controller: sticks swapped, vibration off, light off$')
        self.assertIn("own_controller=angaben.get('pad') or ''", Path(protokoll.__file__).read_text(encoding='utf-8'))
        self.assertIn('winmac_hle::modules::gameinput=info', umgebung.LOG.split(','))        # und das Programm sagt es noch einmal selbst


class ImFenster(Mac):
    def zustand(self, *worte):
        r, aus = self.starter('state', '--json', *worte)
        self.assertEqual(r, 0, aus)
        return json.loads(aus)['controller']

    def test_ab_werk(self):
        z = self.zustand()
        self.assertEqual((z['blocked'], z['own'], z['note'], list(z['kinds'])), ('', [], controller.SOFORT, list(controller.ARTEN)))
        for art, k in z['kinds'].items():
            self.assertEqual((k['changed'], k['missing'], k['vibration'], k['light'], k['dead'], k['rest'], k['reach']), (0, dict(foot=[], car=[]), 100, 'auto', dict(left=None, right=None), [0]*4, [1, 1]), art)
            stark = controller.STARK
            self.assertEqual((k['rumble'], k['trigger'], k['resist'], k['buzz']), (True, True, dict(left=stark['resist'], right=stark['resist']), stark['buzz']), art)
            self.assertEqual({n: (b['foot'], b['car'], b['menu'], b['changed']) for n, b in k['buttons'].items()}, {n: (w, w, w, False) for n, w in controller.KNOEPFE.items()})
        beschriftet = lambda art: [z['kinds'][art]['buttons'][n]['label'] for n in ('South', 'East', 'West', 'North', 'R2', 'Create')]
        self.assertEqual([beschriftet(a) for a in ('dualsense', 'xbox', 'nintendo')],
                         [['Cross', 'Circle', 'Square', 'Triangle', 'R2', 'Create'], ['A', 'B', 'X', 'Y', 'RT', 'View'], ['B', 'A', 'Y', 'X', 'ZR', '−']])

    def test_umstellen(self):
        z = self.zustand('--pad', 'dualsense.both.R1=RT', '--pad', 'dualsense.both.R2=RB', '--pad', 'dualsense.car.South=', '--pad', 'dualsense.dead.right=0.2')
        k = z['kinds']['dualsense']
        self.assertEqual((z['own'], k['changed'], k['missing'], k['dead']), (['dualsense'], 3, dict(foot=[], car=['A']), dict(left=None, right=0.2)))
        self.assertEqual({n: b for n, b in k['buttons'].items() if b['changed']}, {
            'South': dict(foot='A', car='', menu='A', factory='A', label='Cross', changed=True), 'R1': dict(foot='RT', car='RT', menu='RT', factory='RB', label='R1', changed=True),
            'R2': dict(foot='RB', car='RB', menu='RB', factory='RT', label='R2', changed=True)})
        self.assertEqual(self.zustand()['kinds']['dualsense'], k)          # es ist gemerkt
        self.assertEqual(self.zustand('--pad-reset', 'xbox')['own'], ['dualsense'])
        self.assertEqual(self.zustand('--pad-reset')['own'], [])
        # Die uebrigen Einstellungen wissen nichts davon: Eine fruehere Fassung lehnte auswahl.json sonst ab
        self.zustand('--pad', 'xbox.swap=1', '--choice', '{"hud": "off"}', '--save')
        self.assertEqual(set(json.loads((self.d/'auswahl.json').read_text())), set(o.STANDARD))

    def test_zurueck_und_umstellen_in_einem_zug(self):
        """Zuerst wie ab Werk, dann das Neue. Geht etwas davon nicht, ist gar nichts geaendert, auch nichts zurueckgenommen"""
        self.stellen('dualsense.R1=RT', 'xbox.swap=1')
        vorher = self.json.read_bytes()
        for worte in (('--pad-reset', 'dualsense', '--pad', 'dualsense.L1=Laser'), ('--pad-reset', '--pad', 'dualsense.L1=Laser'), ('--pad-reset', 'gamecube', '--pad', 'dualsense.L1=LT')):
            with self.subTest(worte), self.assertRaises(ValueError):
                self.starter('state', '--json', *worte)
            self.assertEqual(self.json.read_bytes(), vorher)
        self.assertEqual(self.zustand('--pad-reset', 'dualsense', '--pad', 'dualsense.L1=LT')['kinds']['dualsense']['changed'], 1)
        self.assertEqual(self.stand(), dict(dualsense={'both.L1': 'LT'}, xbox={'swap': True}))

    def test_im_menue_zaehlt_nur_ueberall(self):
        """Wer zu Fuss oder im Auto etwas umstellt, findet sich in Menues und auf der Karte weiter zurecht"""
        z = self.zustand('--pad', 'dualsense.foot.South=X', '--pad', 'dualsense.car.South=Y', '--pad', 'dualsense.both.East=X')['kinds']['dualsense']['buttons']
        self.assertEqual([(z[k]['foot'], z[k]['car'], z[k]['menu']) for k in ('South', 'East')], [('X', 'Y', 'A'), ('X', 'X', 'X')])

    def test_touchpad_nur_wo_es_eins_gibt(self):
        """Auf dem DualSense ist die Karte auch der Druck aufs Touchpad. Ein Xbox-Controller hat keins"""
        z = self.zustand('--pad', 'dualsense.both.Create=', '--pad', 'xbox.both.Create=')
        self.assertEqual([z['kinds'][a]['missing']['foot'] for a in ('dualsense', 'xbox')], [[], ['View']])

    def test_aufdruck(self):
        """Auf dem DualShock 4 heisst der kleine Knopf links Share, auf dem DualSense Create"""
        self.assertEqual([controller.aufdruck(a, 'Create') for a in controller.ARTEN], ['Create', 'Share', 'View', '−', 'Small left button'])

    def test_wo_es_nicht_geht(self):
        self.assertEqual(self.zustand('--choice', '{"controller": "keyboard"}')['note'], controller.TASTATUR)
        self.orte.hybrid.exe.write_bytes(b'MZ')
        self.lage = Lage(self.orte, dict(geraet=self.lage.geraet, optionen={}))
        self.assertEqual(self.zustand()['blocked'], AELTER)
        with self.assertRaises(ValueError) as e:
            starter.controller_stellen(self.lage, o.STANDARD, ['dualsense.both.R1=RT'], None)
        self.assertEqual((str(e.exception), self.json.exists()), (AELTER, False))
        self.assertEqual(controller.gesperrt(self.lage, dict(o.STANDARD, version='original')), controller.ORIGINAL)


class ImTerminal(Mac):
    def test_zeigen_setzen_zuruecknehmen(self):
        r, aus = self.starter('controller')
        self.assertEqual((r, self.json.exists()), (0, False))
        self.assertRegex(aus, r'(?m)^  Cross +South +Jump +Handbrake$')
        self.assertRegex(aus, r'(?m)^  R2 +R2 +Shoot +Gas$')
        self.assertNotIn('Back button', aus)
        self.assertNotIn('*', aus)
        r, aus = self.starter('controller', 'set', 'dualsense.R1', 'RT')
        self.assertEqual(r, 0)
        self.assertRegex(aus, r'(?m)^\* R1 +R1 +Shoot +Gas$')
        self.assertIn('No button does this on foot now: Cover\n', aus)
        self.assertIn('No button does this in a car now: Shoot\n', aus)
        self.assertEqual(self.stand(), dict(dualsense={'both.R1': 'RT'}))
        self.starter('controller', 'set', 'xbox.car.Paddle1', 'RT')
        self.starter('controller', 'set', 'xbox.vibration', '50')
        r, aus = self.starter('controller', 'show', 'xbox')
        self.assertRegex(aus, r'(?m)^\* Paddle1 +Paddle1 +nothing +Gas$')
        self.assertRegex(aus, r'(?m)^\* vibration +50$')
        self.starter('controller', 'set', 'xbox.R1', 'none')
        self.assertEqual(self.stand()['xbox']['both.R1'], '')
        self.starter('controller', 'reset', 'xbox')
        self.assertEqual(self.stand(), dict(dualsense={'both.R1': 'RT'}))
        self.starter('controller', 'set', 'dualsense.R1', 'factory')
        self.assertEqual(self.stand(), {})

    def test_fehler(self):
        for satz, *worte in (('Say what', 'set'), ('Say what', 'set', 'dualsense.R1'), ('A button can be', 'set', 'dualsense.R1', 'Laser'), ('That is written like', 'set', 'R1', 'RT'),
                             ('There is no kind', 'reset', 'gamecube'), ('There is no kind', 'show', 'gamecube')):
            with self.subTest(worte), self.assertRaisesRegex(ValueError, '^'+satz):       # starter.py macht daraus einen Satz
                self.starter('controller', *worte)
            self.assertFalse(self.json.exists())

    def test_einen_knopf_zurueck(self):
        """Wer einen Knopf zuruecknehmen will, verliert nicht alles andere an diesem Controller"""
        for name, rest in (('dualsense.R1', {'both.L1': 'LT', 'vibration': 50}), ('dualsense.car.R1', {'both.R1': 'RT', 'both.L1': 'LT', 'vibration': 50}), ('dualsense.vibration', {'both.R1': 'RT', 'both.L1': 'LT', 'car.R1': 'A'}),
                           ('dualsense.R9', None), ('dualsense.', None), ('dualsense', {})):
            with self.subTest(name):
                controller.zuruecksetzen(self.orte)
                vorher = self.stellen('dualsense.R1=RT', 'dualsense.L1=LT', 'dualsense.car.R1=A', 'dualsense.vibration=50', 'xbox.swap=1')
                with contextlib.nullcontext() if rest is not None else self.assertRaisesRegex(ValueError, '^There is no setting'):
                    self.starter('controller', 'reset', name)
                self.assertEqual(self.stand(), vorher if rest is None else dict([('dualsense', rest)]*bool(rest), xbox={'swap': True}))


if __name__ == '__main__':
    unittest.main()
