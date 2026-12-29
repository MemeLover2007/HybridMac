# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Was die Bruecke ueber Auftraege schrieb, die die Grafikkarte verloren hat, in hoechstens zwoelf Zeilen und einer mehr je Seitenfehler. Sie stehen in der Zusammenfassung und in der Meldung bei uns selbst: Kam eine
ohne ihre Datei, wussten wir bisher nur, dass etwas hing. Gelesen werden die Zeilen mit [winmac-hang] und [winmac-m4-slow-cb] (tools/macos/metal-bridge.sh, order-programs.h)."""
import re

ENDE = re.compile(rb'\[winmac-hang\] order of submission (\d+) \((\w+) queue, kind .\) ended with error (\d+)(?:, inner (\d+)(?:, ([^:]+))?)?: (.*)')
SATZ = re.compile(rb'\[winmac-hang\] order of submission (\d+) \((\w+) queue\)( in words)?: (.*)')
KOPF = re.compile(rb'\[winmac-m4-slow-cb\] serial=\d+ status=ERR\(.*? encs\(render=(\d+),comp=(\d+)\).*? pipes\(cs=(\d+),cs_ovf=\d+,rs=(\d+),.* submission=(\d+) queue=(\w+)')
DAUER = re.compile(rb'and (?:ended|was reported) ([\d.]+) ms later')
# Womit ein Satz ueber die Zeitmarken anfaengt (m4_marken). Die anderen Saetze der Bruecke nennen Mengen, die ohne die Datei niemandem etwas sagen
MARKEN = (b'every pass had ended', b'the last pass that surely ended', b'none of its ', b'no pass is known to have ended', b'it has no pass with', b'it got no time marks',
          b'Metal does not give out its time marks', b'of its few time marks', b'it is too small for a time mark')       # die letzten beiden: few-marks.h
KAM_BIS = re.compile(rb'of the \d+ checkpoints? ahead of its rays the GPU had reached ')       # ray-last.h, schon beim ersten
SEITENFEHLER = re.compile(rb'\[winmac-hang\] order of submission (\d+): its (page fault was at the address .*)')       # fault-address.h, eine bis drei Sekunden danach
SAGT_WO = 'every pass had ended', 'the last pass that surely ended', 'of its few time marks'
PROGRAMM = re.compile(r', (?:(?:ahead of )?program |the first |the last (?:of the first \d+ )?)(?:pipe:0x)?[0-9a-f]+')
NIE_GELAUFEN = 4        # error-reason.h: macOS hat ihn nicht mehr rechnen lassen, weil davor einer hing. Von ihm gibt es nichts zu sagen
MENGE, ZEICHEN = 3, 330
STRAHLEN = re.compile(rb'\b[1-9]\d* traces? rays\b')


class Verloren:
    def __init__(self):
        self.auftraege = []
        self.strahlen, self.kopf = dict(lost_with_rays=0, lost_without_rays=0), None        # von allen verlorenen, nicht nur denen, die einzeln dastehen

    def zeile(self, z, minute=None, eben=''):
        """`minute`: wie lange die Sitzung da schon lief, `eben`: was kurz davor im Menue umgestellt wurde (menue.py)"""
        m = ENDE.search(z)
        if m:
            if int(m[4] or 0) != NIE_GELAUFEN:
                lange = DAUER.search(m[6])
                self.auftraege.append(dict(submission=int(m[1]), queue=m[2].decode(), reason=(m[5] or b'error '+m[3]).decode('ascii', 'replace'), ms=float(lange[1]) if lange else None,
                                           minute=minute, after=eben, words='', marks=''))
            return
        m = KOPF.search(z)
        if m and b' err_dump=#0(' in z:     # Der hintere Teil einer Abgabe, der nie lief (NIE_GELAUFEN). Er hat dieselbe Nummer wie der, der hing
            return
        if m:       # Die Zeile vor den Worten. Eine Bruecke von frueher hat nur sie
            self.kopf = m[5], m[6]
            zeichnen, rechnen, cs, rs = (int(x) for x in m.groups()[:4])
            self.dazu(m[5], m[6], 'words', '%d drawing passes, %d computing passes; %d drawing programs, %d computing programs' % (zeichnen, rechnen, rs, cs))
            return
        m = SEITENFEHLER.search(z)
        if m:       # Welche Schlange es war, steht nicht dabei
            for a in [a for a in self.auftraege if (a['submission'], a['reason']) == (int(m[1]), 'page fault')][-1:]:
                a.setdefault('addresses', []).append(m[2].decode('utf-8', 'replace').strip())
            return
        m = SATZ.search(z)
        if m and m[3] and self.kopf == (m[1], m[2]):        # Auch wer nur langsam war, bekommt so einen Satz, aber keinen Kopf mit einem Fehler
            self.kopf = None
            self.strahlen['lost_with_rays' if STRAHLEN.search(m[4]) else 'lost_without_rays'] += 1
        bis = m and KAM_BIS.match(m[4])
        if m and (m[3] or bis or m[4].startswith(MARKEN)):
            self.dazu(m[1], m[2], 'words' if m[3] else 'rays' if bis else 'marks', PROGRAMM.sub('', m[4].decode('utf-8', 'replace').strip()))

    def dazu(self, nummer, schlange, was, satz):
        """Zum letzten Auftrag mit dieser Nummer: Eine Abgabe kann aus mehreren bestehen, und die Saetze stehen hinter der Zeile mit dem Fehler"""
        wer = int(nummer), schlange.decode()
        a = next((a for a in reversed(self.auftraege) if (a['submission'], a['queue']) == wer), None)
        if a:
            a[was] = satz

    def ergebnis(self):
        """Der erste ist der wichtigste, aber von ihm weiss meist niemand, wo die Karte stand: Die Zeitmarken kommen erst nach ihm. Darum danach die, bei denen sie es sagen oder
        bei denen macOS die Adresse eines Seitenfehlers nannte, und dann die gleich nach einem Wechsel im Menue. Wer nur mit unterging, weil ein anderer hing, kommt hinter alle anderen."""
        a = self.auftraege
        wahl = sorted(range(1, len(a)), key=lambda i: (not a[i]['marks'].startswith(SAGT_WO) and 'addresses' not in a[i], a[i]['reason'] == 'innocent victim', not a[i]['after'], i))[:MENGE-1]
        return [a[i] for i in sorted([0, *wahl])] if a else []


def kurz(satz):
    return satz if len(satz) <= ZEICHEN else satz[:ZEICHEN-2].rsplit(' ', 1)[0]+' …'


def zeilen(auftraege):
    """Fuer Menschen: je Auftrag, wann und warum, was darin war, und was die Zeitmarken sagen."""
    z = []
    for i, a in enumerate(auftraege or ()):
        z.append(('Lost %d' % (i+1)).ljust(11)+', '.join([
            '%ssubmission %d (%s queue)' % ('in minute %d: ' % (a['minute']+1) if a['minute'] is not None else '', a['submission'], a['queue']), a['reason'],
            *['%s ms on the graphics chip' % ('%.0f' % a['ms'] if a['ms'] >= 1 else 'under 1') for _ in [0] if a['ms'] is not None], *[a['after']]*bool(a.get('after'))]))
        marken = a['marks'] or ('none yet, they come on with the first loss' if not i else '')
        z += [' '*11+kurz(x) for x in (a['words'], a.get('rays') or '', *a.get('addresses', ()), 'time marks: '+marken if marken else '') if x]
    return z
