# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Fenster, die von selbst aufgehen: was darin steht, fuer welchen Chip, wann und wie oft. Ohne Netz und ohne die App.
   /usr/bin/python3 -I -B test_popups.py"""
import contextlib
import io
import json
import os
import re
import sys
import tempfile
import unittest
import urllib.parse
from pathlib import Path
from unittest import mock

HIER = Path(__file__).resolve().parent
sys.path[:0] = [str(HIER), str(HIER.parent), str(HIER.parents[1]/'update')]
import starter                                              # noqa: E402
import test_protokoll as tp                                 # noqa: E402
import test_update as tu                                    # noqa: E402
from bausteine import redstone_legen                        # noqa: E402
import update                                               # noqa: E402
from kern import benchmark, bericht, lauf, optionen as o, popups, profile, protokoll, umstieg, wache, werkstatt      # noqa: E402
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
        self.assertRegex(z['text']+' '.join(z['points']), 'M3/M4 Experimental Shader Speedup.*We recommend it for M3 and M4.*for up to an hour at a time.*as some do without it.*Medium.*screenshot.*restart the Mac.*turns itself off.*6 GB')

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
        """Ueberall als Erstes. Ab dem M5 mit unserem Rat, davor mit dem, was es dort mehr kostet, und was wir nicht kennen, dem raten wir nichts"""
        for chip, familie in {**CHIPS, **NEU, **FREMD}.items():
            z, *mehr = popups.alle(mac(chip, familie, self.d), o.STANDARD, None)
            self.assertEqual((z['id'], z['wait'], [(b['id'], b['title'], b['main'], b['go']) for b in z['buttons']], [x['id'] for x in mehr]),
                             ('redstone', 0, [('get', 'Get FSR 4 and Redstone', True, 'amd'), ('no', 'Not now', False, '')], ['m5_shaders']*(familie == 1009)), chip)
            rat = z['advice'] and (z['advice']['level'], z['advice']['text'])
            if (familie or 0) >= 1010:
                self.assertEqual(rat, ('yes', 'Recommended for your %s.' % chip[6:]))
            elif familie:
                self.assertEqual(rat[0], 'no')
                self.assertRegex(rat[1], r'^Made for the M5\. Fastest here is frame generation off, then MetalFX\. .*\d ms longer than MetalFX \(estimated\)\.$')
            else:
                self.assertIsNone(rat, chip)
            self.assertEqual(popups.knapp(z['points']), z['points'])                  # passt ohne Rollen
        with mock.patch.object(Lage, '_fsr4', return_value=('', False)):              # wer FSR 4 schon hat, liest davon nichts
            [z] = popups.alle(self.lage, o.STANDARD, None)
        self.assertEqual((z['buttons'][0]['title'], 'FSR 4' in json.dumps(z)), ('Get AMD Redstone', False))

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
        self.assertEqual((app.count('"%s": "amd share"' % popups.KNOEPFE), app.count('if button.go == "amd" { getAMD() }')), (1, 1))

    def test_wer_es_nicht_braucht(self):
        self.assertEqual(self.ids(lage=mac('Apple M5 Pro', 1010, self.d, da=False)), [])          # Setup ist nicht fertig
        self.assertEqual(popups.alle(self.lage, dict(o.STANDARD, version='original'), None), [])
        self.assertEqual(self.ids('--choice', '{"frame_generation": "redstone"}', '--save'), [])  # wer es selbst waehlt, kennt es
        self.assertEqual(self.ids('--choice', '{"frame_generation": "off"}', '--save'), [])
        (self.d/'redstone-gezeigt').unlink()
        self.assertEqual(self.ids(), ['redstone'])
        redstone_legen(self.d)
        self.assertEqual(self.ids(lage=mac('Apple M5 Pro', 1010, self.d)), [])                    # es ist schon da


class LangeSitzung(tp.MitLauf):
    """Nach einer langen guten Sitzung fragt HybridMac einmal, ob jemand sie teilen moechte. Ohne einen Klick wird nichts verschickt, und auch danach erst vom Menschen selbst"""
    def setUp(self):
        super().setUp()
        for p in (mock.patch.object(update, 'wartet', return_value=None), mock.patch.dict(os.environ, {popups.KNOEPFE: 'amd share'}), mock.patch.object(popups, 'dieses_update', lambda: '2026-12-30')):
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
