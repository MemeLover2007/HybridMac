# SPDX-License-Identifier: GPL-3.0-or-later
"""irgrenze.py: Laengenpruefungen, die Apples Umwandler vor Lesungen mit festem Abstand setzt. Nur M3 und M4 (kette.py, CHIP); alle Programmarten.

Woher: Fuer M1 bis M4 laesst die Bruecke Apples Umwandler vor jeden Zugriff auf einen rohen oder strukturierten Puffer eine Pruefung bauen, fuer den M5 nie:
    reicht = Laenge des Puffers > fester Abstand          (oder: gerechneter Abstand < Laenge)
    Zeiger = reicht ? Anfang des Puffers : null           (beim Schreiben statt null eine feste Adresse)
    Wert   = lies (Zeiger + Abstand)
In grossen Programmen haelt das je Puffer die Laenge und je Zugriff einen eigenen Zeiger im Register. Sind die Register voll, lagert die Karte in den Speicher aus, und das kostet Zeit.

Der Schritt laesst die Pruefung NUR weg, wo der Abstand eine Zahl im Programm ist UND durch den Zeiger ausschliesslich gelesen wird. Bei jedem gerechneten Abstand und bei jedem Schreiben bleibt sie.

Was sich aendert: nichts, solange der Puffer den festen Abstand enthaelt. Ist er kuerzer, kommt dort der Inhalt des Speichers dahinter statt des Inhalts ab Adresse 0. Genau so liest jeder M5 schon
immer; geschrieben wird nie an eine andere Stelle als vorher. Ein leerer Platz in der Tafel (Anfang 0, Laenge 0) liest mit und ohne Pruefung dieselbe Adresse.

Eine Stelle zaehlt nur, wenn die Form ganz verstanden ist, sonst bleibt sie:
  - Laenge und Anfang stehen im selben Eintrag der Tafel (Anfang vorn, Laenge 16 Byte dahinter), beide aus dem Konstantenspeicher,
  - die Laenge geht nur durch Kuerzen, Schieben und Ausblenden der unteren Bits, dann kommt der Vergleich mit einer Zahl, und "wahr" heisst "reicht" (oder umgekehrt bei vertauschter Auswahl),
  - der feste Abstand ist hoechstens WEIT: Weiter als so viel hinter dem Anfang eines Puffers wird nie ungeprueft gelesen,
  - jeder Benutzer des Zeigers, auch ueber Adressrechnung mit festen Zahlen, Umdeuten, Auswahl und phi, ist eine Lesung. Schreiben, Atombefehle, Rufe, Vergleiche des Zeigers, gespeicherte Zeiger: Pruefung bleibt.
Danach fallen Vergleiche und Lesungen der Laenge weg, die niemand mehr braucht. Eine fluechtige Lesung faellt nie weg."""
import collections

from irexakt3 import raum
from irlocker import BIN,CAST,GEP,SEL,CMP,PHI,LOAD
from irraute import tot
GERAET,FEST=1,2                                                    # Adressraeume: Puffer, Konstantenspeicher
WEIT=1<<16                                                         # Byte
MEHR={34:True,35:True,36:False,37:False,32:False,33:True}          # Vergleich ohne Vorzeichen -> gilt er fuer GROSSE Laengen? (gleich und ungleich nur gegen 0)
DREHE={34:36,35:37,36:34,37:35,32:32,33:33}
def ohne_umdeuten(m,v):
    e=m.d(v)
    while e is not None and e.code==CAST and e.teile[2][1]==11: v=e.teile[0][1];e=m.d(v)
    return v
def platz(m,v):
    """(Anfang, Byte) einer Adresse, soweit sie feste Schritte in Byte weitergeht"""
    n=0;v=ohne_umdeuten(m,v);e=m.d(v)
    while e is not None and e.code==GEP and len(e.teile)==4 and m.typen[e.teile[1][1]]==(7,[8]) and m.konst.get(e.teile[3][1],(0,))[0]==7:
        n+=m.konst[e.teile[3][1]][1];v=ohne_umdeuten(m,e.teile[2][1]);e=m.d(v)
    return v,n
def eintrag(m,v):
    """Platz im Konstantenspeicher, von dem v gelesen ist, sonst None"""
    e=m.d(v);return platz(m,e.teile[0][1]) if e is not None and e.code==LOAD and raum(m,e.teile[0][1])==FEST and e.teile[-1]==('x',0) else None
def laenge(m,v):
    """v ist eine Laenge, hoechstens gekuerzt, geschoben und ohne die unteren Bits: (ihr Eintrag, um wie viele Bits geschoben), sonst None"""
    e=m.d(v);s=0
    while e is not None and e.code in(CAST,BIN):
        if e.code==CAST:
            if e.teile[2][1]!=0: return None
        else:
            k=m.konst.get(e.teile[1][1]);o=e.teile[2][1]
            if k is None or k[0]!=7 or not(o==8 and 0<=k[1]<32 or o==10 and oben(k[1])): return None
            s+=k[1] if o==8 else 0
        v=e.teile[0][1];e=m.d(v)
    q=eintrag(m,v) if e is not None else None;return None if q is None else (q,s)
def oben(k):
    """Maske, die nur untere Bits ausblendet: lauter Einsen ohne Luecke, unten Nullen"""
    k&=(1<<64)-1;u=k&-k;return k>0 and (k+u)&(k+u-1)==0
def zahl(m,v): return m.konst[v][1] if m.konst.get(v,(0,))[0]==7 else None
def reicht(m,c):
    """(Eintrag der Laenge, "wahr" heisst "reicht", verlangte Byte) fuer einen Vergleich Laenge gegen Zahl, sonst None"""
    k=m.d(c)
    if k is None or k.code!=CMP: return None
    a,b,p=k.teile[0][1],k.teile[1][1],k.teile[2][1]
    if zahl(m,a) is not None: a,b,p=b,a,DREHE.get(p)
    z=zahl(m,b)
    if z is None or p not in MEHR or p in(32,33) and z!=0: return None
    q=laenge(m,a);return None if q is None else (q[0],MEHR[p],z<<q[1])
def nur_gelesen(m,U,v):
    """Wird durch den Zeiger v nur gelesen, immer an festen Stellen, auch ueber alles, was daraus gerechnet wird?"""
    st,da=[v],{v}
    while st:
        v=st.pop()
        for e in U.get(v,()):
            if e.code==LOAD: continue
            if e.code in(PHI,SEL) or e.code==GEP and e.teile[2][1]==v and all(zahl(m,t[1]) is not None for t in e.teile[3:]) or e.code==CAST and e.teile[2][1]==11:
                if e.wert not in da: da.add(e.wert);st.append(e.wert)
            else: return False
    return True
def pruefungen(m):
    """[(Auswahl, Zeiger, Vergleich)] aller Auswahlen "Zeiger oder null" auf Puffer"""
    L=[]
    for e in m.ein:
        if e.code!=SEL or raum(m,e.wert)!=GERAET: continue
        a,b,c=(t[1] for t in e.teile[:3])
        if m.null(a)!=m.null(b): L.append((e,b if m.null(a) else a,c))
    return L
def grenze(m):
    Z=collections.Counter();P=pruefungen(m)
    if not P: return Z
    m.geprueft=True                                                # hier stehen Pruefungen, und das Rezept ist fuer M3 oder M4: "fest" (irfest) nimmt sie mit
    U=collections.defaultdict(list)
    for e in m.ein:
        for v in dict.fromkeys(e.werte()): U[v].append(e)
    E={};offen=[]
    for e,v,c in P:
        q=reicht(m,c)
        if q is None: Z['gerechnet']+=1;continue
        p=eintrag(m,ohne_umdeuten(m,v))
        if p is None or q[0]!=(p[0],p[1]+16) or q[1]!=(e.teile[0][1]==v): Z['fremd']+=1;continue
        if not 0<=q[2]<=WEIT: Z['weit']+=1;continue
        if not nur_gelesen(m,U,e.wert): Z['mehr_als_lesen']+=1;continue
        E[e.wert]=v;offen.append(c);Z['weg']+=1
    if not E: return Z
    m.grenze=True;ersetze(m,E);Z['tot']=tot(m,offen);return Z
def ersetze(m,E):
    """jeder Benutzer eines Wertes aus E bekommt dessen Ersatz, die Anweisungen dazu fallen weg"""
    def ziel(v):
        while v in E: v=E[v]
        return v
    m.ein=[e for e in m.ein if e.wert is None or e.wert not in E]
    for e in m.ein:
        T=[(t[0],ziel(t[1]))+tuple(t[2:]) if t[0] in('v','t','s') else t for t in e.teile]
        if T!=e.teile: e.teile=T;e.neu=True
