# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Welche unserer eigenen Wege durch FSR 4 auf diesem Chip schneller sind. Alle geben dasselbe Bild, darum darf der Mac es selbst messen: Setup laesst dafuer
nach jedem Bau tools/macos/fsr4/tune.sh laufen, nur auf Chips vor dem M5, und legt das Ergebnis neben unser Programm. Fehlt es, ist es kaputt oder gehoert es zu
einem anderen Chip oder einer anderen Laufzeit, rechnet FSR 4 ohne ein Wort so, wie es der Port tut."""
import json
import re

DATEI = 'fsr4-ways.json'
NAME = re.compile(r'[a-z][a-z0-9_]{0,31}')


def lesen(ort, chip, laufzeit):
    """Das Ergebnis neben dem Programm im Ordner `ort`, {} = keines, das hier gilt. `laufzeit`: Pruefsumme der Laufzeit, die jetzt benutzt wird"""
    try:
        d = json.loads((ort/DATEI).read_text(encoding='utf-8'))
        gut = (d['v'], d['chip'], d['runtime']) == (1, chip, laufzeit) and all(isinstance(n, str) and NAME.fullmatch(n) for n in d['chosen'])
        zahl = lambda x: isinstance(x, (int, float)) and not isinstance(x, bool)
        gut = gut and zahl(d['port_ms']) and all(NAME.fullmatch(n) and zahl(w['percent']) and zahl(w['spread']) for n, w in d['ways'].items())
        return d if gut and (not d['chosen'] or zahl(d['together']['ms'])) else {}
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return {}


def namen(d):
    """Wert fuer WINMAC_FSR4_WAYS, '' = der Weg des Ports"""
    return ','.join(d.get('chosen') or ())


def satz(d):
    """Eine Zeile fuer das Protokoll einer Sitzung, '' ohne Messung. Aus ihr lesen wir, was auf den Chips schneller ist, die wir nicht haben."""
    if not d:
        return ''
    einzeln = ', '.join('%s %+.1f %% (spread %.1f)%s' % (n, w['percent'], w['spread'], ' other picture' if w.get('same_pictures') is False else '') for n, w in sorted(d['ways'].items()))
    return 'port %.2f ms a picture; %s; in use: %s%s' % (
        d['port_ms'], einzeln or 'nothing to try with this runtime', ', '.join(d['chosen'])+', together %.2f ms' % d['together']['ms'] if d['chosen'] else 'the port\'s own way', '; measured in Low Power Mode' if d.get('low_power') is True else '')
