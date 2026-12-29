#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Pruefungen fuer "amd": FSR 4 und AMD Redstone von ihren Urhebern. Das Netz ist ein kleiner Server auf diesem Mac, Umwandler
und Proben sind Attrappen: Nichts kommt von draussen, nichts geht an die Grafikkarte.

  /usr/bin/python3 -I -B tools/einrichten/pruefen/test_amd.py"""
import contextlib
import json
import os
import re
import signal
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

HIER = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path[:0] = [str(HIER.parent), str(HIER)]
import eigenes                                                       # noqa: E402
import einrichten as e                                               # noqa: E402
import fsr4_netz                                                     # noqa: E402
import geraet                                                        # noqa: E402
import laufzeit                                                      # noqa: E402
import redstone                                                      # noqa: E402
import stuecke                                                       # noqa: E402
from stuecke import Stueck                                           # noqa: E402
from test_einrichten import Ausgedacht                               # noqa: E402
from test_stuecke import Netz, pack, summe                            # noqa: E402


class DieTafeln(unittest.TestCase):
    """Was fest eingetragen ist"""

    def test_jedes_stueck_hat_seine_summe_und_seinen_festen_ort(self):
        alle = [*fsr4_netz.alle(), redstone.DLL, redstone.LIZENZ, *redstone.khronos()]
        for s in alle:
            self.assertRegex(s.sha256, r'\A[0-9a-f]{64}\Z', s.name)
            self.assertGreater(s.byte, 0, s.name)
            self.assertRegex(s.adresse, r'\Ahttps://(?:raw\.githubusercontent\.com/[^/]+/[^/]+/[0-9a-f]{40}/|github\.com/[^/]+/[^/]+/releases/download/)', s.name)      # ein Commit, nie ein Zweig
        self.assertLess(stuecke.ladbar(fsr4_netz.alle()), 1_000_000)
        self.assertLess(stuecke.ladbar(redstone.khronos()), 3_000_000)

    def test_build_sh_kennt_genau_diese_fassung(self):
        """Dieselben Dateien mit denselben Summen, auch das Programm fuer die Chips vor dem M5"""
        text = laufzeit.BAU.read_text(encoding='utf-8')
        tafel = dict(reversed(z.split()) for z in text.split('manifest = """')[1].split('"""')[0].splitlines())
        da = {n: s for n, (_, s) in fsr4_netz.DATEIEN.items()}
        simd = 'src/fsr41x/shaders/fsr411_simd.metal'
        self.assertEqual({n: s for n, s in da.items() if n != simd}, tafel)
        self.assertIn('%s  %s' % (da[simd], simd), text)
        self.assertIn(fsr4_netz.GEWICHTE[2], (laufzeit.BAU.with_name('README.md')).read_text(encoding='utf-8'))

    def test_wide_py_findet_was_es_liest(self):
        """Es macht die zwei schnelleren Schritte aus drei Texten dieser Ausgabe, mit genau diesen Summen"""
        nr = str(fsr4_netz.ORDNER.index(fsr4_netz.wide.GRAPH))
        da = {n: s for n, wo, _, _, _, s in fsr4_netz.SCHRITTE if nr in wo}
        self.assertEqual({n: da.get(n) for n in fsr4_netz.wide.READ}, fsr4_netz.wide.READ)
        self.assertFalse(set(fsr4_netz.wide.WRITTEN) & set(da))

    def test_fuer_jede_groesse_ist_alles_dabei(self):
        for nr, o in enumerate(fsr4_netz.ORDNER):
            namen = [n for n, wo, *_ in fsr4_netz.SCHRITTE if str(nr) in wo]
            self.assertEqual(len(namen), len(set(namen)), o)
            self.assertEqual(len(namen), 3 if 'native' in o else 17 if '_ae1_' in o else 19, o)
        self.assertEqual({o.split('_')[1] for o in fsr4_netz.ORDNER if '_di1_' in o and '_ae1_' in o}, {'1080', '2160'})


UMWANDLER = '''import hashlib, json, os, shutil, subprocess, sys
from pathlib import Path
hier = Path(__file__).resolve().parent
stand, a = (hier/'stand').read_text(), sys.argv[1:]
wort = lambda n: a[a.index(n)+1] if n in a else None
s = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
def ende(code, why=''):
    print(json.dumps(dict(ok=not code, why=why, seconds=0.1)))
    sys.exit(code)
if '--made-by' in a:
    print(stand)
    sys.exit(0)
if '--check' in a:
    o = Path(wort('--check'))
    d = json.loads((o/'redstone.json').read_text())
    if any(not (o/n).is_file() or s(o/n) != x for n, x in d['files'].items()):
        ende(4, 'a file is missing or was changed')
    ende(0 if d['made_by'] == stand else 3)
open(hier/'gerufen', 'a').write(' '.join(x for x in a if x[:2] == '--')+chr(10))
p = wort('--spirv-cross')
if not p or subprocess.run([p, '--revision'], capture_output=True, text=True).stdout.strip() != 'der richtige':
    ende(5, 'spirv-cross writes other text')
if (hier/'kaputt').exists():
    ende(1, 'something in it does not fit')
o = Path(wort('--to'))
(o/'amd').mkdir(parents=True)
model = Path(wort('--dll')).read_bytes()[5:15] if '--dll' in a else (Path(wort('--from'))/'amd/model.bin').read_bytes()
(o/'amd/model.bin').write_bytes(model)
alt = Path(wort('--from') or 'nichts')/'amd/LICENSE.txt'
(o/'amd/LICENSE.txt').write_bytes(alt.read_bytes() if alt.is_file() else b'ein kurzer Satz')
(o/'net.metal').write_text('made by '+stand)
(o/'plan.json').write_text('{}')
(o/'redstone.json').write_text(json.dumps(dict(v=1, made_by=stand, files={n: s(o/n) for n in ('amd/model.bin', 'net.metal', 'plan.json')}, tested={})))
ende(0)
'''
# Steht fuer neural.py und fuer das, was neural.sh damit tut: Ein Ordner je Ausgabe, der zu einer Fassung und zu einer plan.json gehoert
NEURAL = '''import hashlib, json, sys
from pathlib import Path
hier = Path(__file__).resolve().parent
tun, o, groesse = sys.argv[1:4]
n = Path(o)/'neural'/groesse
of = json.loads((Path(o)/'redstone.json').read_text())['files']['plan.json']+(hier/'stand').read_text()
if tun == '--check':
    try:
        sys.exit(0 if json.loads((n/'redstone.json').read_text())['of'] == of else 3)
    except (OSError, ValueError, KeyError):
        sys.exit(4)
if groesse == '1111x1111':
    sys.exit(1)
n.mkdir(parents=True, exist_ok=True)
(n/'redstone.json').write_text(json.dumps(dict(v=1, of=of, tested={})))
'''
QUELLE = '#include <cstdio>\n#include "wort.hpp"\nint main() { puts(wort()); }\n'


class VonAmd(Ausgedacht):
    """Der Befehl "amd", der Knopf im Fenster: eine Frage, dann laden, umwandeln, proben, einbauen"""
    DLL, MODELL = b'KOPF.DAS MODELL. und viel anderes'*4000, b'die Zahlen fuer FSR 4'

    def setUp(self):
        super().setUp()
        self.heim, self.netz = Path(os.environ['WINMAC_HYBRID_PFADE']).parent, Netz(self)
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.w = Path(t.name).resolve()
        for n, x in (('convert.py', UMWANDLER), ('stand', 'fassung 1'), ('smoke.sh', ''), ('neural.py', NEURAL), ('neural.sh', '')):
            (self.w/n).write_text(x)
        self.probe, self.neural = dict(ok=True, way='m5', ms=2.1, build_s=3.4, why=''), dict(ok=True, ms=8.5, paced=9.0, off=3.3, mb=73, why='')
        self.proben, self.fsr4, self.redstone, self.fsr4_nein = [], self.heim/'nur-lokal/fsr4', self.heim/'nur-lokal/redstone', ''
        st = lambda name, d: Stueck(name, summe(d), len(d), self.netz.leg('/'+name, d))
        plan = json.dumps(dict(initializer='initializer.bin', kernels=dict(pre=dict(library='pre.metal')))).encode()
        archiv = b'ZIP'+pack(plan)+pack(b'pre')+pack(b'weights')
        ort = self.netz.leg('/port.zip', archiv)
        schritte = tuple((n, wo, archiv.index(pack(d)), len(pack(d)), len(d), summe(d)) for n, wo, d in (('bindings.json', '01', plan), ('pre.metal', '01', b'pre'), ('w.bin', '2', b'weights')))
        dateien = {'src/fsr411_runtime.h': b'4.8', 'src/a.metal': b'a'}
        for n, d in dateien.items():
            self.netz.leg('/port/'+n, d)
        self.netz.leg('/port/LICENSE', b'MIT')
        cpp = {'main.cpp': QUELLE.encode(), 'wort.hpp': b'const char *wort();', 'wort.cpp': b'const char *wort() { return "der richtige"; }'}
        for n, d in cpp.items():
            self.netz.leg('/khronos/'+n, d)
        self.ohne = self.w/'leer'                                     # ein PATH ohne spirv-cross
        self.ohne.mkdir()
        for m in (mock.patch.multiple(redstone, UMWANDELN=self.w/'convert.py', PROBE=self.w/'smoke.sh', NEURAL=self.w/'neural.py', NEURAL_PROBE=self.w/'neural.sh', DLL=st('fg.dll', self.DLL), LIZENZ=st('license.md', b'MIT von AMD'), KHRONOS=self.netz.ort+'/khronos/',
                                      KHRONOS_DATEIEN={n: (len(d), summe(d)) for n, d in cpp.items()}, uebersetzer=lambda eigener, echt=redstone.uebersetzer: [p for p in echt(eigener) if p.is_relative_to(self.heim) or p.is_relative_to(self.w)]),
                  mock.patch.multiple(fsr4_netz, QUELLE=self.netz.ort+'/port/', ZIP=ort, DLL=self.netz.leg('/up.dll', b'x'*777+self.MODELL), DLL_ORT=777, GEWICHTE=('initializers-lite.bin', len(self.MODELL), summe(self.MODELL)),
                                      DATEIEN={n: (len(d), summe(d)) for n, d in dateien.items()}, LIZENZEN={'LICENSE': (3, summe(b'MIT'))}, SCHRITTE=schritte,
                                      ORDNER=('fsr412_1080_di1_x_ae1_x', 'fsr412_2160_di1_x_ae1_x', 'fsr412_native_1080')),
                  mock.patch.object(laufzeit, 'bekannt', lambda o: True), mock.patch.object(laufzeit, 'kennt', lambda o: (Path(o)/'src/fsr411_runtime.h').is_file()),
                  mock.patch.dict(os.environ, PATH=str(self.ohne)+':/usr/bin:/bin'), mock.patch.dict(redstone.GEMACHT, clear=True)):
            m.start()
            self.addCleanup(m.stop)

    def rufe(setup, cmd, env, was, grenze=None):
        """Steht fuer beide Proben auf der Grafikkarte und die auf der Neural Engine"""
        t = VonAmd.jetzt
        if was == 'neural-test':
            t.assertEqual((cmd[1], cmd[3], cmd[5:], grenze), (redstone.NEURAL_PROBE, '--size', ['--seconds', 5, '--again', '--json'], e.NEURAL_PROBE_S))
            t.proben.append('neural '+cmd[4])
            n = [sys.executable, '-B', redstone.NEURAL]
            da = not e.sp.run([*n, '--check', cmd[2], cmd[4]]).returncode or not e.sp.run([*n, '--make', cmd[2], cmd[4]]).returncode
            d = t.neural if da else dict(ok=False, why='no pictures of %s are made' % cmd[4])
            log = setup.heim/'protokolle/neural-test.log'
            log.parent.mkdir(parents=True, exist_ok=True)
            log.write_text(json.dumps(d)+'\n' if d else 'clang++: error\n')
            if not d.get('ok'):
                raise e.Abbruch('Step "neural-test" failed (code 1)', log)
            return
        if was == 'fsr4-test':
            o = Path(env['WINMAC_FSR4_ROOT'])
            t.assertEqual((o.name, laufzeit.ganz(o)), ('fsr4.wird', True))
            t.proben.append('fsr4')
            if t.fsr4_nein:
                raise e.Abbruch(t.fsr4_nein)
            return
        t.assertEqual((was, cmd[1:2], cmd[3], grenze), ('redstone-test', [redstone.PROBE], '--json', e.REDSTONE_PROBE_S))
        t.assertTrue((Path(cmd[2])/'plan.json').is_file())
        t.proben.append('redstone')
        log = setup.heim/'protokolle/redstone-test.log'
        log.parent.mkdir(parents=True, exist_ok=True)
        log.write_text('building\n'+json.dumps(t.probe)+'\n')
        if not t.probe['ok']:
            raise e.Abbruch('Step "redstone-test" failed (code 1)', log)

    def lauf(self, tun='amd', antwort='yes\n', worte=(), **anders):
        VonAmd.jetzt = self
        redstone.GEMACHT.clear()
        self.proben, self.netz.gefragt = [], []
        code, z, gebaut = self.setup(*worte, tun=tun, antwort=antwort, **anders)
        self.assertFalse([p for o in (self.heim/'nur-lokal', self.heim/'werkzeug') for p in o.glob('*') if p.suffix in ('.wird', '.alt', '.neu')])
        return code, z, [x for x in z if x.get('art') == 'question']

    def eingerichtet(self):
        o = self.heim/'fassungen/version1'
        o.mkdir(parents=True, exist_ok=True)
        (o/'winmac.exe').write_text('x')
        (o/'fassung.json').write_text(json.dumps(dict(hybrid=True)))
        (self.heim/'pfade.json').write_text(json.dumps(dict(v=1, fassung='version1')))

    def zeile(self, **anders):
        return next(x for x in self.lauf('check', **anders)[1][0]['teile'] if x['id'] == 'fsr4')

    def richtiger(self, ort, wort='der richtige'):
        ort.parent.mkdir(parents=True, exist_ok=True)
        ort.write_text('#!/bin/sh\necho "%s"\n' % wort)
        ort.chmod(0o755)

    def umgewandelt(self):
        return (self.w/'gerufen').read_text().splitlines() if (self.w/'gerufen').exists() else []

    def test_beides_mit_einem_klick(self):
        self.eingerichtet()
        x = self.zeile()
        self.assertEqual((x['name'], x['stand'], x['redstone']), ('FSR 4 and Redstone (optional)', 'optional', 'missing'))
        self.assertEqual(x['text'].count('./Start.command amd'), 2)
        code, z, fragen = self.lauf()
        self.assertEqual((code, len(fragen), z[-1]['art']), (0, 1, 'done'), z)
        frage = fragen[0]
        self.assertEqual((frage['title'], frage['yes'], [x['id'] for x in frage['posten']]), ('Get FSR 4 and AMD Redstone?', 'Download', ['amd-fsr4', 'amd-redstone', 'spirv-cross']))
        self.assertLessEqual(frage['text'].count('\n\n'), 3)
        for wort in ('AMD on GitHub', 'its author', 'MIT', 'Apache 2.0', 'contains none of this', "Windows driver"):
            self.assertIn(wort, frage['text'])
        self.assertNotIn('older than the M5', frage['text'])
        self.assertIn('FSR 4 and AMD Redstone are ready. They count from the next start on.', z[-1]['text'])
        self.assertEqual(sorted(self.proben), ['fsr4', 'redstone'])
        self.assertTrue(laufzeit.ganz(self.fsr4))
        for _, plan in laufzeit.plaene(self.fsr4):                    # die Gewichte liegen dort, wo die Rechenschritte sie suchen
            self.assertEqual(Path(plan['initializer']), self.fsr4/'build/fsr412_model/initializers-lite.bin')
            self.assertEqual(Path(plan['initializer']).read_bytes(), self.MODELL)
        self.assertEqual((self.fsr4/'src/licenses/LICENSE').read_bytes(), b'MIT')
        self.assertEqual(((self.redstone/'amd/model.bin').read_bytes(), (self.redstone/'amd/LICENSE.txt').read_bytes()), (self.DLL[5:15], b'MIT von AMD'))
        self.assertEqual(redstone.lesen(self.redstone)['tested'], dict(ok=True, way='m5', ms=2.1, build_s=3.4, chip='Apple M5 Pro', macos='27.2.1'))
        self.assertFalse((self.heim/'geladen').exists())              # AMDs Datei und alles andere Geladene ist wieder weg
        self.assertFalse([p for p in self.heim.rglob('*') if p.is_file() and p.read_bytes() == self.DLL])
        self.assertTrue(os.access(self.heim/'werkzeug/spirv-cross', os.X_OK))
        x = self.zeile()
        self.assertEqual((x['stand'], x['redstone'], 'amd' in x['text']), ('ok', 'ready', False), x)
        code, z, fragen = self.lauf()                                 # noch einmal: nichts zu tun
        self.assertEqual((code, fragen, self.netz.gefragt, self.proben), (0, [], [], []), z)
        self.assertIn('are there already', z[-1]['text'])

    def test_die_schnelleren_schritte(self):
        """wide.py bekommt den fertigen Ordner, vor der Probe auf der Karte. Kann es sie nicht machen, steht das da, und FSR 4 kommt trotzdem"""
        satz, dort = 'The two faster steps of FSR 4 could not be made.', []

        def make(o):
            self.assertEqual((self.proben, laufzeit.ganz(o)), ([], True))
            dort.append(o)
            return gut
        for gut in (True, False):
            with mock.patch.object(fsr4_netz.wide, 'make', make):
                code, z, _ = self.lauf()
            self.assertEqual((code, dort, laufzeit.ganz(self.fsr4)), (0, [self.heim/'geladen/fsr4'], True), z)
            self.assertEqual([x['art'] for x in z if x.get('text', '').startswith(satz)], ['note']*(not gut))
            dort.clear()
            e.shutil.rmtree(self.fsr4)

    def test_nein_laedt_nichts(self):
        for antwort in ('no\n', ''):
            code, z, fragen = self.lauf(antwort=antwort)
            self.assertEqual((code, len(fragen), self.netz.gefragt, z[-1]['text']), (0, 1, [], 'Nothing was downloaded. The game runs as before.'))
            self.assertFalse((self.heim/'nur-lokal').exists() or (self.heim/'geladen').exists())
        code, z, fragen = self.lauf(frei_gb=lambda s: 0.2)
        self.assertEqual((code, fragen, '0.2 GB free' in z[-1]['text']), (1, [], True), z)

    def test_nur_was_fehlt(self):
        self.lauf()
        e.shutil.rmtree(self.redstone)
        code, z, fragen = self.lauf(mac='Apple M3 Max,36,27.2.1')
        self.assertEqual((code, fragen[0]['title'], [x['id'] for x in fragen[0]['posten']], self.proben), (0, 'Get AMD Redstone?', ['amd-redstone'], ['redstone']), z)
        self.assertIn('older than the M5. Redstone takes much longer', fragen[0]['text'])
        self.assertNotIn('Windows driver', fragen[0]['text'])
        self.assertIn('Licences: MIT for these files of AMD.', fragen[0]['text'])
        e.shutil.rmtree(self.fsr4)
        code, z, fragen = self.lauf(mac='Apple M3 Max,36,27.2.1')
        self.assertEqual((code, fragen[0]['title'], self.proben), (0, 'Get FSR 4?', ['fsr4']), z)
        self.assertNotIn('Redstone', fragen[0]['text'])

    def test_noch_einmal_ganz_neu(self):
        """Der Knopf "Reinstall": Beides kommt neu von seinen Urhebern, auch wenn es da ist. Bis das Neue seine Probe bestanden hat, bleibt, was da ist"""
        self.eingerichtet()
        self.lauf()
        code, z, fragen = self.lauf()
        self.assertEqual((code, fragen, self.netz.gefragt, z[-1]['text']), (0, [], [], 'FSR 4 and Redstone are there already. Nothing was downloaded.'))
        alt = self.fsr4/'von vorher'
        alt.write_text('x')
        code, z, fragen = self.lauf(antwort='no\n', worte=['--again'])
        self.assertEqual((code, fragen[0]['title'], self.netz.gefragt, alt.is_file()), (0, 'Reinstall FSR 4 and AMD Redstone?', [], True), z)
        self.assertTrue(fragen[0]['text'].startswith('The files are loaded again. The ones you have stay until'))
        self.netz.stoerung = ['fehler']*stuecke.VERSUCHE
        code, z, _ = self.lauf(worte=['--again'])
        self.assertEqual((code, alt.is_file(), redstone.bereit(self.redstone)), (1, True, True), z)
        code, z, fragen = self.lauf(worte=['--again'])
        self.assertEqual((code, [x['id'] for x in fragen[0]['posten']], sorted(self.proben)), (0, ['amd-fsr4', 'amd-redstone'], ['fsr4', 'redstone']), z)
        self.assertEqual((alt.exists(), redstone.bereit(self.redstone), laufzeit.ganz(self.fsr4), (self.heim/'geladen').exists()), (False, True, True, False))
        self.assertIn('FSR 4 and AMD Redstone are ready.', z[-1]['text'])

    def test_ohne_umwandler_nur_fsr4(self):
        with mock.patch.object(redstone, 'UMWANDELN', self.w/'fehlt'):
            self.assertEqual(self.zeile()['name'], 'FSR 4 (optional)')
            code, z, fragen = self.lauf()
            self.assertEqual((code, fragen[0]['title'], self.redstone.exists()), (0, 'Get FSR 4?', False), z)
            self.assertEqual(self.zeile()['stand'], 'ok')

    def test_ein_winmac_auf_diesem_mac_geht_vor(self):
        """Seine Laufzeit wird kopiert statt geladen, wie bisher"""
        self.lauf()
        os.renames(self.fsr4, self.heim/'Library/WinMac/FSR4-Lite-v4.8')
        laufzeit.einstellen(self.heim/'Library/WinMac/FSR4-Lite-v4.8', self.heim/'Library/WinMac/FSR4-Lite-v4.8')
        code, z, fragen = self.lauf()
        self.assertEqual((code, fragen, self.netz.gefragt, self.proben), (0, [], [], ['fsr4']), z)

    def test_das_netz_reisst_und_kommt_wieder(self):
        """Der erste Klick endet mit einem klaren Satz, der zweite macht dort weiter, wo der erste war"""
        self.netz.stoerung = ['']*8+['fehler']*stuecke.VERSUCHE
        code, z, _ = self.lauf()
        self.assertEqual(code, 1, z)
        self.assertRegex(z[-1]['text'], r'GitHub could not be reached\. .* Nothing half finished is used\. Try again: it goes on where it stopped\.')
        self.assertEqual((redstone.bereit(self.redstone), self.redstone.exists()), (False, False))
        erst = len(self.netz.gefragt)
        self.assertTrue((self.heim/'geladen').is_dir())
        code, z, _ = self.lauf()
        self.assertEqual(code, 0, z)
        self.assertLess(len(self.netz.gefragt), erst)
        self.assertTrue(redstone.bereit(self.redstone) and laufzeit.ganz(self.fsr4))

    def test_eines_geht_nicht_das_andere_schon(self):
        """Eine ausgetauschte Datei nimmt es nicht. Was der andere Teil braucht, wird trotzdem fertig"""
        self.netz.leg('/fg.dll', self.DLL.replace(b'viel', b'mehr'))
        code, z, _ = self.lauf()
        self.assertEqual((code, self.proben, self.redstone.exists(), laufzeit.ganz(self.fsr4)), (1, ['fsr4'], False, True), z)
        self.assertRegex(z[-1]['text'], r'FSR 4 is ready\. AMD Redstone: fg\.dll is not the expected file \(wrong checksum\)\. It is not used\.')
        self.netz.leg('/fg.dll', self.DLL)
        self.probe = dict(ok=False, why='picture 2 differs')
        code, z, _ = self.lauf()
        self.assertEqual((code, self.proben, self.redstone.exists()), (1, ['redstone'], False), z)
        self.assertIn('AMD Redstone: It does not compute as expected on this graphics chip: picture 2 differs.', z[-1]['text'])
        self.probe = dict(ok=True, way='m5')                          # AMDs Datei liegt noch da: beim naechsten Klick kommt nichts durchs Netz
        code, z, _ = self.lauf()
        self.assertEqual((code, self.netz.gefragt, [x for x in z if x.get('schritt') == 'redstone-load']), (0, [], []), z)

    def test_fsr4_besteht_seine_probe_nicht(self):
        """Redstone wird trotzdem fertig. Bei "Reinstall" bleibt, was vorher da war. Und niemand soll es gleich noch einmal versuchen: Das hilft nur, wenn das Netz weg war"""
        self.eingerichtet()
        self.fsr4_nein = 'picture 3 of 6'
        code, z, _ = self.lauf()
        self.assertEqual((code, self.proben, self.fsr4.exists(), redstone.bereit(self.redstone)), (1, ['fsr4', 'redstone'], False, True), z)
        self.assertEqual(z[-1]['text'], 'AMD Redstone is ready. FSR 4: picture 3 of 6. Nothing half finished is used. The game runs without it.')
        self.fsr4_nein = ''
        self.assertEqual(self.lauf()[0], 0)
        alt = self.fsr4/'von vorher'
        alt.write_text('x')
        self.fsr4_nein, self.probe = 'picture 3 of 6', dict(ok=False, why='picture 2 differs')
        code, z, _ = self.lauf(worte=['--again'])
        self.assertEqual((code, self.proben, alt.is_file(), redstone.bereit(self.redstone)), (1, ['fsr4', 'redstone'], True, True), z)
        self.assertRegex(z[-1]['text'], r'^FSR 4: picture 3 of 6\. AMD Redstone: .* Nothing half finished is used\. What was there before stays in use\.$')

    def test_das_passende_spirv_cross(self):
        """Ein vorhandenes, das passt, reicht, und eine Kopie davon bleibt. Schreibt es anderen Text, baut Setup das richtige"""
        self.richtiger(self.ohne/'spirv-cross')
        with mock.patch.object(redstone, 'behalten', wraps=redstone.behalten) as behalten:
            code, z, _ = self.lauf()
            self.assertEqual((code, len(self.umgewandelt()), behalten.call_count, any('/khronos/' in p for p, _ in self.netz.gefragt)), (0, 1, 1, False), z)
        e.shutil.rmtree(self.redstone)
        self.richtiger(self.ohne/'spirv-cross', 'ein neueres')
        code, z, _ = self.lauf()
        self.assertEqual((code, any('/khronos/' in p for p, _ in self.netz.gefragt)), (0, True), z)
        self.assertTrue(any(x['art'] == 'step' and x['text'].startswith('Building SPIRV-Cross') for x in z))
        eigener = self.w/'x/spirv-cross'
        redstone.behalten(self.heim/'werkzeug/spirv-cross', eigener)
        self.assertEqual(eigener.read_bytes(), (self.heim/'werkzeug/spirv-cross').read_bytes())
        eigener.unlink()
        redstone.behalten(self.ohne/'spirv-cross', eigener)           # ein Skript ist kein Programm, auf das man sich in einem Jahr noch verlassen kann
        self.assertFalse(eigener.exists())

    def test_ein_bau_der_nicht_klappt(self):
        kaputt = b'int f( {'
        self.netz.leg('/khronos/wort.cpp', kaputt)
        with mock.patch.dict(redstone.KHRONOS_DATEIEN, {'wort.cpp': (len(kaputt), summe(kaputt))}):
            code, z, _ = self.lauf()
        self.assertEqual((code, self.redstone.exists(), (self.heim/'werkzeug/spirv-cross').exists()), (1, False, False), z)
        self.assertRegex(z[-1]['text'], r'spirv-cross could not be built: wort\.cpp:1:\d+: error')

    def test_stop_mitten_im_bau(self):
        """Der Knopf Stop. Hier wartet der Uebersetzer auf eine Datei, die nie kommt, und trotzdem ist gleich Schluss, auch fuer den Prozess, den clang startet"""
        nie, angehalten, warte = self.w/'nie.hpp', [], threading.Event().wait      # time.sleep schlaeft in diesen Pruefungen nicht (test_stuecke.py)
        os.mkfifo(nie)
        haengt = b'#include "%s"' % os.fsencode(nie)
        self.netz.leg('/khronos/wort.cpp', haengt)
        laeuft = lambda: [z for z in e.sp.run(['/bin/ps', '-axo', 'command='], capture_output=True, text=True).stdout.splitlines() if 'spirv-cross.bau/wort.cpp' in z and str(self.heim) in z]

        def stop():
            while not laeuft():
                warte(0.1)
            warte(1)
            angehalten.append(time.monotonic())
            os.kill(os.getpid(), signal.SIGINT)
            warte(5)
            with contextlib.suppress(OSError):                        # damit die Pruefung auch dann endet, wenn er weiter wartet
                os.close(os.open(nie, os.O_WRONLY | os.O_NONBLOCK))
        faden = threading.Thread(target=stop)
        faden.start()
        with mock.patch.dict(redstone.KHRONOS_DATEIEN, {'wort.cpp': (len(haengt), summe(haengt))}):
            code, z, _ = self.lauf()
        dauer, noch = time.monotonic()-angehalten[0], laeuft()
        faden.join()
        self.assertEqual((code, z[-1]['art'], noch, self.redstone.exists()), (3, 'paused', [], False), z)
        self.assertLess(dauer, 4)

    def test_nach_dem_update_von_selbst(self):
        """Passt der Ordner nicht zur Fassung, entsteht er ohne Frage und ohne Netz neu. Klappt das nicht, laeuft alles andere, und AMDs Teile bleiben da"""
        self.lauf()
        self.eingerichtet()
        (self.w/'gerufen').unlink()
        code, z, fragen = self.lauf('run')
        self.assertEqual((code, fragen, self.proben, self.umgewandelt()), (0, [], [], []), z)
        (self.w/'stand').write_text('fassung 2')
        redstone.GEMACHT.clear()
        self.assertEqual((redstone.bereit(self.redstone), redstone.pruefen(self.redstone)), (False, 'alt'))
        self.assertIn('Setup makes it again for this version', self.zeile()['text'])
        (self.w/'kaputt').write_text('')
        code, z, fragen = self.lauf('run')
        self.assertEqual((code, fragen, self.proben, (self.redstone/'net.metal').read_text()), (0, [], [], 'made by fassung 1'), z)
        self.assertTrue(any("AMD Redstone is not ready, everything else is. AMD's file could not be converted for Metal: something in it does not fit. Until then" in x.get('text', '') for x in z), z)
        (self.w/'kaputt').unlink()
        code, z, fragen = self.lauf('run')
        self.assertEqual((code, fragen, self.proben, self.netz.gefragt), (0, [], ['redstone'], []), z)
        self.assertEqual(((self.redstone/'net.metal').read_text(), (self.redstone/'amd/LICENSE.txt').read_bytes(), redstone.bereit(self.redstone)), ('made by fassung 2', b'MIT von AMD', True))
        (self.w/'stand').write_text('fassung 3')
        (self.heim/'werkzeug/spirv-cross').unlink()                   # ohne es geht es nicht, und von selbst laedt niemand etwas
        code, z, fragen = self.lauf('run')
        self.assertEqual((code, fragen, self.netz.gefragt, any('the right SPIRV-Cross for that is missing' in x.get('text', '') for x in z)), (0, [], [], True), z)
        code, z, fragen = self.lauf()                                 # der Knopf nimmt AMDs Teile von hier und holt nur das
        self.assertEqual((code, fragen, {p.split('/')[1] for p, _ in self.netz.gefragt}, redstone.bereit(self.redstone)), (0, [], {'khronos'}, True), z)

    def test_von_einem_anderen_mac(self):
        """Der Ordner kommt mit nur-lokal mit, und diese Grafikkarte rechnet ihn einmal selbst. Beide haben ihn: Dann bleibt der hiesige, ohne Frage"""
        self.lauf()
        dort = self.w/'anderer Mac/WinMac-Hybrid/nur-lokal'
        e.shutil.copytree(self.heim/'nur-lokal', dort)
        self.assertEqual(eigenes.teile(dort), ['fsr4', 'redstone'])
        e.shutil.rmtree(self.heim/'nur-lokal')
        VonAmd.jetzt, self.proben = self, []
        code, z, _ = self.setup(str(dort), tun='private', mac='Apple M4,24,27.2.1')
        self.assertEqual((code, self.proben, redstone.lesen(self.redstone)['tested']['chip']), (0, ['redstone'], 'Apple M4'), z)
        self.assertIn('Taken over: FSR 4 runtime, AMD Redstone.', z[-1]['text'])
        code, z, _ = self.setup(str(dort), tun='private', mac='Apple M4,24,27.2.1')
        self.assertEqual((code, [x for x in z if x['art'] == 'question'], redstone.lesen(self.redstone)['tested']['chip']), (0, [], 'Apple M4'), z)
        self.probe = dict(ok=False, why='too slow')                   # rechnet die Karte hier falsch, gilt er nicht, und nichts haelt an
        self.eingerichtet()
        code, z, _ = self.lauf('run')
        self.assertEqual((code, self.proben, redstone.bereit(self.redstone)), (0, ['redstone'], False), z)
        self.assertEqual(self.lauf('run')[0:1]+(self.proben,), (0, []))

    def mit_macos(self, build, chip='Apple M5 Pro'):
        g = dict(geraet.angenommen(chip+',24,27.2.1'), build=build)
        return dict(geraet=lambda s: dict(geraet=g, optionen=geraet.optionen(g)))

    def test_neural_engine(self):
        """Nur, wer sie will. Einmal geprobt gilt fuer diesen Chip, dieses macOS, diese Fassung und diesen Plan; aendert sich eines davon, wird neu geprobt"""
        a, b, marke = self.mit_macos('26B131'), self.mit_macos('26C1'), self.redstone/'neural/2560x1440/redstone.json'
        lesen = lambda: json.loads(marke.read_text())['tested']
        code, z, _ = self.lauf('neural', worte=['2560x1440'], **a)
        self.assertEqual((code, self.proben), (1, []), z)
        self.assertIn('AMD Redstone has to be ready first', z[-1]['text'])
        self.lauf(**a)
        self.eingerichtet()
        self.lauf('run', **a)
        self.assertEqual((self.proben, (self.redstone/'neural').exists()), ([], False))
        code, z, fragen = self.lauf('neural', worte=['2560x1440'], **a)
        self.assertEqual((code, fragen, self.proben, self.netz.gefragt), (0, [], ['neural 2560x1440'], []), z)
        self.assertIn('run on the Neural Engine of this Mac, 9.0 ms for a picture of 2560 × 1440, in time for up to 30 real frames a second.', z[-1]['text'])
        self.assertEqual(lesen(), dict(ok=True, chip='Apple M5 Pro', macos='27.2.1', build='26B131', ms=8.5, paced=9.0, off=3.3, mb=73))
        self.assertTrue(redstone.bereit(self.redstone))
        for tun, worte in (('neural', ['2560x1440']), ('run', ())):
            self.assertEqual(self.lauf(tun, worte=worte, **a)[0:1]+(self.proben,), (0, []))
        self.assertEqual(self.lauf('run', **b)[0:1]+(self.proben, lesen()['build']), (0, ['neural 2560x1440'], '26C1'))      # macOS ist neu
        self.assertEqual(self.lauf('run', **self.mit_macos('26C1', 'Apple M4'))[0:1]+(self.proben, lesen()['chip']), (0, ['redstone', 'neural 2560x1440'], 'Apple M4'))
        gewaehlt = marke.parents[4]/'auswahl.json'
        for steht, geprobt in ('{"redstone_neural": "off"}', []), ('[]', ['neural 2560x1440']), ('{"redstone_neural": "on"}', []):        # aus: Setup probt nicht, das tut der Starter, wenn es wieder an ist
            gewaehlt.write_text(steht)
            self.assertEqual(self.lauf('run', **self.mit_macos('26C2', 'Apple M4'))[0:1]+(self.proben, lesen()['build']), (0, geprobt, '26C2' if steht != '{"redstone_neural": "off"}' else '26C1'))
        gewaehlt.unlink()
        self.lauf('run', **b)
        (self.w/'stand').write_text('fassung 2')                      # HybridMac ist neu: Redstone wird neu gemacht, und der Wunsch zieht mit um
        self.assertEqual(self.lauf('run', **b)[0:1]+(self.proben, lesen()['ok']), (0, ['redstone', 'neural 2560x1440'], True))
        code, z, _ = self.lauf(worte=['--again'], **b)                # "Reinstall"
        self.assertEqual((code, self.proben, redstone.neural_groessen(self.redstone)), (0, ['fsr4', 'redstone'], ['2560x1440']), z)
        code, z, _ = self.lauf('neural', worte=['off'], **b)
        self.assertEqual((code, (self.redstone/'neural').exists(), redstone.bereit(self.redstone)), (0, False, True), z)

    def test_neural_engine_sagt_nein(self):
        """Dann rechnet die Karte weiter, es steht da, warum, und von selbst versucht es niemand noch einmal, bis sich etwas aendert"""
        a, b = self.mit_macos('26B131'), self.mit_macos('26C1')
        self.lauf(**a)
        self.eingerichtet()
        self.neural = dict(ok=False, ms=8.0, off=24.1, why='the numbers are too far off')
        code, z, _ = self.lauf('neural', worte=['2560x1440'], **a)
        self.assertEqual((code, self.proben), (1, ['neural 2560x1440']), z)
        self.assertIn('do not run on the Neural Engine of this Mac: the numbers are too far off', z[-1]['text'])
        d = redstone.lesen(redstone.neural_ort(self.redstone, '2560x1440'))['tested']
        self.assertEqual((d['ok'], d['why'], d['build']), (False, 'the numbers are too far off', '26B131'))
        self.assertEqual(self.lauf('run', **a)[0:1]+(self.proben,), (0, []))
        self.assertEqual(self.lauf('neural', worte=['2560x1440'], **a)[0:1]+(self.proben,), (1, ['neural 2560x1440']))      # wer fragt, bekommt eine neue Probe
        code, z, _ = self.lauf('run', **b)
        self.assertEqual((code, self.proben), (0, ['neural 2560x1440']), z)
        self.assertTrue(any('too far off. The graphics chip goes on computing them.' in x.get('text', '') for x in z), z)
        self.neural = {}                                              # es kam gar nicht bis zu einer Antwort
        code, z, _ = self.lauf('neural', worte=['2560x1440'], **b)
        self.assertEqual((code, redstone.lesen(redstone.neural_ort(self.redstone, '2560x1440'))['tested']['ok']), (1, False), z)
        self.neural = dict(ok=True, ms=8.5, paced=9.0)
        self.assertEqual(self.lauf('neural', worte=['2560x1440'], **b)[0], 0)
        for falsch in ('1111x1111', 'x', '../../x', '2560x1440/..', None):
            code, z, _ = self.lauf('neural', worte=[falsch] if falsch else [], **b)
            self.assertEqual((code, redstone.neural_groessen(self.redstone), redstone.bereit(self.redstone)), (1, ['2560x1440'], True), z)

    def test_der_strom_faellt_beim_umzug_aus(self):
        """Der neue Ordner hat schon seinen Namen, neural/ liegt noch im alten"""
        a = self.mit_macos('26B131')
        self.lauf(**a)
        self.eingerichtet()
        self.lauf('neural', worte=['2560x1440'], **a)
        alt = self.redstone.with_name('redstone.alt')
        alt.mkdir()
        os.rename(self.redstone/'neural', alt/'neural')
        self.assertEqual(self.lauf('run', **a)[0:1]+(self.proben, redstone.neural_groessen(self.redstone)), (0, [], ['2560x1440']))

    def test_der_strom_faellt_zwischendurch_aus(self):
        """Zwischen den beiden Umbenennungen: Der Ordner von vorher kommt zurueck, und halb Fertiges ist weg"""
        self.lauf()
        self.eingerichtet()
        os.rename(self.redstone, self.redstone.with_name('redstone.alt'))
        (self.heim/'nur-lokal/redstone.wird').mkdir()
        code, z, _ = self.lauf('run')
        self.assertEqual((code, redstone.bereit(self.redstone), self.proben), (0, True, []), z)

    def test_etwas_eigenes_unter_dem_namen(self):
        self.redstone.mkdir(parents=True)
        (self.redstone/'meins.txt').write_text('meins')
        code, z, _ = self.lauf()
        alt = list((self.heim/'nur-lokal').glob('redstone.before-*'))
        self.assertEqual((code, [(p/'meins.txt').read_text() for p in alt], redstone.bereit(self.redstone)), (0, ['meins'], True), z)

    def test_bereit_heisst_ganz(self):
        self.lauf()
        self.assertTrue(redstone.bereit(self.redstone))
        marke = redstone.lesen(self.redstone)
        for anders in (dict(tested={}), dict(tested=dict(ok=False)), dict(files={}), dict(v=2), dict(made_by='x')):
            e.schreib_json(self.redstone/'redstone.json', dict(marke, **anders))
            self.assertFalse(redstone.bereit(self.redstone), anders)
        e.schreib_json(self.redstone/'redstone.json', marke)
        (self.redstone/'net.metal').write_text('')
        self.assertFalse(redstone.bereit(self.redstone))
        self.assertEqual(redstone.pruefen(self.redstone), 'kaputt')
        code, z, fragen = self.lauf()                                 # veraendert: der Knopf holt es neu
        self.assertEqual((code, len(fragen), redstone.bereit(self.redstone)), (0, 1, True), z)


if __name__ == '__main__':
    unittest.main()
