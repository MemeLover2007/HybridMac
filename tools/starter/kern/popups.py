# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Fenster, die von selbst aufgehen. Ob und welche, entscheidet nur diese Datei: Die App zeigt das erste davon, und nur, wenn gerade kein anderes offen ist.
Welchen Knopf jemand drueckte, sagt sie mit  starter.py state --popup ID --button KNOPF,  und wohin sie danach geht, steht am Knopf (`go`).
`wait`: so viele Sekunden laesst sich das Fenster nicht wegdruecken."""
import contextlib
import itertools
import os
import re

from . import bildformat, optionen as o, quelle, umstieg
from .profile import NEUESTE

KNOEPFE = 'WINMAC_HYBRID_BUTTONS'       # Ziele (`go`) und Arten von Fenstern, die es im ersten nicht gab. Nur das Fenster, das fragt, weiss, ob es sie kennt (app/Core.swift)

BILDWAHL = 'aspect'      # die Kennung des Fensters mit den gezeichneten Schirmen, und unter diesem Namen kennt es die App
NATIVE = 'native-'       # so beginnt die Kennung des einen Fensters, das nicht in alle() steht
NEU, ALT = 'updated', 'old-window'       # die beiden aus wechsel.py. Auch sie stehen dort nicht. Den ersten Namen kennt die App (Popups.swift)
LANG, LANG_S = 'long-session-', 30*60       # so beginnt die Kennung des Fensters nach einer langen Sitzung, und so lange war jemand dafuer in der Welt
BESSER, BESSER_FSR4 = 'better-', 'better-fsr4'       # so beginnt die Kennung des Fensters mit den neuen empfohlenen Einstellungen: dahinter das Profil. Das zweite holt erst FSR 4 dafuer
AUSSETZER = 'dropouts'       # die Kennung des Fensters nach einer Sitzung mit Aussetzern der Grafikkarte
NACH_DEN_ANDEREN = AUSSETZER, LANG, BESSER       # diese kommen nie neben einem anderen und nie gleich danach
ZEILEN, BREIT = 8, 72       # so viele Punkte passen auch bei der kleinsten Groesse hinein, ohne dass jemand rollen muss
STELLT_EIN = {('m5_shaders', 'on'): dict(m5_shaders='on', log='on', log_level='medium'),          # Fenster und Knopf -> Einstellungen, die er dabei macht
              **{(BILDWAHL, k): dict(aspect=k) for k in o.FORMATE}}


def alle(lage, wunsch, neu):
    """`neu`: das Update, das wartet (update.wartet). Bevor Setup fertig ist, gehoert das Fenster Setup. Das Bildformat zuerst: Von ihm haengt ab, ob es AMD Redstone hier geben kann."""
    return [f for f in (bildwahl(lage, wunsch), redstone(lage, wunsch), m5_shaders(lage, wunsch), update(lage, neu)) if f] if lage.orte.da else []


def format_gefragt(orte):
    """Wie gefragt(): eine leere Datei, sobald jemand auf das Fenster geantwortet oder es weggeklickt hat, oder das Bildformat selbst gewaehlt."""
    return orte.ordner/'bildformat-gefragt'


def bildwahl(lage, wunsch):
    """Einmal auf jedem Mac, auch auf einem, dessen Schirm 16:9 hat: Wie soll das Bild den Schirm fuellen? Bis zum Klick gilt nichts, hervorgehoben ist nur, was passt. Es kommt erst,
    wenn das Programm mehr als 16:9 kann. Ein Fenster von frueher kann die Schirme nicht zeichnen und bekommt es nicht. Es ist dann nicht verbraucht und wartet auf das neue. Die Knoepfe
    heissen wie die Werte (STELLT_EIN), "no" laesst alles, wie es ist: So geht auch Esc."""
    if (BILDWAHL not in os.environ.get(KNOEPFE, '').split() or not bildformat.arten(os.environ) or not o.gilt('aspect', wunsch) or not o.normal(wunsch) or
            format_gefragt(lage.orte).exists()):
        return None
    geht = [k for k in bildformat.angebot(os.environ, lage.bildformate()) if not o.sperre('aspect', k, wunsch, lage)]
    if len(geht) < 2:
        return None
    wahl = o.angepasst(wunsch, lage)[0]
    z = bildformat.frage(os.environ, geht, wahl, not lage.knapp(wahl) and lage.knapp(dict(wahl, aspect='16x10')))
    return dict(id=BILDWAHL, title=bildformat.FRAGE, text=bildformat.SPAETER, points=[], advice=None, wait=0, shapes=z,
                buttons=[*(knopf(w['id'], 'Use '+w['name'], main=w['id'] == z['chosen']) for w in z['values']), knopf('no', 'Keep '+o.FORMATE[o.NORMAL].name)])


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


GEMESSEN = 'Measured on an M5 Pro as a Series X, the same walk: '
# (was jemand hat, was jetzt empfohlen ist) -> Titel und Punkte. Gemessen ist nur, was so dasteht. Die Zahlen: drei Fahrten vom 29.12.2026 und die Benchmarks von Spielern. MetalFX wird
# seitdem in Bewegung besser. Darum steht hier nirgends, um wie viel feiner FSR 4 ist, sondern nur, was auch danach stimmt
NEUES = {
    ('metalfx', 'light'): ('faster', [
        'FSR 4 instead of MetalFX, rendered at 960 × 544 instead of 1280 × 720.',
        GEMESSEN+'about 9 % more frames per second. The picture stays about as fine.',
        'On an M3 or M4 nobody has measured both yet. I calculated 5 to 15 % more frames there.']),
    ('compact', 'light'): ('faster', [
        'Rendered at 960 × 544 instead of 1280 × 720. FSR 4 stays on.',
        GEMESSEN+'about 9 % more frames per second, but 12 % less fine detail in motion.',
        'On your chip nobody has measured it yet. I calculated 10 to 15 % more frames.']),
    ('metalfx-max', 'standard'): ('new', [
        'FSR 4 instead of MetalFX. Everything else stays as it is.',
        'On an M5 Pro FSR 4 showed more fine detail in motion, with as many frames per second (measured on 29 December 2026).',
        'Players measured 28 frames per second with it on an M3 Max and 30, the limit, on an M4 Max. With MetalFX I calculated 1 or 2 more on the M3 Max.']),
    ('metalfx-max', 'compact'): ('faster', [
        'Series S instead of Series X: less work for the graphics chip, but also less detail.',
        'FSR 4 instead of MetalFX.',
        'With these settings a player measured 24.7 frames per second in the benchmark, on an M3 Max with 30 graphics cores like yours. With the ones you have I calculated about 22.']),
    ('basic', 'basic-light'): ('faster', [
        'Rendered at 960 × 544 instead of 1280 × 720. MetalFX stays on.',
        'The picture gets softer: it has 43 % fewer pixels to begin with.',
        'Nobody has measured it on an M1 or M2 yet. I estimate 5 to 15 % more frames.'])}


def bessere_gefragt(orte):
    """Darin steht je Zeile die Kennung eines dieser Fenster, auf das jemand geantwortet hat"""
    return orte.ordner/'bessere-gefragt'


def bessere_beantwortet(orte):
    try:
        return bessere_gefragt(orte).read_text(encoding='utf-8').split()
    except (OSError, ValueError):
        return []


def bessere_merken(orte, kennung):
    """Auf einer ganz vollen Platte geht das nicht. Dann fragt es beim naechsten Oeffnen noch einmal, und mehr geschieht nicht."""
    with contextlib.suppress(OSError):
        bessere_gefragt(orte).write_text('\n'.join(dict.fromkeys([*bessere_beantwortet(orte), kennung]))+'\n', encoding='utf-8')


def bessere(lage, wunsch):
    """Einmal je Empfehlung, fuer alle, die noch genau das eingestellt haben, was hier bis zum 29.12.2026 empfohlen war: Jetzt ist es etwas anderes. Umgestellt wird nur mit dem Knopf.
    Wer etwas Eigenes hat, wird nie gefragt, auch nicht, wer im Spiel unter F10 einen anderen Hochrechner gewaehlt hat: Der ginge FSR 4 und MetalFX vor. Wer das Neue schon einmal gespielt
    hat, auch nicht: Der kennt es und ist zurueckgegangen. Fehlt dafuer nur FSR 4, holt der Knopf es, und danach kommt dieses Fenster mit den Einstellungen. Wer sie schon abgelehnt hat,
    hoert auch davon nichts mehr. Und wer noch nie gespielt hat, hat nichts von frueher."""
    alt = profile.fruehere(lage.geraet)
    if not alt or wunsch['version'] == 'original' or profile.profil_von(wunsch) != alt or not (lage.orte.ordner/'auswahl.json').exists() or f10.anderer_hochrechner(lage.orte):
        return None
    neu, (dann, titel) = profile.fuer(lage)[0], profile.mit_fsr4(lage)
    if neu == alt and wunsch['fsr4'] == 'on':       # auf dem M5 ist es schon gewaehlt und gilt, sobald es da ist
        return None
    ziel, kennung = (dann, BESSER_FSR4) if neu == alt else (neu, BESSER+neu)
    # Nach einem Update ist manchmal noch das alte Fenster offen. Dort drueckt Return jeden Hauptknopf, also auch den, der etwas umstellt: Dann wartet die Frage auf das neue
    if (alt, ziel) not in NEUES or {kennung, BESSER+ziel} & {*bessere_beantwortet(lage.orte)} or ('amd' if neu == alt else 'use') not in os.environ.get(KNOEPFE, '').split() or (
            schon_gespielt(lage.orte, alt, ziel)):
        return None
    was, punkte_ = NEUES[alt, ziel]
    if neu == alt:
        return dict(id=kennung, title='I recommend FSR 4 for your %s now' % heisst(lage), advice=None, wait=0,
                    text='You play with the settings I recommended until now. I have new ones, but they need FSR 4, and it is not on this Mac yet.',
                    points=[*punkte_[:2], 'Setup says what it loads, from whom and how big it is, and asks first.',
                            'When it is ready, I ask you before anything changes.'],
                    buttons=[knopf('get', titel, 'amd', main=True), knopf('no', 'Not now')])
    if laufende_bilder(lage, wunsch) == 'redstone' and not o.redstone_gefahren(profile.anwenden(neu, wunsch)):
        punkte_ = [*punkte_, 'AMD Redstone stays on. Nobody has played with it at this size yet.']
    return dict(id=kennung, title='I have %s settings for your %s' % (was, heisst(lage)), advice=None, wait=0,
                text='You play with the ones I recommended until now. Nothing changes unless you click "Use them".',
                points=[*punkte_, 'Your shaders stay. To go back: "%s" on the tab Game under Profile.' % profile.name(alt)],
                buttons=[knopf('use', 'Use them', main=True), knopf('no', 'Keep mine')])


def selbst_gewaehlt(lage, vorher, wunsch):
    """Jemand hat im Fenster gerade selbst eingestellt, was hier frueher empfohlen war, und daneben stand schon, was es jetzt ist. Das ist die Antwort: Sonst ginge gleich nach dem Klick das
    Fenster auf, das davon abraet"""
    alt, neu = profile.fruehere(lage.geraet), profile.fuer(lage)[0]
    if alt and neu != alt and profile.profil_von(wunsch) == alt != profile.profil_von(vorher):
        bessere_merken(lage.orte, BESSER+neu)


def laufende_bilder(lage, wunsch):
    """Welche Zwischenbilder mit diesem Wunsch hier wirklich laufen"""
    return o.angepasst(wunsch, lage)[0]['frame_generation']


def bilder_bleiben(lage, vorher, wunsch):
    """Die Zwischenbilder gehoeren zu keinem Profil, haengen aber daran: Ohne FSR 4 macht Apple sie, auch wenn noch AMD Redstone gespeichert ist, und von selbst geht Redstone nur in der
    Groesse an, in der es gespielt wurde. "Use them" aendert daran nichts. `vorher`: was bis zum Klick galt. Zurueck kommt, was zu speichern ist"""
    laeuft = laufende_bilder(lage, vorher)
    return wunsch if laufende_bilder(lage, wunsch) == laeuft else dict(wunsch, frame_generation=laeuft)


def schon_gespielt(orte, alt, neu):
    """Liegt hier das Log einer guten Sitzung oder eines Benchmarks, in dem etwas von dem, was sich aendern wuerde, schon anders war?"""
    vorher, dann = profile.PROFILE[alt]['settings'], profile.PROFILE[neu]['settings']
    anders = [n for n in dann if dann[n] != vorher[n]]
    for p in protokoll.alle(orte):
        with contextlib.suppress(Exception):        # halb geschrieben, von einer anderen Fassung, oder ein anderer Starter loescht es gerade
            s = protokoll.lesen(p)[0]
            if s['ended'] in ('normal', 'stopped by you', 'benchmark finished') and any(s['settings'].get(n, vorher[n]) != vorher[n] for n in anders):
                return True
    return False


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
                        'It works with every output size. So far it was only played at 1080p, rendered at 1280 × 720. F10 switches it in the game.'],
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
