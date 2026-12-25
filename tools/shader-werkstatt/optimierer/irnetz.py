# SPDX-License-Identifier: GPL-3.0-or-later
"""irnetz.py: Ballast der Uebersetzung in Mesh-Programmen weg. Hinter "zahl", vor "konst". Es aendert sich kein Dreieck, keine Ecke, keine Zahl.

  leer   die Uebersetzung legt zuerst in JEDES Dreieck (0,0,0). Seit "zahl" meldet das Programm genau N Dreiecke an, und jede Spur i < N schreibt ihr Dreieck danach selbst.
         Beweis je Programm: der Block mit dem echten Schreiben wird von JEDER Spur i < N erreicht (jede Verzweigung auf dem Weg folgt aus i < N oder ist fest). Fehlt der Beweis, bleibt das leere Dreieck stehen.
  spur   die Nummer der Spur wird mit Bitmasken nachgebaut. Fuer alle Spuren ausgerechnet ist das Ergebnis die Spurnummer selbst: dann steht dort die Spurnummer.
  fest   Bedingungen, die nie oder immer gelten (z. B. "7-Bit-Zahl > 127"), werden zur festen Zahl. Was dahinter liegt, faellt weg."""
import collections

import irsprung as sp
import irzahl as zl
from irlocker import BIN,CAST,SEL,CMP,BR,CALL
SPUREN=zl.SPUREN
def zahlkonst(m,typ,w):
    """Nummer einer ganzen Zahl als Festwert (vorhanden oder neu)"""
    if typ==m.i1: return sp.bitkonst(m,w)
    for v,k in m.konst.items():
        if m.wt[v][1]==typ and k==(7,w): return v
    m.wt.append(('konst',typ));v=len(m.wt)-1;m.konst[v]=(7,w);m.__dict__.setdefault('neukonst',[]).append((v,typ,4 if w else 2,[w<<1] if w else []));return v
class Fest:
    """Werte, die fuer jede Spur und jede Eingabe dieselbe Zahl sind"""
    def __init__(s,S): s.S=S;s.m=S.m;s.memo={}
    def __call__(s,v):
        if v in s.memo: return s.memo[v]
        s.memo[v]=None;r=s._f(v);s.memo[v]=r;return r
    def _f(s,v):
        m,S=s.m,s.S;w=S.breite(v)
        if w is None: return None
        M=(1<<w)-1;k=m.konst.get(v)
        if k is not None: return k[1]&M if k[0]==7 else None
        L=S.spurwert(v)
        if L is not None and len(set(L))==1: return L[0]
        e=m.d(v)
        if e is None: return None
        if e.code==CMP:
            x,y,p=e.teile[0][1],e.teile[1][1],e.teile[2][1];wa=S.breite(x)
            if not wa: return None
            a,b=s(x),s(y)
            if a is not None and b is not None: return int(zl.vergl(p,a,b,wa))
            if b is None and a is not None and p in zl.TAUSCH: x,y,p,a,b=y,x,zl.TAUSCH[p],b,a
            if b is None: return None
            h=S.hoechstens(x)                                    # 0 <= x <= h
            if p==34: return 0 if h<=b else None
            if p==35: return 0 if h<b else 1 if b==0 else None
            if p==36: return 1 if h<b else 0 if b==0 else None
            if p==37: return 1 if h<=b else None
            if p==32: return 0 if b>h else None
            if p==33: return 1 if b>h else None
            return None
        if e.code==BIN:
            a,b=s(e.teile[0][1]),s(e.teile[1][1]);o=e.teile[2][1]
            if a is not None and b is not None:
                f={0:lambda x,y:x+y,1:lambda x,y:x-y,2:lambda x,y:x*y,7:lambda x,y:x<<y if y<w else None,8:lambda x,y:x>>y if y<w else None,10:lambda x,y:x&y,11:lambda x,y:x|y,12:lambda x,y:x^y}.get(o);r=f(a,b) if f else None
                return None if r is None else r&M
            if o==10 and 0 in(a,b): return 0
            if o==11 and M in(a,b): return M
            return None
        if e.code==CAST:
            a=s(e.teile[0][1]);wa=S.breite(e.teile[0][1]);o=e.teile[2][1]
            if a is None or not wa: return None
            if o in(0,1): return a&M
            if o==2: return (a-(1<<wa) if a>>(wa-1)&1 else a)&M
            return None
        if e.code==SEL:
            c=s(e.teile[2][1]);a,b=s(e.teile[0][1]),s(e.teile[1][1])
            if c is not None: return a if c else b
            return a if a is not None and a==b else None
        if e.code==CALL and m.ruf(e).startswith('air.simd_broadcast_first'): return s(m.args(e)[0])
        return None
def netz(m):
    Z=collections.Counter()
    if m.art!='Mesh' or not m.einfach: return Z
    try: R=m.rollen()
    except zl.Nein: Z['bleibt']=1;return Z
    S=zl.Sicht(m,R);F=Fest(S);spur=[S.arg0+i for i,n in R.items() if n in zl.SPUR_ARG];spur=spur[0] if len(set(m.wt[v][1] for v in spur))==1 and spur else None
    if spur is None or getattr(m,'faeden',SPUREN)!=SPUREN: Z['bleibt']=1;return Z
    # die Spurnummer steht oft zweimal in der Liste der Eingaben: die erste nehmen
    A=[e for e in m.ein if e.code==CALL and m.ruf(e)=='air.set_primitive_count_mesh'];I=[e for e in m.ein if e.code==CALL and m.ruf(e)=='air.set_index_mesh'];weg=set()
    if len(A)==1 and m.args(A[0])[1] not in m.konst:
        y=m.args(A[0])[1];N={y};e=m.d(y)
        if e is not None and e.code==SEL:                        # min(N,128), so schreibt es irzahl
            a,b,c=e.teile[0][1],e.teile[1][1],m.d(e.teile[2][1])
            if m.konst.get(b,(0,0))[1]==SPUREN and c is not None and c.code==CMP and c.teile[2][1]==36 and c.teile[0][1]==a and c.teile[1][1]==b: N.add(a)
        voll=list(range(SPUREN))
        def folgt(c,soll,t=0):
            """gilt c == soll fuer jede Spur i < N ?"""
            f=F(c)
            if f is not None: return bool(f)==soll
            e=m.d(c)
            if e is None or t>20: return False
            if e.code==CMP:
                x,z,p=e.teile[0][1],e.teile[1][1],e.teile[2][1]
                if z in N or x in N:
                    if x in N: x,z,p=z,x,zl.TAUSCH.get(p)
                    return S.spurwert(x)==voll and (p==36 and soll or p==35 and not soll)
                return False
            if e.code==BIN and S.breite(c)==1:
                a,b,o=e.teile[0][1],e.teile[1][1],e.teile[2][1]
                if o==12:
                    for x,z in((a,b),(b,a)):
                        f=F(z)
                        if f is not None: return folgt(x,soll!=bool(f),t+1)
                    return False
                if o==10: return folgt(a,True,t+1) and folgt(b,True,t+1) if soll else folgt(a,False,t+1) or folgt(b,False,t+1)
                if o==11: return folgt(a,True,t+1) or folgt(b,True,t+1) if soll else folgt(a,False,t+1) and folgt(b,False,t+1)
            if e.code==SEL and S.breite(c)==1:
                a,b,q=e.teile[0][1],e.teile[1][1],e.teile[2][1];fa,fb=F(a),F(b)
                if fa==1: return folgt(q,True,t+1) or folgt(b,True,t+1) if soll else folgt(q,False,t+1) and folgt(b,False,t+1)          # q oder b
                if fb==0: return folgt(q,True,t+1) and folgt(a,True,t+1) if soll else folgt(q,False,t+1) or folgt(a,False,t+1)          # q und a
                return folgt(a,soll,t+1) and folgt(b,soll,t+1)
            return False
        def erreicht(b):
            """kommt jede Spur i < N in Block b?"""
            while b:
                d=S.idom(b)
                if d is None: return False
                if b not in S.pdom[d]:
                    e=m.ein[S.B[d][1]]
                    if e.code!=BR or S.vor[b]!=[d] or len(S.nach[d])!=2: return False
                    c=[t[1] for t in e.teile if t[0]=='v'][0]
                    if not folgt(c,S.nach[d][0]==b): return False
                b=d
            return True
        ort={id(e):i for i,e in enumerate(m.ein)};leer=collections.defaultdict(list);echt=collections.defaultdict(list);gut=True
        for e in I:
            _,p,w=m.args(e);L=S.spurwert(p);j=next((j for j in range(3) if L==[3*i+j for i in range(SPUREN)]),None);q=S.spurwert(w)
            if j is None: gut=False;break
            (leer if q is not None and not any(q) else echt)[j].append(e)
        if gut:
            for j,L in leer.items():
                R_=[e for e in echt[j] if erreicht(S.blk[id(e)])]
                for e in L:                                      # das leere Schreiben muss vor dem echten kommen (sonst bliebe die 0 stehen)
                    b=S.blk[id(e)]
                    if any(b in S.dom[S.blk[id(r)]] and ort[id(e)]<ort[id(r)] for r in R_): weg.add(id(e))
        Z['leer_weg']+=len(weg);Z['leer_bleibt']+=sum(map(len,leer.values()))-len(weg)
    else: Z['ohne_zahl']=1
    # feste Bedingungen und nachgebaute Spurnummern ersetzen
    E={};voll=list(range(SPUREN));i32=m.wt[spur][1]
    for e in m.ein:
        v=e.wert
        if v is None or e.code not in(BIN,CAST,SEL,CMP,CALL): continue
        if S.breite(v) not in(1,32): continue
        f=F(v)
        if f is not None: E[v]=('k',m.wt[v][1],f);Z['fest']+=1
        elif m.wt[v][1]==i32 and S.spurwert(v)==voll: E[v]=('s',);Z['spur']+=1
    if not E and not weg: return Z
    def ziel(v):
        r=E.get(v)
        if r is None: return v
        return spur if r[0]=='s' else zahlkonst(m,r[1],r[2]-(1<<32) if r[1]!=m.i1 and r[2]>>31 else r[2]) if r[1]==m.i1 or not r[2]>>31 else v
    for e in m.ein:
        T=[(t[0],ziel(t[1]))+tuple(t[2:]) if t[0] in('v','t','s') and t[1] in E else t for t in e.teile]
        if T!=e.teile: e.teile=T;e.neu=True
    m.ein=[e for e in m.ein if id(e) not in weg];Z['weg']=sp.entruempeln(m)+len(weg);Z['programme']=1
    return Z
