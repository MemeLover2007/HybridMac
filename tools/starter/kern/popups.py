# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Fenster, die von selbst aufgehen. Ob und welche, entscheidet nur diese Datei: Die App zeigt das erste davon, und nur, wenn gerade kein anderes offen ist.
Welchen Knopf jemand drueckte, sagt sie mit  starter.py state --popup ID --button KNOPF,  und wohin sie danach geht, steht am Knopf (`go`).
`wait`: so viele Sekunden laesst sich das Fenster nicht wegdruecken."""
import contextlib
import itertools
import os
import re

from . import bericht, f10, karte_voll, optionen as o, profile, protokoll, quelle, umstieg
from .orte import dieses_update
from .profile import NEUESTE

KNOEPFE = 'WINMAC_HYBRID_BUTTONS'       # Ziele (`go`), die es im ersten Fenster nicht gab, und "use": Den Knopf drueckt Return nicht. Nur das Fenster, das fragt, weiss, ob es sie kennt (app/Core.swift)

NATIVE = 'native-'       # so beginnt die Kennung des einen Fensters, das nicht in alle() steht
NEU, ALT = 'updated', 'old-window'       # die beiden aus wechsel.py. Auch sie stehen dort nicht. Den ersten Namen kennt die App (Popups.swift)
LANG, LANG_S = 'long-session-', 30*60       # so beginnt die Kennung des Fensters nach einer langen Sitzung, und so lange war jemand dafuer in der Welt
BESSER, BESSER_FSR4 = 'better-', 'better-fsr4'       # so beginnt die Kennung des Fensters mit den neuen empfohlenen Einstellungen: dahinter das Profil. Das zweite holt erst FSR 4 dafuer
AUSSETZER = 'dropouts'       # die Kennung des Fensters nach einer Sitzung mit Aussetzern der Grafikkarte
NACH_DEN_ANDEREN = AUSSETZER, LANG, BESSER       # diese kommen nie neben einem anderen und nie gleich danach
ZEILEN, BREIT = 8, 72       # so viele Punkte passen auch bei der kleinsten Groesse hinein, ohne dass jemand rollen muss
STELLT_EIN = {('m5_shaders', 'on'): dict(m5_shaders='on', log='on', log_level='medium'), (AUSSETZER, 'use'): dict(raytracing='off')}      # Fenster und Knopf -> Einstellungen, die er dabei macht


def alle(lage, wunsch, neu):
    """`neu`: das Update, das wartet (update.wartet). Bevor Setup fertig ist, gehoert das Fenster Setup."""
    aussetzer = None if neu or not lage.orte.da else ohne_strahlen(lage, wunsch)
    if aussetzer:       # allein, und vor dem, was wir sonst anbieten: Es geht um die Sitzung von eben
        return [aussetzer]
    z = [f for f in (redstone(lage, wunsch), m5_shaders(lage, wunsch), update(lage, neu)) if f] if lage.orte.da else []
    return z or [f for f in [lage.orte.da and 'share' in os.environ.get(KNOEPFE, '').split() and lange_sitzung(lage.orte)] if f]       # das fragt nur, wenn sonst nichts ist


def native_gezeigt(orte):
    """Darin steht, fuer welche Fassung und welches macOS jemand auf das Fenster geantwortet hat"""
    return orte.ordner/'native-gezeigt'


def native_merken(orte, kennung):
    """Auf einer ganz vollen Platte geht das nicht. Dann kommt das Fenster beim naechsten Oeffnen noch einmal, und mehr geschieht nicht."""
    with contextlib.suppress(OSError):
        native_gezeigt(orte).write_text(kennung, encoding='utf-8')


def native(orte, s):
    """[] oder [Fenster]: einmal je Fassung, wenn das Spiel erst nach "Make native" startet. `s`: werkstatt.stand(). Das zu fragen dauert ein bis zwei Sekunden, darum steht es nicht
    in alle(), sondern kommt mit dem Stand der Shader, den die App beim Oeffnen sowieso holt. Laeuft es schon oder brach es ab, weiss der Spieler davon."""
    kennung = NATIVE+s['version']
    with contextlib.suppress(OSError, ValueError):
        if native_gezeigt(orte).read_text(encoding='utf-8') == kennung:
            return []
    if not s['must'] or s['running'] or s['fix'] == 'setup':
        return []
    return [dict(id=kennung, title='Your Mac needs new shaders', text=s['why'], points=[], advice=None, wait=0,
                 buttons=[knopf('no', 'OK', main=True)] if s['fix'] else [knopf('now', 'Make native', 'native', main=True), knopf('no', 'Not now')])]


def neu_da(lage, updates, offen=''):
    """Dieses Fenster hat gerade ein altes abgeloest (wechsel.py): warum es zu- und wieder aufging, und was neu ist. Die App zeigt es vor allen anderen. Braucht das Spiel erst
    "Make native", kommt danach das Fenster dazu. `updates`: update.gebracht(). `offen`: Das Fenster ist schon das neue, das Programm noch nicht (update.halb): Jemand hat "Later" gesagt
    oder das Update angehalten"""
    return dict(id=NEU, title='HybridMac has a new window' if offen else 'HybridMac was updated', points=knapp(punkte(lage, updates)[0]), advice=None, wait=0, buttons=[knopf('ok', 'OK', main=True)],
                text='It closed and opened again by itself, because the update brings a new window too.'+
                ' The rest of the update waits for you: "Update" on the tab This Mac finishes it, and nothing has to be loaded again.'*bool(offen))


def altes_fenster(grund):
    """`grund`: wechsel.bleibt_alt()"""
    app = quelle.auf_der_platte() if grund == 'open' else None
    return dict(id=ALT, title='This window is from an older version', points=[], advice=None, wait=0, buttons=[knopf('ok', 'OK', main=True)],
                text='It may lack buttons and messages. Quit HybridMac with ⌘Q, then open the one in %s.' % quelle.wo(app) if app else
                'It may lack buttons and messages, and the new one could not be built or put in its place. Quit HybridMac with ⌘Q, then open Start.command in %s once.' %
                quelle.kurz(quelle.REPO))


def lang_gefragt(orte):
    """Darin steht, in welcher Fassung jemand auf das Fenster geantwortet oder die Sitzung schon selbst geteilt hat"""
    return orte.ordner/'lange-sitzung-gefragt'


def lang_merken(orte, kennung):
    with contextlib.suppress(OSError):
        lang_gefragt(orte).write_text(kennung, encoding='utf-8')


def lange_sitzung(orte):
    """Einmal je Fassung, nach einer Sitzung mit einer halben Stunde in der Welt, die mit dieser Fassung lief und gut zu Ende ging: ob jemand sie mit MetalWatch teilen moechte. Es
    zaehlt nur die letzte. Verschickt wird nichts: "Share…" oeffnet das Formular, und absenden kann es nur der Mensch davor. `log`: Um welches es geht, muss die App wissen."""
    fassung = dieses_update()
    kennung = LANG+fassung
    with contextlib.suppress(OSError, ValueError):
        if lang_gefragt(orte).read_text(encoding='utf-8') == kennung:
            return None
    try:
        p = protokoll.alle(orte)[0]
        s, _, dateien = protokoll.lesen(p)
        lief, b, zeit = s['performance'], s.get('benchmark'), (s['performance'].get('seconds') or 0)+(s['performance'].get('menu_seconds') or 0)
        gut = s['ended'] in ('normal', 'stopped by you') and not s['hang'] and not s['held_by_macos'] and not s['guard'].get('at_the_end')
        if not (fassung and s['launcher'].get('update') == fassung and gut and b and lief['seconds'] >= LANG_S and not s['benchmark_run'] and not bericht.warum_nicht(s, [n for n, _ in dateien])):
            return None
    except Exception:       # keines da, von einer frueheren Fassung, halb geschrieben, oder ein anderer Starter loescht es gerade: Dann fragt eben niemand
        return None
    return dict(id=kennung, log=p.name, title='You played for '+('%d h %d min' % divmod(zeit//60, 60) if zeit >= 3600 else '%d min' % (zeit//60)), advice=None, wait=0,
                text='It ran without a crash, at %.1f real frames per second on average. Would you like to share that with MetalWatch? It compares how fast and how long projects like '
                     'HybridMac run on different Macs.' % b['average_fps'],
                points=['"Share…" opens its form in your browser, filled in. You tick the two boxes at the end and send it yourself, with your GitHub account.',
                        'Nothing is sent before you click. Nothing is public before you send it.',
                        'In it are the numbers of this session, your chip, memory and macOS, and the settings. No names, no folders.',
                        'The scene in it is the open world. You can change it in the form.',
                        'I ask once a version. Later: tab Performance, card Session log.'],
                buttons=[knopf('share', 'Share…', 'share', main=True), knopf('no', 'Not now')])


def ohne_strahlen_gefragt(orte):
    """Eine leere Datei, sobald jemand auf das Fenster geantwortet hat"""
    return orte.ordner/'ohne-strahlen-gefragt'


def ohne_strahlen_merken(orte):
    """Auf einer ganz vollen Platte geht das nicht. Dann fragt es beim naechsten Oeffnen noch einmal, und mehr geschieht nicht."""
    with contextlib.suppress(OSError):
        ohne_strahlen_gefragt(orte).touch()


def ohne_strahlen(lage, wunsch):
    """Einmal je Mac, nur auf M3 und M4: Die letzte Sitzung hatte drei oder mehr Aussetzer der Grafikkarte, und in fast allem, was dabei verloren ging, verfolgten Programme Strahlen. Dann
    bietet es an, Raytracing auszuschalten. Umgestellt wird nur mit dem Knopf, und Return drueckt ihn nicht ("use": Popups.swift). Wer gerade etwas ausprobiert ("trial"), wird nicht gefragt."""
    if lage.familie != 1009 or (wunsch['version'], wunsch['raytracing']) != ('hybrid', 'on') or 'use' not in os.environ.get(KNOEPFE, '').split() or ohne_strahlen_gefragt(lage.orte).exists():
        return None
    try:
        s = protokoll.lesen(protokoll.alle(lage.orte)[0])[0]
        g = s['guard']
        n, mit, ohne = g['dropouts_survived'], g['lost_with_rays'], g['lost_without_rays']
        if s['settings']['raytracing'] != 'on' or g['trial'] or min(n, mit) < 3 or mit <= 2*ohne:
            return None
    except Exception:       # keines da, von einer frueheren Fassung oder halb geschrieben: Dann fragt eben niemand
        return None
    return dict(id=AUSSETZER, title='The graphics chip stopped %d times' % n, advice=None, wait=0,
                text='That was in your last session. %s of the work it lost had ray tracing in it. You can play without ray tracing. I cannot promise that the chip stops less often then: nobody has measured it yet.' %
                     ('All' if not ohne else 'Most'),
                points=['Light and reflections look simpler without it. Your other settings stay as they are.',
                        'Some shaders are only needed without it. If they are not ready yet, the game builds them while you play, and may stutter at first.',
                        'To go back: Ray tracing on the tab Picture.',
                        'I ask this only once.'],
                buttons=[knopf('use', 'Turn it off', main=True), knopf('no', 'Leave it on')])


def redstone_gezeigt(orte):
    """Wie gefragt(): eine leere Datei, sobald jemand auf das Fenster geantwortet oder Redstone selbst gewaehlt hat."""
    return orte.ordner/'redstone-gezeigt'


def redstone(lage, wunsch):
    """Einmal je Mac, beim ersten Start nach dem Update oder nach Setup: AMD Redstone gibt es jetzt, und derselbe Knopf wie unter der Option holt es. Gleich nach
    dem Update ist noch das alte Fenster offen. Es kennt das Ziel "amd" nicht, dort waere der Hinweis verbraucht, und nichts geschaehe."""
    titel = next((t for t in (lage.amd_knopf(n, wunsch) for n in ('fsr4', 'frame_generation')) if t and 'Redstone' in t), '')
    if not titel or 'amd' not in os.environ.get(KNOEPFE, '').split() or redstone_gezeigt(lage.orte).exists():
        return None
    laenger, fsr4 = lage.redstone_laenger(), 'FSR 4' in titel
    mit = profile.mit_fsr4(lage)[0]
    empfohlen = fsr4 and bool(mit) and not lage.fuer_redstone        # auf M3 und M4 ist FSR 4 das, was es zu holen lohnt
    dann = profile.anwenden(mit, wunsch) if mit and not (lage.orte.ordner/'auswahl.json').exists() else wunsch        # ohne gespeicherte Einstellung gilt dann, was mit FSR 4 empfohlen ist
    return dict(id='redstone', title='New: AMD Redstone', wait=0,
                advice=dict(level='yes', text='Recommended for your %s.' % heisst(lage)) if lage.fuer_redstone else
                dict(level='yes', text='I recommend FSR 4 for your %s: it makes a sharp large picture out of a small one.' % heisst(lage)) if empfohlen else dict(level='no', text=laenger) if laenger else None,
                text='A neural network by AMD makes a picture between every two real ones, so motion looks smoother. One click gets it for your Mac.',
                points=['FSR 4 is not on this Mac yet, and the same click gets it'+(': it makes a sharp large picture out of a small one.' if not empfohlen else '.')]*fsr4+[
                        'Setup says what it loads, from whom and how big it is, and asks first.',
                        'When it is ready, HybridMac uses it from the next start on.' if umstieg.redstone_kommt(lage, dann) and o.redstone_gefahren(dann) else
                        'When it is ready, choose it on the tab Picture under Frame generation.',
                        'AMD Redstone: '+laenger if empfohlen else 'The game itself gets no faster. Each made picture costs graphics time and a little input delay.',
                        'It works at 1080p, 1440p and 4K. So far it was only played at 1080p, rendered at 1280 × 720. F10 switches it in the game.'],
                buttons=[knopf('get', titel, 'amd', main=True), knopf('no', 'Not now')])


def gefragt(orte):
    """Eine leere Datei neben auswahl.json und nicht darin, aus demselben Grund wie in tasten.py. Sie entsteht mit der Antwort auf das Fenster, oder wenn jemand
    die Option selbst einschaltet: Nach manchem Haenger schaltet die Wache sie wieder aus, und dann soll hier niemand dafuer werben."""
    return orte.ordner/'m5-gefragt'


def m5_shaders(lage, wunsch):
    """Einmal auf M3 und M4: Diese Option gibt es, wir empfehlen sie dort, und manche Sitzung damit endete mit einem Haenger. Alles drei soll gelesen sein, darum die drei
    Sekunden."""
    if wunsch['m5_shaders'] == 'on' or not o.gilt('m5_shaders', wunsch) or o.sperre('m5_shaders', 'on', wunsch, lage) or gefragt(lage.orte).exists():
        return None
    return dict(id='m5_shaders', title='HybridMac may run faster on your %s' % heisst(lage), advice=dict(level='yes', text='Recommended for your %s.' % heisst(lage)), wait=3,
                text='M3/M4 Experimental Shader Speedup leaves out a safety check that costs your graphics chip time. I recommend it for M3 and M4. '
                     'Players have run it for up to an hour at a time. Some of these sessions ended with a hang, as some do without it. So please watch the picture.',
                points=['Play with the session log on Medium while you try it. "Turn it on" sets that too.',
                        'If the picture looks wrong, take a screenshot and share it together with the log.',
                        'If the graphics chip hangs so that you have to restart the Mac, the setting turns itself off.',
                        'It needs a second set of shaders: up to 6 GB, and about as long as the first time. The game waits for them unless you turn it off again.'],
                buttons=[knopf('on', 'Turn it on', 'shaders', main=True), knopf('no', 'Not now')])


def update(lage, neu):
    """Was sich geaendert hat und ob es sich fuer diesen Chip lohnt. Ohne Eintraege in changes.json (tools/update) die Titel der Commits, ohne Rat."""
    if not neu:
        return None
    texte, alle_punkte, betrifft = punkte(lage, neu['updates'])
    rat = None
    gruende = [x['recommended']['why'] for x in neu['updates'] if betrifft(x['recommended']['chips'])]
    if gruende:
        rat = dict(level='yes', text=('Recommended for your %s. %s' % (heisst(lage), gruende[0])).strip())
    elif alle_punkte and not any(betrifft(c['chips']) for c in alle_punkte) and 0 < (lage.familie or 0) <= NEUESTE:       # von einem neueren Chip weiss die Liste nichts
        rat = dict(level='no', text='Nothing in it is for your %s. You can skip it.' % heisst(lage))
    return dict(id='update', title='There is an update', text='It is built next to the version you have now. Your settings, saves and shaders stay, and you can go back.',
                points=knapp(texte or neu['subjects']), advice=rat, wait=0, buttons=[knopf('now', 'Update now', 'update', main=True), knopf('later', 'Later')])


def punkte(lage, updates):
    """(Die Texte, alle Eintraege, eine Funktion, die sagt, ob einer diesen Chip betrifft). Was nur manche angeht, zuerst"""
    chip = (re.match(r'Apple (M\d+)\b', lage.chip) or ['', ''])[1]
    alle_ = [c for x in updates for c in x['changes']]

    def betrifft(chips):
        return chips == 'all' or bool(chip) and chip in chips
    return [c['text'] for c in sorted(alle_, key=lambda c: 1 if c['chips'] == 'all' else 0 if betrifft(c['chips']) else 2)], alle_, betrifft


def heisst(lage):
    """Dieser Mac in einem Satz: "M4 Max" """
    return lage.chip.replace('Apple ', '') if re.match(r'Apple M\d', lage.chip) else 'Mac'


def knopf(kennung, titel, wohin='', main=False):
    return dict(id=kennung, title=titel, main=main, go=wohin)


def knapp(punkte):
    """Hoechstens ZEILEN Zeilen. Passt nicht alles, zaehlt die letzte den Rest."""
    punkte = list(filter(None, dict.fromkeys(punkte)))
    bis = list(itertools.accumulate(-(-len(p)//BREIT) for p in punkte))
    if not bis or bis[-1] <= ZEILEN:
        return punkte
    n = sum(z < ZEILEN for z in bis)
    return punkte[:n]+['and %d more' % (len(punkte)-n)]
