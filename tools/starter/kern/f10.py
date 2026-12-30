# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Was jemand im Spiel unter F10 einstellt, gilt auch beim naechsten Start. Unser Programm schreibt es nach settings.ini neben die Spielstaende (settings.rs), und diese Datei
liegt in der Kopie des Wine-Profils, die nach dem Spiel weg ist. Darum hebt der Starter die Wahl auf:

Was auch im Fenster steht (IM_FENSTER), kommt nach auswahl.json. So zeigen Fenster und Spiel dasselbe, und die letzte Wahl gilt, gleich wo jemand sie trifft.
Was es nur unter F10 gibt (ALLEIN), steht in f10.json daneben und kommt beim naechsten Start wieder nach settings.ini. "default" unter F10 nimmt es zurueck, und wer im Fenster
die Option umstellt, der es vorgeht, auch.

Ein Benchmark nimmt nichts davon und laesst nichts da (lauf.py). F7 und F9 schalten nur fuer den Augenblick um und schreiben nichts. Eine fruehere Fassung kennt f10.json nicht und
laesst es liegen."""
import contextlib
import json
import re
from pathlib import Path

from . import kopie, optionen as o, umstieg, wache

# Name in settings.ini: (Option im Fenster, {Wert unter F10: Wert im Fenster})
AN_AUS = {'on': 'on', 'off': 'off'}
IM_FENSTER = {'frame_generation': ('frame_generation', {'off': 'off', 'metalfx': 'on', 'redstone': 'redstone'}), 'anti_lag': ('anti_lag', AN_AUS),
              'first_person': ('first_person', AN_AUS), 'mouse_speed': ('mouse_speed', {'%gx' % n: n for n in (0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0)}),
              'mouse_updown': ('mouse_updown', {'%gx' % n: n for n in (0.5, 0.75, 1.0, 1.25, 1.5, 2.0)}),
              'mouse_aim': ('mouse_aim', {'%gx' % n: n for n in (0.25, 0.5, 0.75, 1.0, 1.25, 1.5)}), **{n: (n, AN_AUS) for n in o.WEICH},
              'vignette': ('vignette', {'%d%%' % n: n for n in range(0, 101, 10)})}
# Name in settings.ini: (Abschnitt, wie es unter F10 heisst, Option im Fenster, der es vorgeht, was ohnehin gilt: Das zu waehlen ist wie "default")
ALLEIN = {'upscaler': ('picture', 'Upscaler', 'fsr4', 'temporal'), 'present_filter': ('picture', 'Window scaling', '', 'metalfx'),
          'frame_counter': ('picture', 'Frame-rate counter', 'hud', 'off'), 'hdr_look': ('picture', 'HDR: dark tones, colours', '', 'like SDR'),
          'control_scheme': ('controls', 'Control scheme in the game', '', '')}
# Was sich auch im Fenster waehlen laesst, mit denselben Werten wie unter F10 (options.rs). Der erste ist die Vorgabe
AUCH_HIER = {'control_scheme': ('default', 'classic')}
WERT = re.compile(r'[\w.+-][\w .+%-]{0,31}')


def datei(orte):
    return orte.ordner/'f10.json'


def ini(profil, ziel):
    """`ziel`: wo in diesem Profil die Spielstaende liegen (spiel.spielstand_ort), davon der erste Teil, die Titelnummer (runtime.rs, settings_file)"""
    return kopie.im_profil(profil, Path(ziel.parts[0])/'settings.ini')


def lesen(p):
    """{Name: Wert} aus settings.ini, ohne was auf "default" steht. Nennt sie etwas zweimal, gilt das letzte, wie in settings.rs"""
    aus = {}
    for z in p.read_text(encoding='utf-8', errors='replace').splitlines():
        if '=' in z and not z.strip().startswith((';', '#', '[')):
            name, wert = z.split('=', 1)
            aus[name.strip()] = re.split('[;#]', wert)[0].strip()
    return {n: w for n, w in aus.items() if w.lower() != 'default' and WERT.fullmatch(w)}


def _auswahl(orte):
    with contextlib.suppress(OSError, ValueError):
        z = json.loads((orte.ordner/'auswahl.json').read_text(encoding='utf-8'))
        return z if isinstance(z, dict) else {}
    return {}


def _gemerkt(orte):
    """({Name: Wert}, {Name: Wert der Option im Fenster, als es gewaehlt wurde})"""
    with contextlib.suppress(OSError, ValueError, LookupError, TypeError, AttributeError):
        z = json.loads(datei(orte).read_text(encoding='utf-8'))
        zeilen = {n: w for n, w in z['lines'].items() if n in ALLEIN and isinstance(w, str) and WERT.fullmatch(w)}
        return zeilen, {n: w for n, w in z['beside'].items() if n in zeilen}
    return {}, {}


def tempo(orte):
    """Bis es den Regler im Fenster gab, stand das Tempo der Maus hier. Es gilt, bis auswahl.json eines hat: {'mouse_speed': 2.0}, oder nichts"""
    with contextlib.suppress(OSError, ValueError, LookupError, TypeError, AttributeError):
        return {'mouse_speed': IM_FENSTER['mouse_speed'][1][json.loads(datei(orte).read_text(encoding='utf-8'))['lines']['mouse_speed']]}
    return {}


def _gilt(orte):
    """{Name: Wert}, womit der naechste Start beginnt. Bei einem aelteren Programm (nach einem Update mit "Later") bleibt ein anderer Hochrechner so lange liegen: orte.py, hochrechner_bleibt"""
    zeilen = _gemerkt(orte)[0]
    return {n: w for n, w in zeilen.items() if n != 'upscaler'} if ohne_fsr4(zeilen) and not orte.hybrid.hochrechner_bleibt else zeilen


def gewaehlt(orte, name):
    """Womit der naechste Start beginnt, '' = mit der Vorgabe"""
    return _gilt(orte).get(name, '')


def waehlen(orte, name, wert):
    """Im Fenster gewaehlt. Ein Spiel, das gerade laeuft, behaelt seines, und danach wird nur aufgehoben, was dort jemand umgestellt hat (aufheben)"""
    if wert not in AUCH_HIER.get(name, ()):
        raise ValueError('"%s" is %s, not "%s".' % (name, ', '.join(AUCH_HIER[name]), wert) if name in AUCH_HIER else 'There is no "%s" to choose here. There is %s.' % (name, ' and '.join(AUCH_HIER)))
    zeilen, neben = _gemerkt(orte)
    zeilen.pop(name, None)
    _merken(orte, dict(zeilen, **({name: wert} if wert != AUCH_HIER[name][0] else {})), neben)


def _merken(orte, zeilen, neben):
    if 'mouse_speed' not in _auswahl(orte):
        zeilen = dict(zeilen, **{n: '%gx' % w for n, w in tempo(orte).items()})
    if zeilen:
        wache.ablegen(datei(orte), dict(lines=zeilen, beside={n: w for n, w in neben.items() if n in zeilen}))
    else:
        datei(orte).unlink(missing_ok=True)


def dazu(orte, profil, ziel):
    """Vor dem Start nach settings.ini. Zurueck kommt, womit das Spiel beginnt, fuer den Vergleich danach"""
    zeilen, auswahl = _gilt(orte), _auswahl(orte)
    try:
        if zeilen:
            p = ini(profil, ziel)
            p.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
            p.write_text(''.join('[%s]\n%s' % (a, ''.join('%s = %s\n' % (n, w) for n, w in zeilen.items() if ALLEIN[n][0] == a)) for a in ('picture', 'controls')), encoding='utf-8')
    except (OSError, ValueError):       # daran scheitert kein Start: Dann beginnt er mit der Vorgabe, und aufgehoben bleibt, was da steht
        zeilen = {}
    return dict(lines=zeilen, wish={n: auswahl[n] for n in ('fsr4', 'hud', *(x[0] for x in IM_FENSTER.values())) if n in auswahl})


def aufheben(orte, profil, ziel, wahl, davor, sauber):
    """Nach dem Spiel. Es zaehlt nur, was in dieser Sitzung umgestellt wurde. `wahl` und `davor`: womit sie begann. `sauber`: ging sie gut zu Ende? Sonst bleiben Zwischenbilder,
    die dabei erst angingen, beim alten: In zwei Protokollen blieb die Karte Sekunden danach stehen (menue.py), und so begaenne der naechste Start gleich damit. Ebenso ein anderer
    Hochrechner: Ohne FSR 4 kaeme von ihm nur weg, wer noch bis ins Menue des Spiels kommt. Rueckgabe: Satz oder ''."""
    p = ini(profil, ziel)
    if not p.is_file():
        return ''
    drin, alt, damals = lesen(p), davor.get('lines') or {}, davor.get('wish') or {}
    jetzt = {n: w for n, w in drin.items() if n in ALLEIN and w != ALLEIN[n][3]}
    neu = {option: werte[drin[n]] for n, (option, werte) in IM_FENSTER.items() if drin.get(n) in werte}
    if wahl['hud'] != 'apple':          # dann steht unser Zaehler auch im Fenster, nur neben dem von macOS nicht
        jetzt.pop('frame_counter', None)
        neu.update({'hud': z for z in [dict(on='bridge', off='off').get(drin.get('frame_counter'))] if z})
    neu = {n: w for n, w in neu.items() if w != wahl[n]}
    ohne = not sauber and neu.get('frame_generation', 'off') != 'off' and neu.pop('frame_generation')
    auswahl, wo = _auswahl(orte), orte.ordner/'auswahl.json'
    # Hat jemand im Fenster dieselbe Option umgestellt, waehrend das Spiel lief, gilt, was spaeter kam
    spaeter = bool(auswahl) and wo.stat().st_mtime_ns > p.stat().st_mtime_ns
    ueberholt = lambda n: spaeter and n in auswahl and auswahl[n] != damals.get(n, auswahl[n])
    neu = {n: w for n, w in neu.items() if auswahl and auswahl.get(n, wahl[n]) != w and not ueberholt(n)}
    if neu:
        auswahl = dict(auswahl, **neu)
        wache.ablegen(wo, auswahl)
        if 'frame_generation' in neu:
            umstieg.steht(umstieg.redstone_merker(orte))        # selbst gewaehlt: Von allein geht Redstone jetzt nicht mehr an
    zeilen, neben = _gemerkt(orte)
    anders = {n: jetzt.get(n) for n, (_, _, option, _) in ALLEIN.items() if jetzt.get(n) != alt.get(n) and not ueberholt(option)}
    zurueck = anders.get('upscaler') and not (sauber and orte.hybrid.hochrechner_bleibt) and anders.pop('upscaler')
    if anders:
        _merken(orte, {n: w for n, w in dict(zeilen, **anders).items() if w}, dict(neben, **{n: auswahl.get(ALLEIN[n][2]) for n in anders if ALLEIN[n][2]}))
    was = ['%s: %s' % (o.NACH_ID[n].titel, o.zeigen(n, w)) for n, w in neu.items()]+['%s: %s' % (ALLEIN[n][1], w or 'default') for n, w in anders.items()]
    return ' '.join(['What you changed in the F10 menu also counts for the next start. %s.' % ', '.join(was)]*bool(was)+[
        'The frame generation you chose in the F10 menu is not kept: the session did not end cleanly. You can choose it in the window.']*bool(ohne)+[
        'The upscaler you chose in the F10 menu is not kept: %s' % ('the version in use cannot do that yet. Run Setup once.' if sauber else 'the session did not end cleanly. You can choose it there again.')]*bool(zurueck))


def abgleichen(orte, wunsch):
    """Das Fenster oder das Terminal speichert eine Auswahl. Hat jemand dort umgestellt, wem eine Wahl unter F10 vorgeht, gilt das"""
    zeilen, neben = _gemerkt(orte)
    bleibt = {n: w for n, w in zeilen.items() if n not in neben or neben[n] == wunsch.get(ALLEIN[n][2])}
    if bleibt != zeilen:
        with contextlib.suppress(OSError):
            _merken(orte, bleibt, neben)


def satz(orte):
    """Vor dem Start und in `show`, '' = es gibt nichts"""
    zeilen = _gilt(orte)
    return 'Still set from the F10 menu in the game: %s. Choose "default" there to take it back.' % ', '.join('%s %s' % (ALLEIN[n][1], w) for n, w in zeilen.items()) if zeilen else ''


def ohne_fsr4(zeilen):
    """Rechnet damit weder FSR 4 noch MetalFX "temporal"? Dann sagt auch das Protokoll nichts von FSR 4, und das ist kein Fehler"""
    return (zeilen or {}).get('upscaler') in ('spatial', 'bilinear')


def anderer_hochrechner(orte):
    """Hat jemand im Spiel einen gewaehlt, der FSR 4 und MetalFX vorgeht? Auch wenn ihn das Programm von jetzt noch nicht behaelt (_gilt): Mit dem naechsten gilt er wieder"""
    return ohne_fsr4(_gemerkt(orte)[0])


def neben(orte, option, geht=True):
    """Der Satz im Fenster bei der Option, der eine Wahl unter F10 vorgeht, sonst ''. `geht`: laesst sie sich dort umstellen? Ohne AMDs Modell steht FSR 4 fest auf Off."""
    zeilen = _gilt(orte) if option in ('fsr4', 'hud') else {}
    if option == 'fsr4' and ohne_fsr4(zeilen):
        return 'In the game you chose "Upscaler: %s" in the F10 menu, and that goes first. To take it back choose "default" there%s.' % (zeilen['upscaler'], ', or switch FSR 4 here'*geht)
    if option == 'hud' and zeilen.get('frame_counter') == 'on':
        return "WinMac's counter is on as well: you turned it on in the F10 menu."
    return ''
