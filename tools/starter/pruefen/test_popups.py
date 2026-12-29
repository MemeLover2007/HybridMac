# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Fenster, die von selbst aufgehen: was darin steht, fuer welchen Chip, wann und wie oft. Ohne Netz und ohne die App.
   /usr/bin/python3 -I -B test_popups.py"""
import contextlib
import io
import itertools
import json
import os
import re
import shutil
import subprocess as sp
import sys
import tempfile
import unittest
import urllib.parse
from pathlib import Path
from unittest import mock

HIER = Path(__file__).resolve().parent
sys.path[:0] = [str(HIER), str(HIER.parent), str(HIER.parents[1]/'update')]
import starter                                              # noqa: E402
import test_optionen as to                                  # noqa: E402
import test_protokoll as tp                                 # noqa: E402
import test_update as tu                                    # noqa: E402
from bausteine import redstone_legen                        # noqa: E402
import update                                               # noqa: E402
from kern import benchmark, bildformat, lauf, optionen as o, popups, profile, umstieg, wache, werkstatt      # noqa: E402
from kern.lage import Lage                                  # noqa: E402
from kern.orte import Orte                                  # noqa: E402

REPO = HIER.parents[2]
CHIPS = {'Apple M1': 1007, 'Apple M2 Ultra': 1008, 'Apple M3 Pro': 1009, 'Apple M4': 1009, 'Apple M4 Max': 1009, 'Apple M5': 1010, 'Apple M5 Pro': 1010}
NEU, FREMD = {'Apple M6 Max': 1011, 'Apple M10': None}, {'Apple Z9': None, 'Apple processor': None, None: None}      # neuer als alles hier, und gar nicht zu erkennen


def mac(chip, familie=None, ordner='/nirgends', da=True):
    return Lage(Orte(dict(hybrid=dict(wine='/w')) if da else {}, Path(ordner)), dict(geraet=dict(chip=chip, familie=familie), optionen={}))


def neues(*eintraege, titel=()):
    return dict(subjects=list(titel), updates=update.aenderungen(json.dumps(dict(v=1, updates=eintraege))))


def nur(kennung, text, *chips, fuer=(), why='Darum.'):
    return dict(id=kennung, changes=[dict(text=text, chips=list(chips) or 'all')], recommended=dict(chips=fuer, why=why) if fuer else None)


class Rat(unittest.TestCase):
    """Was jemand vor dem Knopf erfaehrt: was sich geaendert hat, und ob es seinen Chip angeht"""
    def fenster(self, chip, neu, familie=None):
        [z] = popups.alle(mac(chip, {**CHIPS, **NEU, **FREMD}.get(chip, familie)), dict(o.STANDARD, m5_shaders='on'), neu)
        self.assertEqual((z['id'], z['title'], z['wait'], [(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']]),
                         ('update', 'There is an update', 0, [('now', 'Update now', True, 'update'), ('later', 'Later', False, '')]))
        return z['points'], z['advice'] and (z['advice']['level'], z['advice']['text'])

    def test_fuer_alle(self):
        for chip in (*CHIPS, *NEU, *FREMD):
            name = chip[6:] if re.match(r'Apple M\d', chip or '') else 'Mac'
            self.assertEqual(self.fenster(chip, neues(nur('2027-01-01', 'A', fuer='all'))), (['A'], ('yes', 'Recommended for your %s. Darum.' % name)))
            self.assertEqual(self.fenster(chip, neues(nur('2027-01-01', 'A', fuer='all', why=''))), (['A'], ('yes', 'Recommended for your %s.' % name)))

    def test_nur_fuer_manche(self):
        """M3 und M4 haben dieselbe Familie, und M1 ist nicht M10. Von einem Chip, den es beim Schreiben noch nicht gab, behauptet das Fenster nichts"""
        for chip in (*CHIPS, *NEU, *FREMD):
            for chips in (['M1'], ['M3'], ['M3', 'M4'], ['M5'], ['M1', 'M2', 'M3', 'M4', 'M5']):
                generation = (re.match(r'Apple (M\d+)', chip or '') or ['', ''])[1]
                ja, ohne = (self.fenster(chip, neues(nur('2027-01-01', 'A', *chips, fuer=f))) for f in (chips, ()))
                name = str(chip)[6:]
                nein = ('no', 'Nothing in it is for your %s. You can skip it.' % name) if chip in CHIPS else None
                self.assertEqual((ja, ohne), ((['A'], ('yes', 'Recommended for your %s. Darum.' % name)), (['A'], None)) if generation in chips else
                                 ((['A'], nein), (['A'], nein)), (chip, chips))

    def test_eigenes_zuerst(self):
        neu = neues(dict(id='2027-01-02', changes=[dict(text=t, chips=c) for t, c in (('alle 2', 'all'), ('M1', ['M1']), ('M4', ['M3', 'M4']))]),
                    dict(id='2027-01-01', changes=[dict(text=t, chips=c) for t, c in (('M5', ['M5']), ('alle 1', 'all'), ('M4 davor', ['M4']), ('alle 2', 'all'))],
                         recommended=dict(chips=['M4', 'M5'], why='Alt.')))
        self.assertEqual(self.fenster('Apple M4 Max', neu), (['M4', 'M4 davor', 'alle 2', 'alle 1', 'M1', 'M5'], ('yes', 'Recommended for your M4 Max. Alt.')))
        self.assertEqual(self.fenster('Apple M3 Pro', neu), (['M4', 'alle 2', 'alle 1', 'M1', 'M5', 'M4 davor'], None))            # etwas ist dabei, empfohlen ist es nicht
        self.assertEqual(self.fenster(None, neu), (['alle 2', 'alle 1', 'M1', 'M4', 'M5', 'M4 davor'], None))
        self.assertEqual(self.fenster('Apple M5', neues(nur('2027-01-02', 'B', fuer=['M5'], why='Neu.'), nur('2027-01-01', 'A', fuer='all', why='Alt.')))[1][1],
                         'Recommended for your M5. Neu.')

    def test_ohne_liste(self):
        """Die Titel der Commits, wie im Reiter This Mac, und kein Rat: Fuer welchen Chip sie sind, steht nirgends"""
        for chip in ('Apple M4', 'Apple M1', None):
            self.assertEqual(self.fenster(chip, neues(titel=['Zwei', 'Eins'])), (['Zwei', 'Eins'], None))
            self.assertEqual(self.fenster(chip, neues()), ([], None))

    def test_passt_ohne_rollen(self):
        zeilen = lambda punkte: sum(-(-len(p)//popups.BREIT) for p in punkte)
        kurz, lang = ['Punkt %d' % i for i in range(50)], ['%02d ' % i+'x'*197 for i in range(50)]
        for viele in (kurz, lang, kurz[:3]+lang, lang[:1]+kurz):
            punkte = self.fenster('Apple M4', neues(titel=viele))[0]
            self.assertTrue(zeilen(punkte) <= popups.ZEILEN and punkte[:-1] == viele[:len(punkte)-1], punkte)
            self.assertEqual(punkte[-1], 'and %d more' % (len(viele)-len(punkte)+1))
        for genau in (kurz[:popups.ZEILEN], lang[:popups.ZEILEN//3], []):
            self.assertEqual(self.fenster('Apple M4', neues(titel=genau))[0], genau)
        self.assertEqual(self.fenster('Apple M4', neues(titel=['A', '', 'A']))[0], ['A'])

    def test_unsere_liste(self):
        """tools/update/changes.json selbst: So steht es in DEVELOPING.md, und jedes Update passt ganz ins Fenster, auf jedem Chip"""
        daten = json.loads((REPO/update.NEUES).read_text(encoding='utf-8'))
        self.assertEqual(set(daten), {'v', 'updates'})
        for x in daten['updates']:
            felder = {'id', 'changes', 'recommended', *['before']*(x is not daten['updates'][-1])} | {'withdrawn'} & set(x)       # nur vor der ersten gab es keine
            self.assertEqual((set(x), [set(c) for c in x['changes']], set(x['recommended'])), (felder, [{'text', 'chips'}]*len(x['changes']), {'chips', 'why'}))
            self.assertRegex(x['id'], r'^\d{4}-\d\d-\d\d(-([2-9]|[1-9]\d+))?$')
            for chips in [c['chips'] for c in x['changes']]+[x['recommended']['chips']]:
                self.assertTrue(chips == 'all' or set(chips) <= {'M1', 'M2', 'M3', 'M4', 'M5'}, chips)
            for text in [c['text'] for c in x['changes']]+[x['recommended']['why']]:
                self.assertTrue(text == update.fremd(text) and len(text) < 140 and text[-1] == '.', text)
            for chip in (*CHIPS, *NEU, *FREMD):
                self.assertEqual(sorted(self.fenster(chip, neues(x))[0]), sorted(c['text'] for c in x['changes']), 'es passt nicht alles hinein')
        self.assertEqual([x['id'] for x in daten['updates']], [x['id'] for x in sorted(daten['updates'], key=lambda x: update.aenderungen(json.dumps(dict(v=1, updates=[x])))[0]['id'], reverse=True)])
        self.assertEqual(len({x['id'] for x in daten['updates']}), len(daten['updates']))


def zustand(lage, *worte):
    """Was die App auf  starter.py state --json WORTE  bekommt"""
    with mock.patch.object(starter.Lage, 'lesen', return_value=lage), contextlib.redirect_stdout(io.StringIO()) as aus:
        assert starter.main(['state', '--json', *worte]) == 0
    [zeile] = aus.getvalue().splitlines()
    return json.loads(zeile)


class M5Shader(unittest.TestCase):
    """Der eine Hinweis auf M3 und M4, dass es dort etwas zum Ausprobieren gibt"""
    JA, NEIN = ('--popup', 'm5_shaders', '--button', 'on'), ('--popup', 'm5_shaders', '--button', 'no')

    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.d = Path(d.name).resolve()
        p = mock.patch.object(update, 'wartet', return_value=None)
        self.wartet = p.start()
        self.addCleanup(p.stop)
        self.lage = mac('Apple M4 Max', 1009, self.d)

    def ids(self, *worte, lage=None):
        return [z['id'] for z in zustand(lage or self.lage, *worte)['popups']]

    def auswahl(self):
        return json.loads((self.d/'auswahl.json').read_text())

    def test_nur_auf_m3_und_m4(self):
        for chip, familie in {**CHIPS, **NEU, **FREMD, 'Apple M3': 1009, 'Apple M3 Ultra': 1009, 'Apple M4 Pro': 1009}.items():
            da = popups.alle(mac(chip, familie, self.d), o.STANDARD, None)
            self.assertEqual([z['title'] for z in da], ['HybridMac may run faster on your %s' % chip[6:]] if familie == 1009 else [], chip)
        [z] = popups.alle(self.lage, o.STANDARD, None)
        self.assertEqual((z['id'], z['wait'], z['advice'], [(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']]),
                         ('m5_shaders', 3, dict(level='yes', text='Recommended for your M4 Max.'), [('on', 'Turn it on', True, 'shaders'), ('no', 'Not now', False, '')]))
        self.assertEqual((len(z['points']), popups.knapp(z['points'])), (4, z['points']))           # passt ohne Rollen
        self.assertRegex(z['text']+' '.join(z['points']), 'M3/M4 Experimental Shader Speedup.*I recommend it for M3 and M4.*for up to an hour at a time.*as some do without it.*Medium.*screenshot.*restart the Mac.*turns itself off.*6 GB')

    def test_nicht_jetzt(self):
        """Eine Antwort genuegt fuer immer, und sie stellt nichts ein"""
        self.assertEqual((self.ids(), self.ids(), [p.name for p in self.d.iterdir()]), (['m5_shaders'],)*2+([],))        # nur ansehen schreibt nichts
        self.assertEqual((self.ids(*self.NEIN), self.ids(), [p.name for p in self.d.iterdir()]), ([], [], ['m5-gefragt']))

    def test_einschalten(self):
        """Der Knopf stellt die Option und das Log dazu ein, sonst nichts. Schaltet die Wache sie nach einem Haenger aus, wirbt niemand noch einmal dafuer"""
        vorher = dict(o.STANDARD, console='s', traffic=1.0, hud='bridge', controller='keyboard')
        (self.d/'auswahl.json').write_text(json.dumps(vorher))
        z = zustand(self.lage, *self.JA)
        soll = dict(vorher, m5_shaders='on', log='on', log_level='medium')
        self.assertEqual((z['popups'], z['wish'], self.auswahl()), ([], soll, soll))
        self.assertEqual(profile.profil_von(soll), profile.profil_von(vorher))
        run = self.d/'run'
        run.mkdir()
        (run/'env.json').write_text('{"WINMAC_METAL_BOUNDS": "0"}')
        self.assertIn('off again', wache.zurueck(self.lage.orte, run))
        self.assertEqual((self.auswahl()['m5_shaders'], self.ids()), ('off', []))

    def test_wer_sie_schon_kennt(self):
        """Wer sie selbst eingeschaltet hat, im Fenster oder im Terminal, wird nicht mehr gefragt, auch nicht nach dem Ausschalten"""
        self.assertEqual(self.ids('--choice', '{"hud": "off"}', '--save'), ['m5_shaders'])
        self.assertEqual(self.ids('--choice', '{"m5_shaders": "on"}'), [])
        self.assertEqual(self.ids(), ['m5_shaders'])                                       # das war nur zum Ansehen
        for wert in ('on', 'off'):
            self.assertEqual(self.ids('--choice', '{"m5_shaders": "%s"}' % wert, '--save'), [])
        (self.d/'m5-gefragt').unlink()
        starter.auswahl_merken(self.lage, dict(o.STANDARD, m5_shaders='on'))               # so merkt es sich auch ein Start aus dem Terminal
        starter.auswahl_merken(self.lage, o.STANDARD)
        self.assertEqual(self.ids(), [])

    def test_nur_in_ruhe(self):
        self.assertEqual(self.ids(lage=mac('Apple M4 Max', 1009, self.d, da=False)), [])          # Setup ist nicht fertig
        with lauf.allein(self.lage.orte):
            self.assertEqual(self.ids(), [])
        with mock.patch.object(wache, 'gesperrt', return_value='The graphics chip hung.'):
            self.assertEqual(self.ids(), [])
        self.assertEqual((popups.alle(self.lage, dict(o.STANDARD, version='original'), None), self.ids()), ([], ['m5_shaders']))       # das Original hat sie nicht

    def test_zuerst_dieser(self):
        """Kommt ein Update dazu, waehrend jemand liest, bleibt das Fenster dasselbe"""
        self.wartet.return_value = neues(titel=['Neu'])
        self.assertEqual((self.ids(), self.ids(*self.NEIN)), (['m5_shaders', 'update'], ['update']))

    def test_benchmark_und_profile_bleiben(self):
        """Der Benchmark hat seine eigenen Einstellungen, und kein Profil schaltet die Option oder das Log ein"""
        an = dict(o.STANDARD, **popups.STELLT_EIN['m5_shaders', 'on'])
        for art in benchmark.ART:
            aus, mit = benchmark.wunsch(art, o.STANDARD), benchmark.wunsch(art, an)
            self.assertEqual({n for n in aus if aus[n] != mit[n]}, {'m5_shaders'})
        for p in profile.PROFILE.values():
            self.assertFalse(set(p['settings']) & {'m5_shaders', 'log', 'log_level'})


class Redstone(unittest.TestCase):
    """Der eine Hinweis beim ersten Start: AMD Redstone gibt es jetzt, und derselbe Knopf wie unter der Option holt es"""
    JA, NEIN = ('--popup', 'redstone', '--button', 'get'), ('--popup', 'redstone', '--button', 'no')

    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.d = Path(d.name).resolve()
        (self.d/'nur-lokal').mkdir()
        (self.d/'nur-lokal/titel.toml').touch()                      # ohne Angaben zum Spiel geht beides nicht
        for p in (mock.patch.object(update, 'wartet', return_value=None), mock.patch.dict(os.environ, {popups.KNOEPFE: 'amd'})):
            p.start()
            self.addCleanup(p.stop)
        self.lage = mac('Apple M5 Pro', 1010, self.d)

    def ids(self, *worte, lage=None):
        return [z['id'] for z in zustand(lage or self.lage, *worte)['popups']]

    def dateien(self):
        return sorted(p.name for p in self.d.iterdir() if p.name != 'nur-lokal')

    def test_auf_jedem_chip(self):
        """Ueberall als Erstes. Ab dem M5 mit unserem Rat, auf M1 und M2 mit dem, was es dort mehr kostet, und was wir nicht kennen, dem raten wir nichts. Auf M3 und M4 ist FSR 4
        empfohlen, und derselbe Klick holt es: Dann ist das der Rat, und was Redstone kostet, steht als Punkt da"""
        for chip, familie in {**CHIPS, **NEU, **FREMD}.items():
            z, *mehr = popups.alle(mac(chip, familie, self.d), o.STANDARD, None)
            self.assertEqual((z['id'], z['wait'], [(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']], [x['id'] for x in mehr]),
                             ('redstone', 0, [('get', 'Get FSR 4 and Redstone', True, 'amd'), ('no', 'Not now', False, '')], ['m5_shaders']*(familie == 1009)), chip)
            rat = z['advice'] and (z['advice']['level'], z['advice']['text'])
            if (familie or 0) >= 1010:
                self.assertEqual(rat, ('yes', 'Recommended for your %s.' % chip[6:]))
            elif familie:
                self.assertEqual(rat[0] if familie < 1009 else rat, 'no' if familie < 1009 else ('yes', 'I recommend FSR 4 for your %s: it makes a sharp large picture out of a small one.' % chip[6:]))
                self.assertRegex(rat[1] if familie < 1009 else ''.join(p[14:] for p in z['points'] if p.startswith('AMD Redstone: ')), r'^Made for the M5\. Fastest here is frame generation off, then MetalFX\. .*\d ms longer than MetalFX \(estimated\)\.$')
            else:
                self.assertIsNone(rat, chip)
            self.assertEqual(popups.knapp(z['points']), z['points'])                  # passt ohne Rollen
        with mock.patch.object(Lage, '_fsr4', return_value=('', False)):              # wer FSR 4 schon hat, liest davon nichts
            [z] = popups.alle(self.lage, o.STANDARD, None)
        self.assertEqual((z['buttons'][0]['title'], 'FSR 4' in json.dumps(z)), ('Get AMD Redstone', False))
        with mock.patch.object(Lage, '_fsr4', return_value=('', False)):
            z = popups.alle(mac('Apple M4', 1009, self.d), o.STANDARD, None)[0]
        self.assertEqual((z['advice']['level'], 'FSR 4' in json.dumps(z), popups.knapp(z['points'])), ('no', False, z['points']))

    def test_was_danach_geschieht(self):
        """Ab dem M5 geht es an, sobald es da ist, wenn niemand selbst gewaehlt hat (kern/umstieg.py). Das und nur das sagt der Hinweis"""
        def sagt(lage, **mehr):
            return [p for p in popups.alle(lage, dict(o.STANDARD, m5_shaders='on', **mehr), None)[0]['points'] if p.startswith('When it is ready')]
        an, waehlen = ['When it is ready, HybridMac uses it from the next start on.'], ['When it is ready, choose it on the tab Picture under Frame generation.']
        self.assertEqual((sagt(self.lage), sagt(self.lage, frame_generation='on'), sagt(self.lage, hdr='on'), sagt(mac('Apple M4 Max', 1009, self.d))), (an, waehlen, an, waehlen))
        umstieg.redstone_merker(self.lage.orte).touch()
        self.assertEqual(sagt(self.lage), waehlen)

    def test_einmal(self):
        """Ansehen schreibt nichts. Eine Antwort genuegt fuer immer, und sie stellt nichts ein"""
        for antwort in (self.NEIN, self.JA):
            self.assertEqual((self.ids(), self.ids(), self.dateien()), (['redstone'],)*2+([],))
            self.assertEqual((self.ids(*antwort), self.ids(), self.dateien()), ([], [], ['redstone-gezeigt']))
            (self.d/'redstone-gezeigt').unlink()

    def test_das_fenster_von_vorher(self):
        """Gleich nach dem Update ist es noch offen. Es kennt den Knopf nicht, also bekommt es den Hinweis nicht, und er wartet auf das neue"""
        for alt in ({}, {popups.KNOEPFE: ''}, {popups.KNOEPFE: 'etwas'}):
            with mock.patch.dict(os.environ, alt):
                if not alt:
                    del os.environ[popups.KNOEPFE]
                self.assertEqual((self.ids(), self.dateien()), ([], []))
        self.assertEqual(self.ids(), ['redstone'])
        app = ''.join(p.read_text(encoding='utf-8') for p in (HIER.parent/'app').glob('*.swift'))
        self.assertEqual((app.count('"%s": "amd aspect"' % popups.KNOEPFE), app.count('if button.go == "amd" { getAMD() }')), (1, 1))

    def test_wer_es_nicht_braucht(self):
        self.assertEqual(self.ids(lage=mac('Apple M5 Pro', 1010, self.d, da=False)), [])          # Setup ist nicht fertig
        self.assertEqual(popups.alle(self.lage, dict(o.STANDARD, version='original'), None), [])
        self.assertEqual(self.ids('--choice', '{"frame_generation": "redstone"}', '--save'), [])  # wer es selbst waehlt, kennt es
        self.assertEqual(self.ids('--choice', '{"frame_generation": "off"}', '--save'), [])
        (self.d/'redstone-gezeigt').unlink()
        self.assertEqual(self.ids(), ['redstone'])
        redstone_legen(self.d)
        self.assertEqual(self.ids(lage=mac('Apple M5 Pro', 1010, self.d)), [])                    # es ist schon da


MACBOOK, BREIT, FLACH = 'built-in 1512x982', 'external 3440x1440', 'external 1920x1080'


class Bildformat(unittest.TestCase):
    """Das eine Fenster mit den gezeichneten Schirmen: Wie soll das Bild den Schirm fuellen?"""
    NEIN = ('--popup', 'aspect', '--button', 'no')

    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.d = Path(d.name).resolve()
        (self.d/'nur-lokal').mkdir()
        (self.d/'nur-lokal/titel.toml').touch()                  # Series X nimmt eine fremde Groesse nur mit den Angaben zum Spiel
        for p in (mock.patch.object(update, 'wartet', return_value=None), mock.patch.dict(os.environ, {popups.KNOEPFE: 'amd aspect', bildformat.SCHIRME: MACBOOK})):
            p.start()
            self.addCleanup(p.stop)
        self.lage = self.mac()
        popups.redstone_gezeigt(self.lage.orte).touch()          # um Redstone geht es nur in test_reihenfolge

    def mac(self, chip='Apple M5 Pro', kann=True, **mehr):
        lage = mac(chip, CHIPS[chip], self.d, **mehr)
        lage.merker['ohne_bildformat'] = '' if kann else 'This program does not know this yet.'
        return lage

    def ids(self, *worte, lage=None):
        return [z['id'] for z in zustand(lage or self.lage, *worte)['popups']]

    def fenster(self, *schirme, lage=None, **mehr):
        with mock.patch.dict(os.environ, {bildformat.SCHIRME: ';'.join(schirme)}):
            return next((z for z in popups.alle(lage or self.lage, dict(o.STANDARD, **mehr), None) if z['id'] == 'aspect'), None)

    def dateien(self):
        return sorted(p.name for p in self.d.iterdir() if p.name not in ('redstone-gezeigt', 'nur-lokal'))

    def auswahl(self):
        return json.loads((self.d/'auswahl.json').read_text())

    def test_was_darin_steht(self):
        """Mit dem Schirm eines MacBook zwei Bilder, mit einem breiten daneben drei, und vorgewaehlt ist, was den groessten fuellt. So hat es jemand abgesegnet"""
        z = self.fenster(MACBOOK)
        self.assertEqual((z['title'], z['text'], z['points'], z['advice'], z['wait']), ('How should the game fill your screen?', 'You can change this later on the tab Picture.', [], None, 0))
        self.assertEqual([(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']],
                         [('16x10', 'Use 16:10', True, ''), ('16x9', 'Use 16:9', False, ''), ('no', 'Keep 16:9', False, '')])
        self.assertEqual(z['shapes'], dict(screens=[dict(laptop=True, ratio=1.6)], chosen='16x10', note='', values=[
            dict(id='16x10', name='16:10', ratio=1.6, lead='Fills the whole screen', text='It has more pixels than 16:9, so the graphics chip needs more time for each picture.'),
            dict(id='16x9', name='16:9', ratio=16/9, lead="The game's own shape", text='Black bars stay above and below. It is less work for the graphics chip.')]))
        z = self.fenster(MACBOOK, BREIT)
        self.assertEqual([(b['title'], b['main']) for b in z['buttons']], [('Use 16:10', False), ('Use 16:9', False), ('Use 21:9', True), ('Keep 16:9', False)])
        self.assertEqual(z['shapes'], dict(screens=[dict(laptop=True, ratio=1.6), dict(laptop=False, ratio=64/27)], chosen='21x9', note='', values=[
            dict(id='16x10', name='16:10', ratio=1.6, lead='Fills the MacBook', text='It has more pixels than 16:9. On the wide screen thick black bars stay.'),
            dict(id='16x9', name='16:9', ratio=16/9, lead="The game's own shape", text='Black bars stay on both screens. It is less work for the graphics chip.'),
            dict(id='21x9', name='21:9', ratio=64/27, lead='Fills the wide screen', text='It has more pixels than 16:9 too. On the MacBook thick black bars stay.')]))

    def test_welche_schirme(self):
        """Breit ist ein Schirm ab 2,2, aussen und nicht gespiegelt. Ein Mac, der nur 16:9 hat, wird nicht gefragt, und auch keiner, dessen Schirme niemand nennt"""
        gespiegelt, hoch, hochkant = BREIT+' mirrored', 'external 1920x1200', 'external 1440x3440'
        for schirme, soll in (([MACBOOK], '16x10'), ([MACBOOK, FLACH], '16x10'), ([MACBOOK, BREIT], '21x9'), ([BREIT, MACBOOK], '21x9'), ([BREIT], '21x9'), ([MACBOOK, gespiegelt], '16x10'),
                              ([MACBOOK, hochkant], '16x10'), ([hoch], '16x10'), ([FLACH, hoch], '16x10'), (['external 5120x1440'], '21x9'), (['external 2200x1000'], '21x9'), (['external 2199x1000'], None),
                              (['built-in 2240x1260'], None), (['built-in 2560x1440', FLACH], None), (['built-in 3440x1440'], None), ([FLACH], None), ([gespiegelt], None), ([hochkant], None), ([], None),
                              (['external 0x0'], None), (['external 3440 x 1440'], None), (['etwas'], None), (['built-in 1512x982 mirrored'], '16x10')):
            z = self.fenster(*schirme)
            self.assertEqual(z and (z['shapes']['chosen'], '21x9' in [w['id'] for w in z['shapes']['values']]), soll and (soll, soll == '21x9'), schirme)
        # Gezeichnet werden hoechstens zwei, in ihrer Form. Auf 32:9 fuellt auch 21:9 nicht alles, und das steht da
        def gezeichnet(*schirme):
            return [(s['laptop'], round(s['ratio'], 2)) for s in self.fenster(*schirme)['shapes']['screens']]
        self.assertEqual([gezeichnet(*x) for x in ([MACBOOK, FLACH], [BREIT, MACBOOK, hoch], [BREIT], [hoch, FLACH], [MACBOOK, 'external 5120x1440'], ['external 9000x1000'])],
                         [[(True, 1.6)], [(True, 1.6), (False, 2.37)], [(False, 2.37)], [(False, 1.6)], [(True, 1.6), (False, 3.56)], [(False, 3.6)]])
        self.assertEqual([self.fenster(*x)['shapes']['values'][-1] for x in (['external 5120x1440'], [MACBOOK, 'external 5120x1440'])], [
            dict(id='21x9', name='21:9', ratio=64/27, lead='Wider than 16:9', text='It has more pixels than 16:9. Thick black bars stay left and right.'),
            dict(id='21x9', name='21:9', ratio=64/27, lead='Wider than 16:9', text='It has more pixels than 16:9 too. On every screen thick black bars stay.')])
        with mock.patch.dict(os.environ):
            del os.environ[bildformat.SCHIRME]
            self.assertEqual((self.ids(), self.dateien()), ([], []))

    def test_nur_was_wirklich_passt(self):
        """"Fills the whole screen" steht genau dort, wo hoechstens 2 % des Schirms schwarz bleiben. Einer mit 4:3 oder 3:2, so auch ein iPad, ist hoeher als 16:10: Dort werden die
        Balken nur kleiner, und die Zeichnung zeigt ihn in seiner Form, also mit ihnen"""
        for schirm in ('1920x1200', '2560x1600', '1680x1050', '2560x1080', '3440x1440', '3840x1600', '5120x2160', '5120x1440', '3840x2560', '2160x1440', '1600x1200', '1280x1024', '1366x1024', '1194x834'):
            b, h = map(int, schirm.split('x'))
            z = self.fenster('external '+schirm)['shapes']
            for w in z['values']:
                rest = 1-min(b/h/w['ratio'], w['ratio']*h/b)
                self.assertEqual(w['lead'] == 'Fills the whole screen', rest < .02, (schirm, w['name']))
                self.assertEqual('stay' in w['text'], rest >= .02, (schirm, w['name']))
            [gezeichnet] = z['screens']
            self.assertLess(abs(gezeichnet['ratio']*h/b-1), .02, schirm)
        hoch = self.fenster('external 1600x1200')['shapes']['values']
        self.assertEqual([(w['lead'], w['text']) for w in hoch], [('Taller than 16:9', 'It has more pixels than 16:9. Smaller black bars stay above and below.'),
                                                                  ("The game's own shape", 'Black bars stay above and below. It is less work for the graphics chip.')])
        ipad = self.fenster(MACBOOK, 'external 1366x1024')['shapes']
        self.assertEqual((ipad['screens'], [(w['lead'], w['text']) for w in ipad['values']]), ([dict(laptop=True, ratio=1.6)], [
            ('Fills the MacBook', 'It has more pixels than 16:9. On the squarer screen smaller black bars stay.'), ("The game's own shape", 'Black bars stay on both screens. It is less work for the graphics chip.')]))

    def test_saetze_stimmen(self):
        """Fuer jede Mischung von Schirmen: Balken nennt der Satz genau dort, wo welche bleiben, und "fills" nur, wo keine bleiben"""
        namen, voll = bildformat.NAMEN, bildformat.FUELLT
        for n in range(1, 7):
            for da in itertools.combinations(('macbook', 'high', 'square', 'wide', 'ultra', 'flat'), n):
                for k in o.FORMATE if da != ('flat',) else ():          # dort fragt niemand (lohnt)
                    kurz, satz = bildformat.saetze(k, da)
                    fuellt, balken = {a for a in da if a in voll[k]}, {a for a in da if a not in voll[k]}
                    self.assertEqual('ars stay' in satz, bool(balken), (da, k, satz))
                    self.assertEqual(kurz.startswith('Fills'), k != '16x9' and bool(fuellt), (da, k))
                    for a in fuellt:
                        self.assertNotIn(namen[a], satz, (da, k))
                        self.assertNotIn('every screen', satz.replace('every screen that is not 16:9', ''), (da, k))
                    self.assertTrue(len(kurz) <= 26 and len(satz) <= 100, (len(satz), satz))

    def test_einmal(self):
        """Ansehen schreibt nichts. Jede Antwort genuegt fuer immer. Wer es wegklickt, behaelt 16:9 und alles, wie es war"""
        for schirme in (MACBOOK, MACBOOK+';'+BREIT):
            with mock.patch.dict(os.environ, {bildformat.SCHIRME: schirme}):
                self.assertEqual((self.ids(), self.ids(), self.dateien()), (['aspect'],)*2+([],))
                self.assertEqual((self.ids(*self.NEIN), self.ids(), self.dateien()), ([], [], ['bildformat-gefragt']))
            (self.d/'bildformat-gefragt').unlink()
        vorher = dict(o.STANDARD, console='s', traffic=1.0, hud='bridge', controller='keyboard')
        for k in ('16x10', '16x9', '21x9'):
            (self.d/'auswahl.json').write_text(json.dumps(vorher))
            z = zustand(self.lage, '--popup', 'aspect', '--button', k)
            self.assertEqual((z['popups'], z['wish'], self.auswahl(), self.ids()), ([], dict(vorher, aspect=k), dict(vorher, aspect=k), []))
            (self.d/'bildformat-gefragt').unlink()
        self.assertEqual(self.ids(), [])                                                   # 21:9 ist gewaehlt: Da ist nichts mehr zu fragen

    def test_wer_schon_gewaehlt_hat(self):
        """Im Reiter oder im Terminal, auch 16:9. Eine andere Einstellung zaehlt nicht, ein Profil auch nicht"""
        self.assertEqual(self.ids('--choice', '{"hud": "off"}', '--save'), ['aspect'])
        self.assertEqual(self.ids('--profile', 'metalfx', '--save'), ['aspect'])
        self.ids('--choice', '{"aspect": "16x9"}')
        self.assertEqual(self.ids(), ['aspect'])                                           # das war nur zum Ansehen
        for k in ('16x9', '16x10'):
            self.assertEqual(self.ids('--choice', '{"aspect": "%s"}' % k, '--save'), [])
            self.assertEqual(self.ids('--choice', '{"aspect": "16x9"}', '--save'), [])
            (self.d/'bildformat-gefragt').unlink()
        self.assertEqual(self.ids(), ['aspect'])

    def test_erst_wenn_das_programm_es_kann(self):
        """Heute kann es keines: Niemand wird gefragt, und die Frage ist nicht verbraucht"""
        self.assertEqual((self.ids(lage=self.mac(kann=False)), self.dateien()), ([], []))
        (self.d/'nur-lokal/titel.toml').rename(self.d/'nur-lokal/weg')           # ohne die Angaben zum Spiel auch nicht. Als Series S braucht es sie nicht
        self.assertEqual([bool(self.fenster(MACBOOK, lage=self.mac(), console=k)) for k in 'xs'], [False, True])
        (self.d/'nur-lokal/weg').rename(self.d/'nur-lokal/titel.toml')
        self.assertEqual(self.ids(lage=self.mac()), ['aspect'])

    def test_das_fenster_von_vorher(self):
        """Gleich nach dem Update ist es noch offen. Es kann die Schirme nicht zeichnen und nennt sie nicht, also wartet die Frage auf das neue"""
        for alt in ('', 'amd', 'aspects'):
            with mock.patch.dict(os.environ, {popups.KNOEPFE: alt}):
                self.assertEqual((self.ids(), self.dateien()), ([], []))
        self.assertEqual(self.ids(), ['aspect'])

    def test_nur_in_ruhe(self):
        self.assertEqual(self.ids(lage=self.mac(da=False)), [])                            # Setup ist nicht fertig
        with lauf.allein(self.lage.orte):
            self.assertEqual(self.ids(), [])
        with mock.patch.object(wache, 'gesperrt', return_value='The graphics chip hung.'):
            self.assertEqual(self.ids(), [])
        self.assertEqual((self.fenster(MACBOOK, version='original'), self.ids()), (None, ['aspect']))         # das Original hat seine eigenen Einstellungen

    def test_reihenfolge(self):
        """Zuerst das Format, dann Redstone, denn das gibt es nur bei 16:9. Wer 16:10 waehlt, bekommt den Hinweis darauf nicht, und er wartet"""
        popups.redstone_gezeigt(self.lage.orte).unlink()
        with mock.patch.object(update, 'wartet', return_value=neues(titel=['Neu'])):
            lage = self.mac('Apple M4 Max')
            self.assertEqual(self.ids(lage=lage), ['aspect', 'redstone', 'm5_shaders', 'update'])
            self.assertEqual(self.ids('--popup', 'aspect', '--button', '16x10', lage=lage), ['m5_shaders', 'update'])
            self.assertEqual(self.ids('--choice', '{"aspect": "16x9"}', '--save', lage=lage), ['redstone', 'm5_shaders', 'update'])

    def test_wer_redstone_benutzt(self):
        """erfaehrt vorher, dass es das nur bei 16:9 gibt, und was stattdessen kommt. Alle anderen lesen davon nichts"""
        for teil in ('src', 'build'):
            (self.d/'nur-lokal/fsr4'/teil).mkdir(parents=True)
        lage, satz = self.mac(), 'AMD Redstone only works with 16:9. With any other choice '
        lage.merker.update(redstone_stand='gut', **{n: '' for n in ('ohne_redstone', 'zwischenbilder', 'groessen', 'fsr4_nur_1080')})
        p = mock.patch.object(Lage, '_fsr4', return_value=('', False))
        p.start()
        self.addCleanup(p.stop)
        for schirme in ([MACBOOK], [MACBOOK, BREIT]):
            self.assertEqual([self.fenster(*schirme, lage=lage, frame_generation=x)['shapes']['note'] for x in ('off', 'on', 'redstone')], ['', '', satz+'Apple MetalFX makes the pictures in between.'])
        self.assertEqual(self.fenster(MACBOOK, lage=lage, frame_generation='redstone', output='4k', inner='1472x828')['shapes']['note'], satz+'there are no pictures in between.')
        with mock.patch.object(o, 'REDSTONE_FORMATE', ('16x9', '21x9')):         # lernt es eines dazu, steht es von selbst da, und kann es alle, steht nichts mehr da
            self.assertEqual([self.fenster(*x, lage=lage, frame_generation='redstone')['shapes']['note'].split('.')[0] for x in ([MACBOOK], [MACBOOK, BREIT])],
                             ['AMD Redstone only works with 16:9', 'AMD Redstone only works with 16:9 or 21:9'])
        with mock.patch.object(o, 'REDSTONE_FORMATE', (*o.FORMATE,)):
            self.assertEqual(self.fenster(MACBOOK, BREIT, lage=lage, frame_generation='redstone')['shapes']['note'], '')


class Native(unittest.TestCase):
    """Eine Fassung braucht neue Shader, bevor das Spiel startet. Das Fenster dazu kommt mit dem Stand der Shader und nicht mit den anderen: Ihn zu holen dauert ein, zwei Sekunden"""
    WARUM = 'Before you play, this Mac has to make new shaders. It takes about 3 min on this Mac.'

    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.d = Path(d.name).resolve()
        self.lage = mac('Apple M5 Pro', 1010, self.d)
        p = mock.patch.object(update, 'wartet', return_value=None)
        p.start()
        self.addCleanup(p.stop)
        popups.redstone_gezeigt(self.lage.orte).touch()

    def fenster(self, **mehr):
        """Was die App auf  starter.py shaders status --json  bekommt, wenn die Werkstatt das sagt"""
        sie = dict(dict(art='status', noetig=True, warum=self.WARUM, fassung='f1', text='x'), **mehr)
        (self.d/'w.py').write_text('print(%r)' % json.dumps(sie))
        with mock.patch.object(werkstatt, 'DATEI', self.d/'w.py'), mock.patch.object(starter.Orte, 'lesen', return_value=self.lage.orte), contextlib.redirect_stdout(io.StringIO()) as aus:
            self.assertEqual(starter.main(['shaders', 'status', '--json']), int(sie['art'] == 'error'))
        [zeile] = aus.getvalue().splitlines()
        return json.loads(zeile)['popups']

    def ids(self, **mehr):
        return [z['id'] for z in self.fenster(**mehr)]

    def test_was_darin_steht(self):
        [z] = self.fenster()
        self.assertEqual((z['id'], z['title'], z['text'], z['points'], z['advice'], z['wait'], [(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']]),
                         ('native-f1', 'Your Mac needs new shaders', self.WARUM, [], None, 0, [('now', 'Make native', True, 'native'), ('no', 'Not now', False, '')]))
        app = ''.join(p.read_text(encoding='utf-8') for p in (HIER.parent/'app').glob('*.swift'))
        self.assertEqual(app.count('if button.go == "native" { prepareShaders(all: true) }'), 1)

    def test_volle_platte(self):
        """Dann hilft der Knopf noch nicht. Es steht da, wie viel fehlt, und dass auch das Spiel Platz braucht"""
        [z] = self.fenster(hilft='platz', warum='Please free up 1.4 GB more.')
        self.assertEqual((z['text'], [(b['title'], b['main'], b['go']) for b in z['buttons']]), ('Please free up 1.4 GB more.'+werkstatt.SPIEL_AUCH, [('OK', True, '')]))

    def test_einmal_je_fassung(self):
        """Ansehen schreibt nichts, und eine Antwort genuegt, gleich welche. Pflicht bleibt es danach trotzdem. Die naechste Fassung und das naechste macOS fragen wieder"""
        vorher, wunsch = sorted(p.name for p in self.d.iterdir()), zustand(self.lage)['wish']
        self.assertEqual((self.ids(), self.ids(), sorted(p.name for p in self.d.iterdir())), (['native-f1'], ['native-f1'], sorted([*vorher, 'w.py'])))
        for fassung, knopf in (('f1', 'no'), ('f2', 'now'), ('f3', 'gibt es nicht')):
            self.assertEqual(self.ids(fassung=fassung), ['native-'+fassung])
            z = zustand(self.lage, '--popup', 'native-'+fassung, '--button', knopf)
            self.assertEqual(([x['id'] for x in z['popups']], z['wish'], (self.d/'auswahl.json').exists()), ([], wunsch, False))
            self.assertEqual(self.ids(fassung=fassung), [])
        (self.d/'native-gezeigt').write_bytes(b'\xff')                 # nicht zu lesen: dann lieber noch einmal
        self.assertEqual(self.ids(), ['native-f1'])

    def test_ganz_volle_platte(self):
        """Geht nicht einmal der Vermerk noch darauf, antwortet der Kern trotzdem. Das Fenster fragt dann erst wieder, wenn jemand es neu oeffnet (app/Popups.swift, due)"""
        with mock.patch.object(Path, 'write_text', side_effect=OSError(28, 'No space left on device')):
            self.assertEqual(zustand(self.lage, '--popup', 'native-f1', '--button', 'no')['popups'], [])
        self.assertEqual(self.ids(hilft='platz'), ['native-f1'])

    def test_wann_keines_kommt(self):
        """Es ist nicht Pflicht, die Werkstatt weiss nichts, sie arbeitet schon, oder Setup muss zuerst etwas richten: Das steht dann oben im Fenster, mit seinem Knopf"""
        for mehr in (dict(noetig=False), dict(noetig=False, warum=''), dict(art='error'), dict(laeuft=True), dict(hilft='setup')):
            self.assertEqual(self.fenster(**mehr), [], mehr)
        self.assertEqual(popups.alle(self.lage, o.STANDARD, None), [])      # und nie bei den anderen, die ohne die Werkstatt auskommen


class Fenster(tu.Basis):
    """Der ganze Weg eines Updates, so wie ihn die App geht: suchen, zeigen, antworten"""
    def setUp(self):
        super().setUp()
        self.lage = mac('Apple M4 Max', 1009, self.w/'heim')
        popups.gefragt(self.lage.orte).touch()
        for name in ('stand', 'wartet', 'spaeter'):         # sie sehen sonst in diesem Repo nach
            p = mock.patch.object(getattr(update, name), '__defaults__', (self.repo,))
            p.start()
            self.addCleanup(p.stop)

    def fenster(self, *worte):
        return [z['id'] for z in zustand(self.lage, *worte)['popups']]

    def veroeffentlichen(self, kennung, chips='all'):
        self.schreiben(self.w/'fern', tu.liste(tu.eintrag(kennung, kennung, chips=chips)), kennung)
        self.assertEqual(update.von_selbst(self.lage.orte, self.repo)['state'], 'new')

    def test_ein_update(self):
        self.assertEqual(self.fenster(), [])
        self.veroeffentlichen('2027-01-01')
        self.assertEqual((self.fenster(), self.fenster()), (['update'], ['update']))          # bis jemand antwortet
        with lauf.allein(self.lage.orte):                                                    # Spiel, Setup, Shader, Update
            self.assertEqual(self.fenster(), [])
        with mock.patch.object(wache, 'gesperrt', return_value='The graphics chip hung.'):
            self.assertEqual(self.fenster(), [])
        self.lage.orte.da = False
        self.assertEqual(self.fenster(), [])
        self.lage.orte.da = True
        for i, knopf in enumerate(('later', 'now', 'gibt es nicht'), 2):
            self.assertEqual((self.fenster('--popup', 'update', '--button', knopf), self.fenster()), ([], []))
            update.merken(self.lage.orte, looked=None)
            self.veroeffentlichen('2027-01-%02d' % i)                                       # ein weiteres Update meldet sich wieder
            self.assertEqual(self.fenster('--popup', 'gibt es nicht', '--button', 'later'), ['update'])
        update.merken(self.lage.orte, auto=False)
        self.assertEqual(self.fenster(), [])

    def test_die_antwort_aendert_keine_einstellung(self):
        self.veroeffentlichen('2027-01-01')
        self.fenster('--popup', 'update', '--button', 'now')
        self.assertFalse((self.w/'heim/auswahl.json').exists())
        self.fenster('--choice', '{"hud": "apple"}', '--save')
        vorher = (self.w/'heim/auswahl.json').read_bytes()
        self.fenster('--popup', 'update', '--button', 'later')
        self.assertEqual((self.w/'heim/auswahl.json').read_bytes(), vorher)


if __name__ == '__main__':
    unittest.main()
