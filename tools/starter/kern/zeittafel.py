# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Was die Grafikkarte wie lange aufhaelt: Mit `speedlog on` schreibt die Bruecke alle zehn Sekunden Zeilen mit GPUTIME ins Protokoll (metal-bridge.sh, "begin tafel",
dort steht auch, was darin steht). Hier wird daraus eine einzige kleine Tafel, gpu-times.txt im Session log, die sich neben die eines anderen Macs legen laesst.
Darin stehen nur Arten, Pruefsummen, die HybridMac selbst gebildet hat, und Zahlen. Die Zeilen selbst kommen nicht in game.log."""
import bisect
import collections
import statistics as st

DATEI = 'gpu-times.txt'
ZEILEN = 40             # so viele Zeilen hat jeder der beiden Teile hoechstens, zusammen also 80. Der Rest steht als Summe darunter
FENSTER = 360           # Fenster von zehn Sekunden, die im Speicher bleiben: Von einer langen Sitzung zaehlt die letzte Stunde
TAKTE = 24000           # so viele Schritte je ms zaehlen die Zeitmarken, auf jedem Chip, den wir kennen
ART = dict(d='draw', c='compute', s='ray tracing structures', k='copy', u='upscaling')
AUFWAERMEN_S, RAND_NS = 120, 5e8


class Sammler:
    """Bekommt die Zeilen mit GPUTIME in ihrer Reihenfolge. Ein Fenster zaehlt nur ganz: Fehlt sein Ende, weil das Spiel vorher zu war oder das Protokoll gekuerzt wurde, faellt es weg."""

    def __init__(self):
        self.fenster, self.teil = collections.deque(maxlen=FENSTER), None
        self.weg = 0            # so viele sind fuer neuere hinausgefallen

    def zeile(self, z):
        w = z.split(None, 2)
        if w[1:2] == [b'w']:
            self.teil = [z]
        elif self.teil is not None and w[1:2] == [b'z']:
            self.weg += len(self.fenster) == self.fenster.maxlen
            self.fenster.append(b''.join(self.teil))
            self.teil = None
        elif self.teil is not None:
            self.teil.append(z)

    def luecke(self):
        self.teil = None


def lesen(roh):
    """Ein Fenster als dict, None = unvollstaendig oder von einer Bruecke, die es anders schreibt."""
    f, teil = None, None
    try:
        for z in roh.decode('ascii').splitlines():
            _, was, *w = z.split()
            if was == 'w':
                if w[0] != '1':
                    return None
                f = dict(zip(('ab', 'bis', 'jedes', 'fehlen', 'ohne'), map(int, w[1:6])), p=None, e=None)
            elif was in ('p', 'e'):
                teil = f[was] = dict(zip(('bilder', 'auftraege', 'us', 'spanne', 'takte', 'voll', 'menge'), map(int, w)), zeilen={}, gezeichnet={})
            elif was == '+':
                for x in w:
                    art, wer, programme, mal, takte = x.split(':')
                    teil['zeilen'][ART[art] and art, int(wer, 16)] = int(programme), int(mal), int(takte)
            elif was == 'm':            # erst seit dem 28.12.2026: von den Zeilen mit d, wie oft darin gezeichnet wurde und wie oft davon mit einem Mesh-Programm
                for x in w:
                    wer, menge, mesh = x.split(':')
                    teil['gezeichnet'][int(wer, 16)] = int(menge), int(mesh)
        ganz = all(len(t['zeilen']) == t['menge'] for t in (f['p'], f['e']) if t)
        return f if ganz and f['p'] and f['p']['bilder'] else None
    except (ValueError, KeyError, TypeError, IndexError):
        return None


def teil(fenster, was, masse, nur=None):
    """Alle Zeilen eines Teils: [(Art, Pruefsumme, ms je Bild, mal je Bild, Programme)], die teuerste zuerst, dazu die Summe je Bild. Jede Zahl ist der Median ueber die
    Fenster. Wo eine Zeile in einem Fenster fehlt, lief sie dort nicht und zaehlt 0."""
    f = [x[was] for x in fenster if x[was] and x[was]['bilder']]
    if not f:
        return [], 0.
    mitte = lambda k, i, durch: st.median(x['zeilen'].get(k, (0, 0, 0))[i]/x['bilder']/durch for x in f)
    alle = {k for x in f for k in x['zeilen'] if not nur or k[0] == nur}
    zeilen = [(*k, mitte(k, 2, masse), mitte(k, 1, 1), max(x['zeilen'].get(k, (0,))[0] for x in f)) for k in alle]
    summe = st.median(sum(t for k, (_, _, t) in x['zeilen'].items() if not nur or k[0] == nur)/x['bilder']/masse for x in f)
    return sorted(zeilen, key=lambda x: (-x[2], x[0], x[1])), summe


def gezeichnet(fenster):
    """{Pruefsumme eines Durchgangs, der zeichnet: (Zeichnungen je Bild, davon mit einem Mesh-Programm)}, None steht fuer alle zusammen. Median ueber die Fenster wie sonst. {} = die Bruecke
    war aelter und sagte es nicht."""
    f = [x['p'] for x in fenster if x['p'].get('gezeichnet')]
    mitte = lambda zahl: tuple(st.median(zahl(x['gezeichnet'], i)/x['bilder'] for x in f) for i in (0, 1))
    return {k: mitte(lambda g, i: g.get(k, (0, 0))[i]) for k in {k for x in f for k in x['gezeichnet']}} | {None: mitte(lambda g, i: sum(v[i] for v in g.values()))} if f else {}


def strecke(bilder, fest, zaehlt):
    """Von wann bis wann (ns) die Fenster zaehlen: die Minuten des Benchmarks (`zaehlt`: seine Bilder), sonst alles ab zwei Minuten nach dem Laden, oder ab dem Laden, wenn es kuerzer war."""
    if zaehlt:
        return zaehlt[0][1], zaehlt[-1][1], 'the %d minutes of the benchmark' % round((zaehlt[-1][1]-zaehlt[0][1])/6e10)
    if not bilder:
        return 0, float('inf'), 'the whole session'
    ab, bis = bilder[0][1], bilder[-1][1]
    if bis-ab > (AUFWAERMEN_S+30)*1e9:
        return ab+AUFWAERMEN_S*1e9, bis, 'the session from %d minutes after the world was loaded%s' % (AUFWAERMEN_S//60, ', the benchmark was not finished' if fest else '')
    return ab, bis, 'the session after the world was loaded, it was short'


def rechnen(sammler, bilder, fest=False, zaehlt=()):
    """Die Zahlen der Tafel. `bilder`: protokoll.Auftraege.bilder ab der geladenen Welt, `fest`: der eingebaute Benchmark. {} = es gibt keine."""
    from .wache import WELT
    von, bis, wo = strecke(bilder, fest, zaehlt)
    menue = [b[1] for b in bilder if b[6] < WELT]*(not zaehlt)       # ein Fenster, in dem ein Menue offen war, zaehlt nicht: Dort fehlen die meisten Durchgaenge
    f = [x for x in map(lesen, sammler.fenster) if x and x['ab'] >= von-RAND_NS and x['bis'] <= bis+RAND_NS and bisect.bisect(menue, x['ab']) == bisect.bisect(menue, x['bis'])]
    if not f:
        return {}
    if sammler.weg and not zaehlt:
        wo = 'the last %d minutes of the session' % round((f[-1]['bis']-f[0]['ab'])/6e10)
    teile = [x[t] for x in f for t in 'pe' if x[t]]
    us, spanne = sum(t['us'] for t in teile), sum(t['spanne'] for t in teile)
    passt = not us or not spanne or .5 <= spanne*1000/TAKTE/us <= 1.1        # von der ersten bis zur letzten Marke ist es fast der ganze Auftrag
    masse = TAKTE if passt else spanne*1000/us
    # So lange war die Karte je Bild beschaeftigt, aus den Zeiten ihrer Auftraege. Das Bild nach einem, das Programm fuer Programm gemessen wurde, traegt dessen Zeit
    voll, enden = [], [b[1] for b in bilder]
    for x in f:
        ms = [b[3] for b in bilder[bisect.bisect(enden, x['ab']):bisect.bisect(enden, x['bis'])] if x['jedes'] < 2 or (b[0]-1) % x['jedes']]
        voll += [sum(ms)/len(ms)] if ms else []
    durchgaenge, summe = teil(f, 'p', masse)
    programme, summe_e = teil(f, 'e', masse, 'c')
    return dict(wo=wo, fenster=len(f), bilder=sum(x['p']['bilder'] for x in f), einzeln=sum(x['e']['bilder'] for x in f if x['e']), jedes=f[-1]['jedes'],
                voll_ms=st.median(voll) if voll else 0., gezeichnet=gezeichnet(f), summe_ms=summe, summe_einzeln_ms=summe_e, durchgaenge=durchgaenge, programme=programme, uhr=0 if passt else masse/1000,
                fehlen=sum(x['fehlen']+sum(x[t]['voll'] for t in 'pe' if x[t]) for x in f), ohne=sum(x['ohne'] for x in f),
                arten={a: st.median(sum(t for k, (_, _, t) in x['p']['zeilen'].items() if k[0] == a)/x['p']['bilder']/masse for x in f) for a in ART})


def anteil(t):
    """Wie viel von der Zeit der Karte in den Durchgaengen steckt, in Prozent. None = das Protokoll hat keine Zeiten je Auftrag."""
    return round(100*t['summe_ms']/t['voll_ms']) if t and t['voll_ms'] else None


def kurz(wer):
    """Die ersten acht Stellen der Pruefsumme, "-" = ein Programm von uns oder gar keins."""
    return ('%016x' % wer)[:8] if wer else '-'


def wievielte(n):
    return '%d%s' % (n, 'th' if n % 100 in (11, 12, 13) else {1: 'st', 2: 'nd', 3: 'rd'}.get(n % 10, 'th'))


KOPF = ' no  kind                    id        ms a frame    share  times a frame  programs'
KOPF_ZEICHNUNGEN, ZEICHNUNGEN = '  draws a frame  mesh', '  %13s  %4s'       # mesh: wie viel Prozent davon ein Mesh-Programm haben
ZEILE = '%3d  %-22s  %-8s  %10.3f  %6.1f %%  %13.2f  %8s'
REST = '     %-22s  %-8s  %10.3f  %6.1f %%'


def zeichnungen(menge, mesh):
    """('123', '45 %'): so viele Zeichnungen je Bild, und so viele davon mit einem Mesh-Programm"""
    return ('%.*f' % (menge < 10, menge), '%d %%' % round(100*mesh/menge)) if menge else ('-', '-')


def liste(zeilen, summe, was, oft=()):
    """Die teuersten Zeilen, darunter der Rest und die Summe. `oft`: gezeichnet()."""
    kopf, prozent = KOPF+KOPF_ZEICHNUNGEN*bool(oft), 100/summe if summe else 0
    z = [kopf, '-'*len(kopf)]
    oben = [x for x in zeilen if x[2] > 0][:ZEILEN]
    for i, (art, wer, ms, mal, programme) in enumerate(oben, 1):
        # Ein Durchgang, der zeichnet, geht nach seinen Zielen (die hintere Haelfte der Pruefsumme ist dann leer), nur ein einzelner Effekt ueber das ganze Bild nach seinem Programm
        name = 'draw, one effect' if art == 'd' and wer & 0xffffffff else ART[art]
        z.append(ZEILE % (i, name, kurz(wer), ms, ms*prozent, mal, programme or '-')+(ZEICHNUNGEN % zeichnungen(*oft.get(wer if art == 'd' else '', (0, 0))) if oft else ''))
    rest = max(summe-sum(x[2] for x in oben), 0)
    return z+[REST % ('the other '+str(len(zeilen)-len(oben)), '', rest, rest*prozent), REST % (was, '', summe, 100 if summe else 0)]


def text(t, s):
    """Die fertige Tafel. s: die Zusammenfassung der Sitzung (protokoll.zusammenfassung)."""
    from . import bericht, umgebung
    m, b = s['mac'], s.get('benchmark') or {}
    mhz = [x[3] for x in b.get('rows', ()) if len(x) > 3]
    hat = anteil(t)
    wahl = s['settings']
    z = ['HybridMac speed log: what the graphics chip spends its time on', '',
         'Mac       %s, %s GPU cores, %s GB, macOS %s%s' % (m['chip'], m['gpu_cores'], m['memory_GB'], m['macos'], ' (%s)' % m['build'] if m.get('build') else ''),
         'Version   %s%s' % (s['version']['name'], ', build '+s['version']['commit'] if s['version']['commit'] else ''),
         'Picture   '+bericht.bildschirm(s),
         'Settings  "%s", %s, ray tracing %s%s' % (s['profile'], bericht.KONSOLE.get(wahl.get('console'), 'unknown console'), wahl.get('raytracing', 'unknown'),
                                                   ', M3/M4 Experimental Shader Speedup on'*(wahl.get('m5_shaders') == 'on')),
         *['Careful   '+x for x in [umgebung.stufe_text(s['guard'].get('step'), s['switches'])] if x],
         'Measured  %s: %d windows of ten seconds, %d frames pass by pass, %d program by program' % (t['wo'], t['fenster'], t['bilder'], t['einzeln']),
         *('Clock     %d MHz for the graphics chip' % st.median(x) for x in [mhz] if x),
         *('Speed     '+bericht.ergebnis(x)+'. Without the speed log it is higher: it costs '+umgebung.SPEEDLOG_KOSTET for x in [b] if x), '']
    if hat is None:
        z.append('The passes below take %.1f ms a frame.' % t['summe_ms'])
    else:
        z.append('The graphics chip is busy for %.1f ms a frame. The passes below are %.1f ms, %d %% of that%s.' % (
            t['voll_ms'], t['summe_ms'], hat, '. It is more than all, because two queues run side by side' if hat > 100 else ', the rest is the time between them%s and showing the picture' % (', MetalFX'*(s.get('upscaler') == 'MetalFX'))))
    z.append('By kind: '+', '.join('%s %.1f' % (ART[a], ms) for a, ms in t['arten'].items())+' ms.')
    if t['gezeichnet']:
        menge, mesh = t['gezeichnet'][None]
        z.append('Draws: %d a frame, %d of them with a mesh program%s.' % (menge, mesh, ' (%d %%)' % round(100*mesh/menge) if menge else ''))
    if t['fehlen'] or t['ohne']:
        z.append('Without a time: %d passes and %d orders.' % (t['fehlen'], t['ohne']))
    if t['uhr']:
        z.append('Please note: the time marks of this chip seem to count %.2f a microsecond and not 24. The times are made with that.' % t['uhr'])
    z += ['', 'Every number is the median of the windows: what ran in less than half of them is only in "the other". An id is a checksum made by HybridMac,',
          '"-" is work of its own or of no program.', '',
          '1. Passes, as they run in the game. A pass goes by its first program, one that draws goes by the size and the number of its targets.',
          '   The programs of a pass run side by side, so only the whole pass has a time. Where one compute pass ends and the next begins depends on how busy',
          '   the chip is. To compare compute with another Mac, take its sum above and part 2.',
          *['   Draws are those the chip was given; one that takes its numbers from memory counts as often as it may draw. An M1 or M2 has no hardware of its own for mesh programs.']*bool(t['gezeichnet']),
          '', *liste(t['durchgaenge'], t['summe_ms'], 'all passes', t['gezeichnet'])]
    if t['programme']:
        z += ['', '2. Compute programs, each on its own, from every %s frame.' % wievielte(t['jedes']),
              '   Nothing runs side by side there, so together they take much longer than in the game. Compare a program with the same one on another Mac.', '',
              *liste(t['programme'], t['summe_einzeln_ms'], 'all programs')]
    return '\n'.join(z)+'\n'


def verweis(x):
    """Was in Zusammenfassung und Bericht dazu steht. x: das Feld speed_log der Zusammenfassung, leer = es war aus."""
    return '' if not x else x.get('why') or DATEI+' in the log file has the table'


def anfuegen(s, sammler, bilder):
    """Rechnet die Tafel zu einer Sitzung, traegt ihre wichtigsten Zahlen in die Zusammenfassung `s` ein und gibt den Text zurueck, '' = es gibt keine."""
    from . import bericht, umgebung, wache
    if not umgebung.mit_speedlog(s['switches']):
        return ''
    fest = bool(s.get('benchmark_run'))
    t = rechnen(sammler, bilder[wache.GELADEN:], fest, bericht.strecke(bilder) if fest else ())
    if not t:
        s['speed_log'] = dict(why='there is no table: '+('no ten seconds in the world were measured from begin to end' if sammler.fenster else
                                                         'the graphics bridge wrote no times, perhaps because the game was closed too early'))
        return ''
    s['speed_log'] = dict(windows=t['fenster'], passes_ms=round(t['summe_ms'], 2), covered_pct=anteil(t))
    return text(t, s)
