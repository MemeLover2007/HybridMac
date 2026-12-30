# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Wurde der Speicher des Spiels waehrend der Sitzung immer mehr, und wessen Teil davon am meisten? In sechs langen Protokollen bis zum 28.12.2026 (54 bis 136 Minuten) waren es 23 bis
37 MB je Minute ohne Ende, auf einem Mac mit 16 GB also irgendwann mehr, als er hat, und kein Protokoll sagte, bei wem. Aus den Zeilen der Bruecke: alle 5 s, was macOS dem Spiel anrechnet
und was in den Vorraeten der Karte liegt (metal-bridge.sh, say_memory), einmal je Minute, wem der Rest gehoert (tools/metal/bridge/memory-posts.h)."""
import collections
import re
import statistics

ANFANG = b'winmac_metal: '
POSTEN = b'winmac_metal: memory posts, minute '
ZIELE = b'metal targets: '                      # je Minute: die Bilder, in die das Spiel zeichnet (crates/winmac-gpu/src/metal/targets.rs)
AUFGABE = re.compile(rb'task: footprint (\d+) MiB .*?graphics (\d+) ')
VORRAETE = re.compile(rb'by kind: wraps [\d.]+ GiB, buffers ([\d.]+) GiB, textures ([\d.]+) GiB, tex heaps \d+ \(([\d.]+) GiB, [\d.]+ used\), rt heaps \d+ \(([\d.]+) GiB, [\d.]+ used\), '
                      rb'buf heaps \d+ \(([\d.]+) GiB, [\d.]+ used\), as heaps \d+ \(([\d.]+) GiB')
TEIL = re.compile(rb'[:,] ([a-z ]+) (-?\d+)(?= \(|[,;])')
GELADEN = 4             # Minuten nach dem Start: Bis dahin laedt die Welt, und die Vorraete fuellen sich
MINDESTENS = 10         # Minuten dazwischen. Kuerzer sagt es nichts
NENNEN = 300            # MB. Weniger schwankt auch so
NAMEN = {'title': 'the game itself', 'low': 'the game\'s program', 'our heap': 'HybridMac\'s own data', 'native heap': 'macOS and Metal within the game', 'translator': 'the translation to Apple\'s '
         'processor', 'stacks': 'stacks', 'high': 'Wine', 'other': 'other', 'rest': 'not known', 'outside': 'all but the graphics', 'textures': 'textures', 'targets': 'pictures the game draws into',
         'buffers': 'buffers on the graphics chip', 'rays': 'ray tracing', 'graphics': 'other graphics'}


class Speicher:
    def __init__(self):
        self.je = collections.defaultdict(lambda: collections.defaultdict(list))        # Minute -> Teil -> MB
        self.vorrat = None

    def zeile(self, z, minute):
        """`minute`: seit der ersten Zeile mit Uhrzeit, None = noch keine"""
        m = VORRAETE.search(z)
        if m:
            puffer, einzeln, texturen, ziele, pufferheime, strahlen = (1024*float(x) for x in m.groups())
            self.vorrat = dict(textures=einzeln+texturen, targets=ziele, buffers=puffer+pufferheime, rays=strahlen)
            return
        if minute is None:
            return
        m = AUFGABE.search(z)
        if m:
            alles, karte = map(float, m.groups())
            teile = dict(self.vorrat or {}, footprint=alles, outside=alles-karte)
            teile['graphics'] = karte-sum((self.vorrat or {}).values())
        elif z.startswith(POSTEN):
            teile = {n.strip().decode(): float(x) for n, x in TEIL.findall(z)}
            for n in ('footprint', 'graphics', 'of these pressed', 'pressed'):
                teile.pop(n, None)
        else:
            return
        for n, x in teile.items():
            self.je[minute][n].append(x)

    def ergebnis(self):
        """{} = zu kurz, sonst minutes, from_MB, to_MB und parts: was mehr oder weniger wurde, das meiste zuerst"""
        def bei(minuten, n):
            x = [y for m in minuten for y in self.je[m].get(n, ())]
            return statistics.median(x) if x else None
        minuten = sorted(m for m in self.je if m >= GELADEN and self.je[m].get('footprint'))
        if not minuten or minuten[-1]-minuten[0] < MINDESTENS:
            return {}
        vorn, hinten = [m for m in minuten if m <= minuten[0]+2], [m for m in minuten if m >= minuten[-1]-2]
        teile = {n: (bei(vorn, n), bei(hinten, n)) for n in {n for m in vorn for n in self.je[m]}}
        von, bis = teile.pop('footprint')
        if any(n in teile and None not in teile[n] for n in ('title', 'our heap')):
            teile.pop('outside', None)      # genauer steht es in den anderen
        teile = [dict(what=n, from_MB=round(a), to_MB=round(b)) for n, (a, b) in teile.items() if None not in (a, b)]
        return dict(minutes=minuten[-1]-minuten[0], from_MB=round(von), to_MB=round(bis), parts=sorted(teile, key=lambda t: (t['from_MB']-t['to_MB'], t['what'])))


def text(w):
    """Ein Satz fuer Menschen. '' = es wurde nicht mehr, oder die Sitzung war zu kurz"""
    mehr = w['to_MB']-w['from_MB'] if w else 0
    if mehr < NENNEN:
        return ''
    gross = [t for t in w['parts'] if t['to_MB']-t['from_MB'] >= max(100, mehr/10)][:3]
    return 'grew from %.1f to %.1f GB in %d minutes (%.0f MB a minute)%s' % (w['from_MB']/1024, w['to_MB']/1024, w['minutes'], mehr/w['minutes'], ', the most by '*bool(gross)+', '.join(
        '%s: +%d MB' % (NAMEN.get(t['what'], t['what']), t['to_MB']-t['from_MB']) for t in gross))
