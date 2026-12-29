# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Eigene Einstellungen je Art von Controller: welcher Knopf was tut (ueberall, zu Fuss, im Auto), wo die Sticks ruhen und wie weit sie gehen, wie stark Vibration und Trigger sind, das Licht.

Gerechnet wird damit im Programm (gameinput_padmap.rs). Hier steht nur, was jemand anders haben will als ab Werk, in controller.json neben auswahl.json und nicht darin: Eine fruehere
Fassung lehnt dort ein fremdes Feld ab, und alle Einstellungen waeren weg. Das Spiel bekommt es als controller.txt in seinem Laufordner (WINMAC_PAD_SETTINGS) und sieht dort jede
Sekunde nach. Darum gilt eine Aenderung auch in einem Spiel, das schon laeuft.

Wie fest die Trigger sind, gilt nur bei dem, was im Spiel gerade passiert, dauernd ist nichts davon da (gameinput_triggers.rs). 100 ist so fest, wie das Spiel es sagt; was ab Werk gilt, steht
allein in trigger.json, und das Programm liest dieselbe Datei. `trigger` und `rumble` schalten alles ab, was die Trigger und die Griffe tun; die Staerken bleiben gemerkt.

Ein Stand ist {Art: {Schluessel: Wert}}, nur mit dem, was anders ist. Die Schluessel sind dieselben in controller.txt, im Fenster (`state --pad`) und im Terminal (`controller set`)."""
import contextlib
import json
import math
import os
import re
from pathlib import Path

from . import tasten

SCHALTER, FUERS_SPIEL = 'WINMAC_PAD_SETTINGS', 'controller.txt'
# So nennt sie auch das Programm (Kind::WORDS). Welche ein Controller ist, sagt macOS (dualsense.m, ds_kind_of)
ARTEN = {'dualsense': 'DualSense', 'dualshock4': 'DualShock 4', 'xbox': 'Xbox controller', 'nintendo': 'Nintendo controller', 'other': 'Another controller'}
# Die Knoepfe am Controller nach ihrem Ort, und was sie ab Werk im Spiel druecken. '' = nichts. Dieselben wie Input::WORDS und FACTORY im Programm, test_controller.py vergleicht sie
KNOEPFE = dict(South='A', East='B', West='X', North='Y', L1='LB', R1='RB', L2='LT', R2='RT', L3='LS', R3='RS', Up='Up', Down='Down', Left='Left', Right='Right', Create='View',
               Options='Menu', Touchpad='View', Share='', Paddle1='', Paddle2='', Paddle3='', Paddle4='')
SPIEL = tuple(dict.fromkeys(w for w in KNOEPFE.values() if w))
WO = ('both', 'foot', 'car')
# Was darauf steht. Was hier fehlt, heisst wie sein Ort
PLAYSTATION = dict(South='Cross', East='Circle', West='Square', North='Triangle')
AUFDRUCK = {
    'dualsense': dict(PLAYSTATION, Paddle1='Back button 1', Paddle2='Back button 2', Paddle3='Back button 3', Paddle4='Back button 4'),
    'dualshock4': dict(PLAYSTATION, Create='Share', Share='Share 2'),
    'xbox': dict(South='A', East='B', West='X', North='Y', L1='LB', R1='RB', L2='LT', R2='RT', L3='Left stick press', R3='Right stick press', Create='View', Options='Menu'),
    'nintendo': dict(South='B', East='A', West='Y', North='X', L1='L', R1='R', L2='ZL', R2='ZR', L3='Left stick press', R3='Right stick press', Create='−', Options='+', Share='Capture'),
    'other': dict(South='Lower button', East='Right button', West='Left button', North='Upper button', Create='Small left button', Options='Small right button')}
MIT_TOUCHPAD = ('dualsense', 'dualshock4')
# Welche Handlung ein Knopf des Spiels zu Fuss und im Auto ist (tasten.HANDLUNGEN)
TUT = {'A': ('foot.jump', 'car.handbrake'), 'B': ('foot.crouch', 'car.lights'), 'X': ('foot.hit', 'car.hit'), 'Y': ('foot.use', 'car.out'), 'LB': ('foot.wheel', 'car.wheel'),
       'RB': ('foot.cover', 'car.shoot'), 'LT': ('foot.aim', 'car.brake'), 'RT': ('foot.shoot', 'car.gas'), 'LS': ('foot.run', 'car.horn'), 'RS': ('foot.behind', 'car.behind'),
       'Up': ('both.phone',)*2, 'Down': ('both.down',)*2, 'Left': ('both.dleft',)*2, 'Right': ('both.dright',)*2, 'View': ('both.map',)*2, 'Menu': ('both.pause',)*2}
# (Text, hoechstens 12 Zeichen) je Handlung, solange tasten.py sie nicht selbst kennt. Kennt sie sie, gilt, was dort steht
TEXTE = {'foot.jump': ('Jump',), 'foot.crouch': ('Crouch',), 'foot.hit': ('Hit',), 'foot.use': ('Get in, interact', 'Get in'), 'foot.wheel': ('Weapon wheel', 'Weapons'), 'foot.cover': ('Cover',),
         'foot.aim': ('Aim',), 'foot.shoot': ('Shoot',), 'foot.run': ('Run',), 'foot.behind': ('Look behind',), 'car.handbrake': ('Handbrake',), 'car.lights': ('Headlights', 'Lights'),
         'car.hit': ('Hit',), 'car.out': ('Get out',), 'car.wheel': ('Weapon wheel', 'Weapons'), 'car.shoot': ('Shoot',), 'car.brake': ('Brake, reverse', 'Brake'), 'car.gas': ('Gas',),
         'car.horn': ('Horn',), 'car.behind': ('Look behind',), 'both.phone': ('Phone, up', 'Phone'), 'both.down': ('Down',), 'both.dleft': ('Left',), 'both.dright': ('Right',),
         'both.map': ('Map',), 'both.pause': ('Pause',)}
STICKS = {'LeftStick': ('Walk', 'Steer'), 'RightStick': ('Camera', 'Camera')}
STARK = json.loads(Path(__file__).with_name('trigger.json').read_text(encoding='utf-8'))
# {Schluessel: (Weg in controller.json, ab Werk, wie er geprueft wird, von, bis)}. Eine Zahl am Ende des Wegs: die Stelle in einer Liste. Unter triggers/left und triggers/right stand frueher,
# wie fest die Trigger dauernd sind. Das meinte etwas anderes, also zaehlt es hier nicht als Wunsch
REGLER = {
    'swap': (('sticks', 'swap'), False, 'ja'), 'invert': (('sticks', 'invert'), False, 'ja'),
    'dead.left': (('sticks', 'dead', 0), None, 'zahl', 0, 0.4), 'dead.right': (('sticks', 'dead', 1), None, 'zahl', 0, 0.4),
    'rest': (('sticks', 'rest'), [0, 0, 0, 0], 'liste', -0.3, 0.3), 'reach': (('sticks', 'reach'), [1, 1], 'liste', 0.5, 1),
    'rumble': (('rumble',), True, 'ja'), 'vibration': (('vibration',), 100, 'prozent', 0, 100),
    'trigger': (('triggers', 'on'), True, 'ja'), 'resist.left': (('triggers', 'resist', 'left'), STARK['resist'], 'prozent', 0, 100),
    'resist.right': (('triggers', 'resist', 'right'), STARK['resist'], 'prozent', 0, 100), 'buzz': (('triggers', 'buzz'), STARK['buzz'], 'prozent', 0, 100), 'light': (('light',), 'auto', 'licht')}
ZURUECK = 'factory'

UNLESBAR = 'Your own controller settings could not be read, so everything is as it comes. Changing something here makes a new file.'
ORIGINAL = 'The original WinMac has no settings for controllers, so there everything is as it comes.'
SOFORT = 'A change counts at once, in a running game too.'
ERST_DANN = 'The game that is running was started without this. A change counts from its next start on.'
TASTATUR = 'You play with keyboard and mouse now. This counts as soon as you choose a controller.'


def datei(orte):
    return orte.ordner/'controller.json'


# Pruefen: Was nicht geht, ist ein Fehler, und der sagt, warum

def knopf(schluessel):
    """('both', 'R1') aus 'both.R1', None = es ist keiner"""
    wo, _, k = schluessel.partition('.')
    return (wo, k) if wo in WO and k in KNOEPFE else None


def zahl(wert, von, bis, was):
    """Aus 0.1234567 wird 0.1235: genauer als ein Stick ist das nicht"""
    try:
        z = float(wert) if not isinstance(wert, bool) else math.nan
    except (TypeError, ValueError, OverflowError):
        z = math.nan
    if not von <= z <= bis:
        raise ValueError('"%s" takes a number from %g to %g.' % (was, von, bis))
    z = round(z, 4)
    return int(z) if z == int(z) else z


def pruefen(schluessel, wert):
    """Der Wert, wie er gespeichert wird: aus einem Text (Fenster, Terminal) oder aus controller.json"""
    if knopf(schluessel):
        wert = '' if wert is None or wert == 'none' else wert
        if wert not in SPIEL and wert != '':
            raise ValueError('A button can be %s, or none, not "%s".' % (', '.join(SPIEL), wert))
        return wert
    if schluessel not in REGLER:
        raise ValueError('There is no setting "%s". It is a button (%s), or %s.' % (schluessel, ', '.join(KNOEPFE), ', '.join(REGLER)))
    _, werk, art, *grenzen = REGLER[schluessel]
    if art == 'ja':
        if wert in (True, False) and isinstance(wert, bool):
            return wert
        if wert not in ('1', '0', 'on', 'off'):
            raise ValueError('"%s" is 1 or 0.' % schluessel)
        return wert in ('1', 'on')
    if art == 'zahl':
        return None if wert in (None, '') else zahl(wert, *grenzen, schluessel)
    if art == 'prozent':
        return int(round(zahl(wert, *grenzen, schluessel)))
    if art == 'liste':
        werte = wert.split(',') if isinstance(wert, str) else wert
        if not isinstance(werte, list) or len(werte) != len(werk):
            raise ValueError('"%s" takes %d numbers with a comma between them.' % (schluessel, len(werk)))
        return [zahl(w, *grenzen, schluessel) for w in werte]
    if isinstance(wert, str) and (wert in ('auto', 'off') or re.fullmatch('#[0-9A-Fa-f]{6}', wert)):
        return wert if wert in ('auto', 'off') else wert.upper()
    raise ValueError('"light" is auto, off or a colour like #0040FF.')


def ab_werk(schluessel, eigen):
    """Was ohne diesen Schluessel gilt. Zu Fuss und im Auto ist das, was der Knopf ueberall tut"""
    k = knopf(schluessel)
    if not k:
        return REGLER[schluessel][1]
    return eigen.get('both.'+k[1], KNOEPFE[k[1]]) if k[0] != 'both' else KNOEPFE[k[1]]


def knapp(eigen):
    """Nur was wirklich anders ist, immer in derselben Reihenfolge"""
    folge = ['%s.%s' % (wo, k) for wo in WO for k in KNOEPFE]+list(REGLER)
    return {s: eigen[s] for s in folge if s in eigen and eigen[s] != ab_werk(s, eigen)}


def tut(eigen, k, wo):
    """Was der Knopf `k` drueckt. `wo`: 'foot', 'car', oder 'both' = in einem Menue"""
    return eigen.get('%s.%s' % (wo, k), eigen.get('both.'+k, KNOEPFE[k]))


# Lesen und schreiben

def aus_json(z):
    """Was hier niemand kennt oder was nicht geht, zaehlt nicht: Vielleicht ist die Datei von einer spaeteren Fassung. Der Rest gilt."""
    def holen(teil, weg):
        for w in weg:
            if isinstance(w, int):
                teil = teil[w] if isinstance(teil, list) and len(teil) == 2 else None
            else:
                teil = teil.get(w) if isinstance(teil, dict) else None
        return teil
    eigen = {}
    for wo in WO:
        knoepfe = holen(z, ('buttons', wo))
        for k, wert in (knoepfe.items() if isinstance(knoepfe, dict) else ()):
            with contextlib.suppress(ValueError, TypeError):
                if k in KNOEPFE:
                    eigen['%s.%s' % (wo, k)] = pruefen('%s.%s' % (wo, k), wert)
    for s, (weg, *_) in REGLER.items():
        with contextlib.suppress(ValueError, TypeError):
            wert = holen(z, weg)
            if wert is not None:
                eigen[s] = pruefen(s, wert)
    return knapp(eigen)


def als_json(eigen):
    z = {}
    for s, wert in eigen.items():
        *weg, letztes = ('buttons', *knopf(s)) if knopf(s) else REGLER[s][0]
        teil = z
        for w in weg:
            teil = teil.setdefault(w, {})
        teil[letztes] = wert
    if 'dead' in z.get('sticks', {}):
        z['sticks']['dead'] = [z['sticks']['dead'].get(i) for i in (0, 1)]
    return z


def lesen(orte):
    """(Stand, ob die Datei nicht zu lesen war)"""
    try:
        z = json.loads(datei(orte).read_text(encoding='utf-8'))
        if z['format'] != 1:
            return {}, True
        stand = {art: aus_json(teil) for art, teil in z['kinds'].items() if art in ARTEN and isinstance(teil, dict)}
        return {art: stand[art] for art in ARTEN if stand.get(art)}, False
    except FileNotFoundError:
        return {}, False
    except (OSError, ValueError, LookupError, TypeError, AttributeError, RecursionError):
        return {}, True


def in_einem_zug(ziel, text):
    neu = ziel.with_name('%s.%d' % (ziel.name, os.getpid()))
    try:
        neu.write_text(text, encoding='utf-8')
        os.replace(neu, ziel)
    finally:
        neu.unlink(missing_ok=True)


def als_text(wert):
    return '' if wert is None else str(int(wert)) if isinstance(wert, bool) else ','.join(map(als_text, wert)) if isinstance(wert, list) else '%g' % wert if isinstance(wert, float) else str(wert)


def fuers_spiel(stand):
    """controller.txt: eine Zeile fuer alles, was anders ist"""
    return ''.join('%s.%s=%s\n' % (art, s, als_text(w)) for art, eigen in stand.items() for s, w in eigen.items())


def mitgeben(orte, lauf):
    """In den Laufordner, vor dem Start. Auch wenn nichts umgestellt ist: Nur mit der Datei gilt eine spaetere Aenderung schon in diesem Spiel."""
    in_einem_zug(lauf/FUERS_SPIEL, fuers_spiel(lesen(orte)[0]))


def laufendes(orte):
    """Der Ordner des Spiels, das gerade laeuft, None = keins"""
    from . import lauf, protokoll
    run = next(iter(protokoll.unsere_laeufe(orte)), None) if lauf.belegt(orte) else None
    return run if run and (run/'env.json').is_file() and not (run/'Ende.json').is_file() else None


def schreiben(orte, stand):
    """Merkt sich den Stand und sagt ihn dem Spiel, das gerade laeuft"""
    stand = {art: knapp(stand[art]) for art in ARTEN if knapp(stand.get(art, {}))}
    if stand:
        orte.ordner.mkdir(parents=True, exist_ok=True)
        in_einem_zug(datei(orte), json.dumps(dict(format=1, kinds={art: als_json(eigen) for art, eigen in stand.items()}), indent=1)+'\n')
    else:
        datei(orte).unlink(missing_ok=True)
    run = laufendes(orte)
    if run and (run/FUERS_SPIEL).is_file():
        with contextlib.suppress(FileNotFoundError):        # es war gerade zu Ende
            in_einem_zug(run/FUERS_SPIEL, fuers_spiel(stand))


def zerlegen(text):
    """('dualsense', 'both.R1', 'RT') aus 'dualsense.both.R1=RT'. Ohne both, foot oder car gilt ein Knopf ueberall"""
    name, gleich, wert = text.partition('=')
    art, _, s = name.strip().partition('.')
    if not gleich or art not in ARTEN:
        raise ValueError('That is written like dualsense.R1=RT. The kinds are %s.' % ', '.join(ARTEN))
    return art, 'both.'+s if s in KNOEPFE else s, wert.strip()


def umstellen(orte, neu, zurueck=None):
    """`neu`: ['ART.SCHLUESSEL=WERT', ...], alles in einem Zug. Was ein Knopf ueberall tun soll, gilt wirklich ueberall: Was er zu Fuss oder im Auto Eigenes tat, ist dann weg, ausser
    `neu` nennt es selbst. ZURUECK statt eines Werts: wie ab Werk. `zurueck`: Davor wird eine Art wie ab Werk, '' = alle. Geht etwas davon nicht, bleibt alles, wie es war."""
    if zurueck and zurueck not in ARTEN:
        raise ValueError('There is no kind of controller "%s". It is %s.' % (zurueck, ', '.join(ARTEN)))
    stand, dazu = {art: dict(eigen) for art, eigen in lesen(orte)[0].items() if zurueck is None or zurueck and art != zurueck}, [zerlegen(x) for x in neu]
    dazu = [(art, s, wert if wert == ZURUECK and (knopf(s) or s in REGLER) else pruefen(s, wert)) for art, s, wert in dazu]
    for art, s, wert in sorted(dazu, key=lambda x: not x[1].startswith('both.')):
        eigen, k = stand.setdefault(art, {}), knopf(s)
        for wo in WO if k and k[0] == 'both' else ():
            eigen.pop('%s.%s' % (wo, k[1]), None)
        eigen.pop(s, None)
        if wert != ZURUECK:
            eigen[s] = wert
    schreiben(orte, stand)


def zuruecksetzen(orte, art=''):
    """Eine Art wie ab Werk, oder alle"""
    umstellen(orte, (), art)


# Was jemand liest

def handlung(kennung):
    """(Text, Kurztext)"""
    if hasattr(tasten, 'HANDLUNGEN'):
        return tasten.text_von(kennung), tasten.kurztext(kennung)
    return TEXTE[kennung][0], TEXTE[kennung][-1]


def handlungen():
    """Was die Knoepfe und Sticks des Spiels tun"""
    alle = {k: (handlung(foot), handlung(car)) for k, (foot, car) in TUT.items()}
    alle.update({k: ((foot,)*2, (car,)*2) for k, (foot, car) in STICKS.items()})
    return {k: dict(foot=foot[0], car=car[0], foot_short=foot[1], car_short=car[1]) for k, (foot, car) in alle.items()}


def aufdruck(art, k):
    return AUFDRUCK[art].get(k, k)


def hat(art, k):
    return k != 'Touchpad' or art in MIT_TOUCHPAD


def eigene_knoepfe(eigen):
    return len({k[1] for k in map(knopf, eigen) if k})


def fehlt(art, eigen, wo):
    """Die Knoepfe des Spiels, die dort gerade niemand druecken kann"""
    da = {tut(eigen, k, wo) for k in KNOEPFE if hat(art, k)}
    return [w for w in SPIEL if w not in da]


def zusammen(stand):
    """Fuer das Protokoll: je Art, wie viele Knoepfe eigene sind, und die Regler. Welcher Controller es ist, steht dort nicht"""
    def eine(art, eigen):
        n, r = eigene_knoepfe(eigen), {s: eigen.get(s, REGLER[s][1]) for s in REGLER}
        teile = ['%d button%s of your own' % (n, 's'*(n != 1))]*bool(n)
        teile += ['sticks swapped']*r['swap']+['camera turned over']*r['invert']
        teile += ['sticks calibrated']*(r['rest'] != [0]*4 or r['reach'] != [1, 1])+['dead zones of your own']*(r['dead.left'] is not None or r['dead.right'] is not None)
        teile += ['vibration %d %%' % r['vibration'] if r['rumble'] else 'vibration off']*(r['vibration'] != 100 or not r['rumble'])
        fest = ['trigger vibration %d %%' % r['buzz']]*(r['buzz'] != STARK['buzz'])
        fest += ['triggers %d %% and %d %% strong' % (r['resist.left'], r['resist.right'])]*(r['resist.left'] != STARK['resist'] or r['resist.right'] != STARK['resist'])
        teile += fest if r['trigger'] else ['triggers off']
        teile += ['light off' if r['light'] == 'off' else 'light of your own']*(r['light'] != 'auto')
        return '%s: %s' % (ARTEN[art], ', '.join(teile))
    return '; '.join(eine(art, eigen) for art, eigen in stand.items())


def gesperrt(lage, wahl):
    """Warum es eigene Einstellungen hier gerade nicht gibt, '' = es gibt sie"""
    return ORIGINAL if wahl['version'] == 'original' else lage.einmal('ohne_controller', lage.orte.hybrid.ohne_controller)


def art_zeigen(art, eigen):
    knoepfe = {k: dict(foot=tut(eigen, k, 'foot'), car=tut(eigen, k, 'car'), menu=tut(eigen, k, 'both'), factory=KNOEPFE[k], label=aufdruck(art, k),
                       changed=any(tut(eigen, k, wo) != KNOEPFE[k] for wo in WO)) for k in KNOEPFE}
    r = {s: eigen.get(s, REGLER[s][1]) for s in REGLER}
    return dict(name=ARTEN[art], buttons=knoepfe, changed=eigene_knoepfe(eigen), missing={wo: fehlt(art, eigen, wo) for wo in ('foot', 'car')}, swap=r['swap'], invert=r['invert'],
                dead=dict(left=r['dead.left'], right=r['dead.right']), rest=r['rest'], reach=r['reach'], rumble=r['rumble'], vibration=r['vibration'], trigger=r['trigger'], resist=dict(left=r['resist.left'], right=r['resist.right']),
                buzz=r['buzz'], light=r['light'])


def anzeige(lage, wahl):
    """Alles fuer die Seite "Controls" im Fenster. Auch wo es gerade nicht geht (`blocked`), steht da, was gespeichert ist"""
    orte, grund = lage.orte, gesperrt(lage, wahl)
    stand, unlesbar = lesen(orte)
    run = laufendes(orte)
    note = UNLESBAR if unlesbar else TASTATUR if wahl['controller'] == 'keyboard' else ERST_DANN if run and not (run/FUERS_SPIEL).is_file() else SOFORT
    return dict(blocked=grund, note=note, own=list(stand), actions=handlungen(), kinds={art: art_zeigen(art, stand.get(art, {})) for art in ARTEN})


def tabelle(stand, art):
    """Fuer das Terminal: jeder Knopf, und was er zu Fuss und im Auto tut. Mit * hat es jemand umgestellt"""
    eigen, was = stand.get(art, {}), handlungen()
    zeilen = ['%s' % ARTEN[art], '  %-22s %-10s %-22s %s' % ('Button', 'Name here', 'On foot', 'In a car')]
    for k in KNOEPFE:
        foot, car = tut(eigen, k, 'foot'), tut(eigen, k, 'car')
        if hat(art, k) and (foot or car or KNOEPFE[k]):
            anders = '*' if any(tut(eigen, k, wo) != KNOEPFE[k] for wo in WO) else ' '
            zeilen.append('%s %-22s %-10s %-22s %s' % (anders, aufdruck(art, k), k, was[foot]['foot'] if foot else 'nothing', was[car]['car'] if car else 'nothing'))
    for s in REGLER:
        if s in eigen:
            zeilen.append('* %-22s %s' % (s, als_text(eigen[s])))
    return zeilen
