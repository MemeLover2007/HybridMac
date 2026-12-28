# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""A guard for every ray and a limit for every loop in the replacement programs for ray tracing, put in on this Mac before they are compiled.

The published programs leave a ray out when it is not a number. Many of them let one with an endless or huge origin or direction
through, and nothing we know of promises that a graphics chip is done with such a ray at once: it could meet nearly every box of the
scene. Most of their loops count their rounds and stop at a fixed limit. Some take that limit from memory, and some have none: They
end when what stands in memory lets them, and macOS stops a program that takes too long. This is a precaution. No hang was traced back
to such a ray or loop so far.

This makes a copy of the checked source in which each TraceRayInline takes its ray through one small function, and every loop has a
fixed limit. A ray that can be used stays as it is, bit for bit. Any other becomes a ray that ends at the first box and hits nothing.
The limits are far above what a scene needs, so a loop that ends by itself ends in the same round as before. And two programs that look
for a probe near a point no longer read from the list of probes when they found none."""
import collections
import re
import shutil
from pathlib import Path

from ersatz import Fehler

KOPF = 'view_heap_layout.hlsli'                                      # die gemeinsame Kopfdatei; ersatz.py haengt seine Hilfen auch dort an
NAME = 'winmac_guarded_ray'
# Verglichen werden die Bits, nicht die Kommazahlen: Mit schneller Gleitkommarechnung darf ein Uebersetzer annehmen, dass nie NaN oder Unendlich vorkommt, und
# Vergleiche von Kommazahlen danach umstellen. Eine Summe von Quadraten ist nie negativ, und dann ordnen die Bits wie die Zahlen: Unendlich und NaN liegen ganz oben.
SCHUTZ = '''
RayDesc %s(RayDesc ray)
{
    uint origin = asuint(dot(ray.Origin, ray.Origin));
    uint direction = asuint(dot(ray.Direction, ray.Direction));
    if (origin >= asuint(1.0e14f) || direction == 0u || direction >= asuint(1.0e12f))
    {
        ray.Origin = float3(5.0e6f, 5.0e6f, 5.0e6f);
        ray.Direction = float3(1.0f, 1.0f, 1.0f);
        ray.TMin = 0.0f;
        ray.TMax = 1.0e-3f;
    }
    return ray;
}
''' % NAME
RUF = re.compile(r'\bTraceRayInline\b')
KOMMENTAR = re.compile(r'"[^"\n]*"|//[^\n]*|/\*.*?\*/', re.S)
BINDET_EIN = re.compile(r'(?m)^[ \t]*#[ \t]*include[ \t]+"(?:[^"\n]*/)?%s"' % re.escape(KOPF))

TREFFER = 2**16-1                                                    # moegliche Treffer je Strahl. Diese Grenze steht in den meisten Programmen schon fest
RUNDEN = 4096                                                        # Runden jeder anderen Schleife. Auch diese Grenze haben fast alle schon
REIHUM = 64                                                          # Runden, in denen die 32 Bahnen einer Gruppe nacheinander fertig werden. Je Runde ist es mindestens eine
SCHLEIFE = re.compile(r'\b(?:for|while|do)\b')
GEZAEHLT = re.compile(r'\b(\w+) = (\w+) \+ 1u;.*?\b\1 (?:>=|<) %du\b.*?\b\2 = \1;' % RUNDEN, re.S)
VON_BIS = re.compile(r'u?int (\w+) = \w+; \1 < (\w+); (?:\+\+\1|\1 \+= (\d+)u)')
HALT = re.compile(r'if \(((?:!\()?([\w.]+) (?:<=?|>|==) ([\w.]+)\)?)\)\s*\{[^{}]*\.Abort\(\);[^{}]*\bbreak;\s*\}')
SETZT = r'(?<![\w.])%s +[-+*/%%&|^]?=(?!=)[^;]*;'                      # ein Befehl, der diesen Wert setzt
# Eine Abfrage mit diesen Merkern legt nie einen moeglichen Treffer vor: Es zaehlen nur feste Dreiecke, und was die treffen, entscheidet die Karte selbst
ABFRAGE = r'\bRayQuery<([^<>;]*)>\s*%s\s*;'
NUR_FEST = re.compile(r'(?=.*\bRAY_FLAG_(?:FORCE_OPAQUE|CULL_NON_OPAQUE)\b).*\bRAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES\b', re.S)
SONDE = re.compile(r'\bconst int +(\w+) = select\((\w+) != -1, \2, \w+\);')
# So viele Stellen hat der Quelltext, den ersatz.BAUM nennt. Bei einer anderen Zahl ist er ein anderer, und jemand muss seine Schleifen erst lesen
STELLEN = {'limit from memory': 17, 'limit too high': 6, 'no limit': 12, 'no probe': 5}
UNKLAR = 'A loop in the source does not look as expected. The ray tracing programs are not built.'


def ohne_kommentare(t):
    """Derselbe Text, gleich lang, mit Leerzeichen statt der Kommentare"""
    return KOMMENTAR.sub(lambda m: m[0] if m[0][0] == '"' else re.sub(r'[^\n]', ' ', m[0]), t)


def strahl(t, auf):
    """(Anfang, Ende) des vierten und letzten Werts in der Klammer, die bei `auf` beginnt, sonst None"""
    tiefe, kommas = 0, []
    for i in range(auf, len(t)):
        if t[i] in '([{':
            tiefe += 1
        elif t[i] in ')]}':
            tiefe -= 1
            if not tiefe:
                return (kommas[2]+1, i) if len(kommas) == 3 and t[kommas[2]+1:i].strip() else None
        elif t[i] == ',' and tiefe == 1:
            kommas.append(i)
    return None


def abgesichert(t):
    """(der Text mit dem Schutz um jeden Strahl, wie viele es sind). Was nicht aussieht wie erwartet, ist ein Fehler: Keiner darf ungeschuetzt bleiben"""
    nackt, aus, ab, n = ohne_kommentare(t), [], 0, 0
    for m in RUF.finditer(nackt):
        wo = strahl(nackt, m.end()) if nackt[m.start()-1:m.start()] == '.' and nackt[m.end():m.end()+1] == '(' else None
        if not wo:
            raise Fehler('A ray query in the source does not look as expected. The ray tracing programs are not built.')
        wort = nackt[wo[0]:wo[1]].strip()
        anfang = nackt.index(wort, wo[0])
        aus += [t[ab:anfang], NAME, '(', wort, ')']
        ab, n = anfang+len(wort), n+1
    if n and not BINDET_EIN.search(nackt):
        raise Fehler('A program with ray queries does not include %s. The ray tracing programs are not built.' % KOPF)
    return ''.join(aus)+t[ab:], n


def klammer(t, ab):
    """(Anfang, Ende) dessen, was in der Klammer steht, die hinter `ab` als Naechstes kommt"""
    m, tiefe = re.compile(r'\s*[({]').match(t, ab), 0
    for k in re.compile(r'[(){}]').finditer(t, m.end()-1) if m else ():
        tiefe += 1 if k[0] in '({' else -1
        if not tiefe:
            return m.end(), k.start()
    raise Fehler(UNKLAR)


def schleifen(t):
    """Jede Schleife als (Art, Stelle, Bedingung, Rumpf), die letzten zwei als (Anfang, Ende)"""
    schluss = set()                                                  # das while am Ende einer do-Schleife faengt keine eigene an
    for m in SCHLEIFE.finditer(t):
        if m.start() in schluss:
            continue
        if m[0] == 'do':
            rumpf = klammer(t, m.end())
            w = re.compile(r'\s*while\b').match(t, rumpf[1]+1)
            if not w:
                raise Fehler(UNKLAR)
            schluss.add(w.end()-len('while'))
            kopf = klammer(t, w.end())
        else:
            kopf = klammer(t, m.end())
            einzeln = re.compile(r'\s*[^\s{]').match(t, kopf[1]+1)
            rumpf = (einzeln.start(), t.find(';', einzeln.start())+1) if einzeln else klammer(t, kopf[1]+1)
        yield m[0], m.start(), kopf, rumpf


def immer(t, stelle):
    """Beginnt hier ein Befehl, der in jeder Runde drankommt? Keiner in einem Zweig, hinter einem if ohne Klammern oder hinter einem else"""
    davor = t[:stelle].rstrip()
    return davor.count('{') == davor.count('}') and davor[-1:] in ('', ';', '}') and not re.search(r'\bcontinue\b', davor)


def halt(t):
    """Wo eine Schleife ueber die moeglichen Treffer eines Strahls aufgibt: (Anfang und Ende der Bedingung, was sie zaehlt, ihre Grenze)"""
    m = list(HALT.finditer(t))
    if len(m) == 1 and immer(t, m[0].start()) and not SCHLEIFE.search(t):
        for zahl, grenze in ((m[0][2], m[0][3]), (m[0][3], m[0][2])):
            n, g, z = re.escape(zahl), re.escape(grenze), list(re.finditer(SETZT % re.escape(zahl), t))
            if len(z) == 1 and z[0][0] in (zahl+' += 1u;', '%s = %s + 1u;' % (zahl, zahl)) and immer(t, z[0].start()) \
                    and re.fullmatch(r'%s (?:>|==) %s|!\(%s < %s\)|%s <= %s|!\(%s > %s\)' % (n, g, n, g, g, n, g, n), m[0][1]):
                return m[0].start(1), m[0].end(1), zahl, grenze
    raise Fehler(UNKLAR)


def begrenzt(t):
    """(der Text mit einer festen Grenze in jeder Schleife, {Art: wie viele Stellen neu sind}). Eine Schleife, die wir so nicht kennen, ist ein Fehler: Keine darf ohne
    Grenze bleiben"""
    nackt, neu, zahl, erst = ohne_kommentare(t), [], collections.Counter(), {}          # erst: Grenzen, die erst beim Laufen feststehen, und wie hoch sie sein duerfen
    for art, stelle, (a, e), (von, bis) in schleifen(nackt):
        kopf, rumpf = nackt[a:e], nackt[von:bis]
        bahnen, reihe, frage = re.fullmatch(r'WaveActiveAnyTrue\((\w+)\)', kopf), VON_BIS.fullmatch(kopf), re.fullmatch(r'\w+\.Proceed\(\)', kopf)
        if art == 'for' and kopf == ';;' and GEZAEHLT.search(rumpf) and 'for (;;)' not in rumpf:
            continue                                                 # zaehlt schon selbst
        elif art == 'while' and re.fullmatch(r'\w+ != 0u', kopf) and '%s &= %s - 1u;' % (kopf[:-6], kopf[:-6]) in rumpf:
            continue                                                 # loescht je Runde ein Bit
        elif art == 'while' and frage and not rumpf.strip() or art == 'do' and re.fullmatch(r'\s*%s = \w+\.Proceed\(\);\s*' % re.escape(kopf), rumpf):
            wie = re.findall(ABFRAGE % re.search(r'(\w+)\.Proceed', kopf+rumpf)[1], nackt[:stelle])
            if wie and NUR_FEST.match(wie[-1]):
                continue                                             # eine Abfrage, die keine moeglichen Treffer vorlegt: Schon die erste Runde ist die letzte
            raise Fehler(UNKLAR)
        elif art == 'while' and frage or art == 'for' and kopf == ';;' and '.Proceed()' in rumpf:
            anfang, ende, gezaehlt, grenze = halt(rumpf)
            if not grenze[0].isdigit():
                erst[grenze] = min(TREFFER, erst.get(grenze, TREFFER))
            elif int(grenze.rstrip('u')) > TREFFER:
                neu.append((von+anfang, von+ende, '%s >= %du' % (gezaehlt, TREFFER)))
                zahl['limit too high'] += 1
        elif art == 'for' and reihe:
            hoechstens = RUNDEN*int(reihe[3] or 1)
            if not reihe[2][0].isdigit():
                erst[reihe[2]] = min(hoechstens, erst.get(reihe[2], hoechstens))
            elif int(reihe[2].rstrip('u')) > hoechstens:
                raise Fehler(UNKLAR)
        elif art == 'do' and bahnen:
            # Auch die Frage selbst wird eine andere: Auf einem M1 Max kam eine Schleife, die mit WaveActiveAnyTrue fragte, nicht zu Ende. crates/winmac-shader fragt
            # darum schon so
            ein, z = nackt[nackt.rfind('\n', 0, stelle)+1:stelle], 'winmac_rounds_%d' % zahl['no limit']
            neu += [(stelle, stelle, 'uint %s = 0u;\n%s' % (z, ein)), (bis, bis, '    ++%s;\n%s' % (z, ein)), (a, e, 'any(WaveActiveBallot(%s) != 0u) && %s < %du' % (bahnen[1], z, REIHUM))]
            zahl['no limit'] += 1
        else:
            raise Fehler(UNKLAR)
    for grenze, hoechstens in erst.items():                          # dort, wo der Wert herkommt: Manche Programme fragen nach der Schleife noch einmal nach ihm
        m = re.search(r'\b(u?int) +%s += ([^;]*);' % re.escape(grenze), nackt)
        if not m or len(re.findall(SETZT % re.escape(grenze), nackt)) != 1:
            raise Fehler(UNKLAR)
        fest = re.fullmatch(r'min\(\w+, (\d+)u?\)', m[2])
        if not fest and m[1] == 'uint':
            neu += [(m.start(2), m.start(2), 'min('), (m.end(2), m.end(2), ', %du)' % hoechstens)]
            zahl['limit from memory'] += 1
        elif not fest or int(fest[1]) > hoechstens:
            raise Fehler(UNKLAR)
    for m in SONDE.finditer(nackt):                                  # ohne Sonde in der Naehe bleibt die Wahl -1, und damit laese das Programm weit hinter der Liste
        wahl = [(x.end(), x[1]) for x in re.finditer(r'\bint (\w+) = select\([^;]*\b%s\)+;[^{}]*?\bbool \w+ = (?=select\()' % m[1], nackt)]
        lesen = [x.start() for x in re.finditer(r'\b\w+ = \w+\.Load3\(raw_off\(\w+, asuint\(%s\) \* 12u\)\);' % m[1], nackt)]
        neu += [(x, x, '(%s != -1) & ' % s) for x, s in wahl]+[(x, x, 'if (%s != -1) ' % m[1]) for x in lesen]
        zahl['no probe'] += len(wahl)+len(lesen)
    aus, ab = [], 0
    for a, e, x in sorted(neu):
        aus += [t[ab:a], x]
        ab = e
    return ''.join(aus)+t[ab:], dict(zahl)


def absichern(quelle, ziel):
    """Kopie des ganzen Ordners quelle nach ziel, mit dem Schutz und den Grenzen. Rueckgabe: {Datei: Zahl der Strahlen} fuer jede, die welche hat"""
    ziel, je, zahl = Path(ziel), {}, collections.Counter()
    shutil.copytree(quelle, ziel)
    for p in sorted(ziel.rglob('*.hlsl*')):
        t = p.read_text(encoding='utf-8')
        if p.name == KOPF:
            kopf, schluss, rest = t.rpartition('#endif')
            if not schluss:
                raise Fehler('%s does not look as expected. The ray tracing programs are not built.' % KOPF)
            t = kopf+SCHUTZ+schluss+rest
        t, n = abgesichert(t)
        t, z = begrenzt(t)
        p.write_text(t, encoding='utf-8')
        zahl.update(z)
        if n:
            je[p.relative_to(ziel).as_posix()] = n
    da = sum(len(RUF.findall(ohne_kommentare(p.read_text(encoding='utf-8')))) for p in Path(quelle).rglob('*.hlsl*'))
    if not da or sum(je.values()) != da:
        raise Fehler('Only %d of %d ray queries got their guard. The ray tracing programs are not built.' % (sum(je.values()), da))
    if dict(zahl) != STELLEN:
        raise Fehler('The loops in the source got other limits than expected (%s instead of %s). The ray tracing programs are not built.' % tuple(
            ', '.join('%s %d' % x for x in sorted(y.items())) or 'none' for y in (zahl, STELLEN)))
    return je
