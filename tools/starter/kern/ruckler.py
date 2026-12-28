# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Was ein Ruckler ist: ein Bild, das mindestens doppelt so lang dauert wie das gewoehnliche, und nie eines unter 50 ms. Bis 2026-12-28-6 war es jedes ab 50 ms. Bei 20 Bildern je
Sekunde ist das jedes zweite, und ein Mac, der nur langsam ist, hatte so 65.000 Ruckler.
Gewoehnlich ist die Mitte der letzten Minute in der Welt, nicht die der ganzen Sitzung: Wird ein Mac nach einer Stunde langsam, zaehlte sonst entweder am Ende jedes Bild, oder die
Ruckler vom Anfang waeren weg. Fuer die Bilder der ersten Minute gilt deren eigene Mitte. Menues zaehlen fuer die Mitte nicht, dort schafft fast jeder Mac die 30.
Auch tools/logs/analyze.py rechnet hiermit, darum braucht diese Datei nichts von den anderen."""
import collections
import statistics
from bisect import bisect_left, bisect_right, insort

AB_MS, MAL, MINUTE_MS = 50, 2, 60000
HALT_MS = 1000          # laenger zaehlt ein einzelnes Bild fuer die Minute nicht: War das Fenster verdeckt, waere es sonst allein darin, und das naechste gewoehnlich
BILDER = 300            # mit weniger aus der Welt gibt es kein gewoehnliches, dann bleibt es bei AB_MS
REGEL = 'A stutter takes at least twice as long as the usual frame of the minute before it, and never less than %d ms.' % AB_MS


class Grenze:
    """Ab wie vielen ms ein Bild ein Ruckler ist. `welt`: (Nummer, ms) von jedem Bild der Welt, der Reihe nach"""

    def __init__(self, welt):
        welt = list(welt)
        self.nummern, self.ms = [n for n, _ in welt], []
        if len(welt) < BILDER:
            return
        minute, sortiert, dauer, fest = collections.deque(), [], 0., None
        for i, (_, ms) in enumerate(welt):
            if fest is None and dauer >= MINUTE_MS:
                fest = i        # so viele Bilder hat die erste Minute
                self.ms = [self.aus(sortiert)]*fest
            if fest is not None:
                self.ms.append(self.aus(sortiert))
            minute.append(ms)
            insort(sortiert, ms)
            dauer += min(ms, HALT_MS)
            while dauer-min(minute[0], HALT_MS) >= MINUTE_MS:
                alt = minute.popleft()
                dauer -= min(alt, HALT_MS)
                del sortiert[bisect_left(sortiert, alt)]
        if fest is None:
            self.ms = [self.aus(sortiert)]*len(welt)

    @staticmethod
    def aus(sortiert):
        return max(AB_MS, MAL*sortiert[(len(sortiert)-1)//2])

    def __call__(self, bild):
        """Ein Bild ohne eigene Zeit in der Welt (Menue, Ladebild) misst sich am letzten davor"""
        return self.ms[max(bisect_right(self.nummern, bild)-1, 0)] if self.ms else AB_MS

    def angaben(self):
        """Welche Grenze galt: in der Mitte, die kleinste und die groesste"""
        return dict(over_ms=round(statistics.median(self.ms or [AB_MS]), 1), over_ms_from=round(min(self.ms, default=AB_MS), 1), over_ms_to=round(max(self.ms, default=AB_MS), 1))


def zaehlen(welt, lang, zaehlt=lambda bild: True):
    """`lang`: (Bild, ms, Ursache) von jedem ab AB_MS, `zaehlt`: welche davon gelten. Rueckgabe: (Angaben fuers Log, die Ruckler mit ihrer Grenze).
    Jedes Bild hat genau eine Ursache. Waren Karte und Prozessor beide langsam, zaehlt es trotzdem nur einmal, und die Ursachen ergeben zusammen immer die Zahl der Ruckler.
    `long`: alle ab AB_MS, so wie Logs bis 2026-12-28-6 die Ruckler zaehlten. Nur diese Zahl ist bei zwei Sitzungen mit demselben Mass gemessen."""
    ab, lang = Grenze(welt), [x for x in lang if x[1] >= AB_MS and zaehlt(x[0])]
    ruckler = [(*x, round(ab(x[0]), 1)) for x in lang if x[1] >= ab(x[0])]
    je = lambda liste: dict(collections.Counter(x[2] for x in liste).most_common())
    return dict(ab.angaben(), count=len(ruckler), by_cause=je(ruckler), long=dict(over_ms=AB_MS, count=len(lang), by_cause=je(lang))), ruckler


def grenze_text(st):
    """'67 ms' oder '93 to 182 ms'. Logs bis 2026-12-28-6 haben nur eine Zahl, 50"""
    von, bis = (round(st.get(n, st['over_ms'])) for n in ('over_ms_from', 'over_ms_to'))
    return '%d ms' % round(st['over_ms']) if bis-von < 3 else '%d to %d ms' % (von, bis)


def ursachen_text(x):
    return ' (%s)' % ', '.join('%s %d' % y for y in x['by_cause'].items()) if x['count'] else ''


def zeilen(st):
    """Fuer Menschen, in summary.txt"""
    z = ['Stutters over %s: %d%s' % (grenze_text(st), st['count'], ursachen_text(st))]
    if st.get('long'):
        z += ['  '+REGEL, '  Frames of %d ms or more: %d%s' % (st['long']['over_ms'], st['long']['count'], ursachen_text(st['long']))]
    return z
