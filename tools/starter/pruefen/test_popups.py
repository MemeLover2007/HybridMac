# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Fenster, die von selbst aufgehen: was darin steht, fuer welchen Chip, wann und wie oft. Ohne Netz und ohne die App.
   /usr/bin/python3 -I -B test_popups.py"""
import contextlib
import io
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
from kern import benchmark, bericht, karte_voll, lauf, optionen as o, orte, popups, profile, protokoll, umstieg, wache, werkstatt      # noqa: E402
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
        self.assertEqual((app.count('"%s": "amd share use"' % popups.KNOEPFE), app.count('if button.go == "amd" { getAMD() }')), (1, 1))

    def test_wer_es_nicht_braucht(self):
        self.assertEqual(self.ids(lage=mac('Apple M5 Pro', 1010, self.d, da=False)), [])          # Setup ist nicht fertig
        self.assertEqual(popups.alle(self.lage, dict(o.STANDARD, version='original'), None), [])
        self.assertEqual(self.ids('--choice', '{"frame_generation": "redstone"}', '--save'), [])  # wer es selbst waehlt, kennt es
        self.assertEqual(self.ids('--choice', '{"frame_generation": "off"}', '--save'), [])
        (self.d/'redstone-gezeigt').unlink()
        self.assertEqual(self.ids(), ['redstone'])
        redstone_legen(self.d)
        self.assertEqual(self.ids(lage=mac('Apple M5 Pro', 1010, self.d)), [])                    # es ist schon da


class KarteVoll(tp.MitLauf):
    """Ging dem Grafikchip in der letzten Sitzung der Speicher aus, sagt ein Fenster einmal, was hilft, und ein Knopf stellt es ein. Sonst erfaehrt niemand etwas davon"""
    GROSS = dict(o.STANDARD, console='s', output='1440p', inner='1472x828', raytracing='on')

    def setUp(self):
        super().setUp()
        p = mock.patch.object(update, 'wartet', return_value=None)
        p.start()
        self.addCleanup(p.stop)
        with self.orte.hybrid.exe.open('a') as h:            # ein Programm von heute: Es nimmt jede Groesse
            h.write(' WINMAC_RENDER_AT path as a Series S '+orte.KLEINER)
        self.lage = Lage(self.orte, dict(geraet=dict(chip='Apple M4', familie=1009, ram_gib=16), optionen={}))
        for f in (popups.redstone_gezeigt, popups.gefragt):          # diese Fenster kaemen sonst dazu
            f(self.orte).touch()

    def sitzung(self, wahl, verloren=131, name='20261224-100000-000001_Hybrid_1'):
        run = self.lauf(bilder=900, name=name, **{n: wahl[n] for n in ('console', 'output', 'inner', 'raytracing')})
        with (run/'Spiel.log').open('a') as h:
            h.write('GPUCLOCK 4 901 5 0 0 5 0 8\n'*verloren+'GPUCLOCK 4 901 5 0 0 5 0 3\n')
        return Path(protokoll.packen(run, self.orte)['path'])

    def test_was_darin_steht_und_was_der_knopf_tut(self):
        starter.auswahl_merken(self.lage, self.GROSS)
        p = self.sitzung(self.GROSS)
        [z] = zustand(self.lage)['popups']
        self.assertEqual((z['id'], z['title'], z['advice'], z['wait'], [(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']]),
                         ('memory-full-'+p.name, 'The graphics memory was full', None, 0, [('use', 'Use 1080p', True, ''), ('no', 'Not now', False, '')]))
        self.assertIn('dropped 131 pieces of work.', z['text'])
        self.assertEqual(z['points'][:2], ['Output 1080p, rendered at 1280 × 720, needs about 1 GB less.', 'Ray tracing off needs less too.'])
        self.assertEqual(popups.knapp(z['points']), z['points'])           # passt ohne Rollen
        self.assertNotRegex(' '.join([z['title'], z['text'], *z['points']]), r"(?i)\b(we|us|our|ours|let's)\b")
        # Auch die Zusammenfassung und die fertige Nachricht sagen es, und was hilft
        s, text, _ = protokoll.lesen(p)
        zeile = 'Full       the graphics memory: 131 pieces of work lost. Output 1080p, rendered at 1280 × 720, needs about 1 GB less'
        self.assertIn('\n'+zeile+'\n', text)
        self.assertIn(zeile, bericht.eckdaten(s))
        z = zustand(self.lage, '--popup', z['id'], '--button', 'use')
        self.assertEqual((z['popups'], {n: z['wish'][n] for n in self.GROSS if z['wish'][n] != self.GROSS[n]}), ([], dict(output='1080p', inner='1280x720')))
        self.assertEqual({n: starter.auswahl_lesen(self.lage)[n] for n in ('console', 'output', 'inner', 'raytracing')}, dict(console='s', output='1080p', inner='1280x720', raytracing='on'))

    def test_es_zaehlt_womit_das_spiel_hier_startet(self):
        """Mit 16 GB laeuft auch die gewuenschte Series X, die Vorgabe, als Series S mit 1080p, und auf einem M2 gibt es kein Raytracing. Was schon so ist, bietet das Fenster nicht an: Der
        Knopf taete nichts"""
        m2 = Lage(self.orte, dict(geraet=dict(chip='Apple M2 Pro', familie=1008, ram_gib=16), optionen={}))
        x = dict(self.GROSS, console='x', output='1440p')
        for lage, wunsch, knoepfe in ((self.lage, x, ['ok']), (m2, x, ['ok']), (self.lage, self.GROSS, ['use', 'no']), (m2, self.GROSS, ['use', 'no'])):
            hier = o.angepasst(wunsch, lage)[0]
            starter.auswahl_merken(lage, wunsch)
            self.sitzung(hier)
            [z] = zustand(lage)['popups']
            self.assertEqual([k['id'] for k in z['buttons']], knoepfe, (lage.chip, wunsch))
            self.assertEqual('Ray tracing off' in ' '.join(z['points']), lage is not m2, lage.chip)
            shutil.rmtree(self.w/'Laeufe.noindex')
        # 4K geht hier nicht, bleibt aber gewuenscht: Der Knopf stellt nur um, was darauf steht
        gross = dict(self.GROSS, output='4k', inner='1920x1080')
        starter.auswahl_merken(self.lage, gross)
        self.sitzung(o.angepasst(gross, self.lage)[0])
        [z] = zustand(self.lage)['popups']
        self.assertEqual(z['buttons'][0]['title'], 'Use 1280 × 720')
        wunsch = zustand(self.lage, '--popup', z['id'], '--button', 'use')['wish']
        self.assertEqual({n: w for n, w in wunsch.items() if w != gross[n]}, dict(inner='1280x720'))

    def test_hoechstens_einmal_je_sitzung(self):
        starter.auswahl_merken(self.lage, self.GROSS)
        self.sitzung(self.GROSS)
        [z] = zustand(self.lage)['popups']
        self.assertEqual(zustand(self.lage, '--popup', z['id'], '--button', 'no')['popups'], [])
        self.assertEqual((zustand(self.lage)['popups'], starter.auswahl_lesen(self.lage)['output']), ([], '1440p'))
        p = self.sitzung(self.GROSS, 1, '20261224-120000-000001_Hybrid_1')            # die naechste, in der es wieder geschah
        [z] = zustand(self.lage)['popups']
        self.assertEqual(z['id'], 'memory-full-'+p.name)
        self.assertIn('dropped one piece of work.', z['text'])
        with lauf.allein(self.orte):
            self.assertEqual(zustand(self.lage)['popups'], [])            # nie im Spiel

    def test_wann_keines_kommt(self):
        starter.auswahl_merken(self.lage, self.GROSS)
        self.assertIsNone(karte_voll.fenster(self.orte, self.GROSS))                # noch kein Log
        p = self.sitzung(self.GROSS, 0)              # ein Fehler, aber ein anderer
        self.assertIsNone(karte_voll.fenster(self.orte, self.GROSS))
        self.assertNotRegex(protokoll.lesen(p)[1], '(?m)^Full ')
        p = self.sitzung(self.GROSS, 5, '20261224-110000-000001_Hybrid_1')
        self.assertIsNotNone(karte_voll.fenster(self.orte, self.GROSS))
        self.assertIsNone(karte_voll.fenster(self.orte, dict(self.GROSS, output='1080p', inner='1280x720')))        # hat es schon selbst umgestellt
        p.write_bytes(p.read_bytes()[:99])
        self.assertIsNone(karte_voll.fenster(self.orte, self.GROSS))
        self.sitzung(self.GROSS, 0, '20261224-120000-000001_Hybrid_1')
        self.assertIsNone(karte_voll.fenster(self.orte, self.GROSS))                # es zaehlt nur die letzte

    def test_ohne_die_zeiten_der_karte(self):
        """Fehlen im Log die Zeilen mit den Zeiten der Karte, weiss es nur der Blick am Ende (nachher.belege), und wie oft es geschah, sagt dann niemand"""
        starter.auswahl_merken(self.lage, self.GROSS)
        run = self.lauf(bilder=900, **{n: self.GROSS[n] for n in ('console', 'output', 'inner', 'raytracing')})
        ende = json.loads((run/'Ende.json').read_text(encoding='utf-8'))
        ende['protokoll']['karte_voll'] = True
        (run/'Ende.json').write_text(json.dumps(ende), encoding='utf-8')
        p = Path(protokoll.packen(run, self.orte)['path'])
        [z] = zustand(self.lage)['popups']
        self.assertIn('ran out of memory and dropped work.', z['text'])
        self.assertIn('\nFull       the graphics memory: work lost. Output 1080p', protokoll.lesen(p)[1])

    def test_was_am_meisten_bringt(self):
        """Je Einstellung: was der Knopf umstellt. Eine Zahl steht nur dort, wo sie gezaehlt ist, und wer schon alles klein hat, bekommt keinen Knopf"""
        for wahl, neu, knopf, zahl in ((dict(output='1440p', inner='game'), dict(output='1080p', inner='1280x720'), 'Use 1080p', True), (dict(output='4k', inner='1472x828'), dict(output='1080p', inner='1280x720'), 'Use 1080p', False),
                                       (dict(output='1440p', inner='960x544'), dict(output='1080p'), 'Use 1080p', False), (dict(output='1080p', inner='1920x1080'), dict(inner='1280x720'), 'Use 1280 × 720', False),
                                       (dict(console='x', output='1440p', inner='1472x828'), dict(console='s', output='1080p', inner='1280x720'), 'Use Series S at 1080p', False),
                                       (dict(output='1080p', inner='game'), {}, 'OK', False), (dict(output='1080p', inner='960x544'), {}, 'OK', False)):
            wahl = dict(self.GROSS, **wahl)
            self.assertEqual(karte_voll.leichter(wahl), neu, wahl)
            self.sitzung(wahl)
            z = karte_voll.fenster(self.orte, wahl)
            self.assertEqual((z['buttons'][0]['title'], 'about 1 GB less' in z['points'][0], len(z['buttons'])), (knopf, zahl, 1+bool(neu)), wahl)
            self.assertEqual(('about 1 GB less' in karte_voll.satz(wahl), 'GB' in karte_voll.satz(wahl)), (zahl, zahl))
            shutil.rmtree(self.w/'Laeufe.noindex')
        self.assertEqual(karte_voll.leichter(dict(self.GROSS, version='original')), {})
        quelle_ = (REPO/'tools/metal/bridge/error-reason.h').read_text(encoding='utf-8')
        self.assertIn('case 8: return "%s";' % karte_voll.GRUND, quelle_)
        self.assertEqual(protokoll.GRUND[8], karte_voll.GRUND)
        self.assertIn('", inner %ld%s%s", code, name ? ", " : ""', quelle_)             # daraus wird karte_voll.ZEILE

    def test_was_vorher_geht(self):
        """Damit es nicht so weit kommt, geben winmac.exe und die Bruecke vorher her, was entbehrlich ist. Das prueft tight-memory.sh an ihrem Text und mit erfundenen Zahlen, ohne Karte"""
        r = sp.run(['/bin/sh', REPO/'tools/macos/tests/tight-memory.sh'], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout+r.stderr)


class LangeSitzung(tp.MitLauf):
    """Nach einer langen guten Sitzung fragt HybridMac einmal, ob jemand sie teilen moechte. Ohne einen Klick wird nichts verschickt, und auch danach erst vom Menschen selbst"""
    def setUp(self):
        super().setUp()
        for p in (mock.patch.object(update, 'wartet', return_value=None), mock.patch.dict(os.environ, {popups.KNOEPFE: 'amd share use'}), mock.patch.object(popups, 'dieses_update', lambda: '2026-12-30')):
            p.start()
            self.addCleanup(p.stop)
        self.lage = Lage(self.orte, dict(geraet=dict(chip='Apple M5 Pro', familie=1010), optionen={}))
        popups.redstone_gezeigt(self.orte).touch()          # dieses Fenster kaeme sonst zuerst

    def sitzung(self, name='20261224-100000-000001_Hybrid_1', aendern=lambda s: None, **mehr):
        """Eine Sitzung, wie sie gepackt daliegt. Die 34 Minuten stehen nur in der Zusammenfassung, sonst dauerte jeder dieser Tests lange"""
        z = protokoll.packen(self.lauf(bilder=9000, name=name, **mehr), self.orte)
        def lang(s, teile):
            s['launcher']['update'], s['performance']['seconds'], s['performance']['menu_seconds'] = '2026-12-30', 2040, 65
            aendern(s)
        self.zip_aendern(z['path'], lang)
        return Path(z['path'])

    def ids(self, *worte):
        return [z['id'] for z in zustand(self.lage, *worte)['popups']]

    def test_was_darin_steht(self):
        p = self.sitzung()
        [z] = popups.alle(self.lage, o.STANDARD, None)
        self.assertEqual((z['id'], z['log'], z['title'], z['advice'], z['wait'], [(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']]),
                         ('long-session-2026-12-30', p.name, 'You played for 35 min', None, 0, [('share', 'Share…', True, 'share'), ('no', 'Not now', False, '')]))
        self.assertEqual(popups.knapp(z['points']), z['points'])           # passt ohne Rollen
        alles = z['text']+' '.join(z['points'])
        self.assertRegex(alles, 'without a crash, at 19.9 real frames per second.*You tick the two boxes at the end and send it yourself.*Nothing is sent before you click')
        self.assertNotRegex(z['title']+alles, r"(?i)\b(we|us|our|ours|let's)\b")
        self.zip_aendern(p, lambda s, teile: s['performance'].update(seconds=12300, menu_seconds=600))
        self.assertEqual(popups.alle(self.lage, o.STANDARD, None)[0]['title'], 'You played for 3 h 35 min')

    def test_wann_keines_kommt(self):
        """Zu kurz, schlecht ausgegangen, ein Benchmark, eine fruehere Fassung, ohne Zahlen, und nie neben einem anderen Fenster"""
        p = self.sitzung()
        teile = p.read_bytes()
        for was, tun in (('kurz', lambda s: s['performance'].update(seconds=1799)), ('Fehler', lambda s: s.update(ended='error')), ('Haenger', lambda s: s.update(ended='hang', hang='x')),
                         ('abgerissen', lambda s: s.update(ended='still running or lost')), ('macOS haelt es', lambda s: s.update(held_by_macos=True)),
                         ('Aussetzer am Ende', lambda s: s['guard'].update(at_the_end=True)), ('Benchmark', lambda s: s.update(benchmark_run=dict(profile='x', differs=[], finished=True))),
                         ('von davor', lambda s: s['launcher'].update(update='2026-12-29')), ('ganz alt', lambda s: s.pop('launcher')), ('ohne Zahlen', lambda s: s.update(benchmark={}))):
            self.zip_aendern(p, lambda s, _: tun(s))
            self.assertEqual(popups.alle(self.lage, o.STANDARD, None), [], was)
            p.write_bytes(teile)
        self.zip_aendern(p, lambda s, _: s.update(ended='stopped by you'))
        self.assertEqual(self.ids(), ['long-session-2026-12-30'])
        p.write_bytes(teile[:len(teile)//2])
        self.assertEqual(self.ids(), [])                # halb geschrieben
        p.write_bytes(teile)
        for alt in ('', 'amd'):                         # das Fenster von vor dem Update kennt den Knopf nicht
            with mock.patch.dict(os.environ, {popups.KNOEPFE: alt}):
                self.assertEqual(self.ids(), [])
        self.assertEqual(popups.alle(mac('Apple M5 Pro', 1010, self.orte.ordner, da=False), o.STANDARD, None), [])       # Setup ist nicht fertig
        with lauf.allein(self.orte):
            self.assertEqual(self.ids(), [])            # nie im Spiel
        self.sitzung('20261224-120000-000001_Hybrid_1', lambda s: s['performance'].update(seconds=300))
        self.assertEqual(self.ids(), [])                # es zaehlt nur die letzte

    def test_nie_mit_einem_anderen(self):
        """Und auch nicht gleich danach: Erst wenn die App das naechste Mal fragt"""
        self.sitzung()
        update.wartet.return_value = neues(titel=['Neu'])
        self.assertEqual(self.ids(), ['update'])
        update.wartet.return_value = None
        self.assertEqual((self.ids('--popup', 'update', '--button', 'later'), self.ids()), ([], ['long-session-2026-12-30']))

    def test_einmal_je_fassung(self):
        p, id = self.sitzung(), 'long-session-2026-12-30'
        for knopf in ('no', 'share'):
            self.assertEqual((self.ids(), self.ids(), self.ids('--popup', id, '--button', knopf), self.ids()), ([id], [id], [], []))      # nur ansehen verbraucht nichts
            popups.lang_gefragt(self.orte).unlink()
        popups.lang_merken(self.orte, 'long-session-2026-12-29')
        self.assertEqual(self.ids(), [id])              # die Antwort galt einer frueheren Fassung
        popups.lang_gefragt(self.orte).unlink()
        kurz = self.sitzung('20261224-090000-000001_Hybrid_1', lambda s: s['performance'].update(seconds=300))
        for welches, danach in ((kurz, [id]), (p, [])):       # wer genau diese Sitzung schon selbst teilt, muss nicht mehr gefragt werden
            with mock.patch.object(starter.Orte, 'lesen', return_value=self.orte), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(starter.main(['logs', 'report', str(welches), '--scene', 'world', '--json']), 0)
            self.assertEqual(self.ids(), danach)

    def test_volle_platte(self):
        self.sitzung()
        with mock.patch.object(Path, 'write_text', side_effect=OSError(28, 'voll')):
            popups.lang_merken(self.orte, 'x')
        self.assertEqual(self.ids(), ['long-session-2026-12-30'])

    def test_nichts_privates(self):
        """Weder im Fenster noch im Formular, das "Share…" oeffnet: kein Name, kein Ordner, kein anderes Programm, nichts aus der eigenen Notiz"""
        run = self.lauf(bilder=9000)
        start = json.loads((run/'Start.json').read_text())
        (run/'Start.json').write_text(json.dumps(dict(start, fremdlast=dict(programme=['Geheimprogramm'], cpu=5), command=[str(self.orte.spiel)])))
        with (run/'Spiel.log').open('a') as h:
            h.write('2026-12-24T10:00:01Z ERROR x: %s/geheim %s@beispiel.org C:\\users\\%s\\Desktop\n' % (tp.HAUS, 'karla', 'karla'))
        p = Path(protokoll.packen(run, self.orte, 'Karla war hier, %s/geheim' % tp.HAUS)['path'])
        self.zip_aendern(p, lambda s, _: (s['launcher'].update(update='2026-12-30'), s['performance'].update(seconds=2040)))
        [z] = popups.alle(self.lage, o.STANDARD, None)
        r = bericht.machen(p, self.orte, 'world')
        for wo, t in (('Fenster', json.dumps(z)), ('Text', r['text']), ('Formular', urllib.parse.unquote(r['link']))):
            for privat in (tp.HAUS, str(self.w), str(Path.home()), Path.home().name, str(self.orte.spiel), self.orte.exe_name, 'karla', 'geheim', '/Users/', 'C:\\'):
                self.assertNotIn(privat.lower(), t.lower(), wo)
        self.assertTrue(r['link'].startswith('https://github.com/metalwatch-vi/metalwatch-vi.github.io/issues/new?template=benchmark_report.yml&'))


class OhneStrahlen(tp.MitLauf):
    """Nach drei oder mehr Aussetzern auf M3 und M4, bei denen Arbeit mit Strahlen verloren ging, bietet HybridMac einmal an, Raytracing auszuschalten"""
    def setUp(self):
        super().setUp()
        for p in (mock.patch.object(update, 'wartet', return_value=None), mock.patch.dict(os.environ, {popups.KNOEPFE: 'amd share use'})):
            p.start()
            self.addCleanup(p.stop)
        self.lage = self.auf('Apple M4 Max', 1009)
        popups.redstone_gezeigt(self.orte).touch()
        popups.gefragt(self.orte).touch()

    def auf(self, chip, familie):
        return Lage(self.orte, dict(geraet=dict(chip=chip, familie=familie), optionen={}))

    def sitzung(self, name='20261224-100000-000001_Hybrid_1', **guard):
        p = Path(protokoll.packen(self.lauf(bilder=300, name=name), self.orte)['path'])
        self.war(p, **guard)
        return p

    def war(self, p, **guard):
        self.zip_aendern(p, lambda s, _: (s['settings'].update(raytracing='on'), s['guard'].update(dict(dropouts_survived=3, lost_with_rays=3, lost_without_rays=0, trial=''), **guard)))

    def ids(self, *worte, lage=None):
        return [z['id'] for z in zustand(lage or self.lage, *worte)['popups']]

    def test_was_darin_steht(self):
        p = self.sitzung(dropouts_survived=12, lost_with_rays=14)
        [z] = popups.alle(self.lage, o.STANDARD, None)
        self.assertEqual((z['id'], z['title'], z['advice'], z['wait'], [(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']]),
                         ('dropouts', 'The graphics chip stopped 12 times', None, 0, [('use', 'Turn it off', True, ''), ('no', 'Leave it on', False, '')]))
        self.assertEqual(popups.knapp(z['points']), z['points'])           # passt ohne Rollen
        alles = z['title']+' '+z['text']+' '+' '.join(z['points'])
        self.assertRegex(alles, r'in your last session\. All of the work it lost had ray tracing in it\..* I cannot promise .*nobody has measured it yet')
        self.assertNotRegex(alles, r"(?i)\b(we|us|our|ours|let's|recommend\w*|fix\w*)\b")
        self.zip_aendern(p, lambda s, _: s['guard'].update(lost_without_rays=2))
        self.assertIn('. Most of the work it lost had ray', popups.alle(self.lage, o.STANDARD, None)[0]['text'])
        # Return drueckt den Knopf nicht, der etwas umstellt, und das Fenster sagt, dass es das kann
        self.assertIn('button.id == "use" ? nil', (HIER.parent/'app/Popups.swift').read_text(encoding='utf-8'))

    def test_wann_keines_kommt(self):
        p = self.sitzung()
        for guard in (dict(dropouts_survived=2), dict(lost_with_rays=2), dict(lost_without_rays=2), dict(trial='compare')):
            self.war(p, **guard)
            self.assertEqual(self.ids(), [], guard)
        self.war(p)
        self.assertEqual(self.ids(), ['dropouts'])
        for chip, familie in (*CHIPS.items(), *NEU.items(), *FREMD.items()):
            self.assertEqual(self.ids(lage=self.auf(chip, familie)), ['dropouts'] if familie == 1009 else [], chip)
        for alt in ('', 'amd', 'amd share'):            # ein Fenster von vor dem Update: Dort drueckte Return den Knopf
            with mock.patch.dict(os.environ, {popups.KNOEPFE: alt}):
                self.assertEqual(self.ids(), [])
        for wahl in (dict(raytracing='off'), dict(version='original')):
            self.assertEqual(popups.alle(self.lage, dict(o.STANDARD, **wahl), None), [], wahl)
        update.wartet.return_value = neues(titel=['Neu'])
        self.assertEqual(self.ids(), ['update'])        # das Update zuerst
        update.wartet.return_value = None
        with lauf.allein(self.orte):
            self.assertEqual(self.ids(), [])            # nie im Spiel
        for aendern in (lambda s: s['settings'].update(raytracing='off'), lambda s: s['guard'].pop('lost_with_rays')):        # ohne Strahlen gespielt; eine Fassung von frueher
            self.war(p)
            self.zip_aendern(p, lambda s, _: aendern(s))
            self.assertEqual(self.ids(), [])
        self.war(p)
        self.assertEqual(self.ids(), ['dropouts'])
        self.sitzung('20261224-120000-000001_Hybrid_1', dropouts_survived=0, lost_with_rays=0)
        self.assertEqual(self.ids(), [])                # es zaehlt nur die letzte

    def test_die_knoepfe(self):
        """"Leave it on" laesst alles, wie es ist, und "Turn it off" aendert nur Raytracing. Danach fragt es nie wieder"""
        self.sitzung()
        wahl = lambda: zustand(self.lage)['wish']       # was gespeichert ist, auch das, was auf diesem Mac gerade nicht geht
        popups.ohne_strahlen_gefragt(self.orte).touch()
        zustand(self.lage, '--choice', '{"fsr4": "on", "frame_generation": "on", "m5_shaders": "on", "draw_distance": 1.0}', '--save')
        vorher = wahl()
        for knopf, soll in (('no', vorher), ('use', dict(vorher, raytracing='off'))):
            popups.ohne_strahlen_gefragt(self.orte).unlink()
            self.assertEqual((self.ids(), self.ids(), vorher['raytracing']), (['dropouts'], ['dropouts'], 'on'))       # nur ansehen verbraucht nichts
            self.assertEqual((self.ids('--popup', 'dropouts', '--button', knopf), wahl()), ([], soll))
        zustand(self.lage, '--choice', '{"raytracing": "on"}', '--save')
        self.assertEqual((wahl()['raytracing'], self.ids()), ('on', []))

    def test_nie_mit_einem_anderen(self):
        """Es kommt allein und vor allem, was HybridMac sonst anbietet, aber nie gleich nach der Antwort auf ein anderes: Erst wenn die App das naechste Mal fragt"""
        self.sitzung()
        update.wartet.return_value = neues(titel=['Neu'])
        self.assertEqual(self.ids(), ['update'])
        update.wartet.return_value = None
        self.assertEqual((self.ids('--popup', 'update', '--button', 'later'), self.ids()), ([], ['dropouts']))
        popups.redstone_gezeigt(self.orte).unlink()
        popups.gefragt(self.orte).unlink()
        self.assertEqual((self.ids(), self.ids('--popup', 'dropouts', '--button', 'no')), (['dropouts'], ['redstone', 'm5_shaders']))
        for datei in (popups.redstone_gezeigt(self.orte), popups.gefragt(self.orte)):
            datei.touch()
        popups.ohne_strahlen_gefragt(self.orte).unlink()
        for spaeter in ('bessere', 'lange_sitzung'):
            with mock.patch.object(popups, spaeter, return_value=dict(id='better-light')):
                self.assertEqual((self.ids(), self.ids('--popup', 'dropouts', '--button', 'no'), self.ids()), (['dropouts'], [], ['better-light']), spaeter)
            popups.ohne_strahlen_gefragt(self.orte).unlink()
        self.assertEqual(popups.alle(mac('Apple M4 Max', 1009, self.orte.ordner, da=False), o.STANDARD, None), [])       # Setup ist nicht fertig

    def test_volle_platte(self):
        """Laesst sich die Antwort nicht festhalten, bekommt die App trotzdem ihren Stand"""
        self.sitzung()
        with mock.patch.object(Path, 'touch', side_effect=OSError(28, 'voll')):
            self.assertEqual(self.ids('--popup', 'dropouts', '--button', 'no'), [])
        self.assertEqual(self.ids(), ['dropouts'])


class Bessere(tp.MitLauf):
    """Das eine Fenster fuer alle, die noch genau die Einstellungen haben, die hier frueher empfohlen waren. Umgestellt wird nur mit dem Knopf"""
    # (Chip, Kerne, GB) -> (was sie hatten, was jetzt kommt), und so viele Punkte stehen dann da
    WER = {('M3', 10, 16): ('metalfx', 'light'), ('M3 Pro', 14, 18): ('metalfx', 'light'), ('M4', 8, 16): ('metalfx', 'light'), ('M4', 10, 16): ('metalfx', 'light'), ('M4 Pro', 20, 24): ('metalfx', 'light'),
           ('M3 Max', 30, 36): ('metalfx-max', 'compact'), ('M3 Max', 40, 48): ('metalfx-max', 'standard'), ('M4 Max', 32, 36): ('metalfx-max', 'standard'), ('M3 Ultra', 60, 96): ('metalfx-max', 'standard'),
           ('M1', 8, 16): ('basic', 'basic-light'), ('M1 Pro', 16, 16): ('basic', 'basic-light'), ('M2 Pro', 19, 16): ('basic', 'basic-light'), ('M5', 8, 16): ('compact', 'light'), ('M5', 10, 24): ('compact', 'light')}
    NIE = {('M1 Max', 24, 32): 'basic', ('M2 Max', 38, 32): 'basic', ('M5 Pro', 16, 24): 'standard', ('M5 Max', 40, 64): 'max', ('M6', 12, 16): 'compact'}

    def setUp(self):
        super().setUp()
        for p in (mock.patch.object(update, 'wartet', return_value=None), mock.patch.dict(os.environ, {popups.KNOEPFE: 'amd share use'}), mock.patch.object(popups, 'dieses_update', lambda: '2026-12-30')):
            p.start()
            self.addCleanup(p.stop)
        d = self.orte.ordner/'nur-lokal'
        for teil in ('fsr4/src', 'fsr4/build'):
            (d/teil).mkdir(parents=True, exist_ok=True)
        (d/'titel.toml').touch()
        popups.redstone_gezeigt(self.orte).touch()          # diese beiden kaemen sonst zuerst
        popups.gefragt(self.orte).touch()

    def mac(self, chip, kerne, gb, fsr4=True):
        lage = Lage(self.orte, dict(geraet=to.von_chip(chip, kerne, gb), optionen={}))
        lage._fsr4 = lambda: ('', False) if fsr4 else ('Not on this Mac yet.', True)
        lage.merker['groessen_klein'] = ''        # sein Programm kennt die kleinen Groessen
        return lage

    def wahl(self, kennung, **mehr):
        w = dict(profile.anwenden(kennung, o.STANDARD), **mehr)
        self.orte.ordner.mkdir(parents=True, exist_ok=True)
        (self.orte.ordner/'auswahl.json').write_text(json.dumps(w))
        return w

    def test_wer_es_sieht(self):
        for (chip, kerne, gb), (alt, neu) in self.WER.items():
            lage, w = self.mac(chip, kerne, gb), self.wahl(alt)
            [z] = popups.alle(lage, w, None)
            self.assertEqual((z['id'], z['title'], z['advice'], z['wait'], [(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']]),
                             ('better-'+neu, 'I have %s settings for your %s' % ('new' if neu == 'standard' else 'faster', chip), None, 0,
                              [('use', 'Use them', True, ''), ('no', 'Keep mine', False, '')]), chip)
            self.assertEqual(popups.knapp(z['points']), z['points'], 'es passt nicht ohne Rollen')
            alles = ' '.join([z['title'], z['text'], *z['points']])
            self.assertNotRegex(alles, r"(?i)\b(we|us|our|ours|let's)\b")
            # Es nennt jede Einstellung, die sich aendert, und keine andere
            a, b = (profile.PROFILE[k]['settings'] for k in (alt, neu))
            self.assertEqual({n for n in a if a[n] != b[n]}, {n for n, wort in (('console', 'Series S instead of Series X'), ('fsr4', 'FSR 4 instead of MetalFX'), ('inner', 'ered at 960 × 544 instead of 1280 × 720')) if wort in alles})
            self.assertIn('To go back: "%s" on the tab Game' % profile.name(alt), alles)
            self.assertEqual('nobody has measured' in alles.lower(), 'light' in neu, 'gerechnet ist gerechnet')
            # Eigene Einstellungen, das Original, und wer es schon hat: nichts
            for anders in (dict(traffic=0.55), dict(inner='1120x624'), dict(fsr4='off' if a['fsr4'] == 'on' else 'on'), dict(version='original'), b):
                self.assertEqual(popups.alle(lage, dict(w, **anders), None), [], (chip, anders))
        for wer, alt in self.NIE.items():
            self.assertEqual(popups.alle(self.mac(*wer), self.wahl(alt), None), [], wer)
        self.assertEqual({(profile.fruehere(to.von_chip(*k)), v[1]) for k, v in to.CHIPS.items() if v[0] != v[1]}, {*popups.NEUES}, 'jeder Wechsel hat seinen Text')

    def test_die_antwort(self):
        """Ansehen aendert nichts. "Keep mine" auch nicht, und danach fragt niemand mehr. "Use them" stellt nur um, was zum Profil gehoert"""
        for (chip, kerne, gb), (alt, neu) in self.WER.items():
            lage, eigen = self.mac(chip, kerne, gb), dict(hud='off', controller='xbox', mouse='off', anti_lag='off')
            for knopf in ('no', 'use'):
                w, merker = self.wahl(alt, **eigen), popups.bessere_gefragt(self.orte)
                merker.unlink(missing_ok=True)
                ids = lambda *worte: (lambda z: ([f['id'] for f in z['popups']], z['wish'], z['profile'], z['recommended']))(zustand(lage, *worte))
                self.assertEqual((ids(), ids(), merker.exists()), (([('better-'+neu)], w, alt, neu),)*2+(False,))
                soll = dict(w, **profile.PROFILE[neu]['settings']) if knopf == 'use' else w
                self.assertEqual((ids('--popup', 'better-'+neu, '--button', knopf), ids()), (([], soll, neu if knopf == 'use' else alt, neu),)*2, (chip, knopf))
                self.assertEqual((json.loads((self.orte.ordner/'auswahl.json').read_text()), merker.read_text()), (soll, 'better-%s\n' % neu))
        self.assertEqual([popups.stellt_ein(*x) for x in (('better-light', 'no'), ('better-weg', 'use'), ('better-fsr4', 'use'), (None, None), ('light', 'use'))], [{}]*5)
        self.assertEqual(popups.stellt_ein('m5_shaders', 'on'), popups.STELLT_EIN['m5_shaders', 'on'])

    def test_erst_fsr4_holen(self):
        """Fehlt nur FSR 4, stellt niemand etwas um: Der Knopf holt es, und erst danach fragt das andere Fenster. Mit MetalFX und weniger als 1280x720 spielt so niemand"""
        for (chip, kerne, gb), (alt, neu) in self.WER.items():
            ohne, mit, w = self.mac(chip, kerne, gb, fsr4=False), self.mac(chip, kerne, gb), self.wahl(alt)
            popups.bessere_gefragt(self.orte).unlink(missing_ok=True)
            if alt == 'basic':              # hier gehoert FSR 4 nicht dazu
                self.assertEqual([f['id'] for f in popups.alle(ohne, w, None)], ['better-'+neu])
                continue
            if w['fsr4'] == 'on':           # auf dem M5 ist es schon gewaehlt: Sobald es da ist, gilt es, und dann kommt das andere Fenster
                self.assertEqual((popups.alle(ohne, w, None), [f['id'] for f in popups.alle(mit, w, None)]), ([], ['better-'+neu]))
                continue
            [z] = popups.alle(ohne, w, None)
            self.assertEqual((z['id'], z['title'], [(b['id'], b['main'], b['go']) for b in z['buttons']]), ('better-fsr4', 'I recommend FSR 4 for your %s now' % chip, [('get', True, 'amd'), ('no', False, '')]))
            self.assertRegex(z['buttons'][0]['title'], '^Get FSR 4')
            self.assertEqual(popups.knapp(z['points']), z['points'])
            with mock.patch.dict(os.environ, {popups.KNOEPFE: 'share'}):
                self.assertEqual(popups.alle(ohne, w, None), [])           # das Fenster von frueher kennt den Knopf nicht
            nach = zustand(ohne, '--popup', 'better-fsr4', '--button', 'get')
            self.assertEqual((nach['popups'], nach['wish'], zustand(ohne)['popups'], [f['id'] for f in zustand(mit)['popups']]), ([], w, [], ['better-'+neu]))
        self.assertEqual(popups.alle(self.mac('M4', 10, 16, fsr4=False), self.wahl('light'), None), [])

    def test_nur_ein_nein(self):
        """Wer die neuen Einstellungen abgelehnt hat, wird auch dann nicht noch einmal gefragt, wenn FSR 4 spaeter fehlt, etwa nach "Go back to previous version". Umgekehrt schon: "Not now"
        hiess dort nur, FSR 4 jetzt nicht zu holen"""
        for wer, (alt, neu) in self.WER.items():
            if 'metalfx' not in alt:
                continue
            popups.bessere_gefragt(self.orte).unlink(missing_ok=True)
            self.wahl(alt)
            ids = lambda fsr4, *worte: [f['id'] for f in zustand(self.mac(*wer, fsr4=fsr4), *worte)['popups']]
            self.assertEqual((ids(False), ids(True), ids(True, '--popup', 'better-'+neu, '--button', 'no'), ids(True), ids(False)), (['better-fsr4'], ['better-'+neu], [], [], []), wer)
            popups.bessere_gefragt(self.orte).unlink()
            self.assertEqual((ids(False, '--popup', 'better-fsr4', '--button', 'no'), ids(False), ids(True)), ([], [], ['better-'+neu]), wer)

    def test_wer_es_gerade_selbst_waehlt(self):
        """Wer nach dem Update das fruehere Profil anklickt oder seine Werte einzeln zurueckstellt, hat gewaehlt. Sonst ginge gleich darauf das Fenster auf, das davon abraet"""
        for wer, (alt, neu) in self.WER.items():
            a, b = (profile.PROFILE[k]['settings'] for k in (alt, neu))
            einzeln = json.dumps({n: a[n] for n in a if a[n] != b[n]})
            for vorher, worte in ((neu, ('--profile', alt)), (neu, ('--choice', einzeln)), ('max', ('--profile', alt))):
                popups.bessere_gefragt(self.orte).unlink(missing_ok=True)
                self.wahl(vorher)
                z = zustand(self.mac(*wer), *worte, '--save')
                self.assertEqual((z['profile'], z['popups'], zustand(self.mac(*wer))['popups']), (alt, [], []), (wer, vorher))
            # Wer es schon vorher hatte und etwas anderes umstellt, hat dazu nichts gesagt. Und wer waehlt, was ohne FSR 4 empfohlen ist, hoert weiter, was es mit FSR 4 waere
            popups.bessere_gefragt(self.orte).unlink()
            self.wahl(alt)
            self.assertEqual([f['id'] for f in zustand(self.mac(*wer), '--choice', '{"controller": "xbox"}', '--save')['popups']], ['better-'+neu], wer)
            if 'metalfx' in alt:
                self.wahl('max')
                self.assertEqual([f['id'] for f in zustand(self.mac(*wer, fsr4=False), '--profile', alt, '--save')['popups']], ['better-fsr4'], wer)

    def test_wer_noch_nie_gespielt_hat(self):
        """Ohne gespeicherte Einstellung gibt es nichts von frueher. Ein neuer Spieler ohne FSR 4 las sonst, er spiele mit den Einstellungen, die hier bisher empfohlen waren"""
        for wer in self.WER:
            for fsr4 in (True, False):
                self.assertFalse((self.orte.ordner/'auswahl.json').exists())
                self.assertEqual(zustand(self.mac(*wer, fsr4=fsr4))['popups'], [], (wer, fsr4))

    def test_das_fenster_von_vorher(self):
        """Nach einem Update ist manchmal noch das alte offen, und dort drueckt Return auch "Use them". Dann wartet die Frage auf das neue Fenster, unbeantwortet"""
        lage = self.mac('M4 Pro', 16, 24)
        self.wahl('metalfx')
        for kennt, ids in (('', []), ('amd', []), ('amd share', []), ('amd share use', ['better-light'])):
            with mock.patch.dict(os.environ, {popups.KNOEPFE: kennt}):
                self.assertEqual(([f['id'] for f in zustand(lage)['popups']], popups.bessere_gefragt(self.orte).exists()), (ids, False), kennt)
        app = (HIER.parent/'app/Popups.swift').read_text(encoding='utf-8')
        self.assertIn('.keyboardShortcut(!awake || button.go == "share" || button.id == "use" ? nil : ', app)

    def test_jede_zahl_sagt_woher_sie_kommt(self):
        """Gemessen, gerechnet oder geschaetzt: Das steht im selben Satz wie die Zahl. Nur wie viele Pixel es weniger sind, ist keine Messung"""
        zahl, woher = re.compile(r'\d[\d.]* (%|more|frames)'), re.compile(r'[Mm]easured|calculated|estimate')
        for paar, (_, punkte) in popups.NEUES.items():
            saetze = [s for p in punkte for s in re.split(r'(?<=\.) ', p) if zahl.search(s) and 'fewer pixels' not in s]
            self.assertTrue(saetze, paar)
            for s in saetze:
                self.assertRegex(s, woher, paar)

    def test_wer_im_spiel_einen_anderen_hochrechner_gewaehlt_hat(self):
        """Unter F10 geht "spatial" oder "bilinear" FSR 4 und MetalFX vor. Das ist eine eigene Wahl: Gefragt wird nicht, und "FSR 4 stays on" waere falsch. Mit "default" dort ist es wieder wie zuvor"""
        for (chip, kerne, gb), (alt, neu) in self.WER.items():
            for ohne in (False, True):
                lage, w = self.mac(chip, kerne, gb, fsr4=not ohne), self.wahl(alt)
                vorher = [f['id'] for f in popups.alle(lage, w, None)]
                for upscaler in ('spatial', 'bilinear'):
                    (self.orte.ordner/'f10.json').write_text(json.dumps(dict(lines=dict(upscaler=upscaler), beside=dict(upscaler=w['fsr4']))))
                    self.assertEqual(popups.alle(lage, w, None), [], (chip, upscaler))
                (self.orte.ordner/'f10.json').write_text(json.dumps(dict(lines=dict(mouse_speed='2x'), beside={})))
                self.assertEqual([f['id'] for f in popups.alle(lage, w, None)], vorher)
                (self.orte.ordner/'f10.json').unlink()
            self.assertTrue(ohne or vorher, chip)

    def test_auch_der_andere_hinweis_bot_es_an(self):
        """Das Fenster mit AMD Redstone hat denselben Knopf. Wer dort geantwortet hat, wird nicht gleich noch einmal danach gefragt"""
        for wer, danach in ((('M4', 10, 16), ['better-fsr4']), (('M5 Pro', 16, 24), [])):
            popups.redstone_gezeigt(self.orte).unlink()
            popups.bessere_gefragt(self.orte).unlink(missing_ok=True)
            self.wahl(self.WER.get(wer, ('standard',))[0])
            ohne = self.mac(*wer, fsr4=False)
            self.assertEqual([f['id'] for f in zustand(ohne)['popups']], ['redstone'])
            self.assertEqual((zustand(ohne, '--popup', 'redstone', '--button', 'no')['popups'], zustand(ohne)['popups'], popups.bessere_beantwortet(self.orte)), ([], [], danach))

    def test_was_das_fenster_zu_redstone_verspricht(self):
        """Von selbst geht AMD Redstone nur in der Groesse an, in der es gespielt wurde. Mit Light auf dem einfachen M5 und mit Max auf dem M5 Max sagte das Fenster trotzdem, es laufe ab
        dem naechsten Start"""
        popups.redstone_gezeigt(self.orte).unlink()
        umstieg.groessen_merker(self.orte).touch()          # wie nach jedem Speichern
        redstone, verspricht = self.orte.ordner/'nur-lokal/redstone', 'When it is ready, HybridMac uses it from the next start on.'
        for wer, gespeichert, fsr4, an in ((('M5', 10, 16), None, True, False), (('M5', 10, 16), None, False, False), (('M5', 10, 16), 'compact', True, True), (('M5', 10, 16), 'light', True, False),
                                           (('M5 Pro', 16, 24), None, True, True), (('M5 Pro', 16, 24), None, False, True), (('M5 Max', 40, 64), None, True, False), (('M5 Max', 40, 64), 'standard', True, True),
                                           (('M6', 12, 16), None, True, True), (('M4 Pro', 16, 24), None, False, False), (('M4 Pro', 16, 24), 'metalfx', False, False)):
            (self.orte.ordner/'auswahl.json').unlink(missing_ok=True)
            if gespeichert:
                self.wahl(gespeichert)
            shutil.rmtree(redstone, ignore_errors=True)
            [z] = zustand(self.mac(*wer, fsr4=fsr4))['popups']
            self.assertEqual((z['id'], verspricht in z['points']), ('redstone', an), (wer, gespeichert, fsr4))
            redstone_legen(self.orte.ordner)
            self.assertEqual(zustand(self.mac(*wer))['choice']['frame_generation'], 'redstone' if an else 'off', (wer, gespeichert, fsr4))

    def test_nie_mit_einem_anderen(self):
        """Weder daneben noch gleich danach, und vor der Frage nach einer langen Sitzung"""
        lage = self.mac('M4 Pro', 16, 24)
        self.wahl('metalfx')
        ids = lambda *worte: [f['id'] for f in zustand(lage, *worte)['popups']]
        update.wartet.return_value = neues(titel=['Neu'])
        self.assertEqual(ids(), ['update'])
        update.wartet.return_value = None
        self.assertEqual((ids('--popup', 'update', '--button', 'later'), ids()), ([], ['better-light']))
        with mock.patch.object(popups, 'lange_sitzung', return_value=dict(id='long-session-x')):
            self.assertEqual((ids(), ids('--popup', 'better-light', '--button', 'no'), ids()), (['better-light'], [], ['long-session-x']))
        popups.bessere_gefragt(self.orte).unlink()
        with lauf.allein(self.orte):
            self.assertEqual(ids(), [])            # nie im Spiel
        self.assertEqual(popups.alle(Lage(Orte({}, self.orte.ordner), dict(geraet=lage.geraet, optionen={})), dict(o.STANDARD, **profile.PROFILE['metalfx']['settings']), None), [])      # Setup ist nicht fertig

    def test_wer_es_schon_gespielt_hat(self):
        """Liegt ein Log einer guten Sitzung oder eines Benchmarks mit einer der neuen Einstellungen da, kennt es der Spieler und will es nicht"""
        lage, w = self.mac('M4 Pro', 16, 24), self.wahl('metalfx')
        p = Path(protokoll.packen(self.lauf(bilder=300), self.orte)['path'])
        ids = lambda: [f['id'] for f in popups.alle(lage, w, None)]
        for einstellungen, ende, da in ((dict(w), 'normal', True), (dict(w, traffic=1.0), 'normal', True), (dict(w, fsr4='on'), 'normal', False), (dict(w, fsr4='on'), 'benchmark finished', False),
                                        (dict(w, inner='1120x624'), 'stopped by you', False), (dict(w, fsr4='on'), 'hang', True), (dict(w, fsr4='on'), 'error', True), ({}, 'normal', True)):
            self.zip_aendern(p, lambda s, _: s.update(settings=einstellungen, ended=ende))
            self.assertEqual(ids(), ['better-light']*da, (ende, da))
        p.write_bytes(p.read_bytes()[:99])
        self.assertEqual(ids(), ['better-light'])

    def test_zwischenbilder_bleiben(self):
        """Sie gehoeren zu keinem Profil, und der Knopf aendert nichts daran, was laeuft. Ohne FSR 4 machte Apple sie, auch wo noch AMD Redstone gespeichert war: Mit FSR 4 ginge sonst
        ungefragt Redstone an, das auf M3 und M4 mehr kostet. Und auf dem M5 ging es von selbst nur bei 1280x720 an: Dort bleibt es. Laeuft Redstone, sagt das Fenster, dass es in
        dieser Groesse noch niemand gespielt hat"""
        satz = 'AMD Redstone stays on. Nobody has played with it at this size yet.'
        for da in (True, False):
            if da:
                redstone_legen(self.orte.ordner)
            else:
                shutil.rmtree(self.orte.ordner/'nur-lokal/redstone')
            for wer, neu, gespeichert, laeuft, danach in (
                    (('M5', 10, 24), 'light', 'redstone', 'redstone', 'redstone'), (('M5', 10, 24), 'light', 'off', 'redstone', 'redstone'), (('M5', 10, 24), 'light', 'on', 'on', 'on'),
                    (('M4 Max', 32, 36), 'standard', 'redstone', 'on', 'on'), (('M4 Pro', 20, 24), 'light', 'redstone', 'on', 'on'), (('M3 Max', 30, 36), 'compact', 'redstone', 'on', 'on'),
                    (('M4 Pro', 20, 24), 'light', 'off', 'off', 'off')):
                if not da:              # was sich nicht machen laesst, macht MetalFX, und gespeichert bleibt der Wunsch
                    laeuft, danach = 'on' if laeuft == 'redstone' and gespeichert == 'redstone' else gespeichert.replace('redstone', 'on'), gespeichert
                popups.bessere_gefragt(self.orte).unlink(missing_ok=True)
                w = self.wahl(self.WER[wer][0], frame_generation=gespeichert)
                [z] = zustand(self.mac(*wer))['popups']
                self.assertEqual((z['id'], satz in z['points'], popups.knapp(z['points'])), ('better-'+neu, laeuft == 'redstone' and neu == 'light', z['points']), (da, wer, gespeichert))
                self.assertEqual(zustand(self.mac(*wer))['choice']['frame_generation'], laeuft, (da, wer, gespeichert))
                nach = zustand(self.mac(*wer), '--popup', 'better-'+neu, '--button', 'use')
                self.assertEqual((nach['choice']['frame_generation'], nach['wish']), (laeuft, dict(w, **profile.PROFILE[neu]['settings'], frame_generation=danach)), (da, wer, gespeichert))
                self.assertEqual(zustand(self.mac(*wer))['choice']['frame_generation'], laeuft, (da, wer, gespeichert))

    def test_volle_platte(self):
        self.wahl('metalfx')
        with mock.patch.object(Path, 'write_text', side_effect=OSError(28, 'voll')):
            popups.bessere_merken(self.orte, 'better-light')
        self.assertEqual([f['id'] for f in zustand(self.mac('M4', 10, 16))['popups']], ['better-light'])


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
