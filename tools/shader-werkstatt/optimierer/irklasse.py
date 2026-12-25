# SPDX-License-Identifier: GPL-3.0-or-later
"""irklasse.py: Wovon haengt ein Wert in einem Ecken- oder Mesh-Programm ab?
  0 Auftrag  (nur Festwerte, Wurzelwerte, Puffer an festen Stellen: fuer den ganzen Zeichenbefehl gleich)      1 Gruppe (dazu die Gruppennummer)      2 Spur (je Ecke oder Dreieck)"""
import re

import irbau as ib
import irzahl as zl
from irexakt3 import raum
from irlocker import PHI,LOAD,STORE,CALL
AUFTRAG={'air.indirect_buffer','air.buffer','air.threads_per_threadgroup','air.threadgroups_per_grid','air.mesh','air.threads_per_simdgroup','air.simdgroups_per_threadgroup','air.instance_count','air.base_instance','air.base_vertex'}
GRUPPE={'air.threadgroup_position_in_grid','air.instance_id'}
def rollen(bc):
    """Art des Shaders und Bedeutung jedes Arguments, fuer alle vier Sorten"""
    t=ib.text(bc);z=dict(re.findall(r'^(!\d+) = (.*)$',t,re.M))
    for art in('mesh','vertex','fragment','kernel','object'):
        q=re.search(r'^!air\.%s = !\{(!\d+)\}'%art,t,re.M)
        if not q: continue
        teile=re.findall(r'!\d+',z[q[1]]);R={}
        for a in re.findall(r'!\d+',z[teile[1]]):
            q=re.match(r'!\{i32 (\d+), !"([^"]+)"',z[a])
            if q: R[int(q[1])]=q[2]
        return art,R
    raise zl.Nein('Shaderart unbekannt')
class Klasse:
    def __init__(s,m,rolle):
        s.m=m;s.S=zl.Sicht(m,rolle);s.rolle=rolle;s.a0=s.S.arg0;N=len(s.S.B);s.st=[0]*N;K={}
        # Startwert 0 (Auftrag), bis nichts mehr steigt: Klasse = Hoechstwert der Eingaben, bei phi auch der Verzweigungen dazwischen
        s.K=K;neu=True;s.schreibt=any(e.code==STORE and raum(m,e.teile[0][1])==1 for e in m.ein)
        for v,w in enumerate(m.wt):
            if w[0]=='arg': r=rolle.get(v-s.a0);K[v]=0 if r in AUFTRAG else 1 if r in GRUPPE else 2
        while neu:
            neu=False
            for e in m.ein:
                if e.wert is None: continue
                c=s._k(e)
                if c>K.get(e.wert,0) or e.wert not in K: K[e.wert]=max(c,K.get(e.wert,0));neu=True
    def k(s,v): return s.K.get(v,0)
    def _k(s,e):
        m=s.m;c=max([s.k(v) for v in e.werte()] or [0])
        if e.code==LOAD: r=raum(m,e.teile[0][1]);return c if r in(1,2) else 2
        if e.code==CALL:
            n=m.ruf(e)
            if zl.REIN.match(n) or zl.LESEN.match(n) or n.startswith(('air.read_','air.get_','air.sample','llvm.','air.unpack','air.convert')): return c
            return 2
        if e.code==PHI:
            b=s.S.blk[id(e)]
            for x in s.S.zwischen(b):
                z=m.ein[s.S.B[x][1]];c=max([c]+[s.k(v) for v in z.werte()])
            return c
        if e.code in(19,59,46): return 2
        return c
