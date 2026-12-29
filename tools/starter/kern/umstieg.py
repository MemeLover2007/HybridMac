# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Einmal je Mac, und danach gilt, was der Mensch waehlt:

Wer in einer frueheren Fassung "Xbox" gewaehlt hat, kommt auf "Controller". Damals nahm der direkte Weg nur einen DualSense, und der Leitfaden
riet fuer jeden anderen zu "Xbox", dem Weg ueber Wine. Heute nimmt der direkte Weg jeden Controller, den macOS kennt (umgebung.py), und "Xbox" heisst "Controller
(backup)". Die Kennungen in auswahl.json sind die alten geblieben: Ob ein "xbox" noch von damals ist, sagt darum nur der Merker.

Und das Session log geht an. Frueher war es von sich aus aus, und "off" steht in jeder auswahl.json von damals, auch wenn es nie jemand gewaehlt hat.

HDR geht ebenso an. Es wirkt nur auf einem Schirm, der es zeigen kann, sonst bleibt das Bild, wie es war.

Wer "Series S" gewaehlt hat, behaelt deren Groesse: 1080p aus 1280 x 720. Eine andere konnte sie frueher nicht, gespeichert blieb aber, was vorher eingestellt war.
Das kommt ohne einen Satz, denn es laeuft weiter wie bisher.

Und wo wir AMD Redstone empfehlen, gehen die Zwischenbilder damit an, sobald Setup es geholt hat. Vorher ging es nicht, und "off" steht in jeder Auswahl, die bis
dahin gespeichert wurde. Wer Apple MetalFX hat oder die Zwischenbilder mit dieser Fassung selbst einstellt, hat gewaehlt."""
import os

from . import optionen as o

SATZ = ('Your choice "Xbox" is now "Controller". It takes every controller that macOS knows. If yours does not work that way, choose "Controller (backup)", '
        'that is the old way.')
LOG_AN = 'The session log is on from now on: after a game you can share with one click how it ran. Nothing is sent by itself.'
SATZ_LOG = LOG_AN+' You can switch it off on the tab Performance.'
SATZ_HDR = ('HDR is on from now on, if your screen can show it: brighter sun, sky and lamps. How bright they get you choose in the game, under Settings, Display, HDR calibration. '
            'You can switch it off on the tab Picture.')
SATZ_REDSTONE = ('Frame generation is on from now on, with AMD Redstone: it is ready, and I recommend it for your Mac. If you like it better without, choose "Off" or '
                 '"Apple MetalFX".')
NUR_DUALSENSE = 'This version takes a DualSense only. For another one choose "Controller (backup)", or run Setup once.'


def aelter(lage):
    """Dieser Starter, aber noch ein aelteres Programm: nach dem Update mit "Later", oder nach "Go back to previous version". Das nimmt mit "Controller" allein
    einen DualSense. Wer damals "Xbox" gewaehlt hat, verloere hier seinen Controller, also wartet der Umstieg, bis das neue Programm benutzt wird. Das Log braucht
    nicht zu warten: Jedes Programm, das dieser Starter startet, kann es."""
    return lage.einmal('nur_dualsense', lage.orte.hybrid.nur_dualsense)


def merker(orte):
    """Eine leere Datei neben auswahl.json und nicht darin, aus demselben Grund wie in tasten.py. Sie entsteht, sobald diese Fassung eine Auswahl speichert:
    Ein "xbox" hat danach jemand als "Controller (backup)" gewaehlt, und dabei bleibt es."""
    return orte.ordner/'controller-umgestellt'


def log_merker(orte):
    """Ebenso: Ein "off" hat danach jemand selbst gewaehlt, und dabei bleibt es."""
    return orte.ordner/'log-umgestellt'


VON_SELBST = 'on by itself\n'


def hdr_merker(orte):
    """Ebenso. Darin steht VON_SELBST, solange der Umstieg es war und niemand seither selbst gewaehlt hat: "Go back" schaltet es dann wieder aus (update.py)"""
    return orte.ordner/'hdr-umgestellt'


def hdr_gesehen(orte):
    """Steht da, sobald ein Spiel hier in HDR gelaufen ist (lauf.py). Bis dahin sagt es im Spiel ein Mal, wo man HDR einstellt."""
    return orte.ordner/'hdr-gesehen'


def groessen_merker(orte):
    return orte.ordner/'groessen-umgestellt'


def redstone_merker(orte):
    """Ebenso, sobald Redstone einmal so anging oder jemand die Zwischenbilder selbst einstellt. Solange beides nicht war, wartet der Umstieg."""
    return orte.ordner/'redstone-umgestellt'


def redstone_kommt(lage, wunsch):
    """Geht Redstone hier von selbst an, sobald es da ist? Nur in den Formaten, in denen es im Spiel schon lief (optionen.REDSTONE_GEFAHREN): 16:9 und 16:10. 16:9 ist es auch, wenn
    das Programm hier das gewaehlte Format nicht kann."""
    lief = wunsch['aspect'] in {form for form, _, _ in o.REDSTONE_GEFAHREN}
    return lage.fuer_redstone and (lief or bool(o.sperre('aspect', wunsch['aspect'], wunsch, lage))) and wunsch['frame_generation'] == 'off' and not lage.bilder_gewaehlt and not redstone_merker(lage.orte).exists()


def gelesen(lage, wunsch, klar=()):
    """Die gespeicherte Auswahl, so wie sie heute gilt. Geschrieben wird hier nichts, darum stehen die Saetze da, bis jemand startet oder etwas einstellt.
    `klar`: was jemand gerade selbst verlangt, das gilt sofort. Beim Original bleibt das Log, wie es war, und der Umstieg wartet, bis jemand den Hybrid nimmt."""
    darf = os.access(lage.orte.ordner, os.W_OK)
    if wunsch['console'] == 's' and ('console' not in klar or klar['console'] == 's') and not groessen_merker(lage.orte).exists():
        wunsch = dict(wunsch, output='1080p', inner=o.VORGABE_INNEN['1080p'])
    if 'controller' not in klar:
        lage.umgestellt = wunsch['controller'] == 'xbox' and not aelter(lage) and not merker(lage.orte).exists() and darf
    fassung = klar['version'] if 'version' in klar else wunsch['version']
    lage.log_umgestellt = wunsch['log'] == 'off' and not lage.log_gewaehlt and fassung != 'original' and not log_merker(lage.orte).exists() and darf
    wunsch = dict(wunsch, **dict(controller='dualsense') if lage.umgestellt else {}, **dict(log='on') if lage.log_umgestellt else {})
    dann = dict(wunsch, **o.gemerkt(dict(klar)))        # was davon nicht geht, sagt gleich der, der danach fragt
    lage.redstone_umgestellt = darf and fassung != 'original' and redstone_kommt(lage, dann) and lage.redstone_empfohlen(o.angepasst(dann, lage)[0])
    wunsch = dict(wunsch, frame_generation='redstone') if lage.redstone_umgestellt else wunsch
    lage.hdr_umgestellt = (darf and fassung != 'original' and wunsch['hdr'] == 'off' and not lage.hdr_gewaehlt and not hdr_merker(lage.orte).exists() and
                           not o.sperre('hdr', 'on', dict(wunsch, version=fassung), lage) and         # ein aelteres Programm kann es noch nicht, dann wartet der Umstieg
                           not lage.einmal('hdr_dunkel', lage.orte.hybrid.ohne_hdr_look))             # oder es zeigt dunkle Stellen noch zu dunkel
    return dict(wunsch, hdr='on') if lage.hdr_umgestellt else wunsch


def festhalten(lage, wunsch):
    """Gleich bevor die Auswahl gespeichert wird. Zurueck kommt, was zu speichern ist: Laesst sich ein Merker nicht schreiben, bleibt es beim alten Wert. Sonst kaeme
    der Umstieg bei jedem Start wieder, auch zu dem, der laengst selbst gewaehlt hat."""
    if not aelter(lage) and not steht(merker(lage.orte)) and lage.umgestellt:       # beim aelteren Programm ohne Merker: Der Umstieg kommt noch
        lage.umgestellt, wunsch = False, dict(wunsch, controller='xbox')
    steht(groessen_merker(lage.orte))
    if (wunsch['version'] != 'original' or lage.log_gewaehlt) and not steht(log_merker(lage.orte)) and lage.log_umgestellt:
        lage.log_umgestellt, wunsch = False, dict(wunsch, log='off')
    wer = VON_SELBST if lage.hdr_umgestellt else '' if lage.hdr_gewaehlt else None
    if (wer is not None or wunsch['hdr'] == 'on') and not steht(hdr_merker(lage.orte), wer) and lage.hdr_umgestellt:
        lage.hdr_umgestellt, wunsch = False, dict(wunsch, hdr='off')
    if (lage.redstone_umgestellt or lage.bilder_gewaehlt) and not steht(redstone_merker(lage.orte)) and lage.redstone_umgestellt:
        lage.redstone_umgestellt, wunsch = False, dict(wunsch, frame_generation='off')
    return wunsch


def steht(datei, inhalt=None):
    try:
        datei.touch() if inhalt is None else datei.write_text(inhalt, encoding='utf-8')
        return True
    except OSError:
        return False


def satz(lage, wunsch, option):
    """Was zu dieser Option zu sagen ist, solange der Umstieg nicht gespeichert ist, '' = nichts. Im Fenster steht es bei ihr (fenster.py)."""
    return (SATZ if option == 'controller' and lage.umgestellt and wunsch['controller'] == 'dualsense' else
            SATZ_LOG if option == 'log' and lage.log_umgestellt and wunsch['log'] == 'on' else
            SATZ_HDR if option == 'hdr' and lage.hdr_umgestellt and wunsch['hdr'] == 'on' else
            SATZ_REDSTONE if option == 'frame_generation' and lage.redstone_umgestellt and wunsch['frame_generation'] == 'redstone' else '')


def saetze(lage, wunsch):
    """Im Terminal stehen sie bei den anderen."""
    return [s for s in (satz(lage, wunsch, n) for n in ('controller', 'log', 'frame_generation', 'hdr')) if s]
