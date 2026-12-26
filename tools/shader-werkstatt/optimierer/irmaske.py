# SPDX-License-Identifier: GPL-3.0-or-later
"""irmaske.py: Masken, die schon gelten, nicht noch einmal hineinrechnen. Nur Rechenprogramme, hinter dem Schritt sprung; kein Bit am Ergebnis aendert sich.

Woher: Die Konsole fuehrt in einem Maskenregister mit, welche Spuren gerade rechnen, und jeder Vergleich wird damit verknuepft. Unsere Uebersetzung schreibt  c2 = Maske UND Vergleich  und
steckt dieselbe Maske eine Zeile weiter wieder hinein. Der Schritt need laesst alte Werte weg, die niemand ansieht, kennt aber nur die Auswahl (Bedingung ? neu : alt).
Hier gilt dasselbe fuer UND und ODER auf Wahrheitswerten:
    Maske UND x    x zaehlt nur, wo die Maske gilt; zaehlt das Ergebnis nur dort, ist es x
    Maske ODER x   x zaehlt nur, wo die Maske nicht gilt; zaehlt das Ergebnis nur dort, ist es x
Danach stehen auch die Auswahlen vor x unter dieser Bedingung und koennen entfallen. Apples Uebersetzer findet das nicht von selbst.

Vorher legt gleich() gleiche Rechnungen zusammen: need erkennt eine Maske daran, dass es derselbe Wert ist. Steht dieselbe Maske zweimal da, sind es zwei.

Beweis, Schritt fuer Schritt entlang der Ausfuehrung (Induktion). Behauptung: Gelten an einer Stelle alle Bedingungen, die need fuer einen Wert gesammelt hat, dann hat der Wert im neuen
Programm Bit fuer Bit den alten Inhalt.
  - Eine Rechnung stellt an ihre Eingaben nie mehr Bedingungen als an ihr Ergebnis, dazu nur solche, die an dieser Stelle ohnehin gelten. Zaehlt das Ergebnis, stimmen also schon alle Eingaben.
  - Bei  Maske UND x  bekommt nur x die Bedingung "Maske gilt" dazu. Gilt sie, stimmen beide Seiten. Gilt sie nicht, ist das Ergebnis falsch, gleich was in x steht. Bei ODER umgekehrt.
  - Nur die spaeter berechnete Seite haengt so an der frueheren, nie beide aneinander. Darum gibt es keinen Kreis, in dem sich zwei Fehler gegenseitig zudecken.
  - Weggelassen wird die Maske nur, wo "Maske gilt" unter den Bedingungen des Ergebnisses steht. Dort sind  Maske UND x  und  x  dasselbe.
  - Was man von aussen sieht (Spruenge, Schreiben, Adressen, Rufe), hat nur Bedingungen, ohne die man dort gar nicht ankommt. Also gelten sie, und was man sieht, ist gleich.
Eine Feinheit von LLVM: Ein UND reicht einen unbestimmten Wert auch dann weiter, wenn die andere Seite falsch ist, eine Auswahl nicht. Darum werden UND/ODER, in die eine Aenderung
hineinreicht, danach als  Auswahl(Maske, x, falsch)  geschrieben. Alle anderen bleiben: Beide Formen rechnen dasselbe, aber wer alle umschreibt, macht einzelne Programme groesser.

Hinter sprung, nicht davor: Der Schritt sprung darf nur nach Bedingungen springen, die ueberall bestimmt sind. Ohne ihre Masken waeren viele das nicht mehr, und es gaebe weniger Spruenge."""
import collections

import irneed as nd
from irlocker import BIN,SEL,PHI,LOAD
from irsprung import bitkonst
def gleich(m):
    """Reine Rechnungen, die auf jedem Weg hierher schon gemacht wurden, nicht noch einmal: gleicher Befehl, gleiche Angaben (auch fast, nsw), gleiche Eingaben, also derselbe Wert"""
    Z=collections.Counter()
    if m.i1 is None: return Z
    f=nd.Fluss(m);B=[[] for _ in range(f.N)];N={};T=collections.defaultdict(list)
    for e in m.ein: B[f.blk[id(e)]].append(e)
    def nr(v):
        while v in N: v=N[v]
        return v
    for b in f.rpo:
        for e in B[b]:
            if e.wert is None or e.typ is None or e.typ<0 or m.typen[e.typ][0]==8 or e.code in(PHI,LOAD,nd.FREEZE) or not nd.rein(m,e): continue        # Zeiger bleiben, wie sie sind
            t=[(q[0],nr(q[1]))+tuple(q[2:]) if q[0]!='x' else q for q in e.teile]
            if e.code==BIN and m.typen[e.typ][0]==7 and t[2][1] in(0,2,10,11,12): t[:2]=sorted(('v',q[1]) for q in t[:2])      # ganze Zahlen: Reihenfolge egal
            k=(e.code,e.typ)+tuple(('v',q[1],m.wt[q[1]][1]) if q[0]!='x' else q for q in t)
            for w,bw in T[k]:
                if f.dom(bw,b): N[e.wert]=w;Z['gleich']+=1;break
            else: T[k].append((e.wert,b))
    if N:
        for e in m.ein:
            t=[(q[0],nr(q[1]))+tuple(q[2:]) if q[0] in('v','t','s') else q for q in e.teile]
            if t!=e.teile: e.teile=t;e.neu=True
        m.ein=[e for e in m.ein if e.wert is None or e.wert not in N]
    return Z
def maske(m,runden=3):
    Z=gleich(m);vorher={id(e):list(e.teile) for e in m.ein}
    for _ in range(runden):
        z=nd.need(m,masken=True);Z['weg']+=z['weg'];Z['maske_weg']+=z['maske_weg']
        if not z['weg']+z['maske_weg']: break
    if Z['weg'] or Z['maske_weg']: als_auswahl(m,Z,{e.wert for e in m.ein if e.wert is not None and e.teile!=vorher[id(e)]})
    return Z
def als_auswahl(m,Z,anders):
    """UND/ODER, die aus geaenderten Werten (anders) gerechnet sind, so schreiben, dass die spaeter berechnete Seite nur angesehen wird, wo die fruehere es zulaesst"""
    N=collections.defaultdict(list);st=list(anders);anders=set(anders)
    for e in m.ein:
        if e.wert is not None and (e.code==PHI or nd.rein(m,e)):
            for v in e.werte(): N[v].append(e.wert)
    while st:
        for w in N[st.pop()]:
            if w not in anders: anders.add(w);st.append(w)
    nr={e.wert:i for i,e in enumerate(m.ein) if e.wert is not None}
    for e in m.ein:
        if e.code!=BIN or e.typ!=m.i1 or e.teile[2][1] not in(10,11) or e.wert not in anders: continue
        a,b=e.teile[0][1],e.teile[1][1]
        if a==b or a not in nr or b not in nr: continue
        if nr[a]>nr[b]: a,b=b,a
        e.teile=[('t',b),('v',bitkonst(m,0)),('t',a)] if e.teile[2][1]==10 else [('t',bitkonst(m,1)),('v',b),('t',a)]
        e.code=SEL;e.neu=True;Z['als_auswahl']+=1
