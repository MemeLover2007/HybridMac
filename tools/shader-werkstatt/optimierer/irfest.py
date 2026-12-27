# SPDX-License-Identifier: GPL-3.0-or-later
"""irfest.py: Lesungen, die fuer den GANZEN Zeichenbefehl denselben Wert liefern, einmal vorab statt je Ecke. Mesh und Vertex, hinter "konst".

"konst" (irkonst2) kann das nur fuer feste Stellen (Puffer + Zahl). Hier sind es Stellen, die an einem Wurzelwert haengen (Puffer + Wurzelwert + Zahl). Auch das ist fuer den ganzen
Zeichenbefehl gleich. Gelesen wird dieselbe Adresse mit derselben Breite, nur als Konstantenspeicher (Adressraum 2): dann darf Apples Uebersetzer die Lesung und alles, was allein
daran haengt, ins Vorabprogramm legen (einmal je Zeichenbefehl).

Bedingungen je Lesung:
  1. die Adresse haengt nur an Festwerten, Wurzelwerten und an Lesungen, fuer die dasselbe gilt (irklasse, Klasse 0)
  2. das Programm schreibt selbst in keinen Puffer (sonst bleibt die Datei unveraendert)
  3. Spur 0 jeder Gruppe kommt sicher an dieser Lesung vorbei: es wird also keine Adresse gelesen, die nicht ohnehin gelesen wird
  4. hoechstens BUDGET Worte, haeufigste zuerst
Auf M1 bis M4 steht vor der Lesung oft die Frage, ob der Puffer lang genug ist ("reicht ? Anfang : null"). Hinter dem Schritt "grenze", also auf M3 und M4, zieht sie mit um: Auch sie haengt
dann nur an solchen Werten (Bedingung 1), und gelesen wird in beiden Faellen dieselbe Adresse wie vorher. Auf M1 und M2 bleibt eine solche Lesung, wo sie ist; dort hat das niemand gemessen."""
import collections
import re

import irklasse as kl
import irsprung as sp
import irzahl as zl
from irexakt3 import raum
from irkonst import Typen,ZEIGER
from irkonst2 import tiefen
from irlocker import Ein,BIN,CAST,GEP,SEL,CMP,BR,LOAD,STORE,CALL
rollen=kl.rollen
class Immer:
    """Bloecke, durch die Spur 0 jeder Gruppe (Mesh) bzw. jede Ecke (Vertex) bei JEDER Eingabe kommt"""
    def __init__(s,C,mesh): s.C=C;s.S=C.S;s.m=C.m;s.mesh=mesh;s.memo={}
    def wert(s,v):
        """fester Wert auf Spur 0 oder None"""
        k=s.m.konst.get(v);w=s.S.breite(v)
        if k is not None: return k[1]&((1<<w)-1) if k[0]==7 and w else None
        if not s.mesh: return None
        L=s.S.spurwert(v);return L[0] if L is not None else None
    def folgt(s,c,soll,t=0):
        f=s.wert(c)
        if f is not None: return bool(f)==soll
        e=s.m.d(c)
        if e is None or t>20: return False
        if e.code==CMP:
            x,z,p=e.teile[0][1],e.teile[1][1],e.teile[2][1]
            if s.wert(x) is not None and s.wert(z) is None and p in zl.TAUSCH: x,z,p=z,x,zl.TAUSCH[p]
            q=s.wert(z)
            if q!=0: return False
            return p==35 and soll or p==36 and not soll          # x >= 0 gilt immer, x < 0 nie
        if e.code==BIN and s.S.breite(c)==1:
            a,b,o=e.teile[0][1],e.teile[1][1],e.teile[2][1]
            if o==12:
                for x,z in((a,b),(b,a)):
                    f=s.wert(z)
                    if f is not None: return s.folgt(x,soll!=bool(f),t+1)
                return False
            if o==10: return s.folgt(a,True,t+1) and s.folgt(b,True,t+1) if soll else s.folgt(a,False,t+1) or s.folgt(b,False,t+1)
            if o==11: return s.folgt(a,True,t+1) or s.folgt(b,True,t+1) if soll else s.folgt(a,False,t+1) and s.folgt(b,False,t+1)
        return False
    def __call__(s,b):
        if b in s.memo: return s.memo[b]
        S=s.S;x=b;ok=True
        while x and ok:
            d=S.idom(x)
            if d is None: ok=False;break
            if x not in S.pdom[d]:
                e=s.m.ein[S.B[d][1]]
                if e.code!=BR or S.vor[x]!=[d] or len(S.nach[d])!=2: ok=False
                else:
                    c=[t[1] for t in e.teile if t[0]=='v'][0];ok=s.folgt(c,S.nach[d][0]==x)
            x=d
        s.memo[b]=ok;return ok
def fest(m,bc,budget=64):
    Z=collections.Counter()
    try: art,R=rollen(bc)
    except zl.Nein: Z['bleibt']=1;return Z
    if not m.einfach: Z['bleibt']=1;return Z
    if any(e.code==STORE and raum(m,e.teile[0][1])==1 or e.code in(59,46) or e.code==CALL and re.search(r'air\.(write_|atomic|store)',m.ruf(e)) for e in m.ein): Z['schreibt']=1;return Z
    C=kl.Klasse(m,R);I=Immer(C,art=='mesh');typ=m.typen;as_=lambda t: typ[t][1][1] if t is not None and t>=0 and typ[t][0]==ZEIGER else None
    mit_frage=getattr(m,'geprueft',False)                          # setzt der Schritt "grenze"
    null64=next((v for v,k in m.konst.items() if k==(7,0) and m.wt[v][1]>=0 and typ[m.wt[v][1]]==(7,[64])),None)
    def kette(v):
        K=[];var=False
        while 1:
            e=m.d(v)
            if e is None: return None
            if e.code==CAST and e.teile[2][1]==11: K.append(e);v=e.teile[0][1]
            elif e.code==GEP: var|=any(t[1] not in m.konst for t in e.teile[3:] if t[0]!='x');K.append(e);v=e.teile[2][1]
            elif e.code==SEL and mit_frage and null64 is not None and m.null(e.teile[0][1])!=m.null(e.teile[1][1]):
                K.append(e);v=e.teile[m.null(e.teile[0][1])][1];q=m.d(v)
                if q is None or q.code not in(CAST,LOAD): return None         # eine Adressrechnung nennt ihren Typ nicht
            elif e.code==LOAD and as_(e.typ)==1 and as_(m.wt[e.teile[0][1]][1])==2: return e,K[::-1],var
            else: return None
    tief,_=tiefen(m);G=collections.OrderedDict()
    for i,e in enumerate(m.ein):
        if e.code!=LOAD or typ[e.typ][0]==ZEIGER or raum(m,e.teile[0][1])!=1 or e.teile[-1]!=('x',0): continue
        Z['geraet']+=1
        if C.k(e.teile[0][1])!=0: continue
        Z['klasse_a']+=1
        if not I(C.S.blk[id(e)]): Z['a_bedingt']+=1;continue
        k=kette(e.teile[0][1])
        if k is None: Z['a_ohne_kette']+=1;continue
        G.setdefault((k[0].wert,tuple((g.code,tuple(t[1] for t in g.teile)) if g.code in(GEP,SEL) else (g.code,g.typ) for g in k[1]),e.typ) if len(k[1])<2 else (e.teile[0][1],),[]).append((e,k,tief[i]))
    W=sorted(G.values(),key=lambda L:-sum(8**min(3,t) for _,_,t in L));T=Typen(m);VOR=collections.defaultdict(list);HINTER=collections.defaultdict(list);bas={};n=0
    for L in W:
        b=sum(max(1,(typ[e.typ][1][0] if typ[e.typ][0]==7 else 32)//32) for e,_,_ in L[:1])
        if n+b>budget: Z['ueber_budget']+=1;continue
        n+=b
        for e,(B,K,var),_ in L:
            def neu(ziel,code,teile,t): c=Ein(code,teile,typ=t);c.wert=len(m.wt);m.wt.append(('ein',t));m.defs[c.wert]=c;ziel.append(c);return c
            if B.wert not in bas:
                z=T.zeiger(typ[B.typ][1][0],2);zz=T.zeiger(z,2);c=neu(HINTER[id(B)],CAST,[('t',B.teile[0][1]),('x',zz),('x',11)],zz);bas[B.wert]=neu(HINTER[id(B)],LOAD,[('t',c.wert),('x',z)]+B.teile[2:],z).wert;Z['basen']+=1
            v=bas[B.wert]
            for g in K:
                if g.code==CAST: t=T.zeiger(typ[g.typ][1][0],2);v=neu(VOR[id(e)],CAST,[('t',v),('x',t),('x',11)],t).wert
                elif g.code==SEL:                                     # die Pruefung bleibt, sie waehlt jetzt zwischen zwei Adressen im Konstantenspeicher
                    t=m.wt[v][1];leer=neu(VOR[id(e)],CAST,[('t',null64),('x',t),('x',10)],t).wert;a,b=(leer,v) if m.null(g.teile[0][1]) else (v,leer)
                    v=neu(VOR[id(e)],SEL,[('t',a),('v',b)]+g.teile[2:],t).wert
                else: v=neu(VOR[id(e)],GEP,[x if i!=2 else ('t',v) for i,x in enumerate(g.teile)],-2).wert
            e.teile=[('t',v)]+e.teile[1:];e.neu=True;Z['lesungen']+=1
    Z['worte']=n
    if n:
        R_=[]
        for e in m.ein: R_+=VOR.get(id(e),[]);R_.append(e);R_+=HINTER.get(id(e),[])
        m.ein=R_;T.fertig();Z['weg']=sp.entruempeln(m)
    return Z
