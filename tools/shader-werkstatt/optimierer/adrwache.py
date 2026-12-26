# SPDX-License-Identifier: GPL-3.0-or-later
"""adrwache.py: welche Stellen darf die Adressregel  schieb  (iradr) anfassen?
Die Regel ist nur fuer gueltige Adressen gleich. Rechnet ein Programm mit einer Nummer, die auch "nichts" (-1) sein kann, landet
der Zugriff mit und ohne Regel an verschiedenen falschen Stellen. Darum bleibt eine Stelle, wie sie ist, wenn das Programm
  schreibt    (ueber diese Adresse oder eine davon abgeleitete; alles, was nicht sicher nur liest, zaehlt als Schreiben), oder
  prueft      (die Adresse haengt an einer Zahl, die es irgendwo mit einer negativen Zahl oder auf ihr Vorzeichen vergleicht. Liest es dieselbe
              Zahl noch einmal, oder dasselbe Feld eines anderen Elements aus demselben Puffer, zaehlt auch die. Legt es sie im Speicher des
              Fadens oder der Gruppe ab, zaehlt alles, was es dort holt. Fragt es erst, was es von dort oder von einem anderen Faden geholt
              hat, zaehlt auch die Zahl, die dorthin ging).
Nicht fraglich ist, was keinen Unterschied machen kann:
  im Gruppenspeicher  Wer dort danebengreift, bekommt nach der Vorschrift von D3D etwas Beliebiges, und wer danebenschreibt, macht alles darin
              ungueltig. Darauf kann sich kein Programm stuetzen. Bei Puffern kann es das: Daneben gelesen ist 0, daneben geschrieben ist nichts.
  nie negativ Die Zahl vor "+ K" liegt an jedem Zugriff fuer jede Eingabe zwischen 0 und 2^31. Dort rechnet die Regel immer gleich.
  geschuetzt  Gelesen wird nur, wo das Programm selbst schon ausgeschlossen hat, dass seine Zahl "nichts" ist: hinter einem Sprung, ueber eine
              Auswahl oder auf jedem Weg, der hierher fuehrt. Ist sie aus anderen gerechnet, gilt das auch fuer die. Schreibstellen bleiben auch dann.
Fuer beides zaehlt nur ein Weg, auf dem jemand ankommen kann. So wird eine Schleife ueber die Bits einer Maske frei: Unsere Uebersetzung setzt -1 ein,
falls die Maske leer ist, aber dann ist die Schleife schon zu Ende.
Im Zweifel fraglich. Fraglich ist kein Fehler im Programm. Ein einzelnes Bit, das ein Programm oben in einer Zahl ablegt (x >> 31), ist keine Pruefung.

Entschieden wird je Umrechnung (der CAST vor der Zeigernummer), denn nur ihn schreibt die Regel um. Rechnet er fuer mehrere Zeiger
und einer davon ist fraglich, bleibt er fuer alle. Was davor steht, laesst die Regel stehen und rechnet daneben neu: Eine fragliche
Stelle, die dieselben Werte benutzt, bleibt Bit fuer Bit gleich."""
import collections
import re

import bitstrom as bs
from irlocker import BIN, CALL, CAST, CMP, EXE, GEP, INE, LOAD, PHI, SEL, SHU, STORE
from irneed import Fluss

ZEIGER = (GEP, CAST, SEL, PHI)                       # daraus entsteht wieder ein Zeiger
WEITER = (BIN, CAST, SEL, PHI, EXE, INE, SHU, 58)    # daraus entsteht wieder eine Nummer, auch ueber Vektoren; 58 = freeze
FADEN = ('simd_', 'quad_')                           # Rufe, deren Zahl von einem anderen Faden kommen kann
WEITER_RUF = (*FADEN, 'min', 'max', 'clamp', 'extract_bits')
GLEICH = ('_broadcast', '_shuffle', '_min', '_max')  # davon die, die genau die Zahl eines Fadens bringen
KLEINSTE = re.compile(r'air\.(min|max)\.([us])\.i32|llvm\.([us])(min|max)\.i32')
GEDREHT = {34: 36, 35: 37, 36: 34, 37: 35, 38: 40, 39: 41, 40: 38, 41: 39}                 # a ? b  heisst  b ? a
FALSCH = {32: 33, 33: 32, 34: 37, 35: 36, 36: 35, 37: 34, 38: 41, 39: 40, 40: 39, 41: 38}   # stimmt a ? b nicht, stimmt das
ALLE = (-(1 << 31), (1 << 31)-1)                     # nichts bekannt
GEDULD = 400                                         # so viele Werte je Stelle, danach bleibt sie fraglich


def stellen(m):
    """(GEP, Umrechnung) jeder Stelle, die iradr.schieben umschreiben wuerde: ((x + K) >> s), geweitet, als Zeigernummer."""
    for e in m.ein:
        if e.code != GEP:
            continue
        for v in e.werte()[1:]:
            d = m.d(v)
            if d is None or d.code != CAST or d.teile[2][1] not in (1, 2):
                continue
            b = m.d(d.teile[0][1])
            if b is None or b.code != BIN or b.typ not in m.i32 or b.teile[2][1] != 8 or b.teile[1][1] not in m.konst:
                continue
            s, a = m.konst[b.teile[1][1]][1], m.d(b.teile[0][1])
            if not 1 <= s <= 4 or a is None or a.code != BIN or a.teile[2][1] != 0 or a.teile[1][1] not in m.konst:
                continue
            k = m.konst[a.teile[1][1]][1]
            if 0 < k < 1 << 28 and not k & ((1 << s)-1):
                yield e, v


def vergleich(m, c, stimmt=True):
    """(a, Art, b) eines ganzzahligen Vergleichs, von beiden Seiten gelesen; stimmt=False: was gilt, wenn er falsch ist"""
    e = m.d(c)
    if e is None or e.code != CMP or e.teile[2][1] < 32:
        return ()
    a, b, art = e.teile[0][1], e.teile[1][1], e.teile[2][1]
    art = art if stimmt else FALSCH[art]
    return (a, art, b), (b, GEDREHT.get(art, art), a)


def zahl(m, v):
    k = m.konst.get(v)
    return k[1] if k is not None and k[0] == 7 else None


def steht(a, art, b):
    """a ? b mit festen Zahlen gleicher Breite"""
    if art < 38:                                         # ohne Vorzeichen ist eine negative Zahl groesser als jede andere
        a, b = a & (1 << 64)-1, b & (1 << 64)-1
    return a == b if art == 32 else a != b if art == 33 else a > b if art in (34, 38) else a >= b if art in (35, 39) else a < b if art in (36, 40) else a <= b


def geprueft(m, frueher=None):
    """{Wert: {(Art, Zahl)}}: womit er verglichen wird, wo nach einer negativen Zahl oder dem Vorzeichen gefragt ist, und welche negativen Zahlen das
    Programm selbst fuer ihn einsetzt. Auch eine sehr grosse Zahl kann "nichts" heissen: 0x7fffffff mal 16 ist negativ. `frueher` kommt dazu."""
    g = collections.defaultdict(set, {v: set(x) for v, x in (frueher or {}).items()})
    abgelegt = {(raum(m, e.teile[0][1]), zahl(m, e.teile[1][1])) for e in m.ein if e.code == STORE and (zahl(m, e.teile[1][1]) or 0) < 0}
    for e in m.ein:
        for x, art, y in vergleich(m, e.wert) if e.code == CMP else ():
            k = zahl(m, y)
            if k is not None and (k < 0 or k == 0 and art in (39, 40) or k >= 0xffffff and art in (32, 33)):
                g[x].add((art, k))
        if e.code in (SEL, PHI) and e.typ in m.i32:      # Wer selbst eine negative Zahl einsetzt, meint damit "nichts" (Art 0)
            for t in e.teile[:2] if e.code == SEL else e.teile[1:]:
                k = zahl(m, t[1]) if t[0] != 'x' else None
                if k is not None and k < 0:
                    g[e.wert].add((0, k))
        if e.code == LOAD and e.typ in m.i32 and abgelegt:      # oder es legt sie in den Speicher des Fadens oder der Gruppe und holt sie von dort
            r = raum(m, e.teile[0][1])
            for k in [k for wo, k in abgelegt if wo == r and r in (0, 3)]:
                g[e.wert].add((0, k))
    return g


def huelle(anfang, weiter):
    """alles, was von `anfang` aus erreicht wird"""
    da, offen = set(), list(anfang)
    while offen:
        v = offen.pop()
        if v not in da:
            da.add(v)
            offen.extend(weiter(v))
    return da


def schritt(m, v):
    """(Rechnung, Zahl, Bits), wenn v aus genau einem anderen Wert durch  + Zahl, * Zahl  oder  << Zahl  entsteht, sonst None"""
    d = m.d(v)
    if d is not None and d.code == BIN and d.teile[2][1] in (0, 2, 7) and zahl(m, d.teile[1][1]) is not None:
        return d.teile[2][1], zahl(m, d.teile[1][1]), m.typen[d.typ][1][0]
    return None


def basis(m, v):
    """(Zahl, Schritte): v entsteht aus der Zahl nur durch solche Schritte und durch Weiten mit Vorzeichen"""
    schritte = []
    while True:
        x, d = schritt(m, v), m.d(v)
        if x:
            schritte.append(x)
        elif d is None or d.code != CAST or d.teile[2][1] != 2:
            return v, schritte[::-1]
        v = d.teile[0][1]


def marke(schritte, k):
    """Welche kleine negative Zahl wird nach diesen Schritten zu k? None = keine oder mehr als eine"""
    aus = []
    for j in range(-1, -9, -1):
        x = j
        for o, n, bits in schritte:
            x = (x+n if o == 0 else x*n if o == 2 else x << (n & bits-1)) & (1 << bits)-1
            x -= x >> (bits-1) << bits
        aus += [j]*(x == k)
    return aus[0] if len(aus) == 1 else None


class Zahlen:
    """Die geprueften Zahlen eines Programms und alles, was dieselbe Art von Zahl ist, in Gruppen: woraus ein Wert nur durch  + Zahl, * Zahl, Weiten,
    Auswahl oder phi entstanden ist, was gleich gerechnet oder noch einmal von derselben Adresse gelesen ist, und Lesungen desselben Felds: gleicher
    Puffer, gleicher Weg zur Nummer bis auf das Element. Je Gruppe die Marken: welche kleinen negativen Zahlen dort "nichts" heissen, "V" = jede
    negative, None = nicht zu sagen. `eigen` = ablage(m)"""

    def __init__(z, m, g, eigen):
        z.m, z.zu, z.von, z.marken = m, {}, {}, collections.defaultdict(set)
        nr, erste = {v: ('k', k, m.wt[v][1]) for v, k in m.konst.items()}, {}
        for e in m.ein:                                  # gleiche Nummer = gleich gerechnet
            if e.wert is not None:
                nr[e.wert] = e.wert if e.code in (CALL, PHI) else erste.setdefault((e.code, e.typ, *(t if t[0] == 'x' else nr.get(t[1], t[1]) for t in e.teile)), e.wert)
        z.nr, marken, da = nr, collections.defaultdict(set), set()
        offen = [(v, v, k if art in (0, 32, 33) else 'V', art) for v, fragen in g.items() for art, k in fragen]
        while offen:                                     # (Wert, wozu er gehoert, wonach gefragt ist, Art)
            v, wer, k, art = x = offen.pop()
            if v in m.konst or x in da:
                continue
            da.add(x)
            _, schritte = basis(m, v)
            k = k if k in ('V', None) else marke(schritte, k)
            marken[wer].add(k)
            while True:
                for n in z.namen(v):
                    z.zu[z.gruppe(n)] = z.gruppe(z.namen(wer)[0])
                z.von[v], d = None, m.d(v)
                if d is None or d.code != CAST and not schritt(m, v):
                    break
                v = d.teile[0][1]
            if art and d is not None:                    # Was hier gefragt ist, ist auch dort gefragt, woher die Zahl kommt
                her = ()
                if d.code in (SEL, PHI):
                    her = [t[1] for t in (d.teile[:2] if d.code == SEL else d.teile[1:]) if t[0] != 'x']
                elif d.code == CALL and any(s in (m.ruf(d) or '') for s in FADEN):
                    her = [a for a in m.args(d) if m.wt[a][1] == d.typ]
                offen += [(a, wer, k, art) for a in (*her, *(a for legt, holt in eigen if v in holt for a in legt if raum(m, a) is None))]
        for v, x in marken.items():
            z.marken[z.gruppe(z.namen(v)[0])] |= x
        z.von = {v: z.gruppe(n) for v in (*z.von, *(e.wert for e in m.ein if e.wert is not None)) if v not in m.konst for n in z.namen(v) if n in z.zu}

    def gruppe(z, n):
        z.zu.setdefault(n, n)
        while z.zu[n] != n:
            n = z.zu[n]
        return n

    def namen(z, v):
        """Woran eine Zahl wiederzuerkennen ist: an ihrer Rechnung und an ihrem Feld"""
        f = z.feld(v)
        return [('n', z.nr.get(v, v))]+([('f', f)] if f else [])

    def feld(z, v):
        """Von wo ist v gelesen? (Puffer, Schrittweite, Platz im Element), ohne Schrittweite (Puffer, Rechenweg zur Nummer). None = nicht zu sagen"""
        m, e = z.m, z.m.d(v)
        if e is None or e.code != LOAD:
            return None
        q = m.d(e.teile[0][1])
        while q is not None and q.code == CAST:
            q = m.d(q.teile[0][1])
        w = q.werte() if q is not None and q.code == GEP else ()
        if len(w) != 2:
            return None
        n, puffer, teiler, mal, plus = w[1], w[0], 0, 1, 0
        while m.d(puffer) is not None and m.d(puffer).code == CAST:
            puffer = m.d(puffer).teile[0][1]
        while True:
            d, x = m.d(n), schritt(m, n)
            if x and x[0] == 0:
                plus += mal*x[1]
            elif x:
                mal *= x[1] if x[0] == 2 else 1 << (x[1] & 31)
            elif d is not None and d.code == BIN and d.teile[2][1] == 8 and d.teile[1][1] in m.konst and not teiler and (mal, plus) == (1, 0):
                teiler = m.konst[d.teile[1][1]][1]
            elif d is None or d.code != CAST:
                break
            n = d.teile[0][1]
        art = (teiler, mal, plus % mal) if mal > 1 else z.weg(w[1])
        return art and (z.nr.get(puffer, puffer), art)

    def weg(z, v, tiefe=0):
        m, d = z.m, z.m.d(v)
        if v in m.konst or d is None or tiefe > 12:
            return m.konst.get(v)
        if d.code == CAST:
            return z.weg(d.teile[0][1], tiefe+1)
        return (d.teile[2][1], z.weg(d.teile[0][1], tiefe+1), m.konst[d.teile[1][1]]) if d.code == BIN and d.teile[1][1] in m.konst else None


class Wache:
    """Was an einem Zugriff sicher gilt: `lage` = Menge von (Bedingung, 0 oder 1), siehe irneed.Fluss"""

    def __init__(w, m, zahlen, haengt, nutzer, eigen):
        w.m, w.z, w.haengt, w.nutzer, w.eigen, w.f, w.sicher = m, zahlen, haengt, nutzer, eigen, Fluss(m), {}

    def lagen(w, e):
        """Die Lage an jedem Zugriff ueber den Zeiger e. Laeuft er durch ein phi, kann der Zugriff eine Runde spaeter sein: Dann zaehlt nur, was schon
        gilt, wo der Zeiger entsteht."""
        da = huelle([e.wert], lambda v: (u.wert for u in w.nutzer[v] if u.code in ZEIGER))
        wo = {w.f.blk[id(e)]} if any(w.m.d(v).code == PHI for v in da) else {w.f.blk[id(u)] for v in da for u in w.nutzer[v] if u.code not in ZEIGER}
        return [w.f.wache[b] for b in wo if b in w.f.pos]

    def folge(w, c, wahr):
        return w.f.folge(c, wahr) if c in w.f.ort else frozenset()

    def wege(w, e):
        """[(Wert, Lage)] je Weg in ein phi"""
        t, b = e.teile, w.f.blk[id(e)]
        return [(t[i][1], w.f.kante(t[i+1][1], b)) for i in range(1, len(t)-1, 2) if t[i][0] == 's' and t[i+1][1] in w.f.pos]

    # ---- "geschuetzt"
    def ausgeschlossen(w, b, lage):
        """Welche Marken kann die Zahl b hier nicht haben?"""
        aus = set()
        for c, wahr in lage:
            for x, art, y in vergleich(w.m, c, wahr):
                n, schritte = basis(w.m, x)
                if n != b:
                    continue
                k = zahl(w.m, y)
                if art == 36 and not schritte:           # kleiner als irgendetwas, ohne Vorzeichen: also nicht die groesste Zahl
                    aus.add(-1)
                if k is None:
                    continue
                if art == 33:
                    aus.add(marke(schritte, k))
                elif not schritte and (k >= 0 and art in (32, 36, 37, 38, 39) or k == -1 and art == 38):
                    aus.add('V')
        return aus

    def saetze(w, lage):
        """Die Bedingungen als {(Wert, Art, Zahl oder ('v', Wert))}"""
        return {(a, art, zahl(w.m, b) if b in w.m.konst else ('v', b)) for c, wahr in lage for a, art, b in vergleich(w.m, c, wahr)}

    def verschieden(w, v, saetze):
        """a ^ b  und  a - b  sind nicht 0, wo a sicher nicht b ist. So nimmt eine Schleife ein Bit nach dem anderen aus ihrer Maske."""
        e = w.m.d(v)
        return e is not None and e.code == BIN and e.teile[2][1] in (1, 12) and (e.teile[0][1], 33, ('v', e.teile[1][1])) in saetze

    def nie(w, a, art, k):
        """Steht der Wert a nie so zur Zahl k? Aus einem phi, wenn es auf jedem Weg hierher ausgeschlossen ist. Vom ersten Faden, wenn es dort ausgeschlossen
        ist, wo er gefragt wird, denn er steht selbst da. Die Maske aller Faeden, die gerade rechnen, ist nie 0: Wer sie holt, steht selbst darin. Beim
        Malen gilt das hier nicht, denn ob die Helfer dort mitzaehlen, ist nicht zu sehen."""
        if (a, art, k) not in w.sicher:
            w.sicher[a, art, k], e = False, w.m.d(a)     # im Kreis: nicht zu sagen
            ruf, null, wege = w.m.ruf(e) or '' if e is not None and e.code == CALL else '', (art, k) == (32, 0), ()
            if e is not None and e.code == PHI and isinstance(k, int):
                wege = w.wege(e)
            elif '_broadcast_first.' in ruf and isinstance(k, int):
                wege = [(w.m.args(e)[0], w.f.wache[w.f.blk[id(e)]] or ())]
            elif null and '.simd_ballot.' in ruf and w.m.art == 'Compute':
                w.sicher[a, art, k] = bool(zahl(w.m, w.m.args(e)[0]))
            if wege:
                w.sicher[a, art, k] = all(v == a or (zahl(w.m, v) is not None and not steht(zahl(w.m, v), art, k)) or (v, FALSCH[art], k) in w.saetze(l)
                                          or null and w.verschieden(v, w.saetze(l)) or w.nie(v, art, k) for v, l in wege)
        return w.sicher[a, art, k]

    def unmoeglich(w, lage):
        """Widersprechen sich die Bedingungen? Dann kommt hier nie jemand an."""
        da = w.saetze(lage)
        return any((c, not wahr) in lage for c, wahr in lage) or any((a, FALSCH[art], b) in da or w.nie(a, art, b) for a, art, b in da)

    def geschuetzt(w, x, lage):
        """Steckt in x hier keine gepruefte Zahl, die noch "nichts" sein kann?"""
        w.geduld = GEDULD
        offen, da = [(x, lage, False)], set()                # (Wert, Lage, ist ausgeschlossen, dass er selbst "nichts" ist?)
        while offen:
            v, lage, selbst = q = offen.pop()
            if q in da or v in w.m.konst or v not in w.haengt:
                continue
            da.add(q)
            v, _ = basis(w.m, v)
            marken, e = w.z.marken[w.z.von[v]] if v in w.z.von else (), w.m.d(v)
            if marken and None not in marken:            # alle Marken sind negativ
                aus = w.ausgeschlossen(v, lage)
                if 'V' in aus or w.bereich(v, lage)[0] >= 0:
                    continue
                selbst = selbst or marken <= aus         # Ist er aus anderen gerechnet, kann eine von denen es noch sein: -1 mal 5 ist nicht -1
            geholt = any(v in holt for _, holt in w.eigen)
            if selbst and (e is None or e.code not in (SEL, PHI, BIN, CAST, CALL) and not geholt):
                continue
            if e is None or None in marken and not selbst or len(da) > GEDULD:
                return False
            t, wege = e.teile, ()
            if e.code == SEL:
                wege = [(t[0][1], lage | w.folge(t[2][1], 1)), (t[1][1], lage | w.folge(t[2][1], 0))]
            elif e.code == PHI:
                wege = w.wege(e)
            elif e.code == CALL and any(s in w.m.ruf(e) for s in FADEN):
                gleich = selbst and any(s in w.m.ruf(e) for s in GLEICH)
                offen += [(a, w.f.wache[w.f.blk[id(e)]], gleich) for a in w.m.args(e)]       # was beim anderen Faden gilt, weiss nur die Stelle, an der beide stehen
            elif geholt and (selbst or not marken):      # dort kann alles liegen, was jemand hineingelegt hat, siehe ablage
                offen += [(a, w.f.wache[w.f.blk[id(u)]], selbst and e.code == LOAD) for legt, holt in w.eigen if v in holt
                          for a in legt if a in w.haengt for u in legt[a] if w.f.blk[id(u)] in w.f.pos]
            elif marken and not selbst or e.code not in (BIN, CAST, CALL):
                return False
            else:
                offen += [(a, lage, selbst and e.code == CAST) for a in (w.m.args(e) if e.code == CALL else e.werte())]
            for a, l in wege:
                if not w.unmoeglich(l):
                    if not selbst and a in w.m.konst and (zahl(w.m, a) is None or zahl(w.m, a) < 0):
                        return False                     # hier setzt das Programm selbst "nichts" ein
                    offen.append((a, l, selbst))
        return True

    # ---- "nie negativ"
    def nie_negativ(w, x, lage):
        w.geduld = GEDULD
        return w.bereich(x, lage)[0] >= 0

    def bereich(w, v, lage, davor=()):
        """(kleinste, groesste) Zahl mit Vorzeichen, die v hier haben kann, gleich welche Eingaben kommen"""
        k = zahl(w.m, v)
        if k is not None:
            return (k, k) if ALLE[0] <= k <= ALLE[1] else ALLE
        w.geduld -= 1
        e, r = w.m.d(v), None
        if e is not None and v not in davor and w.geduld > 0:
            r = w.gerechnet(e, lage, (*davor, v))
        lo, hi = r if r and r[0] >= ALLE[0] and r[1] <= ALLE[1] else ALLE      # laeuft es ueber, ist nichts bekannt
        for c, wahr in lage:
            for x, art, y in vergleich(w.m, c, wahr):
                k = zahl(w.m, y)
                if x != v or k is None:
                    continue
                if art in (32, 39) or art == 38:
                    lo = max(lo, k+(art == 38))
                if art in (32, 41) or art == 40:
                    hi = min(hi, k-(art == 40))
                if art in (36, 37) and k >= 0:
                    lo, hi = max(lo, 0), min(hi, k-(art == 36))
        return (lo, hi) if lo <= hi else ALLE

    def gerechnet(w, e, lage, davor):
        m, t = w.m, e.teile
        von = lambda i, l=lage: w.bereich(t[i][1], l, davor)
        if e.code == BIN and e.typ in m.i32:
            o, (a, b), (c, d) = t[2][1], von(0), von(1)
            fest = c if c == d and 0 <= c < 32 else None
            if o == 0:
                return a+c, b+d
            if o == 1:
                return a-d, b-c
            if o == 2:
                x = (a*c, a*d, b*c, b*d)
                return min(x), max(x)
            if o == 7 and fest is not None:
                return a << fest, b << fest
            if o == 8 and fest:
                return (a >> fest, b >> fest) if a >= 0 else (0, 0xffffffff >> fest)
            if o == 9 and fest is not None:
                return a >> fest, b >> fest
            if o == 10 and (a >= 0 or c >= 0):
                return 0, min(h for l, h in ((a, b), (c, d)) if l >= 0)
            if o in (11, 12) and a >= 0 and c >= 0:
                return 0, (1 << max(b, d).bit_length())-1
            if o == 3 and c == d > 1:
                return (a//c, b//c) if a >= 0 else (0, 0xffffffff//c)
            if o == 5 and c == d > 0:
                return 0, c-1
        elif e.code == CAST and t[2][1] == 1:            # aus weniger Bits geweitet, ohne Vorzeichen
            q = m.typen[m.wt[t[0][1]][1]]
            return (0, (1 << q[1][0])-1) if q[0] == 7 and q[1][0] < 32 else None
        elif e.code in (SEL, PHI):
            r = [(t[0][1], lage | w.folge(t[2][1], 1)), (t[1][1], lage | w.folge(t[2][1], 0))] if e.code == SEL else w.wege(e)
            r = [(w.bereich(v, l, davor), l) for v, l in r]
            r = [x for x, l in r if x[0] >= 0 or not w.unmoeglich(l)]
            return (min(x[0] for x in r), max(x[1] for x in r)) if r else None
        elif e.code == CALL:
            f, a = m.ruf(e), m.args(e)
            if '.ctz.' in f or '.clz.' in f or '.popcount.' in f:
                return 0, 32
            if '.extract_bits.u.' in f and (zahl(m, a[2]) or 0) in range(1, 32):
                return 0, (1 << zahl(m, a[2]))-1
            k = KLEINSTE.fullmatch(f)
            if k:
                was, vorzeichen, r = k[1] or k[4], k[2] or k[3], [w.bereich(x, lage, davor) for x in a]
                if vorzeichen == 'u':                    # ohne Vorzeichen ist eine negative Zahl die groesste
                    r = [x for x in r if x[0] >= 0] if was == 'min' or min(r)[0] >= 0 else ()
                    return (0, min(x[1] for x in r)) if r and was == 'min' else (0, max(x[1] for x in r)) if r else None
                wahl = min if was == 'min' else max
                return wahl(x[0] for x in r), wahl(x[1] for x in r)
        return None


def raum(m, v):
    """Speicherbereich eines Zeigers: 0 = Faden, 1 = Puffer, 2 = nur lesbar, 3 = Gruppenspeicher. None = nicht zu sehen"""
    while True:
        art, typ = m.wt[v]
        if art == 'global':
            n = -1
            for t in m.mod.teile:
                n += isinstance(t, bs.Satz) and t.code in (7, 8, 9, 14)
                if n == v:                               # Bit 1: Der Bereich steht im Satz selbst, sonst im Typ
                    if t.ops[3] & 2:
                        return t.ops[3] >> 2
                    break
        if typ is not None and typ >= 0:                 # 8: Zeiger auf einen Typ, 25: Zeiger ohne Typ
            code, x = m.typen[typ]
            return x[1] if code == 8 else x[0] if code == 25 else None
        e = m.d(v)
        if e is None or e.code != GEP:
            return 0 if e is not None and e.code == 19 else None                # 19: eine Variable des Fadens
        v = e.werte()[0]


def ablage(m):
    """[({Zahl: [Befehl, ...]} hineingelegt, {Zahl, ...} geholt)] fuer den Speicher des Fadens und fuer den der Gruppe. Was herauskommt, kann jede Zahl sein, die
    hineingelegt ist, auch die eines anderen Fadens: So tauscht unsere Uebersetzung Zahlen zwischen den beiden Haelften einer Welle aus. Wo genau, zaehlt nicht."""
    aus = {r: (collections.defaultdict(list), set()) for r in (0, 3)}
    for e in m.ein:
        if e.code in (LOAD, STORE, CALL):
            werte = m.args(e) if e.code == CALL else e.werte()
            for r in {raum(m, v) for v in werte} & set(aus):
                if e.wert is not None:
                    aus[r][1].add(e.wert)
                for v in werte if e.code != LOAD else ():
                    aus[r][0][v].append(e)
    return list(aus.values())


def fragliche(m, frueher=None):
    """{Umrechnung: 'writes' oder 'tests'} fuer jede Stelle, die bleiben soll. `frueher` = geprueft() vor einem Umbau."""
    st = [(e, v) for e, v in stellen(m) if raum(m, e.werte()[0]) != 3]
    if not st:
        return {}
    nutzer = collections.defaultdict(list)
    for e in m.ein:
        for v in e.werte():
            nutzer[v].append(e)

    def ruf(e, *worte):
        return e.code == CALL and any(w in (m.ruf(e) or '') for w in worte)

    # rueckwaerts von allem, was jemand weder nur liest noch als Zeiger weiterreicht, zu den Zeigern, aus denen es entstanden ist
    schreibt = huelle((v for v, us in nutzer.items() if any(u.code != LOAD and u.code not in ZEIGER and not ruf(u, 'load') for u in us)),
                      lambda v: m.d(v).werte() if m.d(v) is not None and m.d(v).code in ZEIGER else ())
    # vorwaerts von jeder geprueften Zahl zu allem, was daran haengt
    eigen = ablage(m)
    zahlen = Zahlen(m, geprueft(m, frueher), eigen)
    prueft = huelle(zahlen.von, lambda v: [u.wert for u in nutzer[v] if u.code in WEITER or ruf(u, *WEITER_RUF)] +
                    [x for legt, holt in eigen if v in legt for x in holt])
    wache, aus = None, {}
    for e, v in st:
        art = 'writes' if e.wert in schreibt else 'tests' if v in prueft else None
        if not art or aus.get(v) == 'writes':
            continue
        wache = wache or Wache(m, zahlen, prueft, nutzer, eigen)
        x = m.d(m.d(m.d(v).teile[0][1]).teile[0][1]).teile[0][1]
        lagen = wache.lagen(e)
        if not all(wache.nie_negativ(x, l) or art == 'tests' and wache.geschuetzt(x, l) for l in lagen):
            aus[v] = art
    return aus
