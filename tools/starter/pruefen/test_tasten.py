# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Tasten, die das Fenster zeigt: Sie stimmen mit GUIDE.md und dem Programm ueberein, und von selbst kommen sie nur einmal. Und die, die jemand umstellt.
   /usr/bin/python3 -I -B test_tasten.py"""
import contextlib
import io
import itertools
import json
import os
import re
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HIER = Path(__file__).resolve().parent
sys.path.insert(0, str(HIER.parent))
import starter                                              # noqa: E402
from kern import fenster, lauf, optionen as o, tasten, umgebung     # noqa: E402
from kern.lage import Lage                                  # noqa: E402
from kern.orte import Orte                                  # noqa: E402

REPO = HIER.parents[2]
NAMEN = {'Left click': 'Left mouse button', 'Right click': 'Right mouse button', '↑': 'Arrow keys', 'hold Tab': 'Tab'}       # so heissen sie im Leitfaden
IM_AUTO = {('G', 'Only if W gives no gas'): 'If W gives no gas in a car, press **G**', ('W', 'Gas'): 'As soon as you sit at the wheel, **W** is gas',
           ('S', 'Brake, reverse'): '**S** brakes and reverses', ('Space', 'Handbrake'): '**Space** is the handbrake', ('E', 'Horn'): '**E** the horn',
           ('Left click', 'Shoot'): 'the left mouse button shoots', ('F', 'Get out'): 'Getting out brings the walking keys back'}


class Leitfaden(unittest.TestCase):
    def setUp(self):
        name = next(w.name for w in o.NACH_ID['controller'].werte if w.id == 'keyboard')        # so heisst auch der Abschnitt, den das Fenster aufschlaegt
        self.text = re.search(r'\n## %s\n(.*?)\n## ' % name, (REPO/'GUIDE.md').read_text(encoding='utf-8'), re.S)[1]
        self.saetze = ' '.join(self.text.split())

    def test_zu_fuss(self):
        """Neben jeder Taste steht in der Tabelle, was sie hier tun soll. Keine Zeile der Tabelle fehlt hier, ausser der Kamera: Die steht im ersten Hinweis."""
        hier, fehlt = {NAMEN.get(t, t): (t, text) for titel, zeilen in tasten.TAFEL.items() for t, text in zeilen if titel != 'In a car'}, []
        for zeile in self.text.splitlines():
            if zeile.startswith('| **'):
                namen, tut = re.findall(r'\*\*(.+?)\*\*', zeile.split('|')[1]), re.sub(r'In a car [^.]*|[^,]* in a car,', '', zeile.split('|')[3]).lower()
                taste, text = hier.pop(next((n for n in namen if n in hier), ''), ('', ''))
                fehlt += [namen]*(not taste)
                self.assertEqual([w for w in re.findall(r'\w+', text.lower()) if w not in tut], [], zeile)
                self.assertEqual('hold ' in taste, 'hold it for' in tut, zeile)
        self.assertEqual((hier, fehlt), ({}, [['Mouse', 'I J K L']]))

    def test_im_auto(self):
        self.assertEqual(set(tasten.TAFEL['In a car']), set(IM_AUTO))
        for satz in IM_AUTO.values():
            self.assertIn(satz, self.saetze)
        programm = (REPO/'crates/winmac-hle/src/modules/gameinput.rs').read_text(encoding='utf-8')
        for satz in ('Driving keys: W gas, S brake, Space handbrake, left mouse button shoots', 'G or getting out (F) brings the walking keys back',
                     'They go on and off by themselves, and G switches them by hand'):
            self.assertIn('"%s"' % satz, programm)

    def test_hinweise(self):
        hier, dort = ' '.join(tasten.HINWEISE).replace('**', ''), re.sub(r'\*\*| \(fn\+F\d+ on a MacBook\)', '', self.saetze)
        for stueck, *satz in (('Click into the game once',), ('the mouse moves the camera',), ('F8 gives the pointer back',), ('Controls shows which key is which button',),
                              ('Back in the game, keys and mouse work at once, or after a click', 'back in the game the mouse moves the camera again if the pointer is over the picture. '
                               'If it is not, click into the picture once.')):
            self.assertTrue(stueck in hier and (satz or [stueck])[0] in dort, stueck)

    def test_vorgelesen(self):
        """So steht es im Fenster: einzeln gezeichnete Tasten, und fuer VoiceOver ein ganzer Name."""
        for z, soll in ((('W A S D', 'Walk'), (list('WASD'), False, 'Walk, W A S D')), (('hold Tab', 'Weapon wheel'), (['Tab'], True, 'Weapon wheel, hold Tab')),
                        (('Left click', 'Shoot'), (['Left click'], False, 'Shoot, left mouse button')), (('↑', 'Phone'), (['↑'], False, 'Phone, Up arrow'))):
            ist = tasten.zeile(*z)
            self.assertEqual((ist['keys'], ist['hold'], ist['spoken']), soll)


class NurEinmal(unittest.TestCase):
    def test_beim_ersten_waehlen(self):
        """Erst wenn jemand im Fenster die Tastatur waehlt und das gemerkt wird. Eine aeltere auswahl.json hat davon nichts, und kein anderer Klick zaehlt."""
        with tempfile.TemporaryDirectory() as d:
            merker, lage = Path(d)/'auswahl.json', Lage(Orte({}, Path(d)), dict(geraet=dict(chip='Apple M5', familie=1010, klasse='base', ram_gib=24, macos='27.2.1'), optionen={}))
            merker.write_text(json.dumps(dict(controller='keyboard', hud='off')))
            tastatur, xbox = '{"controller": "keyboard"}', '{"controller": "xbox"}'
            for worte, controller, soll in (
                    ((), 'keyboard', False), (('--profile', 'basic', '--save'), 'keyboard', False), (('--choice', '{"hud": "apple"}', '--save'), 'keyboard', False),
                    (('--choice', xbox, '--save'), 'xbox', False), (('--choice', tastatur), 'keyboard', False),
                    (('--choice', tastatur, '--save'), 'keyboard', True), (('--choice', xbox, '--save'), 'xbox', True)):
                with mock.patch.object(starter.Lage, 'lesen', return_value=lage), contextlib.redirect_stdout(io.StringIO()) as aus:
                    self.assertEqual(starter.main(['state', '--json', *worte]), 0)
                z = json.loads(aus.getvalue())
                self.assertEqual((next(x['value'] for x in z['options'] if x['id'] == 'controller'), z['keys']['shown']), (controller, soll), worte)
            # Eine fruehere Fassung lehnt auswahl.json mit einem fremden Feld ganz ab, dann waeren alle Einstellungen weg
            self.assertEqual(set(json.loads(merker.read_text())), set(o.STANDARD))


class Tabelle(unittest.TestCase):
    def test_dieselbe_wie_im_programm(self):
        """Eine Handlung, die nur eine Seite kennt, taete im Spiel nichts, und niemand merkte es."""
        quelle = REPO/'crates/winmac-hle/src/modules/gameinput_bindings.rs'
        if not quelle.is_file():
            self.skipTest("this version of the program has no keys of one's own yet")
        dort = re.findall(r'\("([\w.]+)", "([^"]+)", (?:"([^"]+)", )?"([\w,]+)"\)', re.search(r'const ACTIONS: .*?\n\];', quelle.read_text(encoding='utf-8'), re.S)[0])
        self.assertEqual([(a, t, k) for a, t, _, k in dort], [(a, h.text, ','.join(h.tasten)) for a, h in tasten.HANDLUNGEN.items()])
        self.assertEqual({a: kurz for a, _, kurz, _ in dort if kurz not in ('', tasten.kurztext(a))}, {})
        namen = set(re.findall(r'\("(\w+)", (?:0x\w+|[A-Z_0-9]+)\)', re.search(r'const NAMES: .*?\];', quelle.read_text(encoding='utf-8'), re.S)[0]))
        selbst = {*'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789', *('F%d' % n for n in (*range(1, 7), *range(11, 20))), *('Num%d' % n for n in range(10))}      # die zaehlt es dort nicht auf
        self.assertEqual(({*tasten.NAMEN}-namen-selbst, namen-{*tasten.NAMEN}-{*tasten.FEST}), (set(), set()))      # sonst taete sie im Spiel nichts, oder hier wuesste niemand von ihr

    def test_dieselben_namen_wie_im_fenster(self):
        """Was das Fenster von macOS hoert, kennt der Kern, und sagt, was damit geht. Und nach jeder Taste, die er kennt, kann jemand im Fenster greifen."""
        s = (REPO/'tools/starter/app/Keyboard.swift').read_text(encoding='utf-8')
        hier = {'CapsLock'} | set(re.findall(r'k(?:VK|NX)\w+: \(?"(\w+)"', s)) | set(re.findall(r'"((?:Mouse|Wheel)\w+)"', s))
        self.assertEqual(hier ^ {*tasten.NAMEN, *tasten.FEST}, set())

    def test_in_sich(self):
        """Ab Werk tut keine Taste in einem Bereich zweierlei, jede hat einen Namen, und jede Handlung steht in einer Gruppe des Fensters."""
        werk = tasten.werk()
        self.assertEqual((tasten.vergeben(werk, werk), len(werk)), ((werk, []), 41))
        self.assertEqual({t for ts in werk.values() for t in ts}-{*tasten.NAMEN}, set())
        self.assertEqual({*map(tasten.bereich, werk)}, {*tasten.GRUPPEN})
        self.assertTrue(all(1 <= len(t) <= tasten.MEISTENS for t in werk.values()))
        self.assertEqual([(a, tasten.kurztext(a)) for a in werk if len(tasten.kurztext(a)) > 12], [])
        self.assertEqual({a: t for a, t in tasten.BLEIBT.items() if t not in werk[a]}, {})
        self.assertEqual({t for t in tasten.FEST if t in tasten.NAMEN}, {'Escape', 'Enter', 'Backspace', 'LeftAlt'})      # die gibt es ab Werk, aber neu vergeben lassen sie sich nicht
        self.assertEqual(len({*tasten.NAMEN.values()}), len(tasten.NAMEN))          # zwei, die gleich heissen, koennte niemand unterscheiden

    def test_das_tastenblatt_zeigt_dieselben(self):
        """Jede Zeile des Tastenblatts nennt die erste Taste ihrer Handlung. Sonst zeigte sie nach dem Umstellen etwas anderes, als sie sollte."""
        for titel, zeilen in tasten.TAFEL.items():
            self.assertEqual(len(zeilen), len(tasten.ZEILEN[titel]))
            for (t, text), handlungen in zip(zeilen, tasten.ZEILEN[titel]):
                self.assertEqual(t.replace('hold ', ''), ' '.join(tasten.NAMEN[tasten.ab_werk(a)[0]].replace('Left Shift', 'Shift') for a in handlungen), text)


class Umstellen(unittest.TestCase):
    def setUp(self):
        ordner = tempfile.TemporaryDirectory()
        self.addCleanup(ordner.cleanup)
        self.d = Path(ordner.name)
        self.orte = Orte({}, self.d)
        os.environ.pop(tasten.BUCHSTABEN, None)

    def stand(self, **neu):
        return dict(tasten.werk(), **{a.replace('_', '.'): t for a, t in neu.items()})

    def starter(self, *worte):
        """starter.py mit diesem Ordner. Zurueck kommt, was er sagt"""
        with mock.patch.object(starter.Lage, 'lesen', return_value=self.lage()), contextlib.redirect_stdout(io.StringIO()) as aus:
            self.assertEqual(starter.main([*worte]), 0)
        return aus.getvalue()

    def lage(self):
        return Lage(self.orte, dict(geraet=dict(chip='Apple M5', familie=1010, klasse='base', ram_gib=24, macos='27.2.1'), optionen={}))

    def doppelte(self, stand):
        for a, b in itertools.combinations(stand, 2):
            self.assertFalse(tasten.stoert(a, b) and {*stand[a]} & {*stand[b]}, (a, b))

    def test_hin_und_zurueck(self):
        """Gemerkt wird nur, was anders ist. Ist alles wieder wie ab Werk, liegt auch keine Datei mehr da."""
        self.assertEqual((tasten.lesen(self.orte), tasten.datei(self.orte).exists()), ((tasten.werk(), False), False))
        self.assertEqual(tasten.umstellen(self.orte, {'foot.jump': ['Mouse4', 'Space']}), '')
        self.assertEqual(json.loads(tasten.datei(self.orte).read_text()), dict(format=1, keys={'foot.jump': ['Mouse4', 'Space']}))
        self.assertEqual(tasten.lesen(self.orte), (self.stand(foot_jump=('Mouse4', 'Space')), False))
        self.assertEqual(tasten.umstellen(self.orte, {'foot.jump': []}), '')
        self.assertEqual(tasten.lesen(self.orte)[0]['foot.jump'], ())
        self.assertEqual(tasten.zuruecksetzen(self.orte, 'foot.jump'), '')
        self.assertEqual([p.name for p in self.d.iterdir()], [])

    def test_wer_eine_taste_verliert(self):
        """Innerhalb eines Bereichs tut eine Taste eines. Zu Fuss und im Auto darf sie Verschiedenes, und was in beiden gilt, nimmt sie beiden weg."""
        for neu, soll, satz in (
                ({'foot.jump': ['C']}, dict(foot_jump=('C',), foot_crouch=('LeftControl',)), 'C was Crouch. Crouch has only Left Control now.'),
                ({'foot.jump': ['R']}, dict(foot_jump=('R',), foot_hit=()), 'R was Hit. Hit has no key now.'),
                ({'car.horn': ['MouseRight']}, dict(car_horn=('MouseRight',)), ''),              # im Auto ist sie frei
                ({'foot.hit': ['P']}, dict(foot_hit=('P',), both_pause=('Escape',)), 'P was Pause. Pause has only Esc now.'),
                ({'both.camleft': ['E']}, dict(both_camleft=('E',), foot_use=('F',), car_horn=('LeftShift', 'RightShift')),
                 'E was Get in, interact on foot. Get in, interact has only F now. E was Horn in a car. Horn has Left Shift and Right Shift now.'),
                ({'foot.aim': ['Q', 'WheelUp']}, dict(foot_aim=('Q', 'WheelUp'), foot_cover=()), 'Q and Wheel up were Cover. Cover has no key now.'),
                ({'foot.jump': ['C'], 'foot.crouch': ['C']}, dict(foot_jump=(), foot_crouch=('C',)), 'C was Jump. Jump has no key now.')):
            self.assertEqual((tasten.umstellen(self.orte, neu), tasten.lesen(self.orte)[0]), (satz, self.stand(**soll)), neu)
            self.doppelte(tasten.lesen(self.orte)[0])
            tasten.zuruecksetzen(self.orte)
        tasten.umstellen(self.orte, {'foot.jump': ['C']})
        self.assertEqual(tasten.zuruecksetzen(self.orte, 'foot.crouch'), 'C was Jump. Jump has no key now.')

    def test_was_nicht_geht(self):
        """Der Satz sagt, warum, und nichts ist umgestellt. Im Fenster steht derselbe."""
        for handlung, t, satz in (('foot.jump', 'F8', 'F8 gives the pointer back.'), ('foot.jump', 'Escape', 'Esc always pauses'), ('foot.jump', 'Enter', 'Return always confirms'), ('car.gas', 'LeftAlt', 'Command belongs'),
                                  ('foot.slow', 'RightAlt', 'Command belongs'), ('foot.jump', 'NumEnter', 'same key as Return'), ('foot.jump', 'CapsLock', 'cannot be held'), ('foot.jump', 'Option', 'does not reach'),
                                  ('foot.jump', 'Banane', 'There is no key "Banane"'), ('foot.fly', 'A', 'There is no action "foot.fly"'), ('foot.jump', 'space', 'There is no key "space"')):
            with self.assertRaisesRegex(ValueError, satz):
                tasten.umstellen(self.orte, {handlung: [t]})
        with self.assertRaisesRegex(ValueError, 'can have 3 keys'):
            tasten.umstellen(self.orte, {'foot.jump': ['H', 'N', 'B', 'X']})
        with self.assertRaisesRegex(ValueError, 'There is no action'):
            tasten.zuruecksetzen(self.orte, 'foot.fly')
        self.assertFalse(tasten.datei(self.orte).exists())

    def test_was_immer_bleibt(self):
        """Ohne Esc kaeme niemand mehr ins Pausemenue. Und wer langsam geht, bekommt seine Befehlstaste zurueck."""
        tasten.umstellen(self.orte, {'both.pause': ['F1'], 'both.confirm': [], 'both.cancel': ['X']})
        stand = tasten.lesen(self.orte)[0]
        self.assertEqual([stand[a] for a in tasten.BLEIBT], [('Escape', 'F1'), ('Enter',), ('Backspace', 'X')])
        tasten.umstellen(self.orte, {'foot.slow': ['N']})
        self.assertEqual(tasten.umstellen(self.orte, {'foot.slow': ['LeftAlt', 'N']}), '')
        self.assertEqual(tasten.lesen(self.orte)[0]['foot.slow'], ('LeftAlt', 'N'))

    def test_eine_kaputte_datei(self):
        """Dann ist alles wie ab Werk, und ein Satz sagt es. Was nur diese Fassung nicht kennt, faellt still weg."""
        datei = tasten.datei(self.orte)
        for text in ('', '{', '[]', 'null', '7', '{"format": 2, "keys": {}}', '{"keys": {}}', '{"format": 1}', '{"format": 1, "keys": []}', '{"format": 1, "keys": 3}', '['*100000):
            datei.write_text(text)
            self.assertEqual(tasten.lesen(self.orte), (tasten.werk(), True), text[:40])
            self.assertEqual(tasten.anzeige(self.orte)['change']['note'], tasten.UNLESBAR)
        datei.write_bytes(b'\xff\xfe')
        self.assertEqual(tasten.lesen(self.orte), (tasten.werk(), True))
        datei.write_text(json.dumps(dict(format=1, keys={
            'foot.fly': ['A'], 'foot.jump': ['Mouse9', 'H', 7, None, ['x'], 'F8'], 'foot.hit': ['Mouse9'], 'foot.run': 'X', 'car.horn': [], 'both.pause': ['F1', 'F2', 'F3', 'F4'], 'foot.aim': ['H', 'C']})))
        stand, kaputt = tasten.lesen(self.orte)
        self.assertEqual((stand, kaputt), (self.stand(foot_jump=(), car_horn=(), both_pause=('Escape', 'F1', 'F2'), foot_aim=('H', 'C'), foot_crouch=('LeftControl',)), False))
        self.doppelte(stand)
        tasten.umstellen(self.orte, {'foot.cover': ['N']})
        self.assertEqual(tasten.lesen(self.orte), (dict(stand, **{'foot.cover': ('N',)}), False))

    def spiel(self, mit=True):
        run = self.orte.laeufe/'20261229-120000-000001_Hybrid_1'
        run.mkdir(parents=True)
        (run/'Start.json').write_text(json.dumps(dict(starter=lauf.WIR)))
        (run/'env.json').write_text('{}')
        if mit:
            tasten.mitgeben(self.orte, run)
        return run

    def test_bricht_das_schreiben_ab_gilt_der_alte_stand(self):
        """Ganz oder gar nicht: Wer die Datei gerade liest, auch das Spiel, sieht nie eine halbe"""
        tasten.umstellen(self.orte, {'foot.jump': ['C']})
        vorher = tasten.datei(self.orte).read_bytes()
        with mock.patch.object(tasten.os, 'replace', side_effect=OSError('no room')), self.assertRaises(OSError):
            tasten.umstellen(self.orte, {'foot.jump': ['Mouse4']})
        self.assertEqual(tasten.datei(self.orte).read_bytes(), vorher)
        self.assertEqual([p.name for p in tasten.datei(self.orte).parent.iterdir() if p.name.startswith('tasten.json')], ['tasten.json'])

    def test_ein_laufendes_spiel_hoert_davon(self):
        run = self.spiel()
        blatt = run/tasten.FUERS_SPIEL
        self.assertEqual(blatt.read_text(), '')
        with mock.patch.object(lauf, 'belegt', return_value=True):
            tasten.umstellen(self.orte, {'foot.jump': ['Mouse4', 'C'], 'foot.hit': []})
            self.assertEqual(blatt.read_text(), 'foot.jump=Mouse4,C\nfoot.crouch=LeftControl\nfoot.hit=\n')
            self.assertEqual(tasten.anzeige(self.orte)['change']['note'], tasten.SOFORT)
            tasten.zuruecksetzen(self.orte)
            self.assertEqual(blatt.read_text(), '')
            (run/'Ende.json').write_text('{}')          # zu Ende: Der Ordner liegt vielleicht noch fuer das Protokoll da
            tasten.umstellen(self.orte, {'foot.jump': ['X']})
            self.assertEqual(blatt.read_text(), '')
        self.assertEqual(sorted(p.name for p in run.iterdir()), sorted(['Ende.json', 'Start.json', 'env.json', tasten.FUERS_SPIEL]))

    def test_ein_spiel_von_vor_dem_update(self):
        """Es liest keine Datei. Das Fenster sagt es, und legt ihm auch keine hin."""
        run = self.spiel(mit=False)
        with mock.patch.object(lauf, 'belegt', return_value=True):
            tasten.umstellen(self.orte, {'foot.jump': ['X']})
            self.assertEqual((tasten.anzeige(self.orte)['change']['note'], (run/tasten.FUERS_SPIEL).exists()), (tasten.ERST_DANN, False))
        self.assertEqual(tasten.anzeige(self.orte)['change']['note'], tasten.SOFORT)

    def test_das_tastenblatt(self):
        """Wer nichts umgestellt hat, sieht dasselbe wie immer. Danach nennt keine Zeile eine Taste, die nicht mehr stimmt."""
        zeilen = lambda: {(g['title'], r['text']): r for g in tasten.anzeige(self.orte)['groups'] for r in g['rows']}
        immer = [dict(title=titel, rows=[tasten.zeile(*z) for z in z_]) for titel, z_ in tasten.TAFEL.items()]
        self.assertEqual(tasten.anzeige(self.orte)['groups'], immer)
        tasten.umstellen(self.orte, {'foot.forward': ['ArrowUp'], 'foot.jump': ['Mouse4', 'Space'], 'foot.hit': [], 'car.gas': ['N'], 'foot.wheel': ['X'], 'both.driving': ['B']})
        z = zeilen()
        for (gruppe, text), soll in {('On foot', 'Walk'): '↑ A S D', ('On foot', 'Jump'): 'Mouse 4', ('On foot', 'Hit'): 'no key', ('In a car', 'Gas'): 'N', ('On foot', 'Weapon wheel'): 'X',
                                     ('In a car', 'Only if N gives no gas'): 'B', ('On foot', 'Run'): 'Shift', ('On foot and in a car', 'Phone'): 'no key'}.items():
            self.assertEqual(z[gruppe, text]['keys'], soll.split(' ') if len(soll) == 7 and '↑' in soll else [soll], text)
        self.assertEqual((z['On foot', 'Weapon wheel']['hold'], z['On foot', 'Walk']['spoken'], z['On foot', 'Jump']['spoken']), (True, 'Walk, Up arrow A S D', 'Jump, mouse button 4'))
        tasten.umstellen(self.orte, {'car.gas': []})
        self.assertIn(('In a car', 'Driving keys on or off'), zeilen())
        self.assertEqual(tasten.anzeige(self.orte, 'no')['groups'], immer)          # wo es keine eigenen gibt, gelten die ab Werk

    def test_die_buchstaben_dieser_tastatur(self):
        """Die Taste mit dem Y liegt auf einer deutschen Tastatur dort, wo auf einer US-Tastatur das Z ist."""
        with mock.patch.dict(os.environ, {tasten.BUCHSTABEN: json.dumps({'Z': 'Y', 'Y': 'Z', 'W': 'W', 'Semicolon': 'Ö', 'Space': 'X', 'Quote': '', 'Comma': 'x'*9, 'Slash': 3})}):
            self.assertEqual({r['text']: r['keys'] for r in tasten.anzeige(self.orte)['groups'][0]['rows']}['Look behind'], ['Y'])
            self.assertEqual([*map(tasten.heisst, ('Z', 'Y', 'Semicolon', 'Space', 'Quote', 'Comma', 'Slash', 'A'))], ['Y', 'Z', 'Ö', 'Space', "'", ',', '/', 'A'])
            self.assertEqual(tasten.umstellen(self.orte, {'foot.jump': ['Z']}), 'Y was Look behind. Look behind has only Middle click now.')
        for text in ('{', '[]', 'null', '7', ''):
            with mock.patch.dict(os.environ, {tasten.BUCHSTABEN: text}):
                self.assertEqual(tasten.heisst('Z'), 'Z')

    def test_was_das_fenster_bekommt(self):
        z = tasten.anzeige(self.orte)['change']
        self.assertEqual((z['blocked'], z['own'], z['told'], [g['title'] for g in z['groups']], sum(len(g['rows']) for g in z['groups'])), ('', 0, '', ['On foot', 'In a car', 'Menus, phone and camera'], 41))
        tasten.umstellen(self.orte, {'foot.wheel': ['X']})
        reihen = {r['id']: r for g in tasten.anzeige(self.orte)['change']['groups'] for r in g['rows']}
        self.assertEqual(reihen['foot.wheel'], dict(id='foot.wheel', text='Weapon wheel', short='Weapons', hold=True, changed=True, keys=[dict(id='X', name='X', spoken='X', stays=False)], button='LB'))
        self.assertEqual([(k['name'], k['stays']) for a in ('both.pause', 'foot.slow') for k in reihen[a]['keys']], [('Esc', True), ('P', False), ('Left ⌘', False)])
        self.assertEqual([a for a, r in reihen.items() if r['changed']], ['foot.wheel'])

    def test_im_terminal_und_vom_fenster(self):
        wie = lambda *w: json.loads(self.starter('state', '--json', *w))['keys']['change']
        self.assertIn('C was Crouch. Crouch has only Left Control now.', self.starter('keys', 'set', 'foot.jump', 'Mouse4', 'C'))
        self.assertIn(' * foot.jump      Jump                            Mouse4, C\n', self.starter('keys'))
        self.assertEqual(wie()['own'], 2)
        z = wie('--key', 'foot.jump=Mouse4,Space', '--key', 'foot.crouch=C,LeftControl')         # so nimmt das Fenster etwas zurueck: alles in einem Zug
        self.assertEqual((z['own'], z['told']), (1, ''))
        z = wie('--key', 'foot.hit=')
        self.assertEqual(next(r for r in z['groups'][0]['rows'] if r['id'] == 'foot.hit')['keys'], [])
        self.assertEqual(wie('--key', 'foot.hit=Space')['told'], 'Space was Jump. Jump has only Mouse 4 now.')
        self.assertEqual((wie('--keys-reset', 'foot.hit')['own'], wie('--keys-reset')['own']), (1, 0))
        self.assertIn('Mouse5', self.starter('keys', 'names'))
        self.assertNotIn('F8', self.starter('keys', 'names'))
        for worte in (('keys', 'set'), ('keys', 'set', 'foot.jump', 'F8'), ('state', '--json', '--key', 'foot.jump=F8'), ('state', '--json', '--key', 'Unsinn')):
            with self.assertRaises(ValueError):
                self.starter(*worte)
        self.assertFalse(tasten.datei(self.orte).exists())

    def test_nicht_wo_das_programm_es_nicht_kann(self):
        """Ein aelteres Programm (nach "Later" oder "Go back") und das Original: Dann zeigt das Fenster die Tasten ab Werk, und umstellen geht nicht."""
        exe, run = self.d/'winmac.exe', self.d/'lauf'
        tasten.umstellen(self.orte, {'foot.jump': ['X'], 'foot.hit': ['N']})
        self.orte.hybrid.exe = exe
        for inhalt, grund in ((b'MZ', 'The version in use does not know this yet. Run Setup once.'), (b'MZ WINMAC_KEY_BINDINGS', '')):
            exe.write_bytes(inhalt)
            lage = self.lage()
            e, angaben = umgebung.bauen(o.STANDARD, lage, run)
            self.assertEqual((tasten.gesperrt(lage, o.STANDARD), e.get(tasten.SCHALTER), angaben['tasten']), (grund, None if grund else umgebung.win(run/'tasten.txt'), 0 if grund else 2))
            self.assertNotIn(tasten.SCHALTER, umgebung.bauen(o.STANDARD, lage)[0])        # ohne Lauf auch nicht: Diese Schalter bekommt die Werkstatt
            z = fenster.aufbauen(lage, o.STANDARD)['keys']
            self.assertEqual((z['change']['blocked'], next(r['keys'] for r in z['groups'][0]['rows'] if r['text'] == 'Jump')), (grund, ['Space'] if grund else ['X']))
        original = dict(o.STANDARD, version='original')
        self.assertEqual(tasten.gesperrt(lage, original), tasten.ORIGINAL)
        with self.assertRaisesRegex(ValueError, 'its own keys'):
            starter.tasten_stellen(lage, original, ['foot.jump=X'], None)


class ImLog(unittest.TestCase):
    def test_wer_am_steuer_sitzt(self):
        """docs/macos.md verspricht je Wechsel und je Aussetzer eine Zeile "seat:". Der Starter laesst Hinweise nur von den Teilen durch, die in LOG stehen, und seat.rs selbst steht nicht darin"""
        quelle = (REPO/'crates/winmac-hle/src/seat.rs').read_text(encoding='utf-8')
        self.assertEqual(re.findall(r'tracing::info!\((.*?)"seat: ', quelle), ['target: LOG, ']*2)
        self.assertIn(re.search(r'const LOG: &str = "(.*?)";', quelle)[1]+'=info', umgebung.LOG.split(','))


if __name__ == '__main__':
    unittest.main()
