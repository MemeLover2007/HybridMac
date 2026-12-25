# SPDX-License-Identifier: GPL-3.0-or-later
"""irhalb.py: "32-Bit-Kommazahl -> 16 Bit, zur Null abgeschnitten" mit der Umwandlung der Grafikkarte statt mit rund 25 Ganzzahlbefehlen, Bit fuer Bit gleich.

Unsere Uebersetzung baut diese Umwandlung in Ganzzahlen nach, weil es die Rundungsart "zur Null" auf Apples Karten nicht gibt.
Neu:  h = halb(x * 1)                   Umwandlung der Karte, naechste gerade Zahl. Die 1 kennt der Uebersetzer nicht (irknapp.undurchsichtig): Liest die Umwandlung
                                        eine Eingabe des Bildpunkts unmittelbar, rechnet er sonst schon die Zwischenwerte in 16 Bit, und das Ergebnis waere oft um 1 daneben
      zu weit = |h| > |x|               als Kommazahlen verglichen
      ergebnis = bits(h) - zu weit      ein Schritt zur Null, wenn weg von der Null gerundet wurde (macht auch aus "unendlich durch Ueberlauf" wieder die groesste Zahl)
Gleich fuer jede Zahl (beweis/beweis.m, halves: alle 2^32). Nicht-Zahlen bleiben Nicht-Zahlen, nur ihre Nutzbits koennen anders sein.

Die Stelle wird nicht am Aussehen erkannt, sondern nachgerechnet: Der ganze Teilbaum darf nur von x abhaengen und muss fuer alle Probewerte genau die abgeschnittene Zahl liefern.
Dazu die kleinen Helfer nutzer, ersetze, tot und raum, die auch irspur braucht."""
import collections
import random

import irknapp
import irneed as nd
from irlocker import Ein,BIN,CAST,GEP,SEL,CMP,PHI,LOAD,CALL
B32=0xffffffff
def abschneiden(x):
    """Sollwert: f32-Bits -> f16-Bits, zur Null gerundet; NaN bleibt NaN"""
    s=x>>16&0x8000;a=x&0x7fffffff
    if a>0x7f800000: return None
    if a==0x7f800000: return s|0x7c00
    e=a>>23
    if e==0: return s
    m=a&0x7fffff|0x800000                                   # Wert = m * 2^(e-150)
    if e>=143: return s|0x7bff
    if e>=113: return s|(e-112)<<10|(m>>13&0x3ff)
    k=126-e;return s|(m>>k if k<32 else 0)                    # Schritt der kleinsten Haelften: 2^-24
def proben():
    r=random.Random(7);P=[0,0x80000000,1,0x80000001,0x7fffff,0x800000,0x7f800000,0xff800000,0x477fdfff,0x477fe000,0x477fe001,0x477fefff,0x477ff000,0x47800000,0x7f7fffff,0xc77ff000,0x387fc000,0x38800000,0x387fffff,0x33000000,0x33000001,0x337fffff,0x33800000,0x33800001,0x3f800000,0xbf800000,0x3f801fff,0x3f802000]
    for e in range(96,146):
        for _ in range(6): P.append(r.getrandbits(1)<<31|e<<23|r.getrandbits(23))
    return P+[r.getrandbits(32) for _ in range(80)]
PROBEN=proben()
def rechne(m,v,x,X,merk):
    """Wert von v (ganze Zahl), wenn x das Bitmuster X hat; None = haengt von etwas anderem ab"""
    if v==x: return X
    if v in merk: return merk[v]
    if v in m.konst: return m.konst[v][1]&B32 if m.konst[v][0]==7 else None
    e=m.d(v)
    if e is None: return None
    f=lambda w: rechne(m,w,x,X,merk);r=None
    if e.code==BIN and e.typ in m.i32:
        a=f(e.teile[0][1]);b=f(e.teile[1][1]);o=e.teile[2][1]
        if a is not None and b is not None: r={0:a+b,1:a-b,2:a*b,7:a<<(b&31),8:a>>(b&31),10:a&b,11:a|b,12:a^b}.get(o) if not(o in(7,8) and b>31) else None
        if r is not None: r&=B32
    elif e.code==CMP:
        a=f(e.teile[0][1]);b=f(e.teile[1][1])
        if a is not None and b is not None: r={32:a==b,33:a!=b,34:a>b,35:a>=b,36:a<b,37:a<=b}.get(e.teile[2][1]);r=None if r is None else int(r)
    elif e.code==SEL:
        c=f(e.teile[2][1])
        if c is not None: r=f(e.teile[0][1] if c else e.teile[1][1])
    elif e.code==CALL and m.ruf(e) in('llvm.umin.i32','llvm.umax.i32'):
        a=[f(q) for q in m.args(e)]
        if None not in a: r=min(a) if 'umin' in m.ruf(e) else max(a)
    merk[v]=r;return r
def umstellen(m):
    Z=collections.Counter();K=[v for v,k in m.konst.items() if k[0]==7 and k[1]&B32==0x38800000]
    if not K: return Z
    U=collections.defaultdict(list)
    for e in m.ein:
        for v in e.werte(): U[v].append(e)
    N=[];eins=irknapp.undurchsichtig(m,0x3f800000,N)
    if eins is None: Z['kein_zeiger']+=1;return Z
    betrag=next((e for e in m.ein if m.ruf(e)=='air.fast_fabs.f32'),None)
    if betrag is not None: i=next(i for i,t in enumerate(betrag.teile) if t[0]=='t');kopf=[betrag.teile[0],('x',betrag.teile[1][1]&~(1<<17)),betrag.teile[i-1],betrag.teile[i]]
    halb=next((i for i,t in enumerate(m.typen) if t[0]==10),None);i16=next((i for i,t in enumerate(m.typen) if t[0]==7 and t[1]==[16]),None);f32=m.f32[0] if m.f32 else None;i32=m.i32[0]
    maske=next((v for v,k in m.konst.items() if k[0]==7 and k[1]&B32==0x7fffffff and m.wt[v][1] in m.i32),None);NEU=collections.defaultdict(list)
    for e in list(m.ein):
        if e.code!=CMP or e.teile[1][1] not in K or e.teile[2][1]!=36: continue
        Z['anker']+=1;a=m.d(e.teile[0][1])
        if not m.bin_(a,10) or maske is None or maske not in a.werte(): Z['anderer_aufbau']+=1;continue
        x=next(v for v in a.werte() if v!=maske)
        if halb is None or i16 is None or f32 is None or m.i1 is None: Z['typ_fehlt']+=1;continue
        # vom Anker nach unten: jedes ODER, das nur noch von x abhaengt und den Sollwert liefert
        st=[e.wert];ges=set(st);ziel=[]
        while st:
            for q in U[st.pop()]:
                if q.wert is None or q.wert in ges or q.code not in(SEL,BIN): continue
                ges.add(q.wert);st.append(q.wert)
                if q.code==BIN and q.teile[2][1]==11 and q.typ in m.i32: ziel.append(q)
        gut=[]
        for q in ziel:
            ok=True
            for X in PROBEN:
                s=abschneiden(X)
                if s is None: continue
                if rechne(m,q.wert,x,X,{})!=s: ok=False;break
            if ok and all((lambda w: w is not None and w&0x7c00==0x7c00 and w&0x3ff and w>>16==0)(rechne(m,q.wert,x,X,{})) for X in(0x7fc00000,0xffc00001,0x7f800001,0x7fffffff)): gut.append(q)
        if not gut: Z['kein_abschneiden']+=1;continue
        for q in gut:
            def neu(code,teile,t): c=Ein(code,teile,typ=t);c.wert=len(m.wt);m.wt.append(('ein',t));m.defs[c.wert]=c;NEU[id(q)].append(c);return c.wert
            f=m.bits(x)
            if f is None or m.wt[f][1]!=f32: f=neu(CAST,[('t',x),('x',f32),('x',11)],f32)
            p=neu(BIN,[('t',f),('v',eins),('x',2)],f32);h=neu(CAST,[('t',p),('x',halb),('x',7)],halb);z=neu(CAST,[('t',h),('x',f32),('x',8)],f32)
            g=neu(CAST,[('t',h),('x',i16),('x',11)],i16)
            if betrag is not None:
                ruf=lambda v: neu(CALL,kopf+[('v',v)],f32)
                w=neu(CMP,[('t',ruf(z)),('v',ruf(f)),('x',2)],m.i1)
            else:
                b=neu(CAST,[('t',z),('x',i32),('x',11)],i32);b=neu(BIN,[('t',b),('v',maske),('x',10)],i32);w=neu(CMP,[('t',b),('v',a.wert),('x',34)],m.i1)
            w=neu(CAST,[('t',w),('x',i16),('x',1)],i16);r=neu(BIN,[('t',g),('v',w),('x',1)],i16)
            q.code=CAST;q.teile=[('t',r),('x',i32),('x',1)];q.neu=True;Z['umgebaut']+=1
    irknapp.setze_ein(m,N,NEU)
    return Z
def nutzer(m):
    U=collections.defaultdict(list)
    for e in m.ein:
        for v in dict.fromkeys(e.werte()): U[v].append(e)
    return U
def ersetze(m,karte):
    """alle Benutzungen von v durch karte[v] (Ketten werden aufgeloest)"""
    def z(v):
        while v in karte: v=karte[v]
        return v
    n=0
    for e in m.ein:
        T=[(t[0],z(t[1]))+tuple(t[2:]) if t[0] not in('x','a') and t[1] in karte else t for t in e.teile]
        if T!=e.teile: e.teile=T;e.neu=True;n+=1
    return n
def tot(m):
    """nie gelesene Rechnungen ohne Wirkung weg"""
    n=0
    while 1:
        U=set()
        for e in m.ein: U.update(e.werte())
        w={id(e) for e in m.ein if e.wert is not None and e.wert not in U and (nd.rein(m,e) or e.code in(PHI,LOAD) and e.teile[-1]!=('x',1) or e.code==CALL and m.ruf(e).startswith(('air.quad_shuffle','air.quad_broadcast')))}
        if not w: return n
        n+=len(w);m.ein=[e for e in m.ein if id(e) not in w]
def raum(m,v):
    while True:
        x=m.wt[v][1]
        if m.wt[v][0]=='global': return 3
        if x is not None and x>=0: return m.typen[x][1][1] if m.typen[x][0]==8 else None
        e=m.d(v)
        if e is None: return None
        if e.code==19: return 0
        if e.code!=GEP: return None
        v=next(q[1] for q in e.teile if q[0]!='x')
def halb(m):
    Z=umstellen(m);Z['tot']=tot(m);return Z
