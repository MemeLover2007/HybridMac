# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Bleibt, was jemand im Spiel unter F10 einstellt? Ohne Spiel: Hier schreibt der Test die settings.ini, so wie unser Programm es taete.   /usr/bin/python3 -I -B test_f10.py
Der ganze Weg mit einem Scheinprogramm steht in test_lauf.py."""
import json
import os
import re
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

STARTER = Path(__file__).resolve().parents[1]
REPO = STARTER.parents[1]
sys.path.insert(0, str(STARTER))
import starter                                              # noqa: E402
from kern import f10, fenster, optionen as o, spiel, umgebung, umstieg       # noqa: E402
from kern.lage import Lage                                          # noqa: E402
from kern.orte import Orte                                          # noqa: E402

ZIEL = Path('0000BEEF/saves')/spiel.BENUTZER/'00000000-0000-0000-0000-00000000beef'
VORGABE = '; Kommentar\n[picture]\nupscaler = default\nframe_generation = default\nanti_lag = default\npresent_filter = default\nframe_counter = default\nhdr_look = default\nheat_haze = default\ndistance_blur = default\ndepth_of_field = default\nvignette = default\n' \
          '\n[controls]\nmouse_speed = default\nmouse_updown = default\nmouse_aim = default\ncontrol_scheme = default\n\n[game]\nfirst_person = default\n'


class F10(unittest.TestCase):
    def setUp(self):
        self.ort = tempfile.TemporaryDirectory()
        self.addCleanup(self.ort.cleanup)
        self.w = Path(self.ort.name).resolve()
        self.orte = Orte({}, self.w)
        self.n = 0
        self.fenster(**o.STANDARD)

    def auswahl(self):
        return json.loads((self.w/'auswahl.json').read_text())

    def fenster(self, **was):
        """Jemand stellt im Fenster etwas um (starter.py, auswahl_merken)"""
        p = self.w/'auswahl.json'
        wunsch = dict(self.auswahl() if p.exists() else {}, **was)
        p.write_text(json.dumps(wunsch))
        f10.abgleichen(self.orte, wunsch)

    def sitzung(self, sauber=True, waehrend=None, zuletzt='f10', **menue):
        """Ein Start, im Spiel unter F10 `menue`, und das Ende. `waehrend`: was jemand dabei im Fenster umstellt, `zuletzt`: wer von beiden spaeter dran war.
        Rueckgabe: (womit das Spiel begann, der Satz danach)"""
        self.n += 1
        profil = self.w/('profil%d' % self.n)
        (profil/'drive_c/users/crossover').mkdir(parents=True)
        wahl, davor = self.auswahl(), f10.dazu(self.orte, profil, ZIEL)
        p = f10.ini(profil, ZIEL)
        anfang = f10.lesen(p) if p.exists() else {}
        p.parent.mkdir(parents=True, exist_ok=True)
        text = p.read_text() if p.exists() else VORGABE
        for name, wert in menue.items():        # wie File::set
            zeile = '%s = %s' % (name, wert)
            text = re.sub(r'(?m)^%s = .*$' % name, zeile, text) if re.search(r'(?m)^%s = ' % name, text) else text+'[controls]\n'+zeile+'\n'
        p.write_text(text)
        if waehrend:
            self.fenster(**waehrend)
        t = (self.w/'auswahl.json').stat().st_mtime_ns
        os.utime(p, ns=(t+(1 if zuletzt == 'f10' else -1),)*2)
        return anfang, f10.aufheben(self.orte, profil, ZIEL, wahl, json.loads(json.dumps(davor)), sauber)

    def test_nichts_umgestellt(self):
        vorher = (self.w/'auswahl.json').read_bytes()
        self.assertEqual(self.sitzung(), ({}, ''))
        self.assertEqual(((self.w/'auswahl.json').read_bytes(), f10.datei(self.orte).exists(), f10.satz(self.orte)), (vorher, False, ''))

    def test_was_auch_im_fenster_steht(self):
        """Es kommt in die Auswahl des Fensters, und beim naechsten Start sagt es das Fenster dem Spiel"""
        self.assertEqual(self.sitzung(frame_generation='metalfx', anti_lag='off', first_person='on')[1],
                         'What you changed in the F10 menu also counts for the next start. Frame generation: Apple MetalFX, Anti-lag: Off, First person: On.')
        self.assertEqual(self.auswahl(), dict(o.STANDARD, frame_generation='on', anti_lag='off', first_person='on'))
        self.assertFalse(f10.datei(self.orte).exists())
        self.assertTrue(umstieg.redstone_merker(self.orte).exists())        # sonst ginge nach einem "off" Redstone von selbst wieder an
        self.assertEqual(self.sitzung(), ({}, ''))
        self.sitzung(frame_generation='off')
        self.assertEqual(self.auswahl()['frame_generation'], 'off')
        self.fenster(anti_lag='on')                                         # und im Fenster zurueck
        self.sitzung()
        self.assertEqual(self.auswahl()['anti_lag'], 'on')

    def test_was_die_ferne_weich_macht(self):
        """Was hier im Menue steht, steht danach auch im Fenster, und umgekehrt"""
        for n in o.WEICH:
            self.assertEqual(self.sitzung(**{n: 'off'})[1], 'What you changed in the F10 menu also counts for the next start. %s: Off.' % o.NACH_ID[n].titel)
            self.assertEqual({x: self.auswahl()[x] for x in o.WEICH}, dict(dict.fromkeys(o.WEICH, 'on'), **{n: 'off'}))
            self.assertTrue(self.sitzung(**{n: 'on'})[1].endswith(": On."), n)
            self.assertEqual([self.auswahl()[x] for x in o.WEICH], ['on']*3)
        self.assertEqual(self.sitzung(heat_haze='default')[1], '')

    def test_dunkle_ecken(self):
        """Unter F10 in Zehnern, im Fenster in Fuenfern: Jeder Schritt von dort kommt hier an"""
        for n in range(0, 100, 10):
            self.assertEqual(self.sitzung(vignette='%d%%' % n)[1], 'What you changed in the F10 menu also counts for the next start. Vignette: %d %%.' % n)
            self.assertEqual(self.auswahl()['vignette'], n)
        self.fenster(vignette=35)
        self.sitzung()
        self.assertEqual(self.auswahl()['vignette'], 35)
        self.sitzung(vignette='100%')
        self.assertEqual(self.auswahl(), o.STANDARD)
        quelle = (REPO/'crates/winmac-hle/src/settings/options.rs').read_text(encoding='utf-8').split('const SHARES: &[Choice] = &[')[1].split('];')[0]
        self.assertEqual({t: round(float(w)*100) for t, w in re.findall(r'c\("(.*?)", ([\d.]+)\)', quelle)}, f10.IM_FENSTER['vignette'][1])

    def test_was_es_nur_unter_f10_gibt(self):
        self.assertIn('Window scaling: linear', self.sitzung(present_filter='linear', hdr_look='as sent')[1])
        self.assertEqual(self.auswahl(), o.STANDARD)
        self.assertEqual(f10.satz(self.orte), 'Still set from the F10 menu in the game: Window scaling linear, HDR: dark tones, colours as sent. Choose "default" there to take it back.')
        for _ in range(2):
            self.assertEqual(self.sitzung(), (dict(present_filter='linear', hdr_look='as sent'), ''))
        self.assertEqual(self.sitzung(control_scheme='classic', present_filter='default')[0], dict(present_filter='linear', hdr_look='as sent'))
        self.assertEqual(self.sitzung(hdr_look='like SDR')[0], dict(control_scheme='classic', hdr_look='as sent'))      # die Vorgabe selbst gewaehlt ist wie "default"
        self.assertEqual(self.sitzung(control_scheme='default')[0], dict(control_scheme='classic'))
        self.assertEqual((self.sitzung(), f10.datei(self.orte).exists()), (({}, ''), False))

    def test_das_fenster_kommt_danach(self):
        """Wer im Fenster FSR 4 umstellt, meint das, und nicht mehr die Wahl unter F10, die ihm vorging. Andere Klicks aendern nichts"""
        self.sitzung(upscaler='spatial', present_filter='linear')
        self.assertIn('Upscaler: spatial', f10.neben(self.orte, 'fsr4'))
        self.fenster(traffic=.8)
        self.assertEqual(self.sitzung()[0], dict(upscaler='spatial', present_filter='linear'))
        self.fenster(fsr4='off')
        self.fenster(fsr4='on')
        self.assertEqual((self.sitzung()[0], f10.neben(self.orte, 'fsr4')), (dict(present_filter='linear'), ''))

    def test_unser_zaehler(self):
        """Im Fenster steht er als "WinMac". Neben der Anzeige von macOS kann es ihn nicht zeigen, dort bleibt er ohne es an"""
        self.fenster(hud='off')
        self.sitzung(frame_counter='on')
        self.assertEqual((self.auswahl()['hud'], f10.datei(self.orte).exists()), ('bridge', False))
        self.sitzung(frame_counter='off')
        self.assertEqual(self.auswahl()['hud'], 'off')
        self.fenster(hud='apple')
        self.sitzung(frame_counter='on')
        self.assertEqual((self.auswahl()['hud'], self.sitzung()[0]), ('apple', dict(frame_counter='on')))
        self.assertTrue(f10.neben(self.orte, 'hud'))
        self.fenster(hud='off')
        self.assertEqual((self.sitzung(), self.auswahl()['hud']), (({}, ''), 'off'))

    def test_waehrend_das_spiel_laeuft(self):
        """Fenster und F10 stellen dasselbe um: Es gilt, was spaeter kam. Etwas anderes im Fenster haelt F10 nicht auf"""
        for zuletzt, soll in (('f10', 'redstone'), ('fenster', 'on')):
            self.fenster(frame_generation='off')
            self.sitzung(frame_generation='redstone', waehrend=dict(frame_generation='on', traffic=.7), zuletzt=zuletzt)
            self.assertEqual((self.auswahl()['frame_generation'], self.auswahl()['traffic']), (soll, .7))
        self.sitzung(anti_lag='off', upscaler='spatial', waehrend=dict(traffic=.9), zuletzt='fenster')
        self.assertEqual((self.auswahl()['anti_lag'], self.auswahl()['traffic'], self.sitzung()[0]), ('off', .9, dict(upscaler='spatial')))
        self.sitzung(waehrend=dict(fsr4='off'), zuletzt='fenster')
        self.assertEqual(self.sitzung()[0], {})
        self.sitzung(upscaler='bilinear', waehrend=dict(fsr4='on'), zuletzt='fenster')
        self.assertEqual(self.sitzung()[0], {})

    def test_nach_einem_haenger(self):
        """Zwischenbilder, die in dieser Sitzung erst angingen, kommen nicht mit: Vielleicht lag es an ihnen. Alles andere schon, auch wer sie dabei ausschaltet"""
        satz = self.sitzung(sauber=False, frame_generation='metalfx', present_filter='linear')[1]
        self.assertIn('The frame generation you chose in the F10 menu is not kept: the session did not end cleanly.', satz)
        self.assertNotIn('Apple MetalFX', satz)
        self.assertEqual((self.auswahl()['frame_generation'], self.sitzung()[0]), ('off', dict(present_filter='linear')))
        self.fenster(frame_generation='on')
        self.sitzung(sauber=False, frame_generation='off')
        self.assertEqual(self.auswahl()['frame_generation'], 'off')
        # Ein anderer Hochrechner auch nicht: Haengt das Spiel damit gleich am Anfang, kaeme ohne FSR 4 niemand mehr davon weg. War er schon einmal gut zu Ende gegangen, bleibt er
        self.assertEqual(self.sitzung(sauber=False, upscaler='spatial')[1], 'The upscaler you chose in the F10 menu is not kept: the session did not end cleanly. You can choose it there again.')
        self.assertEqual(self.sitzung(upscaler='spatial')[0], dict(present_filter='linear'))
        self.assertEqual(self.sitzung(sauber=False, upscaler='bilinear')[0], dict(present_filter='linear', upscaler='spatial'))
        self.sitzung(sauber=False, present_filter='nearest')
        self.assertEqual(self.sitzung(sauber=False, upscaler='default')[0], dict(present_filter='nearest', upscaler='spatial'))
        self.assertEqual(self.sitzung()[0], dict(present_filter='nearest'))

    def test_das_fenster_nennt_nur_wege_die_es_gibt(self):
        """Ohne AMDs Modell steht FSR 4 im Fenster fest auf Off: Es dort umzustellen ist dann kein Weg zurueck"""
        self.sitzung(upscaler='spatial')
        lage = Lage(self.orte, dict(geraet=dict(familie=1010, ram_gib=24), optionen={}))
        wahl = o.angepasst(o.STANDARD, lage)[0]
        for da in (False, True):
            with mock.patch.object(o, 'sperre', (lambda *_: '') if da else o.sperre):
                z = fenster.option(o.NACH_ID['fsr4'], wahl, lage)
            text = next(w['text'] for w in z['values'] if w['id'] == z['value'])
            self.assertEqual((z['value'], 'choose "default" there' in text, 'or switch FSR 4 here' in text), ('off', True, da))

    def test_ein_versuch_aendert_die_auswahl_nicht(self):
        """Mit "trial as-before" beginnt das Spiel ohne Anti-lag. Aus zu lassen, was aus ist, ist keine Wahl"""
        wahl, profil = dict(o.STANDARD, anti_lag='off'), self.w/'profil'
        (profil/'drive_c/users/crossover').mkdir(parents=True)
        davor = f10.dazu(self.orte, profil, ZIEL)
        f10.ini(profil, ZIEL).parent.mkdir(parents=True)
        f10.ini(profil, ZIEL).write_text('[picture]\nanti_lag = off\n')
        self.assertEqual((f10.aufheben(self.orte, profil, ZIEL, wahl, davor, True), self.auswahl()['anti_lag']), ('', 'on'))

    def test_kaputtes_haelt_nichts_auf(self):
        """Eine fremde oder halbe f10.json zaehlt nicht, und was ein Wert nicht sein kann, kommt nicht ins Spiel"""
        for text in ('', '[1]', '{"lines": 5}', '{"lines": {"present_filter": "linear\\n[x]"}, "beside": {}}', '{"lines": {"fremd": "2x"}, "beside": {}}'):
            f10.datei(self.orte).write_text(text)
            self.assertEqual((self.sitzung(), f10.satz(self.orte)), (({}, ''), ''), text)
        self.sitzung(present_filter='linear')
        leer = self.w/'ohne'                    # ein Profil ohne Benutzer: Der Start geht weiter, und die Wahl bleibt aufgehoben
        (leer/'drive_c/users').mkdir(parents=True)
        self.assertEqual((f10.dazu(self.orte, leer, ZIEL)['lines'], self.sitzung()[0]), ({}, dict(present_filter='linear')))

    def test_das_tempo_der_maus(self):
        """Es steht auch im Fenster. Bis es dort einen Regler gab, lag es in f10.json, und das gilt weiter, bis jemand eines waehlt"""
        self.assertIn('Mouse look speed: 1.5×', self.sitzung(mouse_speed='1.5x')[1])
        self.assertEqual((self.auswahl()['mouse_speed'], f10.datei(self.orte).exists(), self.sitzung()), (1.5, False, ({}, '')))
        self.sitzung(mouse_speed='1x')
        self.assertEqual(self.auswahl()['mouse_speed'], 1)
        lage = Lage(self.orte, dict(geraet=dict(familie=1010, ram_gib=24), optionen={}))
        alt = {n: w for n, w in self.auswahl().items() if n not in o.MAUS}
        (self.w/'auswahl.json').write_text(json.dumps(alt))
        f10.datei(self.orte).write_text('{"lines": {"mouse_speed": "2x", "hdr_look": "as sent"}, "beside": {}}')
        gilt = lambda: starter.auswahl_lesen(lage)['mouse_speed']
        self.assertEqual((gilt(), f10.satz(self.orte)), (2, 'Still set from the F10 menu in the game: HDR: dark tones, colours as sent. Choose "default" there to take it back.'))
        # Auch wenn sich in f10.json etwas anderes aendert, bevor jemand im Fenster etwas waehlt
        for darin in ('nearest', 'default'):
            profil = self.w/('von-'+darin)
            (profil/'drive_c/users/crossover').mkdir(parents=True)
            wahl, davor = starter.auswahl_lesen(lage), f10.dazu(self.orte, profil, ZIEL)
            self.assertNotIn('mouse_speed', f10.lesen(f10.ini(profil, ZIEL)))       # sonst ginge es dem Regler vor
            f10.ini(profil, ZIEL).write_text('[picture]\npresent_filter = %s\n' % darin)
            f10.aufheben(self.orte, profil, ZIEL, wahl, davor, True)
            self.assertEqual(gilt(), 2, darin)
        # Unter F10 zurueck auf 1×, und im Fenster hat noch niemand etwas gewaehlt
        profil = self.w/'zurueck'
        (profil/'drive_c/users/crossover').mkdir(parents=True)
        davor = f10.dazu(self.orte, profil, ZIEL)
        f10.ini(profil, ZIEL).parent.mkdir(parents=True, exist_ok=True)
        f10.ini(profil, ZIEL).write_text('[controls]\nmouse_speed = 1x\n')
        self.assertIn('Mouse look speed: 1×', f10.aufheben(self.orte, profil, ZIEL, starter.auswahl_lesen(lage), davor, True))
        self.assertEqual(gilt(), 1)
        (self.w/'auswahl.json').write_text(json.dumps(alt))
        starter.auswahl_merken(lage, dict(starter.auswahl_lesen(lage), mouse_speed=.75))
        self.assertEqual(gilt(), .75)
        (self.w/'auswahl.json').unlink()
        f10.datei(self.orte).write_text('{"lines": {"mouse_speed": "3x"}, "beside": {}}')
        self.assertEqual(gilt(), 3)             # noch nie im Fenster gewesen
        f10.datei(self.orte).write_text('{"lines": {"mouse_speed": "9x"}, "beside": {}}')
        self.assertEqual(gilt(), 1)

    def test_jede_option_des_menues(self):
        """Kommt unter F10 eine dazu oder heisst ein Wert anders, faellt es hier auf. Und was "ohnehin gilt", muss es auch tun"""
        text = (REPO/'crates/winmac-hle/src/settings/options.rs').read_text(encoding='utf-8')
        menue = {k: (seite.lower(), label, werte) for k, seite, label, werte in re.findall(r'key: "(\w+)",\s+page: Page::(\w+),\s+label: "([^"]+)".*?choices: ([^\n]+),\n', text, re.S)}
        self.assertEqual(set(menue), {*f10.IM_FENSTER, *f10.ALLEIN})
        werte = {k: re.findall(r'c\("([^"]+)"', re.search(r'const %s: &\[Choice\] = (.*?);' % w, text)[1] if w.isupper() or '_' in w and w.replace('_', '').isupper() else w) for k, (_, _, w) in menue.items()}
        for name, (option, dort) in f10.IM_FENSTER.items():
            x = o.NACH_ID[option]
            self.assertEqual((set(werte[name]), set(dort.values())), (set(dort), {w.id for w in x.werte} if not x.regler else {o.wert_lesen(option, w) for w in dort}), name)
        e = umgebung.bauen(dict(o.STANDARD, hdr='on'), Lage(self.orte, dict(geraet=dict(familie=1010, ram_gib=24), optionen={})))[0]
        self.assertEqual((e['WINMAC_FIDELITYFX_METALFX'], e['WINMAC_METAL_PRESENT_FILTER'], e['WINMAC_METAL_FPS_OVERLAY'], e['WINMAC_HDR_LOOK'], e.get('WINMAC_MOUSE_SENS')),
                         ('temporal', 'metalfx', '0', '1', None))
        for name, (abschnitt, heisst, option, sonst) in f10.ALLEIN.items():
            self.assertEqual((menue[name][0], menue[name][1].split(' (')[0]), (abschnitt, heisst))
            self.assertTrue(sonst in werte[name] or not sonst, name)
            self.assertTrue(option in o.NACH_ID or not option)
            self.assertTrue(all(f10.WERT.fullmatch(w) for w in werte[name]))

    def test_der_start_geht_nicht_nach_f10(self):
        """In welcher Groesse das Spiel zeichnet, entscheidet unser Programm einmal, vor dem ersten Bild (hooks.rs, render_mode), und da ist die aufgehobene Wahl schon gelesen. Ginge es
        nach ihr, begaenne es nach "spatial" oder "bilinear" ohne unsere Groesse, als Series X auch ohne FSR 4, MetalFX und Zwischenbilder, und "default" braechte sie erst beim Start danach zurueck"""
        q = (REPO/'crates/winmac-hle/src/modules/fidelityfx/spatial.rs').read_text(encoding='utf-8')
        rumpf = lambda name: re.search(r'fn %s\(\) -> \w+ \{\n(.*?)\n\}\n' % name, q, re.S)[1]
        self.assertIn('launched() == UpscaleMode::Temporal', rumpf('temporal_selected'))
        self.assertNotRegex(rumpf('temporal_selected')+rumpf('launched'), r'upscaler_asked|\bmode\(\)')
        self.assertIn('upscaler_asked', rumpf('mode'))              # was hochrechnet, geht weiter nach ihr
        start = (REPO/'apps/winmac/src/run.rs').read_text(encoding='utf-8')
        self.assertLess(start.index('settings::load('), start.index('hooks::render_mode('))
        self.assertIn('launcher_asked = ?launched()', q)            # daran erkennt der Starter so ein Programm

    def test_ein_aelteres_programm(self):
        """Nach einem Update mit "Later" startet dieser Starter noch das alte Programm, und das begaenne das Spiel mit einem anderen Hochrechner ohne unsere Groesse und ohne FSR 4.
        Dort bleibt es bei der Vorgabe, bis das neue da ist"""
        def programm(inhalt):
            (self.w/'probe.exe').write_text(inhalt)
            self.orte = Orte(dict(hybrid=dict(exe=str(self.w/'probe.exe'))), self.w)
        self.sitzung(upscaler='spatial', present_filter='linear')
        programm('exe')
        self.assertEqual((f10.satz(self.orte), f10.neben(self.orte, 'fsr4')), ('Still set from the F10 menu in the game: Window scaling linear. Choose "default" there to take it back.', ''))
        self.assertEqual(self.sitzung(present_filter='nearest')[0], dict(present_filter='linear'))
        self.assertEqual(self.sitzung(upscaler='bilinear'), (dict(present_filter='nearest'), 'The upscaler you chose in the F10 menu is not kept: the version in use cannot do that yet. Run Setup once.'))
        programm('exe launcher_asked')
        self.assertEqual(self.sitzung()[0], dict(present_filter='nearest', upscaler='spatial'))
        self.assertIn('"Upscaler: spatial"', f10.neben(self.orte, 'fsr4'))


if __name__ == '__main__':
    unittest.main(verbosity=1)
