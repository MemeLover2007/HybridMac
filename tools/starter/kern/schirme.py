# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Welche Bildschirme der Mac hatte und wo das Fenster des Spiels lag, aus den Zeilen mit [winmac-screen] (tools/metal/bridge/screens.h). "Das Vollbild fuellt meinen zweiten
Bildschirm nicht" liess sich aus keinem Log beantworten (Issue 29). Jede Aenderung steht mit ihrer Uhrzeit im Protokoll, hier nur, was am laengsten galt."""
import datetime as dt
import re

ZEILE = re.compile(rb'\[winmac-screen\] (\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)Z (?:(\d+) screens?: |window )(.*?)(?: \(no more of these lines\))?\s*$')


class Schirme:
    def __init__(self):
        self.gesagt = [], []       # (wann in ms, Satz) der Bildschirme und des Fensters

    def zeile(self, z):
        m = ZEILE.search(z)
        if m:
            wann = dt.datetime.fromisoformat(m[1].decode()+'+00:00').timestamp()*1e3
            self.gesagt[m[2] is None].append((wann, m[3].decode('utf-8', 'replace')))

    def ergebnis(self, ende=None):
        """`ende`: wann das Protokoll aufhoert, in ms. Am Schluss geht jemand noch zu einem anderen Programm oder das Fenster schliesst: Darum zaehlt die Dauer und nicht das Letzte."""
        def am_laengsten(liste):
            dauer = {}
            for (ab, satz), bis in zip(liste, [x[0] for x in liste[1:]]+[max(ende or 0, liste[-1][0])]):
                dauer[satz] = dauer.get(satz, 0)+bis-ab
            return max(dauer, key=dauer.get)
        schirme, fenster = self.gesagt
        return dict(screens=am_laengsten(schirme), window=am_laengsten(fenster) if fenster else '', changes=len(schirme)+max(len(fenster), 1)-2) if schirme else {}


def saetze(x):
    """[(Titel, Satz)] fuer Menschen, leer bei einem Log von frueher"""
    wechsel = x.get('changes') if x else 0
    return [('Screens', x['screens'])]+[('Window', x['window']+(' (%d change%s)' % (wechsel, 's'*(wechsel != 1)) if wechsel else ''))]*bool(x['window']) if x else []
