# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Was jemand waehrend des Spiels in unserem Menue umgestellt hat, aus den Zeilen von crates/winmac-hle/src/settings/menu.rs. Zusammenfassung und Meldung nannten nur, womit das Spiel
anfing. In zwei Logs (Issue 29 und 40) blieb die Karte 4 und 18 Sekunden nach dem Umstellen der Zwischenbilder stehen, und das stand nur in einer von zehntausend Zeilen."""
import itertools
import re

ANFANG = b'settings       menu: '
ZEILE = re.compile(re.escape(ANFANG)+rb'(\w+) (.+?) -> (.+?), at once; ')
ICH = b'first person   '        # F7 oder der Griff am Controller, am Menue vorbei (first_person.rs, toggle). Beim Start steht noch etwas dahinter
TASTE = re.compile(re.escape(ICH)+rb'(on|off)\s*$')
GLEICH = 30.        # s: was so bald danach geschieht, kann daran liegen
MENGE = 4


class Menue:
    def __init__(self):
        self.wechsel = []

    def zeile(self, z, s=None):
        """`s`: wie viele Sekunden die Sitzung da schon lief"""
        m = ZEILE.search(z)
        if m:
            was, vorher, jetzt = (x.decode('utf-8', 'replace').replace("default (launcher's)", 'default') for x in m.groups())
            self.wechsel.append(dict(s=s, option=was.replace('_', ' '), old=vorher, new=jetzt))
        m = TASTE.match(z)
        if m:
            self.wechsel.append(dict(s=s, option='first person', old='off' if m[1] == b'on' else 'on', new=m[1].decode(), key=True))

    def eben(self, s):
        """Der letzte Wechsel, wenn er gerade erst war, sonst ''. `s` wie oben"""
        w = self.wechsel[-1] if self.wechsel else None
        if not w or None in (s, w['s']) or not 0 <= s-w['s'] <= GLEICH:
            return ''
        her = s-w['s']
        return '%s after %s %s -> %s%s' % ('%.0f s' % her if her >= 1 else 'less than 1 s', w['option'], w['old'], w['new'], ' in the menu'*(not w.get('key')))


def text(wechsel):
    """Fuer Menschen, das Letzte zuletzt. Wer in einer Minute mehrere Werte durchgeht, bekommt eine Kette"""
    minute = lambda w: None if w['s'] is None else int(w['s'])//60+1
    z = []
    for (option, m), w in itertools.groupby(wechsel or (), lambda w: (w['option'], minute(w))):
        w = list(w)
        z.append('%s %s%s' % (option, ' -> '.join([w[0]['old'], *(x['new'] for x in w)]), '' if m is None else ' in minute %d' % m))
    return '%s%s' % ('%d more, then ' % (len(z)-MENGE) if len(z) > MENGE else '', ', '.join(z[-MENGE:]))
