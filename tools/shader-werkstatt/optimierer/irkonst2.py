# SPDX-License-Identifier: GPL-3.0-or-later
"""irkonst2.py: wie irkonst.py, aber mit Budget. Nur ausgewaehlte Lesungen an festen Stellen gehen ueber einen zweiten Zeiger in den Konstantenspeicher:
zuerst die in Schleifen, dann die haeufigsten, hoechstens `budget` Worte (32 Bit). Alle uebrigen Lesungen bleiben Byte fuer Byte wie sie sind.

Konstantenspeicher heisst: Der Inhalt aendert sich nicht, solange der Auftrag laeuft. Apples Uebersetzer liest dann einmal vorab, auch wenn die Lesung in einer Schleife steht.
Puffer, in die das Programm selbst schreibt, bleiben darum aus dem Spiel: Eine Schleife, die eine Zahl liest und sie mit "vergleiche und tausche" weiterzaehlt, saehe sonst fuer immer
die alte Zahl und kaeme nie zum Ziel."""
import sys,collections
import irbau as ib,bitstrom as bs
from irexakt import Modul
from irexakt3 import raum
from irlocker import Ein,schreibe,BIN,CAST,GEP,SEL,CMP,EXV,PHI,LOAD,STORE,CALL,BR,SWI,RET
from irkonst import Typen,ZEIGER
from irsprung import LES
def tiefen(m):
    """Schleifentiefe je Anweisung (natuerliche Schleifen ueber Rueckkanten)"""
    blk=[];b=0;enden=[]
    for e in m.ein:
        blk.append(b)
        if e.code in(BR,SWI,RET,15): enden.append(e);b+=1
    N=len(enden);nach=[[] for _ in range(N)]
    for i,e in enumerate(enden):
        x=[t[1] for t in e.teile if t[0]=='x']
        if e.code==BR: nach[i]=[q for q in x[:2]]
        elif e.code==SWI: q=[t for t in e.teile];nach[i]=[t[1] for k,t in enumerate(q) if t[0]=='x' and k>=2 and (k-2)%2==0][:N]
    vor=[[] for _ in range(N)]
    for i,L in enumerate(nach):
        for j in L:
            if 0<=j<N: vor[j].append(i)
    farbe=[0]*N;rueck=[];st=[(0,iter(nach[0]))];farbe[0]=1
    while st:
        i,it=st[-1]
        for j in it:
            if not 0<=j<N: continue
            if farbe[j]==1: rueck.append((i,j))
            elif farbe[j]==0: farbe[j]=1;st.append((j,iter(nach[j])));break
        else: farbe[i]=2;st.pop()
    T=[0]*N;S=collections.defaultdict(set)
    for i,k in rueck:
        g={k};ab=[i]
        while ab:
            q=ab.pop()
            if q in g: continue
            g.add(q);ab+=vor[q]
        S[k]|=g
    for g in S.values():
        for q in g: T[q]+=1
    return [T[b] if b<N else 0 for b in blk],blk
def rechnungen(m):
    """f(v): Nummer der Rechnung, aus der v kommt. Gleiche Nummer = sicher derselbe Wert. Eine Lesung zaehlt mit, wenn sie aus dem Konstantenspeicher kommt; dort liegen die Tafeln"""
    nr={};merk={}
    def tafel(v):
        while True:
            t=m.wt[v][1] if v<len(m.wt) else None
            if t is not None and t>=0: return m.typen[t][0]==ZEIGER and m.typen[t][1][1]==2
            e=m.d(v)
            if e is None or e.code!=GEP: return False
            v=e.teile[2][1]
    def f(v,n=0):
        if v not in merk:
            e=m.d(v);r=('wert',v)
            if e is None:
                if v in m.konst: r=('fest',m.konst[v],m.wt[v][1])
            elif n<99 and (e.code in(BIN,CAST,GEP,SEL,CMP,EXV) or e.code==LOAD and e.teile[-1]==('x',0) and tafel(e.teile[0][1])):
                r=(e.code,e.typ)+tuple(t if t[0]=='x' else f(t[1],n+1) for t in{BIN:e.teile[:3],CAST:e.teile[:3],LOAD:e.teile[:1],GEP:e.teile[1:]}.get(e.code,e.teile))
            merk[v]=nr.setdefault(r,len(nr))
        return merk[v]
    return f
def platz(m,v):
    """(Anfang, Byte) einer Adresse, soweit sie feste Schritte in Byte weitergeht"""
    n=0;e=m.d(v)
    while e is not None and (e.code==CAST and e.teile[2][1]==11 or e.code==GEP and len(e.teile)==4 and m.typen[e.teile[1][1]]==(7,[8]) and m.konst.get(e.teile[3][1],(0,))[0]==7):
        if e.code==GEP: n+=m.konst[e.teile[3][1]][1];v=e.teile[2][1]
        else: v=e.teile[0][1]
        e=m.d(v)
    return v,n
def beschrieben(m,f):
    """{(Rechnung des Anfangs, Byte)} aller Eintraege der Tafel, durch die das Programm schreibt oder tauscht. Vorn im Eintrag steht die Adresse des Puffers, 8 Byte dahinter der Griff
    fuer Zugriffe mit Zahlenformat. Jeder Ruf, der nicht sicher nur liest, gilt als Schreiben."""
    S=set();da=set();st=[]
    for e in m.ein:
        if e.code in(STORE,59,46): st.append((e.teile[0][1],0))
        elif e.code==CALL and not LES.match(m.ruf(e)): st+=[(v,8*('_texture' in m.ruf(e))) for v in m.args(e)]
    while st:
        v,griff=x=st.pop();e=m.d(v)
        if x in da or e is None: continue
        da.add(x)
        if e.code==GEP: st.append((e.teile[2][1],griff))
        elif e.code==CAST and e.teile[2][1]==11: st.append((e.teile[0][1],griff))
        elif e.code==SEL: st+=[(t[1],griff) for t in e.teile[:2]]
        elif e.code==PHI: st+=[(t[1],griff) for t in e.teile if t[0]=='s']
        elif e.code==LOAD: a,n=platz(m,e.teile[0][1]);S.add((f(a),n-griff))
    return S
def umstellen(m,budget=64,ab_tiefe=0):
    """m.grenze: Schritt "grenze" (irgrenze) hat Pruefungen weggenommen. Dahinter wird oft geradewegs von einer Adressrechnung gelesen, deren Typ der Leser nicht kennt: dort zaehlt ihr Anfang."""
    Z=collections.Counter();U=collections.defaultdict(list);typ=m.typen;direkt=getattr(m,'grenze',False);pos={id(e):i for i,e in enumerate(m.ein)}
    for e in m.ein:
        for v in e.werte(): U[v].append(e)
    as_=lambda t: typ[t][1][1] if t is not None and t>=0 and typ[t][0]==ZEIGER else None
    tief,blk=tiefen(m);G=collections.defaultdict(list);f=rechnungen(m);tabu=beschrieben(m,f)
    def kette(v):
        """(Basis, Glieder) wenn v = GEP/CAST-Kette mit lauter festen Zahlen ab einem geladenen Zeiger"""
        K=[]
        while 1:
            e=m.d(v)
            if e is None: return None
            if e.code==CAST and e.teile[2][1]==11: K.append(e);v=e.teile[0][1]
            elif e.code==GEP:
                if any(t[1] not in m.konst for t in e.teile[3:] if t[0]!='x'): return None
                K.append(e);v=e.teile[2][1]
            elif e.code==LOAD and as_(e.typ)==1 and as_(m.wt[e.teile[0][1]][1])==2: return e,K[::-1]
            else: return None
    for e in m.ein:
        if e.code!=LOAD or typ[e.typ][0]==ZEIGER or (raum(m,e.teile[0][1]) if direkt else as_(m.wt[e.teile[0][1]][1]))!=1 or e.teile[-1]!=('x',0): continue
        k=kette(e.teile[0][1])
        if k is None: continue
        if tabu:
            a,n=platz(m,k[0].teile[0][1])
            if (f(a),n) in tabu: Z['beschrieben']+=1;continue
        s=(k[0].wert,tuple((g.code,tuple(m.konst[t[1]][1] if t[1] in m.konst else t[1] for t in g.teile if t[0]!='x' and t[1] in m.konst),tuple(t[1] for t in g.teile if t[0]=='x')) for g in k[1]),e.typ)
        G[s].append((e,k))
    def gewicht(L): return sum(8**min(3,t) for t in {blk[pos[id(e)]]:tief[pos[id(e)]] for e,_ in L}.values())
    W=sorted(G.items(),key=lambda x:-gewicht(x[1]));T=Typen(m);NEU=collections.defaultdict(list);bas={};n=0
    for s,L in W:
        if n>=budget: break
        if max(tief[pos[id(e)]] for e,_ in L)<ab_tiefe: continue
        B,K=L[0][1];n+=1
        def neu(code,teile,t): c=Ein(code,teile,typ=t);c.wert=len(m.wt);m.wt.append(('ein',t));m.defs[c.wert]=c;NEU[id(B)].append(c);return c
        if B.wert not in bas:
            ziel=T.zeiger(typ[B.typ][1][0],2);zz=T.zeiger(ziel,2);c=neu(CAST,[('t',B.teile[0][1]),('x',zz),('x',11)],zz);bas[B.wert]=neu(LOAD,[('t',c.wert),('x',ziel)]+B.teile[2:],ziel).wert;Z['basen']+=1
        v=bas[B.wert]
        for g in K:
            if g.code==CAST: t=T.zeiger(typ[g.typ][1][0],2);v=neu(CAST,[('t',v),('x',t),('x',11)],t).wert
            else: t=T.zeiger(typ[g.typ][1][0],2) if as_(g.typ) is not None else -2;v=neu(GEP,[x if i!=2 else ('t',v) for i,x in enumerate(g.teile)],t).wert
        for e,_ in L: e.teile=[('t',v)]+e.teile[1:];e.neu=True;Z['lesungen']+=1
        Z['worte']+=1
    if NEU:
        R=[]
        for e in m.ein: R.append(e);R+=NEU.get(id(e),[])
        m.ein=R;T.fertig()
    return Z
def wandle(q,**k):
    if isinstance(q,(bytes,bytearray)): i=q.find(b'MTLB');K,L=q[:i],q[i:]
    else: K,L=ib.lies(q)
    bc=ib.bitcode(L);m=Modul(bc)
    # zweite Funktion ist nur irconverter_discard (Hilfsfunktion hinter main): bleibt unangetastet
    Z=umstellen(m,**k);return (ib.setze(K,L,schreibe(m,bc)) if Z['basen'] else K+L),Z
if __name__=='__main__':
    b,Z=wandle(sys.argv[1],budget=int(sys.argv[3]));open(sys.argv[2],'wb').write(b);print(sys.argv[1][:20],dict(Z))
