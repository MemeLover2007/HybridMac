# SPDX-License-Identifier: GPL-3.0-or-later
"""irlicht.py: Listen als Bitmaske: jede Spur nimmt ihren eigenen naechsten Eintrag, statt bei jedem Eintrag der ganzen Gruppe zu warten. Nur Rechenprogramme; kein Bit am Ergebnis aendert sich.

Woher: Jede Spur hat eine Maske "meine" (ein Bit je Lampe, die sie trifft). Die Konsole geht die Lampen fuer die ganze Gruppe gemeinsam durch:
    rest = ODER aller Masken
    solange rest:  alle = rest der ersten Spur;  bit = unterstes Bit von alle;  wenn meine & bit: Koerper(Nummer des Bits);  rest = alle ^ bit
Trifft jede Spur andere Lampen, rechnet die Gruppe den ganzen Koerper fuer jede Lampe der VEREINIGUNG, und die meisten Spuren sehen zu. Danach:
    offen = meine
    ...            treffer = alle & offen;  wenn treffer: Koerper(Nummer des untersten Bits von treffer);  offen = treffer ohne dieses Bit
Der Koerper laeuft nur noch so oft, wie die Spur mit den MEISTEN Lampen braucht. Die uebrigen Runden sind leer. Unser Uebersetzer kann das schon, laesst aber viele Schleifen aus.

Beweis. Die Zahl der Runden und alles, was alle Spuren gemeinsam steuert (rest, alle, bit, Rundenzaehler), bleibt. In Runde t hat "alle" die untersten t Bits der Vereinigung verloren, und
der t-te Eintrag einer Spur steht nie vor dem t-ten Eintrag der Vereinigung. Also findet jede Spur jeden ihrer Eintraege noch vor, bevor die Schleife endet, und zwar in derselben
aufsteigenden Reihenfolge. Damit das genuegt, muss eine Runde ohne Treffer nichts am Zustand der Spur aendern, und der Koerper darf ausser diesem Zustand, der Nummer und Werten von vor der
Schleife nichts sehen: nicht rest, alle, bit oder den Zaehler, nichts von anderen Spuren, und er darf nichts schreiben. Genau das prueft plan(); im Zweifel bleibt die Schleife, wie sie ist.
Einzige Ausnahme: "Wert der ersten Spur" im Koerper. Bisher rechnen dort alle Spuren dieselbe Lampe. Ist der Wert nur aus der Nummer und aus Werten gerechnet, die in allen Spuren gleich
sind, dann ist er in jeder Spur schon der eigene, und die Frage nach der ersten Spur entfaellt. Speicher zaehlt dabei als gleich, wenn das Programm durch diesen Zeiger nie schreibt: Direct3D
verbietet, dieselben Daten im selben Aufruf zu schreiben und als Eingabe zu lesen.

Wie viel es bringt, haengt daran, wie verschieden die Masken der Spuren sind. Haben alle dieselbe, bringt es nichts und kostet je Runde drei Befehle."""
import collections
import re

import irneed as nd
import irspur
import irsprung
from irlocker import BIN,CAST,SEL,CMP,GEP,BR,SWI,PHI,LOAD,CALL,Ein
from irexakt3 import raum
ALLE=0xffffffff
ERSTE='air.simd_broadcast_first.'
RECHNET=re.compile(r'(air\.(convert|extract_bits|insert_bits|ctz|clz|popcount|reverse_bits|min|max|abs|mul_hi|unpack|pack|fast_|fma|fmin|fmax|isnan|isinf|sign|saturate|clamp|dot|rotate)|llvm\.(u|s)(min|max)|llvm\.(abs|fshl|fshr|ctpop|bswap|bitreverse|fabs|minnum|maxnum|fma|fmuladd|sqrt|floor|ceil|trunc))[._a-z0-9]')
LIEST=re.compile(r'air\.(read_(texture|depth|buffer)|gather_|get_|is_null)')
MUSTER=re.compile(r'air\.sample_')
RECHNEN={0:lambda a,b:a+b,1:lambda a,b:a-b,2:lambda a,b:a*b,7:lambda a,b:a<<b,8:lambda a,b:a>>b,10:lambda a,b:a&b,11:lambda a,b:a|b,12:lambda a,b:a^b}
class Nein(Exception): pass
def ganz(m,v):
    """Festwert einer ganzen Zahl, ohne Vorzeichen; sonst None"""
    q=m.konst.get(v);t=m.wt[v][1]
    if q is None or q[0]!=7 and q[1]!=0 or t is None or t<0 or m.typen[t][0]!=7: return None
    return q[1]&(1<<m.typen[t][1][0])-1
def breite(m,v): t=m.wt[v][1];return m.typen[t][1][0] if t is not None and t>=0 and m.typen[t][0]==7 else None
def rechne(o,a,b,n):
    if o not in RECHNEN or o in(7,8) and b>=n: return None
    return RECHNEN[o](a,b)&(1<<n)-1
def vergleiche(o,a,b,n):
    s=lambda x: x-(1<<n) if x>>n-1 else x
    return int({32:a==b,33:a!=b,34:a>b,35:a>=b,36:a<b,37:a<=b,38:s(a)>s(b),39:s(a)>=s(b),40:s(a)<s(b),41:s(a)<=s(b)}[o])
class Schleife:
    """eine Schleife ueber die Bits einer gemeinsamen Maske; plan() wirft Nein(Grund), wenn irgendetwas nicht sicher ist"""
    def __init__(s,w,h,L): s.w=w;s.m=w.m;s.f=w.f;s.h=h;s.L=L;s.tafeln={}
    def tafel(s,v,n=0):
        """Der Wert v fuer jedes unterste Bit 0 bis 31 von "alle" (alle ist nie 0), wenn er an nichts anderem haengt; sonst None"""
        if v in s.tafeln: return s.tafeln[v]
        m=s.m;k=ganz(m,v);r=None
        if k is not None: return [k]*32
        e=m.d(v)
        if e is None or n>12: return None
        if e.code==CALL:
            if m.ruf(e)=='air.ctz.i32' and m.args(e)[0]==s.alle: r=list(range(32))
        elif e.code==CMP and e.teile[2][1] in(32,33) and s.alle in(e.teile[0][1],e.teile[1][1]):
            if ganz(m,e.teile[1][1] if e.teile[0][1]==s.alle else e.teile[0][1])==0: r=[int(e.teile[2][1]==33)]*32
        elif e.code in(BIN,CMP) and breite(m,e.teile[0][1]):
            a,b=s.tafel(e.teile[0][1],n+1),s.tafel(e.teile[1][1],n+1)
            if a and b:
                r=[(rechne if e.code==BIN else vergleiche)(e.teile[2][1],x,y,breite(m,e.teile[0][1])) for x,y in zip(a,b)]
                if None in r: r=None
        elif e.code==SEL and breite(m,e.wert):
            a,b,c=(s.tafel(t[1],n+1) for t in e.teile[:3])
            if c and (a or not any(c)) and (b or all(c)): r=[(a if z else b)[i] for i,z in enumerate(c)]
        elif e.code==CAST and e.teile[2][1] in(0,1) and breite(m,e.wert):
            a=s.tafel(e.teile[0][1],n+1)
            if a: r=[x&(1<<breite(m,e.wert))-1 for x in a]
        s.tafeln[v]=r;return r
    def runden(s,v,n=0):
        """Der Wert v in Runde 0 bis 31, wenn er nur mitzaehlt; sonst None"""
        m=s.m;k=ganz(m,v)
        if k is not None: return [k]*32
        e=m.d(v)
        if e is None or n>6: return None
        if e.code==PHI and s.f.blk[id(e)]==s.h:
            a,z=s.w.wege(e,s.L);q=m.d(z);a=None if a is None else ganz(m,a)
            if a is None or q is None or q.code!=BIN or q.teile[2][1]!=0 or e.wert not in(q.teile[0][1],q.teile[1][1]): return None
            d=ganz(m,q.teile[1][1] if q.teile[0][1]==e.wert else q.teile[0][1])
            return None if d is None else [a+i*d&(1<<breite(m,v))-1 for i in range(32)]
        if e.code in(BIN,CMP) and breite(m,e.teile[0][1]):
            a,b=s.runden(e.teile[0][1],n+1),s.runden(e.teile[1][1],n+1)
            if a and b: r=[(rechne if e.code==BIN else vergleiche)(e.teile[2][1],x,y,breite(m,e.teile[0][1])) for x,y in zip(a,b)];return None if None in r else r
    def steuert(s,c,letzte,n=0):
        """Ausgang einer Bedingung hinter dem Koerper: letzte = ist "alle" gerade das eine Bit? None = haengt an etwas anderem"""
        m=s.m;k=ganz(m,c)
        if k is not None: return k
        e=m.d(c)
        if e is None or n>8: return None
        if e.code==CMP and e.teile[2][1] in(32,33):
            a,b=e.teile[0][1],e.teile[1][1]
            for x,y in((a,b),(b,a)):
                if x==s.alle and s.tafel(y)==s.BITS or x==s.rest_neu and ganz(m,y)==0: return int(letzte==(e.teile[2][1]==32))
        r=s.runden(c)
        if r and len(set(r))==1: return r[0]                       # die Notgrenze der Uebersetzung: hoechstens 32 Runden, sie greift nie
        if e.code==BIN and breite(m,c)==1 and e.teile[2][1] in(10,11,12):
            a,b=s.steuert(e.teile[0][1],letzte,n+1),s.steuert(e.teile[1][1],letzte,n+1);o=e.teile[2][1]
            if o==10 and 0 in(a,b): return 0
            if o==11 and 1 in(a,b): return 1
            return None if None in(a,b) else {10:a&b,11:a|b,12:a^b}[o]
    BITS=[1<<i for i in range(32)]
    def plan(s):
        m,f,w,h,L=s.m,s.f,s.w,s.h,s.L;K=w.B[h]
        A=[e for e in K if e.code==CALL and m.ruf(e).startswith(ERSTE) and breite(m,e.wert)==32]
        A=[e for e in A if (q:=m.d(m.args(e)[0])) is not None and q.code==PHI and f.blk[id(q)]==h]
        if len(A)!=1: raise Nein('keine gemeinsame Maske')
        s.alle=A[0].wert;rest=m.args(A[0])[0];s.rest_neu=None;ende=K[-1]
        if ende.code!=BR or len(f.nach[h])!=2: raise Nein('kein Sprung im Kopf')
        c=m.d(ende.werte()[0])
        if c is None or c.code!=CMP or c.teile[2][1] not in(32,33) or ganz(m,c.teile[1][1])!=0: raise Nein('Kopf fragt nichts')
        t=m.d(c.teile[0][1])
        if t is None or t.code!=BIN or t.teile[2][1]!=10 or f.blk[id(t)]!=h: raise Nein('Kopf fragt keine Maske')
        a,b=t.teile[0][1],t.teile[1][1];meine=b if s.tafel(a)==s.BITS else a if s.tafel(b)==s.BITS else None
        if meine is None: raise Nein('schon umgebaut oder andere Maske')
        if meine in m.konst or not w.vorher(meine,h,L): raise Nein('eigene Maske nicht fest')
        if len(w.nutz[t.wert])!=1 or len(w.nutz[c.wert])!=1 or f.blk[id(c)]!=h: raise Nein('Treffer anderswo benutzt')
        ja,nein=[x[1] for x in ende.teile[:2]]
        if c.teile[2][1]==32: ja,nein=nein,ja
        vor=[p for p in f.vor[h] if p not in L];rueck=[p for p in f.vor[h] if p in L]
        if len(vor)!=1 or len(rueck)!=1: raise Nein('mehrere Wege in den Kopf')
        vor,rueck=vor[0],rueck[0]
        # Koerper: alles hinter "ja", bis die Wege bei M wieder mit dem Weg ohne Treffer zusammenkommen
        M=nein;leer=h
        while len(w.B[M])==1 and w.B[M][0].code==BR and len(f.nach[M])==1 and f.vor[M]==[leer]: leer,M=M,f.nach[M][0]
        if f.vor[ja]!=[h] or ja==M: raise Nein('Koerper hat mehrere Eingaenge')
        R=set();st=[ja]
        while st:
            x=st.pop()
            if x==M or x in R: continue
            if x==h or x not in L or not f.nach[x]: raise Nein('Koerper verlaesst die Schleife')
            R.add(x);st+=f.nach[x]
        if M not in L or M==h or any(p not in R|{h} for x in R for p in f.vor[x]) or any(p not in R|{leer} for p in f.vor[M]): raise Nein('Koerper nicht geschlossen')
        s.R=R;s.ja=ja;s.rueck=rueck;s.vor=vor;s.t=t;s.meine=meine
        # gemeinsame Steuerung: rest ist nie 0 und verliert je Runde genau das unterste Bit; hinter dem Koerper entscheidet nur, ob noch etwas uebrig ist
        r0,r1=w.wege(m.d(rest),L);e=m.d(r1)
        if e is None or e.code!=BIN or e.teile[2][1]!=12 or not any(x==s.alle and s.tafel(y)==s.BITS for x,y in((e.teile[0][1],e.teile[1][1]),(e.teile[1][1],e.teile[0][1]))): raise Nein('rest anders gerechnet')
        s.rest_neu=r1
        if not ganz(m,r0) and not any(w.nicht_null(q,g,r0) for q,g in f.kante(vor,h)): raise Nein('rest vielleicht 0')
        for letzte in(True,False):
            x=M;n=0
            while x in L and x!=h:
                q=w.B[x][-1];n+=1
                if q.code!=BR or n>50: raise Nein('Steuerung hinter dem Koerper')
                if len(f.nach[x])==1: x=f.nach[x][0];continue
                g=s.steuert(q.werte()[0],letzte)
                if g is None: raise Nein('Ende haengt an etwas anderem')
                x=q.teile[0][1] if g else q.teile[1][1]
            if (x==h)==letzte: raise Nein('Ende anders als erwartet')
        # Zustand der Spur: ohne Treffer bleibt er, wie er ist, und niemand sonst in der Schleife sieht ihn an
        zustand=set();hinten=L-R-{h}
        for p in w.B[M]:
            if p.code!=PHI: break
            x=next(p.teile[i][1] for i in range(1,len(p.teile)-1,2) if p.teile[i+1][1]==leer);q=m.d(x)
            if not w.nutz[p.wert]: continue
            if q is None or q.code!=PHI or f.blk[id(q)]!=h or w.wege(q,L)[1]!=p.wert: raise Nein('Runde ohne Treffer aendert etwas')
            zustand.add(x)
            for u in w.nutz[p.wert]:
                if f.blk[id(u)] in L and u is not q: raise Nein('Zustand hinter dem Koerper benutzt')
            for u in w.nutz[x]:
                if u is not p and f.blk[id(u)] not in R: raise Nein('alter Zustand anderswo benutzt')
        for p in w.B[M]:
            if p.code!=PHI: break
            for i in range(1,len(p.teile)-1,2):                    # auch auf dem Weg aus dem Koerper darf nichts von der gemeinsamen Steuerung in den Zustand kommen
                x=p.teile[i][1];q=m.d(x)
                if p.teile[i+1][1] in R and w.nutz[p.wert] and q is not None and f.blk[id(q)]==h and x not in zustand: raise Nein('Zustand sieht die gemeinsame Steuerung')
        for x in hinten:
            for e in w.B[x]:
                if e.code not in(PHI,BIN,CMP,SEL,CAST,BR): raise Nein('Arbeit hinter dem Koerper')
        for e in K:
            if e.code not in(PHI,BIN,CMP,SEL,CAST,BR) and e is not A[0] and not(e.code==CALL and RECHNET.match(m.ruf(e))): raise Nein('Arbeit im Kopf')
        # Koerper
        s.nummer=set();s.erste=[]
        for x in sorted(R):
            for e in w.B[x]:
                for v in dict.fromkeys(e.werte()):
                    d=m.d(v)
                    if d is None or f.blk[id(d)]!=h or v in zustand: continue
                    if s.tafel(v)==list(range(32)): s.nummer.add(v)
                    else: raise Nein('Koerper sieht die gemeinsame Steuerung')
                if e.code==CALL:
                    r=m.ruf(e)
                    if r.startswith(ERSTE): s.erste.append(e)
                    elif MUSTER.match(r): w.muster(e)
                    elif not RECHNET.match(r) and not LIEST.match(r): raise Nein('Ruf '+r.split('.',1)[-1].split('.')[0])
                elif e.code==LOAD:
                    if irsprung.fluechtig(m,e): raise Nein('fluechtige Lesung')
                elif e.code not in(PHI,BR,SWI,GEP) and not nd.rein(m,e) and e.code!=BIN: raise Nein('Wirkung im Koerper')
        for v in s.nummer:
            for u in w.nutz[v]:
                if f.blk[id(u)] not in R|{h}: raise Nein('Nummer anderswo benutzt')
        for e in s.erste:
            if w.verschieden(m.args(e)[0],f.blk[id(e)]): raise Nein('erste Spur: Wert nicht ueberall gleich')
        return s
    def baue(s):
        m=s.m;w=s.w;i32=m.wt[s.t.wert][1]
        def neu(code,teile): e=Ein(code,teile,None,None,i32);e.wert=len(m.wt);m.wt.append(('ein',i32));m.defs[e.wert]=e;return e
        eins=w.konstante(ALLE,i32);treffer=s.t.wert;ctz=next(e for e in w.B[s.h]+[x for b in w.B for x in b] if e.code==CALL and m.ruf(e)=='air.ctz.i32')
        i=next(i for i,q in enumerate(ctz.teile) if q[0]=='t')
        k=neu(CALL,ctz.teile[:i+1]+[('v',treffer),ctz.teile[i+2]])                          # im Koerper: Nummer des eigenen untersten Bits
        a=neu(BIN,[('t',treffer),('v',eins),('x',0)]);offen=neu(BIN,[('t',treffer),('v',a.wert),('x',10)])     # treffer & (treffer-1)
        p=neu(PHI,[('x',i32),('s',s.meine),('x',s.vor),('s',offen.wert),('x',s.rueck)])
        s.t.teile=[('t',s.alle),('v',p.wert),('x',10)];s.t.neu=True
        E={v:k.wert for v in s.nummer}
        for e in s.erste: E[e.wert]=m.args(e)[0]
        def ziel(v):
            while v in E: v=E[v]
            return v
        for x in s.R:
            for e in w.B[x]:
                T=[(t[0],ziel(t[1]))+tuple(t[2:]) if t[0] in('v','t','s') else t for t in e.teile]
                if T!=e.teile: e.teile=T;e.neu=True
        for x in s.f.nach[s.ja]+[y for b in s.R for y in s.f.nach[b]]:                       # was hinter dem Koerper steht, bekommt eine weggefallene "erste Spur" nur ueber ein phi
            if x in s.R: continue
            for e in w.B[x]:
                if e.code!=PHI: break
                T=[(t[0],ziel(t[1]))+tuple(t[2:]) if t[0]=='s' and t[1] in E and t[1] not in s.nummer else t for t in e.teile]
                if T!=e.teile: e.teile=T;e.neu=True
        weg={id(e) for e in s.erste};w.B[s.h].insert(0,p)
        j=next(j for j,e in enumerate(w.B[s.ja]) if e.code!=PHI);w.B[s.ja].insert(j,k);w.B[s.rueck][-1:-1]=[a,offen]
        for x in s.R: w.B[x]=[e for e in w.B[x] if id(e) not in weg]
class Werk:
    def __init__(w,m):
        w.m=m;w.f=nd.Fluss(m);w.S=irspur.Schleifen(w.f);w.B=[[] for _ in range(w.f.N)];w.nutz=collections.defaultdict(list);w.D=None;w.formen={}
        for e in m.ein:
            w.B[w.f.blk[id(e)]].append(e)
            for v in dict.fromkeys(e.werte()): w.nutz[v].append(e)
    def wege(w,e,L):
        """(Wert beim Eintritt, Wert aus der Runde davor) eines phi im Kopf"""
        Q=[(e.teile[i][1],e.teile[i+1][1]) for i in range(1,len(e.teile)-1,2) if e.teile[i][0]=='s'];a=[v for v,b in Q if b not in L];z=[v for v,b in Q if b in L]
        return (a[0],z[0]) if len(a)==len(z)==1 else (None,None)
    def vorher(w,v,h,L):
        d=w.f.ort.get(v);return d is None or d not in L and w.f.dom(d,h)
    def nicht_null(w,c,g,v):
        e=w.m.d(c);return e is not None and e.code==CMP and e.teile[2][1]==(33 if g else 32) and v in(e.teile[0][1],e.teile[1][1]) and 0 in(ganz(w.m,e.teile[0][1]),ganz(w.m,e.teile[1][1]))
    def muster(w,e):
        """Bild lesen: nur mit ausdruecklicher Stufe oder Ableitung, nie mit einer, die aus den Nachbarn kommt"""
        r=w.m.ruf(e)
        if '_grad.' in r: return
        A=w.m.args(e);I=[ganz(w.m,v) for v in A if breite(w.m,v)==1]
        if not I or I[-1]!=1: raise Nein('Bildstufe aus Nachbarn')
    def verschieden(w,v,b):
        if w.D is None:
            m=w.m;G=set()
            for e in m.ein:
                if e.code in(44,59,46,45): G.add(w.herkunft(e.teile[0][1]))
                elif e.code==CALL and any(x in m.ruf(e) for x in('atomic','write_buffer','memcpy','memset','memmove')): G.update(w.herkunft(x) for x in m.args(e))
            w.D=irspur.verschieden(m,nur_gelesen=lambda e: raum(m,e.teile[0][1])==1 and w.herkunft(e.teile[0][1]) not in G)[4]
        return w.D(v,b)
    def herkunft(w,v):
        """Ausgangszeiger hinter Adressrechnungen und Umdeutungen; ein Griff, der zweimal von derselben Stelle gelesen wird, ist derselbe"""
        while True:
            e=w.m.d(v)
            if e is None: return v
            if e.code not in(GEP,CAST): return w.form(v)
            v=e.teile[2][1] if e.code==GEP else e.teile[0][1]
    def form(w,v,n=0):
        if v in w.formen: return w.formen[v]
        m=w.m;e=m.d(v)
        if e is None: r=('k',m.konst[v],m.wt[v][1]) if v in m.konst else v
        elif n>40 or e.code not in(LOAD,GEP,CAST,BIN,SEL,26): r=v
        else: r=(e.code,)+tuple((w.form(t[1],n+1),) if t[0]!='x' else t[1] for t in e.teile)
        w.formen[v]=r;return r
    def konstante(w,k,typ):
        m=w.m
        for v in m.konst:
            if ganz(m,v)==k and m.wt[v][1]==typ: return v
        m.wt.append(('konst',typ));v=len(m.wt)-1;m.konst[v]=(7,-1 if k==ALLE else k);m.__dict__.setdefault('neukonst',[]).append((v,typ,4,[3 if k==ALLE else k<<1]));return v
def licht(m):
    Z=collections.Counter()
    if m.art not in('Compute','Kernel') or not any(e.code==CALL and m.ruf(e).startswith(ERSTE) for e in m.ein): return Z
    w=Werk(m);P=[];belegt=set()
    for h,L in w.S.L:
        if h not in w.f.pos: continue
        try: p=Schleife(w,h,L).plan()
        except Nein as e: Z['nein: '+str(e)]+=1;continue
        if L&belegt: Z['nein: verschachtelt']+=1;continue
        belegt|=L;P.append(p)
    for p in P: p.baue();Z['umgebaut']+=1;Z['erste_spur']+=len(p.erste)
    if P: m.ein=[e for b in w.B for e in b]
    return Z
