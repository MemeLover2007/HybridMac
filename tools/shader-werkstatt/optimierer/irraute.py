# SPDX-License-Identifier: GPL-3.0-or-later
"""irraute.py: typisierte Pufferlesungen ohne die Frage nach dem Zahlenformat. Fuer alle Programmarten; kein Bit am Ergebnis aendert sich.

Woher: Metal kennt Puffer mit ganzen Zahlen und Puffer mit Kommazahlen als verschiedene Typen, Direct3D sagt das Format erst in der Beschreibung des Puffers. Unsere Uebersetzung baut darum
    wenn das Format ganzzahlig ist:  w = lies vier ganze Zahlen (Puffer, Stelle)
    sonst:                           w = Bits von (lies vier Kommazahlen (Puffer, Stelle))
Danach:  w = lies vier ganze Zahlen (Puffer, Stelle), ohne Sprung. Mehrere Lesungen hintereinander koennen dann auch nebeneinander laufen; vorher wartete jeder Arm auf seine eigene.

Beweis. Apples Uebersetzer macht aus beiden Lesungen denselben Befehl, Byte fuer Byte (kleine eigene Programme, gebaut fuer jede Karte von M1 bis M5: eine Komponente oder alle, feste und
gerechnete Stellen, auch sicher ausserhalb, Schleifen, Tafeln von Puffern, beschreibbare Puffer). Welches Format der Puffer hat, was ausserhalb steht und womit fehlende Komponenten gefuellt
werden (1 oder 1.0), entscheidet die Beschreibung des Puffers, und die ist in beiden Armen dieselbe. Schreiben ist NICHT derselbe Befehl; Schreibstellen bleiben, wie sie sind.
Apple sichert den gleichen Befehl nirgends zu. Darum baut beweis/gleich.m auf jedem Mac solche Paare und vergleicht den Maschinencode; ist er nicht gleich, laeuft der Schritt dort nicht.

Die Regel sieht sich jede Stelle an und nimmt sie nur, wenn
  - beide Arme nur von diesem einen Sprung erreicht werden und danach am selben Block weitergehen,
  - in den Armen nichts steht ausser Lesungen und Rechnungen ohne Wirkung,
  - beide Arme genau dieselben Stellen derselben Puffer lesen: gleiche Rechnung aus gleichen Werten, Griffe aus dem Konstantenspeicher eingeschlossen,
    Lesungen von vorher aber nicht: zwischen zwei Lesungen derselben Stelle kann jemand geschrieben haben. Nur in den Armen selbst schreibt niemand,
  - jeder Wert, der aus den Armen herauskommt, in beiden dieselbe Komponente derselben Lesung ist, ohne weitere Rechnung ausser Umdeuten gleich breiter Zahlen.
Sonst bleibt der Abzweig. Es kommt keine Lesung dazu, die nicht vorher auf jedem Weg stattfand, und keine faellt weg."""
import collections

import irneed as nd
from irlocker import BIN,CAST,GEP,SEL,EXE,INE,SHU,CMP,RET,BR,SWI,PHI,LOAD,CALL,EXV,UNOP
GANZ=('air.read_texture_buffer_1d.s.v4i32','air.read_texture_buffer_1d.u.v4i32')
KOMMA=('air.read_texture_buffer_1d.v4f32',)
def bloecke(m):
    """[Anweisungen] je Block, Nachfolger, Vorgaenger"""
    B=[[]]
    for e in m.ein:
        B[-1].append(e)
        if e.code in(BR,SWI,RET,nd.UNR): B.append([])
    B.pop();nach=[ziele(b[-1]) for b in B];vor=[[] for _ in B]
    for i,L in enumerate(nach):
        for j in dict.fromkeys(L): vor[j].append(i)
    return B,nach,vor
def ziele(e):
    if e.code==BR: return [t[1] for t in e.teile[:2] if t[0]=='x']
    return [t[1] for k,t in enumerate(e.teile) if k>=2 and k%2==0] if e.code==SWI else []
class Formen:
    """Zwei Werte mit derselben Form sind an derselben Stelle des Programms gleich, Bit fuer Bit. arm: Lesung -> der Sprung, in dessen Armen sie steht"""
    def __init__(s,m,arm): s.m=m;s.merk={};s.nr={};s.arm=arm
    def breite(s,t):
        """(Zahl der Komponenten) einer Kommazahl oder ganzen Zahl mit 32 Bit, sonst None"""
        m=s.m;q=m.typen[t] if t is not None and t>=0 else (0,)
        if q[0]==12: return None if s.breite(q[1][1])!=1 else (q[1][0],)
        return 1 if q[0]==3 or q[0]==7 and q[1]==[32] else None
    def __call__(s,v,n=0):
        if v in s.merk: return s.merk[v]
        r=s.bilde(v,n);r=s.nr.setdefault(r,len(s.nr));s.merk[v]=r;return r
    def bilde(s,v,n):
        m=s.m;e=m.d(v)
        if e is None: return ('fest',m.konst[v],m.wt[v][1]) if v in m.konst else ('wert',v)
        if n>60: return ('wert',v)
        c=e.code;f=lambda x: s(x,n+1)
        if c==CALL:
            r=m.ruf(e)
            if r in GANZ+KOMMA: return ('lies',)+tuple(f(x) for x in m.args(e))+(('x',s.arm[id(e)]),) if id(e) in s.arm else ('wert',v)
            if not nd.RUF.match(r): return ('wert',v)
        elif c==CAST:
            if e.teile[2][1]==11 and s.breite(e.typ) is not None and s.breite(e.typ)==s.breite(m._t(e.teile[0])): return ('gleich',f(e.teile[0][1]))
        elif c in(EXV,EXE): return (c,)+tuple(f(t[1]) if t[0]!='x' else t for t in e.teile)
        elif c==LOAD:
            if not fest_gelesen(m,e): return ('wert',v)
        elif c not in(BIN,GEP,SEL,CMP,INE,SHU,UNOP): return ('wert',v)
        return (c,e.typ)+tuple((f(t[1]),m.wt[t[1]][1]) if t[0]!='x' else t for t in e.teile)
    def ohne_umdeuten(s,k):
        """dieselbe Form ohne die Umdeutungen aussen und zwischen den Schritten"""
        if not hasattr(s,'zurueck') or len(s.zurueck)!=len(s.nr): s.zurueck={i:q for q,i in s.nr.items()}
        q=s.zurueck[k]
        while q[0]=='gleich': k=q[1];q=s.zurueck[k]
        return (q[0],s.ohne_umdeuten(q[1]))+q[2:] if q[0] in(EXV,EXE) else k
    def darin(s,L):
        """alle Formen, aus denen die Formen L gerechnet sind"""
        z={i:q for q,i in s.nr.items()};S=set();st=list(L)
        while st:
            k=st.pop()
            if k in S: continue
            S.add(k);q=z[k]
            if q[0] in('gleich','lies',EXV,EXE): st+=[x for x in q[1:] if isinstance(x,int)]
            elif q[0] not in('wert','fest'): st+=[x[0] for x in q[2:] if x[0]!='x']
        return S
def fest_gelesen(m,e):
    """Lesung aus dem Konstantenspeicher: gleiche Adresse, gleicher Wert"""
    v=e.teile[0][1]
    if e.teile[-1]!=('x',0): return False
    while True:
        t=m.wt[v][1]
        if t is not None and t>=0: return m.typen[t][0]==8 and m.typen[t][1][1]==2
        e=m.d(v)
        if e is None or e.code!=GEP: return False
        v=e.teile[2][1]
def sammle(m,F,arm):
    """(Art der Lesungen, ihre Formen) eines Arms oder None, wenn dort noch etwas anderes steht. Griffe duerfen darin geladen werden, aber nur die der Lesungen"""
    art=set();L=set();G=set()
    for e in arm[:-1]:
        r=m.ruf(e) if e.code==CALL else None
        if r in GANZ: art.add('ganz');L.add(F(e.wert))
        elif r in KOMMA: art.add('komma');L.add(F(e.wert))
        elif e.code==LOAD and fest_gelesen(m,e): G.add(F(e.wert))
        elif e.code==PHI or not nd.rein(m,e): return None
    return (art.pop(),L) if len(art)==1 and G<=F.darin(L) else None
def finde(m,Z):
    """[(Kopf, Arm mit ganzen Zahlen, Arm mit Kommazahlen, Block dahinter)]"""
    B,nach,vor=bloecke(m);P=[];K=[]
    for i,b in enumerate(B):
        if b[-1].code!=BR or len(nach[i])!=2: continue
        x,y=nach[i]
        if x==y or vor[x]!=[i] or vor[y]!=[i] or len(nach[x])!=1 or nach[x]!=nach[y] or B[x][-1].code!=BR or B[y][-1].code!=BR or nach[x][0] in(i,x,y): continue
        if any(e.code==CALL and m.ruf(e) in KOMMA for e in B[x]+B[y]): K.append((i,x,y))
    F=Formen(m,{id(e):i for i,x,y in K for e in B[x]+B[y]})
    for i,x,y in K:
        p,q=sammle(m,F,B[x]),sammle(m,F,B[y])
        if p is None or q is None: Z['nein: mehr als Lesen']+=1;continue
        if {p[0],q[0]}!={'ganz','komma'}: continue
        if p[1]!=q[1]: Z['nein: andere Stelle']+=1;continue
        j=nach[x][0];gut=True
        for e in B[j]:
            if e.code!=PHI: break
            T={e.teile[k+1][1]:e.teile[k][1] for k in range(1,len(e.teile)-1,2) if e.teile[k][0]=='s'}
            if T[x]!=T[y] and F.ohne_umdeuten(F(T[x]))!=F.ohne_umdeuten(F(T[y])): gut=False;break
        if not gut: Z['nein: andere Komponente']+=1;continue
        P.append((i,x,y,j) if p[0]=='ganz' else (i,y,x,j))
    return P,B,vor
def raute(m):
    Z=collections.Counter();N={m.ruf(e) for e in m.ein if e.code==CALL}
    if N.isdisjoint(GANZ) or N.isdisjoint(KOMMA): return Z
    P,B,vor=finde(m,Z)
    if not P: return Z
    ersatz={};weg=set();an={};offen=[]                             # an[Block] = Block, an dessen Ende seine Anweisungen jetzt stehen
    wo=lambda b: wo(an[b]) if b in an else b
    for i,g,k,j in P:
        Z['weg']+=1;Z['lesungen']+=sum(e.code==CALL and m.ruf(e) in GANZ for e in B[g]);weg.add(k)
        offen+=[v for e in B[k]+B[i][-1:] for v in e.werte()]
        if sorted(vor[j])==sorted((g,k)):                          # dahinter kommt nur, wer hier durchging: alles in einen Block
            n=0
            while B[j][n].code==PHI: e=B[j][n];ersatz[e.wert]=next(e.teile[q][1] for q in range(1,len(e.teile)-1,2) if e.teile[q+1][1]==g);n+=1
            B[j]=B[j][n:];an[j]=g;Z['verschmolzen']+=1
        else:
            for e in B[j]:
                if e.code!=PHI: break
                T=e.teile;e.teile=T[:1]+[t for q in range(1,len(T)-1,2) if T[q+1][1]!=k for t in T[q:q+2]]+(T[-1:] if len(T)%2==0 else []);e.neu=True
        an[g]=i
    L=[[] for _ in B]
    for b in range(len(B)):
        if b in an or b in weg: continue
        L[b]=B[b]
    kette={}                                                        # Kopf -> was in dieser Reihenfolge angehaengt wird
    for i,g,k,j in P: kette[i]=(g,j if an.get(j)==g else None)
    for b in range(len(B)):
        if b in an or b in weg: continue
        x=b
        while x in kette:
            g,j=kette[x];L[b]=L[b][:-1]+B[g]
            if j is None: break
            L[b]=L[b][:-1]+B[j];x=j
    nr={};neu=[]
    for b in range(len(B)):
        if b not in an and b not in weg: nr[b]=len(neu);neu.append(L[b])
    def ziel(v):
        while v in ersatz: v=ersatz[v]
        return v
    m.ein=[]
    for b in neu:
        for e in b:
            T=[(t[0],ziel(t[1]))+tuple(t[2:]) if t[0] in('v','t','s') else t for t in e.teile]
            if e.code==BR: T=[('x',nr[t[1]]) if t[0]=='x' else t for t in T]
            elif e.code==SWI: T=[('x',nr[t[1]]) if k>=2 and k%2==0 else t for k,t in enumerate(T)]
            elif e.code==PHI: T=[('x',nr[wo(t[1])]) if t[0]=='x' and k and T[k-1][0]=='s' else t for k,t in enumerate(T)]
            if T!=e.teile: e.teile=T;e.neu=True
            m.ein.append(e)
    m.bloecke=len(neu);Z['tot']=tot(m,offen);return Z
def tot(m,offen):
    """was nur fuer die Frage nach dem Format und fuer die gestrichenen Lesungen gerechnet wurde"""
    U=collections.Counter(v for e in m.ein for v in e.werte());da={id(e) for e in m.ein};W=set()
    while offen:
        v=offen.pop();e=m.d(v)
        if e is None or U[v] or id(e) not in da or id(e) in W or not(nd.rein(m,e) or e.code==PHI or e.code==LOAD and e.teile[-1]==('x',0)): continue
        W.add(id(e))
        for x in e.werte(): U[x]-=1;offen.append(x)
    m.ein=[e for e in m.ein if id(e) not in W];return len(W)
