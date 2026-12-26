# SPDX-License-Identifier: GPL-3.0-or-later
"""irspur.py: "Wert der ersten Spur" streichen, wo der Wert in allen Spuren der Gruppe beweisbar gleich ist. Nur Pixelprogramme; kein Bit am Ergebnis aendert sich.

Woher: Der urspruengliche Shader-Uebersetzer holt gemeinsame Werte in ein Rechenwerk fuer die ganze Gruppe, auch wenn sie in allen Spuren schon gleich sind. Apples Karten haben dieses
Rechenwerk nicht; dort kostet es nur: Helferabfrage, Spurliste, erste Spur suchen, Austausch, Auswahl.

Beweis: x ist in allen Spuren gleich, die an dieser Stelle zusammen laufen (ohne Helfer-Bildpunkte). Dann ist "x der ersten Spur" = x. Helfer behalten in unserer Uebersetzung ohnehin ihr eigenes x.
Gleich ist, was nur aus Festwerten, aus Gruppenergebnissen (simd_or, simd_min, erste Spur ...) und aus Lesungen an gleicher Adresse gerechnet wird. An Stellen, wo Spuren mit verschiedenem Weg
wieder zusammenkommen, gilt ein Wert nur als gleich, wenn jeder Weg denselben Wert bringt. Werte aus Schleifen, die Spuren zu verschiedener Zeit verlassen, gelten danach als verschieden.
Im Zweifel: verschieden, dann bleibt alles, wie es ist."""
import collections
import heapq

import irhalb as ip
import irneed as nd
from irlocker import BIN,CAST,GEP,SEL,BR,PHI,LOAD,STORE,CALL
GRUPPE=('air.simd_or.','air.simd_and.','air.simd_xor.','air.simd_min.','air.simd_max.','air.simd_sum.','air.simd_product.','air.simd_any','air.simd_all','air.simd_ballot','air.simd_broadcast_first','air.simd_vote')
HELFER='air.simd_is_helper_thread'
class Schleifen:
    def __init__(s,f):
        s.f=f;K=collections.defaultdict(set)
        for u in range(f.N):
            if u not in f.pos: continue
            for h in f.nach[u]:
                if f.dom(h,u):                                                      # Rueckkante u -> h
                    S=K[h];S.add(h);st=[u]
                    while st:
                        x=st.pop()
                        if x in S: continue
                        S.add(x);st+=[p for p in f.vor[x] if p in f.pos]
        s.L=sorted(K.items(),key=lambda q:len(q[1]));s.innen=[None]*f.N;s.eltern={}
        for i,(h,S) in enumerate(s.L):
            for b in S:
                if s.innen[b] is None: s.innen[b]=i
            s.eltern[i]=next((j for j in range(i+1,len(s.L)) if h in s.L[j][1]),None)
        s.kettet=[[] for _ in range(f.N)]
        for b in range(f.N):
            i=s.innen[b]
            while i is not None: s.kettet[b].append(i);i=s.eltern[i]
def zusammen(f,s,anfang,i):
    """Wo treffen sich Wege wieder, die bei "anfang" [(Block, Marke)] auseinandergehen? i = innerste Schleife des Sprungs. Liefert (Treffpunkte, verlassen?)"""
    kopf,S=s.L[i] if i is not None else (None,None);marke={};treff=set();aus=False;km=None;h=[];drin=set()
    def kante(z,k):
        nonlocal aus,km
        if S is not None and z not in S: aus=True;return
        if S is not None and z==kopf:
            if km is None: km=k
            elif km!=k: treff.add(kopf)
            return
        if z not in marke: marke[z]=k
        elif marke[z]==k: return
        else:
            treff.add(z)
            if marke[z]==('t',z): return
            marke[z]=('t',z)
        if z not in drin: drin.add(z);heapq.heappush(h,(f.pos[z],z))
    for z,k in anfang: kante(z,k)
    while h:
        _,k=heapq.heappop(h);drin.discard(k)
        if not h and km is None and not aus: break                                  # alle Wege sind hier wieder beisammen
        for z in f.nach[k]: kante(z,marke[k])
    return treff,aus
def verschieden(m,mitgeraet=True,nur_gelesen=lambda e:False):
    """Menge der Werte, die in den zusammen laufenden Spuren (ohne Helfer) verschieden sein koennen; dazu Fluss, Schleifen und die Schleifen mit ungleichem Verlassen.
    nur_gelesen(Lesung): Speicher, in den waehrend des Programms sicher niemand schreibt, auch wenn es sonst irgendwohin schreibt"""
    f=nd.Fluss(m);s=Schleifen(f);D=set();J=set();LA=set();fertig=set()
    schreibt=any(e.code in(59,46,45) or e.code==STORE and ip.raum(m,e.teile[0][1]) in(1,3,None) or e.code==CALL and any(x in m.ruf(e) for x in('write','atomic','fence')) for e in m.ein)
    for i,w in enumerate(m.wt):
        if w[0]=='arg' and not(w[1] is not None and w[1]>=0 and m.typen[w[1]][0]==8): D.add(i)
    helfer={e.wert for e in m.ein if e.code==CALL and m.ruf(e).startswith(HELFER)}
    B=[[] for _ in range(f.N)]
    for e in m.ein: B[f.blk[id(e)]].append(e)
    def anders(v,b):
        """v, benutzt in Block b"""
        if v in D: return True
        d=f.ort.get(v)
        return d is not None and any(i in LA and b not in s.L[i][1] for i in s.kettet[d])
    def neu(e,b):
        c=e.code
        if c==PHI:
            Q=[(e.teile[i][1],e.teile[i+1][1]) for i in range(1,len(e.teile)-1,2) if e.teile[i][0]=='s'];W={v for v,_ in Q if v!=e.wert}
            if any(anders(v,p) or anders(v,b) for v,p in Q if v!=e.wert): return True      # b: auch ein phi, das einen Wert nur aus der Schleife hinaustraegt, benutzt ihn dahinter
            return b in J and len(W)>1
        if c==CALL:
            r=m.ruf(e);A=m.args(e)
            if r.startswith(HELFER) or r.startswith(GRUPPE): return False
            if r.startswith(('air.simd_shuffle.','air.simd_broadcast.')): return anders(A[1],b)
            if nd.rein(m,e) or r.startswith('llvm.') and not r.startswith('llvm.lifetime') or r.startswith(('air.convert.','air.extract_bits','air.insert_bits','air.ctz','air.clz','air.popcount','air.reverse_bits','air.min.','air.max.','air.abs','air.mul_hi','air.unpack','air.pack')): return any(anders(v,b) for v in A)
            if r.startswith('air.read_') and not schreibt or r.startswith(('air.get_',)): return any(anders(v,b) for v in A)
            return True
        if c==LOAD:
            q=ip.raum(m,e.teile[0][1])
            return not(q==2 or q==1 and mitgeraet and not schreibt or nur_gelesen(e)) or anders(e.teile[0][1],b)
        if c==SEL and e.teile[2][1] in helfer: return anders(e.teile[1][1],b)
        if c==GEP or nd.rein(m,e): return any(anders(v,b) for v in e.werte())
        return True
    while True:
        n=(len(D),len(J),len(LA))
        for b in f.rpo:
            for e in B[b]:
                if e.wert is not None and e.wert not in D and neu(e,b): D.add(e.wert)
            t=f.enden[b]
            if b in fertig or len(f.nach[b])<2 or not any(anders(v,b) for v in t.werte()[:1 if t.code==BR else None]): continue
            fertig.add(b);i=s.innen[b];A=[(z,z) for z in f.nach[b]]
            while True:
                T,aus=zusammen(f,s,A,i);J|=T
                if not aus: break
                LA.add(i);S=s.L[i][1];A=[(z,('k',p)) for p in sorted(S) for z in f.nach[p] if z not in S];i=s.eltern[i]
        if n==(len(D),len(J),len(LA)): break
    return D,f,s,LA,anders,helfer
def spur(m):
    Z=collections.Counter()
    if m.art!='Fragment' or not any(e.code==CALL and m.ruf(e).startswith('air.simd_') for e in m.ein): return Z
    D,f,s,LA,anders,helfer=verschieden(m);K={}
    def nicht_helfer(v):
        e=m.d(v);return e is not None and e.code==BIN and e.teile[2][1]==12 and (e.teile[0][1] in helfer and m.konst.get(e.teile[1][1],(0,0))[1]&1 or e.teile[1][1] in helfer and m.konst.get(e.teile[0][1],(0,0))[1]&1)
    def erste(v,b):
        """v = Nummer der ersten laufenden Spur, die kein Helfer ist (in Block b bestimmt)"""
        e=m.d(v)
        while e is not None and e.code==CAST and e.teile[2][1] in(0,1): e=m.d(e.teile[0][1])
        if e is None or not m.ruf(e).startswith('air.ctz.') or f.blk[id(e)]!=b: return False
        q=m.d(m.args(e)[0])
        while q is not None and q.code==CAST and q.teile[2][1] in(0,1): q=m.d(q.teile[0][1])
        if q is None or not m.ruf(q).startswith('air.simd_ballot') or f.blk[id(q)]!=b: return False
        return nicht_helfer(m.args(q)[0])
    for e in m.ein:
        b=f.blk[id(e)]
        if e.code==SEL and e.teile[2][1] in helfer:
            q=m.d(e.teile[1][1])
            if q is None or not m.ruf(q).startswith('air.simd_shuffle.'): continue
            Z['tausch']+=1
            if m.args(q)[0]!=e.teile[0][1]: Z['anderer_wert']+=1;continue
            if f.blk[id(q)]==b and erste(m.args(q)[1],b) and not anders(e.teile[0][1],b): K[e.wert]=e.teile[0][1];Z['weg']+=1
    if K:
        ip.ersetze(m,K);Z['tot']=ip.tot(m)
        n=0
        while True:                                                                 # Reste ohne Leser: Spurliste, Helferabfrage
            L=set()
            for e in m.ein: L.update(e.werte())
            W={id(e) for e in m.ein if e.code==CALL and e.wert is not None and e.wert not in L and m.ruf(e).startswith(('air.simd_shuffle.','air.simd_ballot','air.simd_is_helper','air.simd_broadcast_first','air.ctz.'))}
            if not W: break
            n+=len(W);m.ein=[e for e in m.ein if id(e) not in W];ip.tot(m)
        Z['reste']=n
    return Z
