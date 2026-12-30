# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Das alte Fenster macht nach einem Update dem neuen Platz (kern/wechsel.py), und nie zur falschen Zeit. Das alte Fenster ist hier ein kleines Programm ohne Fenster, das an seiner
Stelle liegt und den Starter ruft. Was macOS dazu sagte (was zu sehen ist, wer vorn ist, das Beenden, das Oeffnen), ist nachgebaut. Prozesse, Sperren und Dateien sind echt.
   /usr/bin/python3 -I -B test_wechsel.py"""
import contextlib
import json
import os
import plistlib
import shutil
import subprocess as sp
import sys
import tempfile
import threading
import time
import unicodedata
import unittest
import zipfile
from pathlib import Path
from unittest import mock

HIER = Path(__file__).resolve().parent
sys.path[:0] = [str(HIER), str(HIER.parent), str(HIER.parents[1]/'update')]
import starter                                                 # noqa: E402
import update                                                  # noqa: E402
from bausteine import GERAET, STARTER, mac_bauen, uebrig, werkstatt_legen    # noqa: E402
from kern import bericht, lage, lauf, popups, quelle, wechsel   # noqa: E402
from kern.orte import Orte                                      # noqa: E402

ALT = 'a'*12
# Wie das alte Fenster: Jede Zeile ist ein Befehl, den es als sein Kind laufen laesst. Es wartet nicht darauf, so wie auch das Fenster weiterlebt
FENSTER = r'''
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
int main(void) {
    char zeile[65536];
    signal(SIGCHLD, SIG_IGN);
    puts("da"); fflush(stdout);
    while (fgets(zeile, sizeof zeile, stdin)) {
        zeile[strcspn(zeile, "\n")] = 0;
        if (!fork()) { execl("/bin/sh", "sh", "-c", zeile, (char *)0); _exit(127); }
    }
    return 0;
}
'''


class Basis(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        ordner = tempfile.TemporaryDirectory(prefix='.winmac-pruefung-', dir=Path.home()/'Library/Caches')
        cls.addClassCleanup(ordner.cleanup)
        cls.programm = Path(ordner.name).resolve()/'fenster'
        sp.run(['/usr/bin/xcrun', 'clang', '-x', 'c', '-', '-o', str(cls.programm)], input=FENSTER.encode(), check=True)

    def setUp(self):
        d = tempfile.TemporaryDirectory(prefix='.winmac-pruefung-', dir=Path.home()/'Library/Caches')
        self.addCleanup(d.cleanup)
        self.w = Path(d.name).resolve()
        self.pfade = mac_bauen(self.w/'mac')
        self.orte, self.neu = Orte.lesen(self.pfade), quelle.quelle()
        self.app = self.w/'apps/HybridMac.app'
        for was in (mock.patch.dict(os.environ, HOME=str(self.w/'heim'), WINMAC_HYBRID_APPS=str(self.w/'apps'), WINMAC_HYBRID_WINDOW=ALT, WINMAC_HYBRID_BUTTONS='amd'),
                    mock.patch.object(quelle, 'REPO', self.w/'repo'),
                    mock.patch.multiple(wechsel, RUHE=.4, TAKT=.05, ENDE=3, HOECHSTENS=20, zu_sehen=lambda pid: self.sieht, programm=self.programm_von, oeffnen=self.oeffnen),
                    mock.patch.object(wechsel.wache, 'vorn', lambda: (self.vorn, 'x')), mock.patch.object(lauf, 'laeuft_schon', lambda namen: False)):
            was.start()
            self.addCleanup(was.stop)
        for n in (wechsel.KENNT_ES, 'WINMAC_HYBRID_PFADE'):
            os.environ.pop(n, None)
        self.sieht, self.hoert, self.unseres, self.geoeffnet, self.gebeten = 1, True, True, [], []
        self.legen(ALT)                     # so sieht es beim Start des alten Fensters aus
        self.p = self.starten(self.app)
        self.vorn = self.p.pid
        self.legen(self.neu)                # und so nach dem Update

    def legen(self, summe, app=None, **mehr):
        """Eine App auf die Platte legen, wie applications.sh: erst daneben, dann an den Platz"""
        app = app or self.app
        ort = app.with_name('.neu')
        (ort/'Contents/MacOS').mkdir(parents=True)
        shutil.copy(self.programm, ort/'Contents/MacOS/HybridMac')
        z = dict(dict(CFBundleIdentifier=quelle.KENNUNG, HybridMacSource=summe, WinMacRepo=str(quelle.REPO)), **mehr)
        (ort/'Contents/Info.plist').write_bytes(plistlib.dumps({k: v for k, v in z.items() if v is not None}))
        shutil.rmtree(app, ignore_errors=True)
        ort.rename(app)

    def starten(self, app):
        p = sp.Popen([str(app/'Contents/MacOS/HybridMac')], stdin=sp.PIPE, stdout=sp.PIPE, text=True)
        self.addCleanup(lambda: (p.kill(), p.wait(), p.stdin.close(), p.stdout.close()))
        self.assertEqual(p.stdout.readline(), 'da\n')
        return p

    def programm_von(self, pid):
        """Wie wechsel.programm. Das Fenster ist hier kein Programm mit Fenstern, also beendet es sich auf ein Signal"""
        def sagen(was):
            self.gebeten.append((pid, was, json.loads(wechsel.merker(self.orte).read_text())['source'], lauf.belegt(self.orte)))
            if self.hoert:
                self.p.terminate()
                threading.Thread(target=self.p.wait).start()        # sonst bliebe er als Rest in der Liste stehen
        return sagen if self.unseres and pid == self.p.pid else None

    def oeffnen(self, app):
        self.geoeffnet.append((app, self.p.poll() is not None, lauf.belegt(self.orte)))
        return True

    def tauschen(self):
        wer = wechsel.steht_an(self.orte, self.p.pid)
        return wer and wechsel.tauschen(self.orte, *wer)

    def unberuehrt(self):
        self.assertEqual((self.p.poll(), self.gebeten, self.geoeffnet), (None, [], []))


class Tausch(Basis):
    def test_das_alte_geht_und_das_neue_kommt(self):
        self.assertTrue(self.tauschen())
        self.assertEqual(self.gebeten, [(self.p.pid, b'terminate', self.neu, True)])        # vermerkt ist es davor, und solange startet nichts anderes
        self.assertEqual(self.geoeffnet, [(self.app, True, False)])                          # das neue erst, wenn das alte weg ist, und dann ist die Sperre frei

    def test_auch_ein_ganz_altes_das_nichts_von_sich_sagt(self):
        for n in ('WINMAC_HYBRID_WINDOW', 'WINMAC_HYBRID_BUTTONS'):
            del os.environ[n]
        self.assertTrue(self.tauschen())

    def test_nie_ein_zweites_mal_zum_selben(self):
        """Auch wenn das neue Fenster aus irgendeinem Grund wieder nicht passt"""
        self.assertTrue(self.tauschen())
        self.p = self.starten(self.app)
        self.vorn, self.gebeten, self.geoeffnet = self.p.pid, [], []
        self.assertIsNone(wechsel.steht_an(self.orte, self.p.pid))
        self.assertFalse(wechsel.tauschen(self.orte, self.p.pid, wechsel.fenster(self.p.pid)[0]))       # auch wenn es schon wartete
        self.unberuehrt()

    def test_nach_dem_rueckweg_wieder(self):
        """Hin, zurueck und noch einmal hin: Wer gelesen hat, was neu ist, hat den Vermerk damit gestrichen"""
        self.assertTrue(self.tauschen())
        with mock.patch.dict(os.environ, WINMAC_HYBRID_WINDOW=self.neu):
            self.assertTrue(wechsel.gewechselt(self.orte))
            wechsel.gelesen(self.orte)
            self.assertFalse(wechsel.gewechselt(self.orte))
        self.p = self.starten(self.app)
        self.assertTrue(wechsel.steht_an(self.orte, self.p.pid))

    def test_ein_kaputter_zettel(self):
        """Er zaehlt wie keiner. Sonst bekaeme das alte Fenster gar keine Antwort mehr"""
        for inhalt in ('', '[1]', '{"wanted": "%s"}' % self.neu, '{"wanted": "%s", "since": "x", "asked": null}' % self.neu):
            wechsel.merker(self.orte).write_text(inhalt)
            self.assertFalse(wechsel.dauert(self.orte), inhalt)
            self.assertEqual(wechsel.gemerkt(self.orte)['asked'], 1, inhalt)
        self.assertTrue(self.tauschen())

    def test_ohne_vermerk_kein_tausch(self):
        """Die Platte ist voll: Dann bliebe er beim naechsten Mal unbemerkt, und es koennte sich drehen"""
        with mock.patch.object(lauf, 'schreiben', side_effect=OSError(28, 'voll')), self.assertRaises(OSError):
            self.tauschen()
        self.unberuehrt()

    def test_das_spiel_laeuft(self):
        """Oder "Make native", ein Update, Setup: Alle nehmen dieselbe Sperre"""
        wer = wechsel.steht_an(self.orte, self.p.pid)
        with lauf.allein(self.orte):
            self.assertIsNone(wechsel.steht_an(self.orte, self.p.pid))
            self.assertFalse(wechsel.tauschen(self.orte, *wer))         # beim Fragen lief es noch nicht
        self.unberuehrt()

    def test_die_karte_hing(self):
        """Da steht, dass dieser Mac neu starten soll, und danach geht ohnehin das neue auf. Bis dahin sagt auch niemand, das Fenster sei alt"""
        wechsel.wache.merken(self.orte, 'lauf', 'Grund', False)
        self.assertIsNone(wechsel.steht_an(self.orte, self.p.pid))
        wechsel.wache.merkdatei(self.orte).unlink()
        self.assertTrue(wechsel.steht_an(self.orte, self.p.pid))

    def test_die_werkstatt_laeuft_fuer_sich(self):
        """./Start.command shaders all im Terminal, waehrend das Fenster offen ist"""
        sperre = self.orte.speicher/'metal/werkstatt/sperre'
        sperre.parent.mkdir(parents=True)
        with sperre.open('w') as f:
            wechsel.fcntl.flock(f, wechsel.fcntl.LOCK_EX)
            self.assertFalse(self.tauschen())
        self.unberuehrt()

    def test_ein_kind_arbeitet(self):
        """Eine Antwort dauert, oder Setup fragt gerade etwas: Es wartet, bis das Fenster keines mehr hat, und dann noch die Ruhe"""
        self.p.stdin.write('exec /bin/sleep 1.5\n')
        self.p.stdin.flush()
        while not wechsel.kinder(self.p.pid):
            time.sleep(.01)
        ab = time.monotonic()
        self.assertTrue(self.tauschen())
        self.assertGreater(time.monotonic()-ab, 1.4+wechsel.RUHE)

    def test_erst_wenn_es_eine_weile_ruhig_war(self):
        """Direkt nach einem Update fragt das Fenster noch zweimal, dazwischen hat es kurz kein Kind"""
        with mock.patch.object(wechsel, 'RUHE', 1):
            ab = time.monotonic()
            threading.Timer(.5, lambda: setattr(self, 'sieht', 2)).start()
            threading.Timer(.7, lambda: setattr(self, 'sieht', 1)).start()
            self.assertTrue(self.tauschen())
            self.assertGreater(time.monotonic()-ab, 1.7)

    def test_im_letzten_augenblick_startet_jemand_etwas(self):
        """Zwischen dem letzten Blick und der Sperre"""
        with mock.patch.object(lauf, 'allein', side_effect=RuntimeError('belegt')):
            self.assertFalse(self.tauschen())
        self.unberuehrt()
        echt = lauf.allein

        @contextlib.contextmanager
        def zu_spaet(orte):
            with echt(orte):
                self.sieht = 2              # da geht noch eine Frage auf
                yield
        with mock.patch.object(lauf, 'allein', zu_spaet):
            self.assertFalse(self.tauschen())
        self.unberuehrt()

    def test_eine_frage_ist_offen(self):
        """Ein Blatt, eine Frage, ein Menue oder die Anleitung: Es wartet, auch laenger als die Ruhe, und tauscht danach"""
        self.sieht, ab = 2, time.monotonic()
        threading.Timer(1.2, lambda: setattr(self, 'sieht', 1)).start()
        self.assertTrue(self.tauschen())
        self.assertGreater(time.monotonic()-ab, 1.2+wechsel.RUHE)

    def test_das_ergebnis_eines_benchmarks_ist_offen(self):
        """Es steht im Hauptfenster selbst, macOS zaehlt also nur eines. Eine Notiz dazu schreibt das Log neu. Jedes andere Log hat sein eigenes Blatt"""
        (self.orte.ordner/'Session Logs').mkdir()

        def log(wann, **inhalt):
            p = self.orte.ordner/('Session Logs/hybridmac-log-%s-hybrid-x.zip' % wann)
            with zipfile.ZipFile(p, 'w') as z:
                z.writestr('summary.json', json.dumps(inhalt))
            return p
        ergebnis = log('20260101-100000', benchmark_run=dict(profile='x'))
        self.assertFalse(self.tauschen())
        self.unberuehrt()
        self.assertTrue(wechsel.steht_an(self.orte, self.p.pid))        # es bleibt aufgeschoben
        for alter, offen in ((wechsel.ERGEBNIS+9, False), (wechsel.ERGEBNIS-9, True), (-3600, False)):      # zuletzt: Die Uhr ging falsch
            os.utime(ergebnis, (time.time()-alter,)*2)
            self.assertEqual(wechsel.ergebnis_offen(self.orte), offen, alter)
        os.utime(ergebnis)
        log('20260101-110000', benchmark_run={})
        self.assertTrue(self.tauschen())

    def test_niemand_sitzt_davor(self):
        """Das neue draengte sich sonst vor das, was jemand gerade tut. Kommt er zurueck, fragt das alte Fenster den Starter wieder"""
        self.vorn = 1
        self.assertFalse(self.tauschen())
        self.unberuehrt()

    def test_unbekannt_heisst_nein(self):
        with mock.patch.object(wechsel, 'HOECHSTENS', 1):
            for self.sieht in (-1, 0):          # macOS sagt nichts, oder das Fenster ist zu
                self.assertFalse(self.tauschen())
        self.unberuehrt()

    def test_es_beendet_sich_nicht(self):
        """Dann bleibt es, wie es ist: kein zweites daneben, und nichts wird mit Gewalt beendet"""
        self.hoert = False
        with mock.patch.object(wechsel, 'ENDE', .5):
            self.assertFalse(self.tauschen())
        self.assertEqual((self.p.poll(), len(self.gebeten), self.geoeffnet, lauf.belegt(self.orte)), (None, 1, [], False))
        self.assertIsNone(wechsel.steht_an(self.orte, self.p.pid))

    def test_zwei_warten(self):
        """Das Fenster fragt oft. Nur einer wartet auf den Augenblick"""
        self.sieht, wer, sagen = 2, wechsel.steht_an(self.orte, self.p.pid), []
        t = threading.Thread(target=lambda: sagen.append(wechsel.tauschen(self.orte, *wer)))
        t.start()
        time.sleep(.3)
        self.assertFalse(wechsel.tauschen(self.orte, *wer))
        self.unberuehrt()
        self.sieht = 1
        t.join()
        self.assertEqual((sagen, len(self.gebeten), len(self.geoeffnet)), ([True], 1, 1))


class Fremdes(Basis):
    """Was nicht nachweislich unser altes Fenster ist, bleibt, und getauscht wird nur gegen die App, die hierher gehoert"""
    def nicht(self):
        self.assertIsNone(wechsel.steht_an(self.orte, self.p.pid))
        self.assertFalse(wechsel.gewechselt(self.orte))
        self.unberuehrt()

    def test_ein_anderes_programm(self):
        self.assertIsNone(wechsel.steht_an(self.orte, os.getpid()))
        ort = self.w/'apps/Anderes.app'
        self.legen(None, ort)
        self.p = self.starten(ort)
        self.nicht()

    def test_ein_anderer_benutzer(self):
        """Dieselbe App, auf diesem Mac von jemand anderem geoeffnet"""
        wer = os.getuid()+1
        with mock.patch.object(os, 'getuid', lambda: wer):
            self.assertEqual(wechsel.app_von(self.p.pid), ())
        self.assertTrue(wechsel.app_von(self.p.pid))

    def test_macos_kennt_es_anders(self):
        self.unseres = False
        self.assertFalse(self.tauschen())
        self.unberuehrt()

    def test_die_nummer_gehoert_inzwischen_einem_anderen(self):
        self.assertFalse(wechsel.tauschen(self.orte, self.p.pid, 'Thu Jan  1 00:00:00 1970'))
        self.unberuehrt()

    def test_das_fenster_eines_anderen_ordners(self):
        self.legen(self.neu, WinMacRepo='/nirgends/WinMac-Hybrid')
        self.legen(self.neu, self.w/'heim/Applications/HybridMac.app')          # unser neues laege da
        self.assertTrue(quelle.auf_der_platte())
        self.nicht()

    def test_ein_umlaut_im_weg(self):
        """build.sh schreibt den Ordner so hinein, wie er auf der Platte steht, oft mit einem Zeichen fuer ü. Das Fenster gibt ihn dem Starter mit zweien: u und die Punkte"""
        ort = self.w/unicodedata.normalize('NFC', 'für')
        ort.mkdir()
        self.legen(self.neu, WinMacRepo=str(ort))
        with mock.patch.object(quelle, 'REPO', self.w/unicodedata.normalize('NFD', 'für')):
            self.assertNotEqual(str(quelle.REPO), str(ort))
            self.assertEqual((quelle.auf_der_platte(), quelle.warum(os.environ)), (self.app, 'open'))
            self.assertTrue(self.tauschen())

    def test_die_app_zum_laden(self):
        """Sie nennt keinen Ordner, richtet nur ein und reicht am Ende selbst weiter"""
        self.legen(ALT, WinMacRepo=None)
        self.legen(self.neu, self.w/'heim/Applications/HybridMac.app')
        self.nicht()

    def test_auf_der_platte_liegt_nicht_das_neue(self):
        self.legen('b'*12)                  # es liess sich nicht bauen
        self.nicht()
        shutil.rmtree(self.app)
        self.nicht()
        self.legen(self.neu, self.w/'wo/HybridMac.app')
        self.app.symlink_to(self.w/'wo/HybridMac.app')
        self.nicht()

    def test_es_verschwindet_waehrend_es_wartet(self):
        self.sieht, wer = 2, wechsel.steht_an(self.orte, self.p.pid)
        threading.Timer(.3, lambda: (self.legen('b'*12), setattr(self, 'sieht', 1))).start()
        self.assertFalse(wechsel.tauschen(self.orte, *wer))
        self.unberuehrt()

    def test_das_neue_liegt_woanders(self):
        """Es lief aus dem Projektordner, und applications.sh hat es nach Programme gestellt"""
        ort = self.w/'repo/aus/HybridMac.app'
        self.legen(ALT, ort)
        self.p = self.starten(ort)
        self.vorn = self.p.pid
        shutil.rmtree(ort)
        self.assertTrue(self.tauschen())
        self.assertEqual(self.geoeffnet, [(self.app, True, False)])

    def test_in_programme_liegt_die_eines_anderen(self):
        """Zwei Ordner mit HybridMac auf demselben Stand: Die App in Programme gehoert zum anderen, die zu diesem liegt in aus/ (applications.sh). Aufgehen darf nur diese"""
        ort = self.w/'repo/aus/HybridMac.app'
        self.legen(ALT, ort)
        self.p = self.starten(ort)
        self.vorn = self.p.pid
        self.legen(self.neu, ort)
        (self.w/'zwei').mkdir()
        for fremd in (dict(CFBundleIdentifier='com.example.HybridMac'), dict(WinMacRepo=str(self.w/'zwei'))):
            self.legen(self.neu, **fremd)
            self.assertEqual(quelle.auf_der_platte(), ort, fremd)
        self.assertTrue(self.tauschen())
        self.assertEqual(self.geoeffnet, [(ort, True, False)])

    def test_wer_es_selbst_kann_oder_passt(self):
        """Oder eine Vorschau: Sie hat ihren eigenen Ordner, und ihre App liegt in aus/"""
        self.legen(self.neu, self.w/'heim/Applications/HybridMac.app')
        for mehr in ({wechsel.KENNT_ES: '1'}, dict(WINMAC_HYBRID_WINDOW=self.neu), dict(WINMAC_HYBRID_PFADE='/x/pfade.json', WINMAC_HYBRID_APPS=''), dict(WINMAC_HYBRID_APPS='')):
            with mock.patch.dict(os.environ, mehr):
                self.assertIsNone(wechsel.steht_an(self.orte, self.p.pid), mehr)
        self.assertTrue(wechsel.steht_an(self.orte, self.p.pid))


class Meldungen(Basis):
    def popups(self, offen=''):
        """Was der Starter diesem Fenster zeigt. `offen`: update.stand()['unfinished']"""
        stand = dict(update.stand(self.orte), unfinished=offen)
        with mock.patch.object(update, 'stand', lambda orte: stand), mock.patch.object(starter, 'json_zeile') as aus, \
                mock.patch.object(lage, 'geraet_holen', lambda ordner=None, frisch=False: dict(geraet=GERAET, optionen={})):
            starter.main(['--pfade', str(self.pfade), 'state', '--json'])
        return aus.call_args[0][0]['popups']

    def test_die_beiden_texte(self):
        alt = popups.altes_fenster('open')
        self.assertEqual((alt['id'], alt['title'], alt['text']), ('old-window', 'This window is from an older version',
                                                                  'It may lack buttons and messages. Quit HybridMac with ⌘Q, then open the one in your Applications folder.'))
        self.assertEqual(popups.altes_fenster('disk')['text'], 'It may lack buttons and messages, and the new one could not be built or put in its place. Quit HybridMac with ⌘Q, then '
                         'open Start.command in %s once.' % (self.w/'repo'))

    def test_das_update_ist_noch_nicht_fertig(self):
        """Jemand hat "Later" gesagt oder es angehalten, als das Fenster schon gebaut war (update.halb): Dann sagt das neue nicht, HybridMac sei jetzt auf dem neuen Stand"""
        os.environ['WINMAC_HYBRID_WINDOW'] = self.neu
        lauf.schreiben(wechsel.merker(self.orte), dict(source=self.neu, at=1))
        for offen, titel in (('', 'HybridMac was updated'), (update.HALB, 'HybridMac has a new window')):
            z = self.popups(offen)[0]
            self.assertEqual((z['id'], z['title'], '"Update" on the tab This Mac finishes it' in z['text']), ('updated', titel, bool(offen)))

    def test_angehalten_bevor_es_gebaut_war(self):
        """Wer "Stop" klickt, waehrend das neue Fenster entsteht, liest nicht, es habe sich nicht bauen lassen: "Update" macht es fertig, und das steht schon da"""
        self.legen('b'*12)
        self.assertNotIn('old-window', [p['id'] for p in self.popups(update.HALB)])
        self.assertEqual(self.popups()[0]['id'], 'old-window')

    def test_nach_einem_haenger_der_karte(self):
        """Dann steht im Fenster, dass dieser Mac neu starten soll. Weder das alte noch das neue legt etwas darueber"""
        self.legen('b'*12)
        self.assertEqual(self.popups()[0]['id'], 'old-window')
        wechsel.wache.merken(self.orte, 'lauf', 'Grund', False)
        self.assertEqual(self.popups(), [])
        os.environ['WINMAC_HYBRID_WINDOW'] = self.neu
        lauf.schreiben(wechsel.merker(self.orte), dict(source=self.neu, at=1))
        self.assertEqual(self.popups(), [])
        wechsel.wache.merkdatei(self.orte).unlink()
        self.assertEqual(self.popups()[0]['id'], 'updated')

    def test_ein_zettel_von_frueher(self):
        """"Go back" zu einer Version, die ihn nicht kannte, und von dort von Hand wieder nach vorn: Er nennt noch jene, und zu ihr ginge es sonst nie wieder. Einem Fenster, das nicht
        passt, bleibt er: Er schuetzt vor der Schleife"""
        damals = dict(source='c'*12, at=1)
        lauf.schreiben(wechsel.merker(self.orte), damals)
        self.assertNotIn('updated', [p['id'] for p in self.popups()])
        self.assertEqual(wechsel.gemerkt(self.orte), damals)
        os.environ['WINMAC_HYBRID_WINDOW'] = self.neu
        self.assertNotIn('updated', [p['id'] for p in self.popups()])
        self.assertFalse(wechsel.merker(self.orte).exists())

    def test_wann_es_sagt_dass_es_alt_ist(self):
        """Nicht, solange es gleich getauscht wird. Danach einmal, mit dem, was hilft"""
        bleibt = lambda: wechsel.bleibt_alt(self.orte, wechsel.steht_an(self.orte, self.p.pid))
        self.assertEqual(bleibt(), '')
        lauf.schreiben(wechsel.merker(self.orte), dict(source=self.neu))        # versucht, und es half nicht
        self.assertEqual(bleibt(), 'open')
        wechsel.gelesen(self.orte)
        self.assertEqual((bleibt(), wechsel.gemerkt(self.orte)['source']), ('', self.neu))       # gelesen, und der Vermerk gegen die Schleife bleibt
        wechsel.merker(self.orte).unlink()
        self.legen('b'*12)
        self.assertEqual(bleibt(), 'disk')
        with mock.patch.dict(os.environ, WINMAC_HYBRID_WINDOW=self.neu):
            self.assertEqual(bleibt(), '')

    def test_ein_fenster_das_sich_selbst_tauscht(self):
        """Es sagt nur dann etwas, wenn an seinem Platz es selbst liegt und das neue woanders (die App gehoert einem anderen Benutzer), oder wenn es schon versucht wurde"""
        os.environ[wechsel.KENNT_ES] = '1'
        bleibt = lambda: wechsel.bleibt_alt(self.orte, wechsel.steht_an(self.orte, self.p.pid))
        with mock.patch.object(wechsel.os, 'getppid', lambda: self.p.pid):
            self.assertEqual(bleibt(), '')
            self.legen(ALT)
            self.legen(self.neu, self.w/'repo/aus/HybridMac.app')
            self.assertEqual(bleibt(), 'open')
            self.assertIn('then open the one in %s.' % (self.w/'repo/aus'), popups.altes_fenster('open')['text'])
            self.legen(self.neu)
            lauf.schreiben(wechsel.merker(self.orte), dict(source=self.neu))
            self.assertEqual(bleibt(), 'open')

    def test_das_log_sagt_was_hilft(self):
        self.assertEqual([quelle.warum(os.environ), quelle.warum(dict(WINMAC_HYBRID_WINDOW=self.neu)), quelle.warum({})], ['open', '', ''])
        self.legen('b'*12)
        self.assertEqual(quelle.warum(os.environ), 'disk')
        satz = lambda **x: [z for z in bericht.fassungs_zeilen(dict(version=dict(name='Hybrid', commit=''), launcher=x)) if z.startswith('NOT A PAIR')]
        self.assertEqual([satz(window='same'), satz(window='')], [[], []])
        for warum, was in (('open', 'then open it again.'), ('disk', 'then open Start.command once.'), (None, 'then open it again.')):      # None: ein Log von frueher
            [z] = satz(window='other', **dict(window_why=warum) if warum else {})
            self.assertTrue(z.startswith('NOT A PAIR The window (HybridMac.app) is from another version') and z.endswith('Quit HybridMac with ⌘Q, '+was), z)


class Echt(Basis):
    """Durch den echten Starter, und was macOS wirklich sagt"""
    def setUp(self):
        super().setUp()
        self.repo = mock.patch.object(quelle, 'REPO', STARTER.parents[2])
        self.repo.start()
        self.addCleanup(self.repo.stop)
        werkstatt_legen(self.w/'mac', noetig=True, warum='Darum.', fassung='f1')

    def fragen(self, *worte, **mehr):
        aus = self.w/'antwort'
        env = ' '.join("%s='%s'" % x for x in mehr.items())
        self.p.stdin.write("exec > '%s' 2>&1; exec /usr/bin/env %s '%s' -I -B -S '%s' '%s' --pfade '%s' %s\n" % (
            aus, env, sys.executable, HIER/'bausteine.py', STARTER, self.pfade, ' '.join("'%s'" % x for x in worte)))
        self.p.stdin.flush()
        ende = time.monotonic()+30
        while time.monotonic() < ende:
            time.sleep(.05)
            if aus.exists() and not wechsel.kinder(self.p.pid) and aus.read_text().endswith('}\n'):
                return json.loads(aus.read_text().splitlines()[-1])
        self.fail(aus.read_text() if aus.exists() else 'keine Antwort')

    def test_von_der_frage_bis_zum_fenster_danach(self):
        self.legen(self.neu)
        with mock.patch.object(sp, 'Popen') as popen:       # nur wie er gerufen wuerde
            wechsel.anstossen(STARTER, self.pfade, (7, 'Mon Dec 28 21:10:31 2026'))
            self.assertEqual((popen.call_args[0][0][-5:], popen.call_args[1]['start_new_session']), (['--pfade', str(self.pfade), 'renew', '7', 'Mon Dec 28 21:10:31 2026'], True))
        ids = lambda z: [p['id'] for p in z['popups']]
        self.assertEqual(ids(self.fragen('state', '--json')), [])                    # es ist gleich weg
        self.assertEqual(ids(self.fragen('shaders', 'status', '--json')), [])

        def angestossen():
            """Hier ist kein Fenster zu sehen und HybridMac nicht vorn, also hoert der Tausch gleich wieder auf. Seine Sperrdatei bleibt"""
            sperre, ende = self.orte.ordner/'fenster.lock', time.monotonic()+20
            while not sperre.exists() and time.monotonic() < ende:
                time.sleep(.05)
            sperre.unlink()
            self.unberuehrt()
        angestossen()
        z = wechsel.gemerkt(self.orte)
        self.assertEqual((z['wanted'], z['asked']), (self.neu, 1))
        lauf.schreiben(wechsel.merker(self.orte), dict(z, since=z['since']-86400))
        self.assertEqual(ids(self.fragen('state', '--json')), [])                    # jemand kommt nach einem Tag zurueck: Es ist immer noch gleich weg
        lauf.schreiben(wechsel.merker(self.orte), dict(z, asked=99))
        self.assertEqual(ids(self.fragen('state', '--json')), [])                    # viel geklickt, aber das Update ist gerade erst da
        time.sleep(2)               # die beiden davor sind durch
        angestossen()
        lauf.schreiben(wechsel.merker(self.orte), dict(z, asked=99, since=z['since']-86400))
        self.assertEqual(ids(self.fragen('state', '--json'))[0], 'old-window')       # der Augenblick kam nie. Versucht wird es trotzdem weiter
        angestossen()
        self.assertEqual(ids(self.fragen('shaders', 'status', '--json')), ['native-f1'])
        self.assertTrue(wechsel.steht_an(self.orte, self.p.pid))
        self.assertNotIn('old-window', ids(self.fragen('state', '--json', '--popup', 'old-window', '--button', 'ok')))
        self.assertNotIn('old-window', ids(self.fragen('state', '--json')))
        lauf.schreiben(wechsel.merker(self.orte), dict(source=self.neu, at=1))
        neu = dict(WINMAC_HYBRID_WINDOW=self.neu, WINMAC_HYBRID_RENEWS='1')
        z = self.fragen('state', '--json', **neu)
        self.assertEqual(ids(z)[0], 'updated')
        self.assertEqual((z['popups'][0]['title'], [b['title'] for b in z['popups'][0]['buttons']]), ('HybridMac was updated', ['OK']))
        self.assertEqual(ids(self.fragen('shaders', 'status', '--json', **neu)), ['native-f1'])      # und das kommt danach
        self.assertNotIn('updated', ids(self.fragen('state', '--json', '--popup', 'updated', '--button', 'ok', **neu)))
        self.assertNotIn('updated', ids(self.fragen('state', '--json', **neu)))
        self.assertFalse(wechsel.merker(self.orte).exists())
        lauf.schreiben(wechsel.merker(self.orte), dict(source=self.neu, at=1))
        lauf.schreiben(self.orte.ordner/'update.json', dict(left='a'*40, back_to='b'*12))
        pfade = json.loads(self.pfade.read_text())
        self.pfade.write_text(json.dumps(dict(pfade, fassung='b'*12)))
        self.assertNotIn('updated', ids(self.fragen('state', '--json', **neu)))         # nach "Go back" ist nichts neu
        self.assertFalse(wechsel.merker(self.orte).exists())
        self.pfade.write_text(json.dumps(pfade))
        lauf.schreiben(wechsel.merker(self.orte), dict(source=self.neu, at=1))
        self.assertEqual(ids(self.fragen('state', '--json'))[0], 'old-window')         # das alte ist noch da
        self.assertNotIn('old-window', ids(self.fragen('state', '--json', '--popup', 'old-window', '--button', 'ok')))
        self.assertEqual(ids(self.fragen('shaders', 'status', '--json')), ['native-f1'])
        self.assertEqual(uebrig(self.w/'mac'), [])


class MacOS(unittest.TestCase):
    """Was in den anderen Tests nachgebaut ist, hier echt, an diesem Prozess: Er hat kein Fenster und ist kein HybridMac"""
    def test_ohne_fenster(self):
        self.assertIn(wechsel.zu_sehen(os.getpid()), (0, -1))
        self.assertIsNone(wechsel.programm(os.getpid()))
        self.assertIsNone(wechsel.programm(2**22))
        self.assertEqual((wechsel.app_von(os.getpid()), wechsel.app_von(2**22), wechsel.kinder(2**22)), ((), (), 0))

    def test_oeffnen(self):
        rufe = []

        def run(befehl, **mehr):
            rufe.append(befehl)
            self.assertEqual(list(mehr['env']), ['PATH'])        # mehr erbte das neue Fenster, und von ihm das Spiel
            return mock.Mock(returncode=len(rufe) < 3)
        with mock.patch.object(wechsel.sp, 'run', run), mock.patch.object(wechsel, 'TAKT', 0):
            self.assertTrue(wechsel.oeffnen(Path('/x/HybridMac.app')))
            self.assertEqual(rufe, [['/usr/bin/open', '/x/HybridMac.app']]*3)
        with mock.patch.object(wechsel.sp, 'run', lambda *a, **k: mock.Mock(returncode=1)), mock.patch.object(wechsel, 'TAKT', 0):
            self.assertFalse(wechsel.oeffnen(Path('/x/HybridMac.app')))


if __name__ == '__main__':
    unittest.main()
