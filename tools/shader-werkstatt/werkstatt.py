#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""HybridMac shader workshop: makes the shaders of YOUR OWN copy of the game native for the graphics chip of THIS Mac.

  werkstatt.py status [--json]    how far it is; builds nothing
  werkstatt.py all    [--json]    everything that is still open, step by step
  werkstatt.py warm   [--json]    only prepare the pipelines again, for example after a macOS update
  werkstatt.py trial  [--json]    all steps on a small sample: does it work here, and how long will everything take?
  werkstatt.py proof  [--json]    only check on this graphics chip that the optimizers' arithmetic holds
  werkstatt.py overlap [--json]   list the programs behind which the next work may begin early (ueberlappung.py)
  werkstatt.py tidy   [--json]    delete the workshop's intermediate files; the finished shaders stay

Ctrl+C stops at any time; the next call continues where it stopped. The game folder is only read. Nothing is downloaded or
uploaded. The result stays on this Mac, outside this repository, in one folder per graphics chip:
  ~/Library/Application Support/WinMac-Hybrid/speicher/<graphics chip>/Warmcache"""
import argparse
import collections
import contextlib
import errno
import hashlib
import itertools
import json
import multiprocessing as mp
import os
import plistlib
import random
import re
import shutil
import signal
import subprocess as sp
import sys
import time
import traceback
from multiprocessing.connection import wait as warten
from pathlib import Path

HIER = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HIER))
import packen                                                        # noqa: E402
import schritte_aus                                                   # noqa: E402
import ueberlappung                                                   # noqa: E402
import ueberlappung_chips                                             # noqa: E402
from gruende import Gruende                                           # noqa: E402
from kern import (Abbruch, Anzeige, METAL_ORDNER, Pause, STILLE, STILLE_WIEDER, SYSENV, Werkstatt, allein, datei_klonen, dauer, fensterpfad,  # noqa: E402
                  frei_gb, gesperrt, kerne, klon, lies_json, schreib_json, zahl)

SCHRITTE = (('collect', 'Reading the shader pack'), ('translate', 'Translating shaders'), ('convert', 'Converting for this graphics chip'),
            ('improve', 'Improving shaders'), ('native', 'Native rewrites'), ('warm', 'Preparing pipelines'), ('check', 'Checking'),
            ('publish', 'Finishing'), ('pack', 'Packing shaders'))
NAME = dict(SCHRITTE)
UMWANDELN_BLOCK, WAERMEN_BLOCK, PRUEFEN_BLOCK = 4096, 2048, 8192      # Pipelines je Aufruf; mehr als 8192 nimmt das Programm nicht
AUSLASSEN_MAX = 20                                                    # so viele Pipelines duerfen das Programm zum Abbruch bringen, mehr ist ein Fehler
# Lehnt das Programm einen ganzen Block ab, liegt es bis zu dieser Zahl an den Pipelines, darueber an etwas anderem. Einzelne gehen auf jedem Mac nicht, aber nie
# viele hintereinander. So wenige sind nur offen, wenn ein Update oder eine Korrektur ein paar neue bringt; der erste Block eines Macs ist immer viel groesser.
WENIGE = 256
PLATZ_NEU, PLATZ_WEITER = 15, 8                                       # GB: beim ersten Mal, und spaeter hoechstens. Was ein Rest wirklich braucht, sagt braucht()
# So viele GB schreibt ein Schritt, wenn er alles neu macht (gemessen am Speicher eines M5 Pro, 31.161 Pipelines: 1,70, 0,82, 0,62 und 1,95), IR_GB je Datei
SATZ_GB, IR_GB = dict(translate=1.8, convert=0.9, improve=0.7, warm=2.1), 4.5e-5
DAZU_GB = 0.3                                                         # Listen, Protokolle, die Verzeichnisse der Kopie und ein paar sehr grosse Programme
HAAR_TEIL = 0.05                                                      # Haar, Blaetter und Zaeune: 1.373 von 36.206 Dateien, zusammen 0,2 GB und 6 Minuten (gemessen). Der Reihe nach (M1, M2) sind es dieselben Programme
FREI_NACH = 2                                                         # siehe scheitert(). 0 = nie: Dann bleibt "Make native" Pflicht, was auch geschieht
FENSTER = 45                                                          # Sekunden, aus denen die Restzeit gerechnet wird
KLEIN = 'Only a small part is missing: %s. Everything else is ready. "Make native" does just this part.'
KLEIN_NEU = 'Only what is new is missing: %s, and any that only this version of HybridMac knows. "Make native" adds just these.'
EINZELN = dict(korrekturen='the few shaders that the fixes for water and fog change', raytracing='the ray tracing programs that Setup built again')      # was nur fuer sein Programm zaehlt
FERTIG = 'Shaders ready for this graphics chip.'
FERTIG_NEU = FERTIG+' This version of HybridMac may know more of them than the one before. Click "Make native" once: it adds just these.'
SCHNELLER = ('The shaders are ready. "Make native" can now make some of them faster, and adds any that only this version of HybridMac knows. '
             'The game uses the ones you have until then.')
OHNE_PAKET = ('Your shaders are ready. One file of 1.1 GB is still missing: the same shaders packed together, which saves memory while you play. "Make native" '
              'adds just this file. That takes about 10 seconds on an M5 Pro.')
OHNE_PAKET_NEU = ('Your shaders are ready. This version of HybridMac can also pack them into one file of 1.1 GB, which saves memory while you play, and it may '
                  'know more shaders than the one before. Click "Make native" once: it adds just what is missing. Without new shaders that takes about half '
                  'a minute on an M5 Pro.')
VERSUCH = ('The shaders are ready, but not built for the trial you have chosen ("./Start.command trial"). "Make native" does that once. The game uses the ones you have '
           'until then.')
OHNE_HAAR = ('The shaders are ready, but those for hair, leaves and fences are made in another way now: the old ones could stop the graphics chip for seconds. "Make native" '
             'makes the new ones.')
SCHNELLER_OHNE = 'Some shaders are missing: %s. "Make native" adds them, and it can make some of the others faster.'
# Warum das Spiel erst nach "Make native" startet (`warum` in status): steht im Fenster unter dem grossen Knopf und im Terminal, darum kurz
PFLICHT = 'Before you play, this Mac has to make %s.'
PFLICHT_HAAR, PFLICHT_MEHR = 'the shaders for hair, leaves and fences once more', 'new shaders, above all those for hair, leaves and fences'
PFLICHT_WEIL = ' The old ones can stop the graphics chip for seconds.'
# Wie die Shader auf einem M5 lesen, solange dort nichts ausprobiert wird: mehrere Zahlen auf einmal, und ohne nach dem Ende zu sehen (grundschalter.json)
LESEN = {'WINMAC_M5_WIDE_WINDOW': '1', 'WINMAC_M5_ADDR_WIDE_V2': '1', 'WINMAC_M5_RAW_COALESCE_V2': '1', 'WINMAC_M5_GATHER_OPT': '5'}
liest = lambda x: {'WINMAC_METAL_BOUNDS': '0', **LESEN, **(x.get('lesen') or {})}      # nennt jemand einen davon nicht, gilt der uebliche Wert: Das ist kein anderer Satz
PFLICHT_ALLES = '%s Before you play, this Mac has to make its shaders again.'
PFLICHT_REST = 'Before you play, "Make native" has to finish. It goes on where it stopped.'
PFLICHT_M5 = 'You turned on "M3/M4 Experimental Shader Speedup". Before you play, this Mac has to make a second set of shaders for it.'
PFLICHT_M5_AUS = ' If you turn it off again, the game takes the ones you have.'
PFLICHT_M5_WEG = '"M3/M4 Experimental Shader Speedup" is off now. Before you play, this Mac has to make the shaders without it.'
PFLICHT_PLATZ = ('Before you play, this Mac has to make new shaders, but its disk is too full. That needs %(braucht)g GB of free space, and %(frei)g GB are free. Please free up '
                 '%(fehlt)g GB more.')
PFLICHT_SETUP = '"Make native" stopped. %s'
PFLICHT_NOCHMAL = '"Make native" stopped with an error the last time. Please click it once more: before you play, it has to finish.'
TROTZDEM = ('You can play without "Make native": it stopped with an error of HybridMac %s in a row. The game now makes what is missing while you play, and that can stutter. '
            'Please report the error.')
KEIN_RECHT = 'You can play without "Make native": it cannot write into %s. The game now makes what is missing while you play, and that can stutter.'
SCHLUESSEL = re.compile(r'[0-9a-f]{32}')
PROGRAMM = re.compile(r'\b(?:compute|vertex|mesh|pixel) [0-9a-f]{16}\b')
VOLL = errno.ENOSPC, errno.EDQUOT


def kurz(*teile):
    h = hashlib.sha256()
    for t in teile:
        h.update(json.dumps(t, sort_keys=True).encode())
    return h.hexdigest()[:16]


def datei_kennung(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()[:16]


def enden(p):
    """Groesse, Anfang und Ende einer grossen Datei. Nicht die Zeit: Eine Kopie des Spiels ist dasselbe Spiel."""
    n, h = p.stat().st_size, hashlib.sha256()
    with open(p, 'rb') as f:
        h.update(f.read(1 << 20))
        f.seek(max(0, n-(1 << 20)))
        h.update(f.read(1 << 20))
    return [n, h.hexdigest()]


def zeilen(p):
    try:
        return [z for z in Path(p).read_text(encoding='utf-8').splitlines() if z]
    except OSError:
        return []


def gilt_fuer(speicher):
    """Wozu ein fertiger Speicher ohne Korrekturen gehoert (sein WERKSTATT.json). Bevor es Korrekturen gab, stand dort nur die Kennung"""
    return speicher.get('basis') or speicher.get('kennung')


class Merkliste:
    """Erledigtes, eine Zeile je Stueck. Der Kopf nennt, wofuer es gilt; passt er nicht mehr, beginnt die Liste neu."""

    def __init__(self, p, gilt):
        self.p, kopf = Path(p), '# '+gilt
        z = zeilen(p)
        self.frisch = not z or z[0] != kopf
        self.da = {} if self.frisch else {x.split('\t', 1)[0]: x for x in z[1:]}
        if self.frisch:
            self.p.parent.mkdir(parents=True, exist_ok=True)
            self.p.write_text(kopf+'\n', encoding='utf-8')

    @staticmethod
    def kopf(p):
        z = zeilen(p)
        return z[0][2:] if z else None

    def dazu(self, neu):
        with open(self.p, 'a', encoding='utf-8') as h:
            for z in neu:
                h.write(z+'\n')
                self.da[z.split('\t', 1)[0]] = z
            h.flush()
            os.fsync(h.fileno())


class Uhr:
    """Zeit eines Schritts, getrennt nach Anlauf (bis ein Aufruf sein erstes Stueck liefert) und Arbeit je Stueck."""

    def __init__(self, fruehere=None):
        self.alt, self.aufrufe, self.anlauf, self.stueck, self.t0 = fruehere or {}, 0, 0.0, 0, time.monotonic()
        self.wartet, self.verlauf = False, collections.deque()

    def aufruf(self):
        self.aufrufe, self.beginn, self.wartet = self.aufrufe+1, time.monotonic(), True

    def fertig(self, n=1):
        if self.wartet:
            self.anlauf, self.wartet = self.anlauf+time.monotonic()-self.beginn, False
        self.stueck += n
        self.verlauf.append((time.monotonic()-self.t0-self.anlauf, self.stueck))
        while len(self.verlauf) > 2 and self.verlauf[-1][0]-self.verlauf[1][0] > FENSTER:
            self.verlauf.popleft()

    def je(self):
        """Sekunden je Stueck: aus der letzten Dreiviertelminute (die grossen Programme kommen oft zum Schluss), sonst aus der letzten
        Messung auf diesem Mac."""
        if not self.verlauf:
            return self.alt.get('je_stueck')
        arbeit, stueck = time.monotonic()-self.t0-self.anlauf-self.verlauf[0][0], self.stueck-self.verlauf[0][1]
        return arbeit/stueck if self.stueck >= 50 and arbeit > 5 and stueck else self.alt.get('je_stueck')

    def start(self):
        """Sekunden, bis ein Aufruf sein erstes Stueck liefert"""
        return self.anlauf/self.aufrufe if self.aufrufe else self.alt.get('anlauf', 0)

    def rest(self, stueck, aufrufe=0):
        je = self.je()
        return None if je is None else stueck*je+aufrufe*self.start()

    def messung(self, faeden):
        s = time.monotonic()-self.t0
        return dict(je_stueck=max(0.0, s-self.anlauf)/self.stueck, anlauf=round(self.anlauf/max(1, self.aufrufe), 2), stueck=self.stueck,
                    sekunden=round(s, 1), am=time.strftime('%Y-%m-%d %H:%M'), faeden=faeden)


class Lauf:
    def __init__(self, als_json=False, probe=0):
        self.w = Werkstatt()
        if probe:                                                      # eigener Ordner, veroeffentlicht nichts
            self.w.werk = self.w.ordner/'probe'
            for name, ort in (('cache', 'cache'), ('original', 'original'), ('logs', 'protokolle'), ('stand_datei', 'stand.json')):
                setattr(self.w, name, self.w.werk/ort)
        self.probe, self.a = probe, Anzeige(als_json)
        ram = self.w.geraet.get('ram_gib') or 16
        self.faeden = max(2, min(kerne(), 16, int(ram/1.5)))
        self.liste, self.programme = self.w.werk/'pipelines.tsv', self.w.werk/'programme.tsv'
        self.schritt, self.basis, self.varianten, self.arten, self.warum, self.fehlt = '', {}, {}, {}, {}, []

    # ---- Kennungen ------------------------------------------------------------------------------------------------
    def kennungen(self):
        """Woran haengt welcher Schritt? Aendert sich eine Kennung, laeuft der Schritt noch einmal. Wie viel er dabei wieder
        verwenden darf, sagen `umwandler`, `optik` und `archiv`: Nach einem Update ohne neuen Uebersetzer findet er fast alles vor."""
        w = self.w
        _, exe, _, _ = w.pruefe_programm()
        paket, bau = w.paket(), lies_json(exe.parent/'fassung.json', {}) or {}
        msc = w.pfade.get('msc')
        if msc and not Path(msc).expanduser().is_file():
            raise Abbruch("Apple's shader converter is missing. It is a part of Apple's toolkit. Run Setup, it asks for the toolkit.", 'setup')
        from verbessern import optimierer_kennung
        teile, war = (enden(paket), bau.get('shader_schluessel') or datei_kennung(exe)), self.schritt_stand('translate').get('kennung')
        schalter = w.schalter_kennung()
        k = {'translate': kurz(*teile, schalter, self.probe)}
        # Haar und Blaetter ohne Schloesser: eine zweite Uebersetzung nur fuer Programme, die Schloesser haben. Jeder Schritt geht noch einmal ueber alles und findet
        # den Rest vor. Der fertige Speicher bleibt spielbar (`grund`), auch wenn sie ihm noch fehlen
        self.haar, formen = w.haar(), lambda x: (x, kurz(x, 'hair'), kurz(x, 'order'))
        haar = lambda x: formen(x)[2 if self.haar == 'order' else 1]
        if war not in (None, *formen(k['translate'])):
            frueher = (kurz(*teile, w.schalter_kennung(**s), self.probe) for s in (dict(alle=True), dict(WINMAC_MOUSE_PAD='1')))
            k['translate'] = next((x for x in frueher if war in formen(x)), k['translate'])      # vorbereitet, als versteckte Dateien oder der Schalter der Maus noch mitzaehlten: Das gilt weiter
        # Die Liste gilt mit und ohne "M3/M4 Experimental Shader Speedup": Es aendert die Shader, nicht, welche Pipelines das Paket beschreibt
        liste = kurz(*teile, dict(schalter, WINMAC_METAL_BOUNDS='1'), self.probe) if schalter.get('WINMAC_METAL_BOUNDS') == '0' else k['translate']
        k['collect'] = kurz(liste, bau.get('commit') or datei_kennung(exe))      # jede neue Fassung liest die Liste neu (15 s); bleibt sie gleich, ist der Rest noch gut
        k['umwandler'] = kurz(w.familie, datei_kennung(Path(msc).expanduser()) if msc else '')
        self.ohne = schritte_aus.wanted(w.schalter())
        # Wie die Shader lesen, nur auf einem M5: Daran sieht der Starter, ob sie fuer "trial checks" oder "single-reads" gemacht sind (umgebung.py, versuch_shader)
        self.lesen = dict(lesen={n: schalter[n] for n in ('WINMAC_METAL_BOUNDS', *LESEN) if n in schalter}) if w.familie >= 1010 else {}
        k['optik'] = kurz(k['umwandler'], optimierer_kennung(), sorted(self.beweise()), *([self.ohne] if self.ohne else ()))      # fehlt nichts, bleibt sie, wie sie war
        k['archiv'] = kurz(k['umwandler'], w.geraet.get('build'), w.kennung)      # ohne die Optimierer: Eine Pipeline, deren Dateien gleich bleiben, steht weiter darin
        k['grund'] = kurz(kurz(k['translate'], k['umwandler']), k['archiv'])      # dazu passt ein fertiger Speicher, gleich wie schnell seine Shader sind und wie viele er kennt
        # `grund` mit dem anderen Wert von "M3/M4 Experimental Shader Speedup": Steht das im fertigen Speicher, hat nur jemand die Option umgestellt, und es fehlt der zweite Satz
        self.m5 = schalter.get('WINMAC_METAL_BOUNDS') == '0'
        self.andersherum = kurz(kurz(liste if self.m5 else kurz(*teile, dict(schalter, WINMAC_METAL_BOUNDS='0'), self.probe), k['umwandler']), k['archiv'])
        # So hiess `convert`, als es Haar ohne Schloesser noch nicht gab: Daran erkennt gehoert() einen Speicher, der `grund` noch nicht nennt
        self.vor_haar = kurz(kurz(k['translate'], k['umwandler']), self.alle_pipelines())
        k['translate'] = haar(k['translate']) if self.haar else k['translate']
        k['umgewandelt'] = kurz(k['translate'], k['umwandler'])        # was je Pipeline erledigt ist, gilt auch bei einer anderen Liste
        k['gewaermt'] = haar(kurz(k['grund'], k['optik'])) if self.haar else kurz(k['grund'], k['optik'])
        k['convert'] = kurz(k['umgewandelt'], self.alle_pipelines())
        k['improve'] = k['native'] = kurz(k['convert'], k['optik'])
        k['warm'] = k['check'] = k['publish'] = kurz(k['improve'], k['archiv'])
        self.k, self.basis, einzeln = k, dict(k), self.einzeln()
        self.varianten = self.mit_korrekturen(einzeln)
        if self.varianten != {}:                                       # nur diese Pipelines sind andere; `basis` sagt, woran alle uebrigen haengen
            k['convert'] = kurz(k['convert'], einzeln if self.varianten is None else self.varianten)
            k['improve'] = k['native'] = kurz(k['convert'], k['optik'])
            k['warm'] = k['check'] = k['publish'] = kurz(k['improve'], k['archiv'])
        k['pack'] = kurz(k['publish'], packen.FASSUNG)                 # nur fuer die Zeiten: Ob das Paket da ist, sagt gepackt()
        return k

    def einzeln(self):
        """{Programm: was nur fuer dieses Programm zaehlt}: seine Korrektur und, wenn Setup es neu gebaut hat, das Raytracing-Programm. Fuer den Rest des
        Pakets aendert beides nichts. `arten` merkt sich, was es ist, fuer den Satz im Fenster. Eine Korrektur allein steht hier wie frueher."""
        s = self.w.schalter()
        fixes, neu = self.w.korrekturen(s), self.w.raytracing(s)
        self.arten = {p: {a for a, x in (('korrekturen', fixes), ('raytracing', neu)) if p in x} for p in {*fixes, *neu}}
        return {**fixes, **{p: [fixes.get(p), x] for p, x in neu.items()}}

    def mit_korrekturen(self, fixes):
        """{Pipeline: Kennung} fuer jede, in der ein Programm vorkommt, das einzeln zaehlt. None = noch nicht bekannt: Die Liste des Pakets nennt die
        Programme erst, wenn diese Fassung der Werkstatt es gelesen hat."""
        z = zeilen(self.programme) if fixes else ()
        if not fixes or not z or z[0] != next(iter(zeilen(self.liste)), ''):
            return None if fixes else {}
        je = {x: {p: fixes[p] for p in ps if p in fixes} for x, *ps in map(str.split, z[1:])}
        self.warum = {x: set().union(*(self.arten.get(p, ()) for p in ihre)) for x, ihre in je.items() if ihre}
        return {x: kurz(ihre) for x, ihre in je.items() if ihre}

    def marke(self, x):
        """So steht eine Pipeline in den Listen des Erledigten. Mit einer Korrektur ist sie dort eine andere: Beide Fassungen bleiben fertig, und wer
        zu einer Version ohne die Korrekturen zurueckgeht, findet alles vor."""
        v = (self.varianten or {}).get(x)
        return x+'.'+v if v else x

    def schritt_stand(self, name):
        return (self.w.stand().get('schritte') or {}).get(name) or {}

    def erledigt(self, name):
        if name == 'pack':                                             # haengt nur am fertigen Speicher, nicht daran, wie er zustande kam
            return bool(self.probe) or self.gepackt(lies_json(self.w.fertig/'WERKSTATT.json', {}) or {})
        s = self.schritt_stand(name)
        return bool(s.get('kennung') == self.k[name] and s.get('ende')) and not (name == 'collect' and self.varianten is None)      # erst die neue Liste sagt, welche Pipelines Korrekturen haben

    def merke(self, name, **neu):
        s = self.w.stand().get('schritte') or {}
        s[name] = {**(s.get(name) or {}), **neu}
        self.w.merke(schritte=s)

    def tempo(self):
        return lies_json(self.w.ordner/'tempo.json', {}) or {}

    def gemessen(self, name, uhr, alle, frisch=None):
        """Tempo auf diesem Mac merken, fuer die Restzeit. Nur echte Arbeit zaehlt, nicht das Nachsehen, ob schon alles da ist. Auch die
        kleine Probe zaehlt nicht: Bei ihr bestimmen Anlauf und die paar groessten Programme die Zeit, hochgerechnet kaeme ein Vielfaches heraus."""
        n = uhr.stueck
        arbeit = n > 0 and (n if frisch is None else frisch)*4 >= n
        self.echt = arbeit and n*2 >= alle
        if arbeit and not self.probe and n >= max(20, alle/10):
            schreib_json(self.w.ordner/'tempo.json', dict(self.tempo(), **{name: uhr.messung(self.faeden)}))

    def schaetzung(self, pipelines, fertig=None, teil=None):
        """(Schritt, Sekunden) fuer das, was noch offen ist. Nur aus eigenen Messungen dieses Macs, sonst None. `teil`: siehe anteil()"""
        t, s, fertig, aus = self.tempo(), self.w.stand(), fertig or {}, []
        programme, b = s.get('programme') or 0, lies_json(self.w.ordner/'beweis.json', {}) or {}
        if b.get('gilt') != self.beweis_gilt():                        # neue Rechenproben laufen einmal, vor allem anderen
            aus.append(('improve', b.get('sekunden') or 120))
        for name, menge, block in (('translate', programme, 0), ('convert', pipelines, UMWANDELN_BLOCK), ('improve', s.get('dateien') or programme, 0),
                                   ('warm', pipelines, WAERMEN_BLOCK), ('check', pipelines, PRUEFEN_BLOCK)):
            offen = max(0, menge-fertig.get(name, 0))*(teil or {}).get(name, 1)
            if name not in t:
                return None
            aus.append((name, offen*t[name]['je_stueck']+(-(-offen//block) if block else 1 if offen else 0)*t[name].get('anlauf', 0)))
        return aus

    def anteil(self, fertig):
        """{Schritt: welcher Teil seiner Arbeit hoechstens neu ist}, wenn der fertige Speicher sonst passt (passt(): schneller). Anders uebersetzt wird dann nur Haar, und mit
        denselben Optimierern ist auch nur das zu verbessern"""
        return dict(translate=HAAR_TEIL, improve=HAAR_TEIL if self.eigener(fertig).get('optik') == self.k['optik'] else 1)

    def offen(self):
        """Pipelines, die noch nicht im Archiv liegen. Was hier gar nicht geht, ist erledigt."""
        w = self.w.werk
        da = {z.split('\t', 1)[0] for z in zeilen(w/'warm.fertig')[1:]} | {z.split('\t', 1)[0] for z in zeilen(w/'convert.fertig')[1:] if z.endswith('\tno')}
        return [x for x in self.alle_pipelines() if self.marke(x) not in da]

    def rest_klein(self, offen):
        """Sekunden, wenn nur Pipelines mit Korrekturen fehlen: das Lesen des Pakets, je Schritt ein Anlauf und das Hinstellen, alles auf diesem Mac
        gemessen. Der Anlauf zaehlt dreifach: In einem langen Lauf liegt schon alles im Speicher, hier kommt es erst von der Platte (gemessen: 59 statt
        22 Sekunden). Auf die wenigen Pipelines selbst kommt es weniger an. Ohne Messungen None."""
        t, feste = self.tempo(), ('collect',)*(self.varianten is None)+('publish', 'pack')
        if any(n not in t for n in ('convert', 'improve', 'warm', 'check')):
            return None
        return (sum(self.schritt_stand(n).get('voll') or self.schritt_stand(n).get('sekunden') or 0 for n in feste)
                + sum(3*t[n].get('anlauf', 0)+menge*offen*t[n]['je_stueck'] for n, menge in (('convert', 1), ('improve', 2), ('warm', 1), ('check', 1))))      # eine Pipeline hat hoechstens zwei Dateien

    # ---- Aufruf unseres Programms ---------------------------------------------------------------------------------
    def programm(self, name, extra, zeile=None, pipelines=True, stille=STILLE):
        worte = ['translate', '--cache']+(['--pipelines'] if pipelines else [])+['--jobs', str(self.faeden), fensterpfad(self.w.paket())]
        return self.w.wine(name, worte, extra, zeile=zeile, stille=stille)

    def toolkit(self):
        """Welche Fassung von Apples Toolkit ist das? Der Umwandler liegt darin neben den Angaben dazu"""
        try:
            v = plistlib.loads((Path(self.w.pfade['msc']).expanduser().parent/'Info.plist').read_bytes())['CFBundleShortVersionString']
        except Exception:                                              # fehlt etwas oder ist es kaputt, steht die Fassung eben nicht da
            return ''
        return "Apple's toolkit on this Mac: %s." % v

    def fehler(self, name, log, r, abgelehnt=False):
        """`abgelehnt`: Es lief ordentlich zu Ende und nahm keine Pipeline. Nur dann sagt der Grund, den es bei einzelnen nennt, woran es lag"""
        if r == 124:
            return Abbruch('%s: the program said nothing for %s and was ended. Log: %s' % (NAME[name], dauer(STILLE), log))
        g = Gruende(log, abgelehnt)
        if frei_gb(self.w.ordner) < 2:
            return Abbruch('%s did not finish. The disk is almost full. Make room on it and click "Make native" again. Log: %s' % (NAME[name], log), 'platz')
        if g.zeile:
            return Abbruch(' '.join(filter(None, ('%s did not finish.' % NAME[name], g.satz, g.rat, 'The program said: "%s".' % g.wortlaut().rstrip('.'),
                                                  self.toolkit(), 'Log: %s' % log))), g.hilft, g.kurz())
        ende = [z for z in Path(log).read_text(encoding='utf-8', errors='replace').splitlines() if z.strip()][-3:]
        return Abbruch('%s did not finish (code %s). %s Last lines: %s  Log: %s' % (NAME[name], r, g.rat, ' | '.join(z[:200] for z in ende), log))

    # ---- Schritte -------------------------------------------------------------------------------------------------
    def collect(self, k):
        """Welche Pipelines beschreibt das Shader-Paket? Uebersetzt nichts."""
        neu = self.w.werk/'index.neu'
        neu.unlink(missing_ok=True)
        r, log = self.programm('collect', {'WINMAC_PREBUILD_KEYS': fensterpfad(neu)})
        if r or not neu.is_file():
            raise self.fehler('collect', log, r)
        rechnen, zeichnen, benutzt, je, ohne = set(), {}, set(), {}, 0
        for z in zeilen(neu):
            t = z.split('\t')
            if SCHLUESSEL.fullmatch(t[0]):
                je[t[0]] = namen = PROGRAMM.findall(t[2])
                if t[1].startswith('Compute'):
                    rechnen.add(t[0])
                else:
                    zeichnen[t[0]] = namen[::-1]                       # the pixel program first
                benutzt.update(namen)                                  # nicht jedes Programm des Pakets kommt in einer Pipeline vor
            else:
                ohne += 1
        neu.unlink()
        if not rechnen and not zeichnen:
            raise Abbruch('The shader pack describes no pipeline this program knows. Is the game folder complete?')
        # Every block writes an archive with its own copies of the programs in it, so pipelines that share a pixel program stand together.
        nur = sorted(zeichnen.keys()-rechnen, key=lambda x: (zeichnen[x], x))
        alle = [(x, 'compute') for x in sorted(rechnen)]+[(x, 'graphics') for x in nur]
        im_paket = len(alle)
        if self.probe:                                                 # gleichmaessig aus beiden Arten, immer dieselben
            z = random.Random(1)
            n = min(self.probe//2, len(rechnen))
            alle = [(x, 'compute') for x in sorted(z.sample(sorted(rechnen), n))]
            alle += [(x, 'graphics') for x in sorted(z.sample(sorted(nur), min(self.probe-n, len(nur))))]
        # Zahl der Programme im Paket: der kleinste Block zaehlt alle und uebersetzt nur ein 256stel
        stufe = {}
        r, log = self.programm('count', {'WINMAC_WARM_SHADERS': '0/256'}, lambda z: self.stufen(z, stufe), pipelines=False)
        if r or 'unique' not in stufe:
            raise self.fehler('collect', log, r)
        for p, inhalt in ((self.programme, ''.join('%s\t%s\n' % (x, ' '.join(y.split()[1] for y in je[x])) for x, _ in alle)),
                          (self.liste, ''.join('%s\t%s\n' % x for x in alle))):
            t = p.with_suffix('.neu')
            t.write_text('# %s\n' % k+inhalt, encoding='utf-8')
            os.replace(t, p)
        self.w.merke(programme=stufe['unique'], uebersetzer=stufe.get('ordner'), dateien=len(benutzt), pipelines=len(alle), im_paket=im_paket, ohne_schluessel=ohne, compute=sum(a == 'compute' for _, a in alle))
        return len(alle), len(alle)

    @staticmethod
    def stufen(z, aus):
        m = re.match(r'STAGE END v=1 unique=(\d+) hits=(\d+) translated=(\d+) refused=(\d+)', z)
        if m:
            aus.update(zip(('unique', 'hits', 'translated', 'refused'), map(int, m.groups())))
        m = re.match(r'cache  .*[\\/]([0-9a-f]{16}) \(\d+ MB\)$', z)       # der Ordner in shaders/, in dem genau dieser Uebersetzer nachsieht
        if m:
            aus['ordner'] = m[1]

    def alle_pipelines(self):
        return [z.split('\t')[0] for z in zeilen(self.liste) if not z.startswith('#')]

    def translate(self, k):
        """Alle Programme des Pakets uebersetzen. Jedes liegt sofort im Speicher, ein Abbruch verliert nichts."""
        stand = self.w.stand()
        gesamt, stufe, n, uhr = stand['programme'], {}, [0], Uhr(self.tempo().get('translate'))
        if self.probe:
            gesamt //= 64

        def zeile(z):
            if z.startswith('STAGE ITEM '):
                n[0] += 1
                uhr.fertig(z.split()[-2:-1] == ['0'])                  # schon frueher uebersetzte zaehlen nicht als Arbeit
                self.fortschritt('translate', n[0], max(gesamt, n[0]), uhr)
            else:
                self.stufen(z, stufe)
        uhr.aufruf()
        r, log = self.programm('translate', {'WINMAC_WARM_SHADERS': '0/64' if self.probe else 'all', 'WINMAC_WARM_LIST': '1'}, zeile, pipelines=False)
        if r or 'hits' not in stufe:
            raise self.fehler('translate', log, r)
        self.gemessen('translate', uhr, gesamt)
        fertig = stufe['hits']+stufe['translated']
        self.w.merke(nicht_uebersetzt=stufe['refused'])
        return fertig, fertig+stufe['refused']

    def fortschritt(self, name, fertig, gesamt, uhr, aufrufe=0):
        self.a.fortschritt(name, NAME[name], fertig, gesamt, uhr.rest(gesamt-fertig, aufrufe))

    def bloecke(self, name, k, groesse, extra, schluessel):
        """Pipelines blockweise durch unser Programm. Ein Block zaehlt erst, wenn er ganz fertig und geschrieben ist. Bricht das Programm
        in einem Block ab, wird er geteilt, bis die eine Pipeline gefunden ist, an der es liegt. Sie wird ausgelassen. Schwieg es dabei, wartet die Suche nach
        ihr nicht jedes Mal wieder so lange: Bis zu zwoelfmal eine Viertelstunde waeren drei Stunden. Lief es ordentlich zu
        Ende und lehnte alles ab, hilft kein Teilen: Dann gehen diese wenigen hier nicht (WENIGE), oder es geht gar nichts, und das sagt die Meldung."""
        p, geht = self.w.werk/(name+'.fertig'), lambda: any(z.endswith('\tyes') for z in erledigt.da.values())
        erledigt = Merkliste(p, k)
        if erledigt.da and not geht():                                 # Fassungen davor teilten auch dann und liessen dabei gute Pipelines aus
            p.unlink()
            erledigt = Merkliste(p, k)
        offen = [x for x in schluessel if self.marke(x) not in erledigt.da]
        stapel = [offen[i:i+groesse] for i in range(0, len(offen), groesse)]
        uhr, geaendert, daneben, ausgelassen, verdacht = Uhr(self.tempo().get(name)), 0, 0, 0, 0      # verdacht: so viele vorn im Stapel sind Teile von einem, in dem es schwieg
        dateien = lambda: sum(p.endswith('.ir') for p in os.listdir(self.w.ir)) if self.w.ir.is_dir() else 0
        vorher = dateien()
        while stapel:
            teil, wieder, verdacht = stapel.pop(0), verdacht > 0, max(0, verdacht-1)
            r, log, nein, ende = self.block(name, teil, extra, uhr, len(schluessel), sum(map(len, stapel)), len(stapel), max(STILLE_WIEDER, 10*uhr.start()) if wieder else STILLE)
            heil = ende.get('ok') == '1' and ende.get('pending') == '0'
            nichts = heil and len(nein) == len(teil)
            # Was alle trifft, sagt nichts ueber die einzelne. Und was geprueft wird, ging gerade eben noch
            if nein and (nichts and (name == 'check' or len(teil) > WENIGE or not geht()) or Gruende(log).alle):
                raise self.fehler(name, log, r, nichts)
            if nichts:
                wort = Gruende(log).wortlaut().rstrip('.')
                self.a.sag('note', ('One pipeline does not work on this Mac and is left out.' if len(teil) == 1 else '%d pipelines do not work on this Mac and are left out.' % len(teil))
                           + (' The program said: "%s".' % wort)*bool(wort), schritt=name)
            if heil and r == 0 or nichts:
                daneben, geaendert = 0, geaendert+int(ende.get('dirty', 0))
                erledigt.dazu('%s\t%s' % (self.marke(x), 'no' if x in nein else 'yes') for x in teil)
                continue
            daneben += 1
            if daneben > 14 or ausgelassen >= AUSLASSEN_MAX or frei_gb(self.w.ordner) < 2:      # 2^13 = 8192: Es liegt nicht an einer einzelnen
                raise self.fehler(name, log, r)
            if len(teil) > 1:
                stapel[:0] = [teil[:len(teil)//2], teil[len(teil)//2:]]
                verdacht += 2*(wieder or r == 124)
                continue
            ausgelassen += 1
            erledigt.dazu([self.marke(teil[0])+'\tno'])
            self.a.sag('note', 'One pipeline makes the program stop and is left out. The game builds it itself if it ever needs it.', schritt=name)
        self.gemessen(name, uhr, len(schluessel), dict(convert=dateien()-vorher, warm=geaendert).get(name))
        gut = sum(erledigt.da[self.marke(x)].endswith('\tyes') for x in schluessel)
        return gut, len(schluessel), geaendert

    def block(self, name, teil, extra, uhr, gesamt, danach, aufrufe, stille):
        """Ein Aufruf. `danach` und `aufrufe`: was hinter diesem Block noch kommt"""
        datei, nein, ende, n = self.w.werk/(name+'.liste'), set(), {}, [0]
        datei.write_text('\n'.join(teil)+'\n', encoding='utf-8')

        def zeile(z):
            if z.startswith(('PREP RESOLVED ', 'PREP REFUSED ')):
                n[0] += 1
                if z.startswith('PREP REFUSED '):
                    nein.add(z.split()[-1])
                uhr.fertig()
                self.fortschritt(name, gesamt-danach-len(teil)+n[0], gesamt, uhr, aufrufe)
            elif z.startswith('PREP END '):
                ende.update(x.split('=') for x in z.split() if '=' in x)
        uhr.aufruf()
        r, log = self.programm(name, dict(extra, WINMAC_WARM_METAL='part', WINMAC_WARM_METAL_LIST=fensterpfad(datei)), zeile, stille=stille)
        return r, log, nein, ende

    def convert(self, k):
        """Apples Umwandler fuer jede Pipeline laufen lassen, ohne sie schon zu bauen: Erst wird verbessert, dann einmal gebaut."""
        w = self.w
        if w.stand().get('umwandler') != self.k['umwandler']:          # anderer Umwandler: seine alten Dateien gelten nicht mehr
            for p in (w.ir, w.original):
                shutil.rmtree(p, ignore_errors=True)
            w.merke(umwandler=self.k['umwandler'])
        gut, gesamt, _ = self.bloecke('convert', self.k['umgewandelt'], UMWANDELN_BLOCK, {'WINMAC_METAL_IR_ONLY': '1'}, self.alle_pipelines())
        return gut, gesamt

    def beweise(self):
        from beweisen import BEWEISE
        da = {}
        for name, gilt, _ in self.proben():
            b = lies_json(self.w.ordner/name, {}) or {}
            da.update((b.get('ergebnis') or {}) if b.get('gilt') == gilt else {})
        # M1 bis M4: Nur dort setzt Apples Umwandler Pruefungen (metal-bridge.sh, ir_compat_flags), die ein Teil der Optimierer herausnehmen darf (optimierer/irgrenze.py)
        return tuple(n for n in BEWEISE if da.get(n) is True)+(('checks',) if self.w.familie < 1010 else ())

    def beweis_gilt(self):
        return kurz(self.w.kennung, self.w.geraet.get('build'), datei_kennung(HIER/'beweis/beweis.m'), datei_kennung(HIER/'beweis/soll.json'))

    def proben(self):
        """(Datei, woran ihr Ergebnis haengt, Satz davor). Zwei Dateien: Kommt eine Probe dazu, muss die lange nicht noch einmal laufen."""
        return (('beweis.json', self.beweis_gilt(), 'Checking on this graphics chip that the optimizers compute exactly the same results (about two minutes on an M5 Pro, longer with fewer cores) ...'),
                ('gleich.json', kurz(self.w.kennung, self.w.geraet.get('build'), datei_kennung(HIER/'beweis/gleich.m')), None))

    def beweis(self):
        """Gilt auf dieser Grafikkarte, worauf sich die Optimierer verlassen? Schritte ohne Beweis laufen hier nicht."""
        import beweisen
        offen = [x for x in self.proben() if (lies_json(self.w.ordner/x[0], {}) or {}).get('gilt') != x[1]]
        fehlt = []
        for name, gilt, satz in offen:
            if satz:
                self.a.sag('note', satz, schritt='improve')
            t0 = time.monotonic()
            erg, text = (beweisen.beweisen if name == 'beweis.json' else beweisen.gleiche)(self.w.werk)
            schreib_json(self.w.ordner/name, dict(gilt=gilt, ergebnis=erg, am=time.strftime('%Y-%m-%d %H:%M'), sekunden=round(time.monotonic()-t0),
                                                  chip=self.w.geraet.get('chip'), macos=self.w.geraet.get('macos'), einzeln=text))
            fehlt += [n for n, ok in erg.items() if not ok]
        if fehlt or any(satz for _, _, satz in offen):
            self.a.sag('note', 'All checks passed on this graphics chip.' if not fehlt else
                       'Not proven on this graphics chip: %s. The steps that need it are left out here.' % ', '.join(fehlt), schritt='improve')

    def frueher(self, k_liste):
        """{Datei: Pruefsummen} aus den Listen mit anderen Optimierern. Was damals genauso herauskam, hat LLVM schon einmal geprueft; das ist der groesste
        Teil der Arbeit. Die Liste bleibt neben der neuen liegen, bis die ganz fertig ist."""
        liste, alt, aus = self.w.werk/'verbessert.tsv', self.w.werk/'verbessert.alt.tsv', {}
        if len(zeilen(liste)) > 1 and Merkliste.kopf(liste) != k_liste:
            with open(alt, 'a', encoding='utf-8') as h:
                h.write('\n'.join(zeilen(liste)[1:])+'\n')
        for t in (z.split('\t') for z in zeilen(alt)):
            if len(t) > 5:
                aus.setdefault(t[0], []).append(t[5])
        return aus

    def improve(self, k):
        """Unsere Optimierer ueber jede umgewandelte Datei. Das unveraenderte Original bleibt in original/."""
        from verbessern import eine
        w, k_liste, liste = self.w, self.k['optik'], self.w.werk/'verbessert.tsv'
        w.original.mkdir(parents=True, exist_ok=True)
        for p in w.ir.glob('*.wird.*'):
            p.unlink()
        namen = sorted(p for p in os.listdir(w.ir) if p.endswith('.ir'))
        if not namen:
            raise Abbruch('There are no converted shaders to improve.')
        verbesserte, frueher = {z.split('\t')[0] for z in zeilen(liste)[1:]}, self.frueher(k_liste)
        weg = [n for n in namen if n in verbesserte and not (w.original/n).exists()]
        if weg and Merkliste.kopf(liste) != k_liste:                   # "tidy" hat die Originale geloescht, jetzt werden sie wieder gebraucht
            self.a.sag('note', 'The untouched originals were deleted. Converting %s programs again ...' % zahl(len(weg)), schritt='improve')
            self.merke('convert', ende=None)                           # haelt hier jemand an, wandelt der naechste Lauf zuerst den Rest um
            (w.werk/'convert.fertig').unlink(missing_ok=True)
            for n in weg:
                (w.ir/n).unlink()
            liste.unlink()
            self.convert(self.schritt_stand('convert')['kennung'])
            self.merke('convert', ende=time.strftime('%Y-%m-%d %H:%M:%S'))
            namen, verbesserte = sorted(p for p in os.listdir(w.ir) if p.endswith('.ir')), set()
        for n in namen:                                                # Erst sichern, dann aendern: Was noch nicht gesichert ist, ist noch unveraendert
            if n not in verbesserte and not (w.original/n).exists():
                t = w.original/(n+'.neu')
                t.unlink(missing_ok=True)
                datei_klonen(w.ir/n, t)
                os.replace(t, w.original/n)
        liste = Merkliste(liste, k_liste)
        offen = [n for n in namen if n not in liste.da]
        uhr, vorher, puffer, schlecht = Uhr(self.tempo().get('improve')), len(namen)-len(offen), [], 0
        beweise = self.beweise()
        if offen:
            uhr.aufruf()
            try:
                with verteilt(self.faeden, eine, [(n, str(w.original), str(w.ir), beweise, frueher.get(n, ())) for n in offen], schritte_aus.start, self.ohne, still) as fertige:
                    for i, x in enumerate(fertige, 1):
                        if x.get('fehler'):
                            schlecht += 1
                            self.a.sag('note', '%s: %s' % (x['datei'][:12], x['was']), schritt='improve')
                        else:
                            puffer.append('\t'.join(str(x.get(f, '')) for f in ('datei', 'art', 'was', 'alt', 'neu', 'sha')).replace('\n', ' '))
                        if len(puffer) >= 200:
                            liste.dazu(puffer)
                            puffer = []
                        uhr.fertig()
                        self.fortschritt('improve', vorher+i, len(namen), uhr)
            finally:
                liste.dazu(puffer)
            self.gemessen('improve', uhr, len(namen), sum(liste.da[n].split('\t')[5] not in frueher.get(n, ()) for n in offen if n in liste.da))
        if schlecht:
            raise Abbruch('%d files could not be written. Is the disk full?' % schlecht)
        if frueher:
            w.merke(veraltet=(w.stand().get('veraltet') or 0)+sum(n in frueher and z.split('\t')[5] not in frueher[n] for n, z in liste.da.items()))
            (w.werk/'verbessert.alt.tsv').unlink()
        was = [z.split('\t')[2] for z in liste.da.values()]
        self.w.merke(verbessert=sum(x.startswith(('full', 'careful')) for x in was), adressen_behalten=sum(' addresses kept' in x for x in was),
                     vorsichtig=sum(x.startswith('careful') for x in was), original_behalten=sum(x.startswith('kept') for x in was))
        return len(namen), len(namen)

    def native(self, k):
        """Platz fuer einen spaeteren Schritt: Programme, die der Automat ganz neu schreibt. Er laege in nativ.py und bekaeme nur
        Ordner auf diesem Mac: hinein w.original, hinaus w.ir. Heute gibt es ihn nicht."""
        if not (HIER/'nativ.py').is_file():
            return 0, 0
        from nativ import umschreiben
        return umschreiben(self.w, self.a)

    def warm(self, k):
        """Jede Pipeline einmal fuer genau diese Grafikkarte bauen, Rechenprogramme zuerst. Je Block entsteht eine Archivdatei. Mit anderen Optimierern
        bleiben die Archive: Gesucht wird darin nach dem Inhalt, also wird nur gebaut, was anders ist. Was niemand mehr sucht, kostet nur Platz; ist es
        mehr als ein Drittel, faengt das Archiv neu an."""
        s = self.w.stand()
        if s.get('archiv') != self.k['archiv'] or (s.get('veraltet') or 0)*3 > (self.schritt_stand('improve').get('gesamt') or 0):      # anderes macOS: Die alten Archive passen nicht mehr
            for p in self.w.archive.glob('*.metallib'):
                p.unlink()
            for n in ('warm.fertig', 'check.fertig'):
                (self.w.werk/n).unlink(missing_ok=True)
            self.w.merke(archiv=self.k['archiv'], veraltet=0)
        umgewandelt, alle = Merkliste(self.w.werk/'convert.fertig', self.k['umgewandelt']).da, self.alle_pipelines()
        gut, gesamt, _ = self.bloecke('warm', self.k['gewaermt'], WAERMEN_BLOCK, {'WINMAC_METAL_COMPILE_MAX': '1'},
                                      [x for x in alle if not umgewandelt.get(self.marke(x), '').endswith('\tno')])
        self.w.merke(ohne_pipeline=len(alle)-gut)
        return gut, gesamt

    def check(self, k):
        """Zweiter Durchgang ueber alle Pipelines: Alles muss schon im Archiv liegen. Was in genau diesem Archiv schon geprueft ist, gilt weiter: Kommen
        nur Korrekturen dazu, wird auch nur geprueft, was sie aendern. Dazu die Pruefsummen der verbesserten Dateien."""
        fertig = Merkliste(self.w.werk/'warm.fertig', self.k['gewaermt']).da
        gut = [x for x in self.alle_pipelines() if fertig.get(self.marke(x), '').endswith('\tyes')]
        for _ in range(3):
            n, gesamt, neu = self.bloecke('check', self.basis['check'], PRUEFEN_BLOCK, {'WINMAC_METAL_COMPILE_MAX': '1'}, gut)
            if not neu:
                break
            (self.w.werk/'check.fertig').unlink(missing_ok=True)
            self.a.sag('note', '%s pipelines were not in the archive yet and have been added. Checking again.' % zahl(neu), schritt='check')
        else:
            raise Abbruch('The archive does not stay complete: every pass adds pipelines again. Please keep the logs in %s.' % self.w.logs)
        for z in zeilen(self.w.werk/'verbessert.tsv')[1:]:
            t = z.split('\t')
            if t[5] and hashlib.sha256((self.w.ir/t[0]).read_bytes()).hexdigest() != t[5]:      # ohne: Den Aufbau kennen die Optimierer nicht, die Datei blieb, wie sie war
                raise Abbruch('A finished shader changed on disk (%s). Please run "all" again after deleting the workshop folder.' % t[0][:12])
        return n, gesamt

    def publish(self, k):
        """Fertigen Speicher in einem Zug hinstellen. Auf APFS kostet die Kopie keinen Platz."""
        w, neu, alt = self.w, self.w.ordner/'Warmcache.neu', self.w.ordner/'Warmcache.alt'
        n = len(self.alle_pipelines())
        if self.probe:
            return n, n
        for p in (neu, alt):
            shutil.rmtree(p, ignore_errors=True)
        neu.mkdir(parents=True)
        for q in ('shaders', w.archive.name):
            klon(w.cache/q, neu/q)
        dazu = self.gelerntes(neu)
        frueh = list(dict.fromkeys(x for p in (*w.heim.glob('Gelernt.noindex/*-f%d/early-pipelines.txt' % w.familie), w.fertig/'pipelines/early-pipelines.txt')
                                   for x in zeilen(p) if SCHLUESSEL.fullmatch(x)))
        if not frueh:                                                  # vor der ersten Fahrt weiss es niemand: dann alle Rechenprogramme, ohne sie steht das Bild
            frueh = [z.split('\t')[0] for z in zeilen(self.liste) if z.endswith('\tcompute')]
        frueh = frueh[:8192]
        (neu/'pipelines').mkdir()
        (neu/'pipelines/early-pipelines.txt').write_text('\n'.join(frueh)+('\n' if frueh else ''), encoding='utf-8')
        s, basis, da = w.stand(), self.basis['publish'], self.geprueft()
        ohne = [x for x in self.alle_pipelines() if x not in da]
        schreib_json(neu/'WERKSTATT.json', dict(v=1, gpu=w.kennung, familie=w.familie, build=w.geraet.get('build'), kennung=k if ohne else basis,
                                                grund=self.k['grund'], optik=self.k['optik'], haar=self.haar,
                                                basis=basis, ohne=ohne, mit=sorted(x for x in da if '.' in x), pipelines=n,      # siehe passt()
                                                gelernt=dazu, am=time.strftime('%Y-%m-%d %H:%M'), beweise=list(self.beweise()),
                                                verbessert=s.get('verbessert'), ohne_schritte=self.ohne, auch=self.auch(neu, basis), **self.lesen))
        w.gepackt.unlink(missing_ok=True)                              # gehoert zum alten Speicher; das neue macht der naechste Schritt
        if w.fertig.exists():
            os.replace(w.fertig, alt)
        os.replace(neu, w.fertig)
        shutil.rmtree(alt, ignore_errors=True)
        self.eintragen()
        return n, n

    def pack(self, k):
        """Alle uebersetzten Programme noch einmal in EINER Datei neben dem fertigen Speicher (packen.py). Sie spart dem Spiel nur Arbeitsspeicher: Geht
        es hier nicht, ist trotzdem alles fertig. Erst wenn sie steht, nennt der Speicher sie; ein neuer Speicher (publish) beginnt ohne."""
        w, n, gross = self.w, 0, 0
        try:
            ordner = sorted(p for p in (w.fertig/'shaders').iterdir() if p.is_dir())
            ordner = [p for p in ordner if p.name == w.stand().get('uebersetzer')] or ordner      # nach denen eines frueheren Uebersetzers sieht niemand mehr
            n, gross = packen.packen(ordner, w.gepackt, w.werk, lambda fertig, gesamt: self.a.fortschritt('pack', NAME['pack'], fertig, gesamt))
        except (packen.Unmoeglich, OSError) as e:
            self.a.sag('note', 'The packed shader file could not be made: %s. The shaders are ready all the same, the game only needs more memory without it.' % (
                getattr(e, 'strerror', None) or e), schritt='pack')
            if isinstance(e, (OSError, packen.Platz)):                 # etwa eine volle Platte: beim naechsten Mal noch einmal
                return 0, 0
        schreib_json(w.fertig/'WERKSTATT.json', dict(lies_json(w.fertig/'WERKSTATT.json', {}) or {}, gepackt=dict(v=packen.FASSUNG, programme=n, bytes=gross)))
        return n, n

    def gepackt(self, fertig):
        """Hat der fertige Speicher sein Paket? `fertig`: sein WERKSTATT.json. 0 Byte = es geht auf diesem Mac nicht, dann fehlt auch nichts."""
        d = fertig.get('gepackt') or {}
        try:
            return d.get('v') == packen.FASSUNG and (not d['bytes'] or self.w.gepackt.stat().st_size == d['bytes'])
        except OSError:
            return False

    def auch(self, neu, basis):
        """[Wofuer der Speicher bisher galt], wenn der neue noch alle seine Dateien hat. Wer "M3/M4 Experimental Shader Speedup" (M3 und M4) umstellt, findet so die Shader
        von vorher sofort wieder: Beide Saetze liegen nebeneinander, und keine Datei des einen heisst wie eine des anderen. Mit neuen Optimierern gilt das nicht mehr:
        "improve" rechnet beide neu, gebaut wird nur der eine."""
        alt = lies_json(self.w.fertig/'WERKSTATT.json', {}) or {}
        nie = {} if 'haar' in alt else dict(haar=False)                # so alt, dass es die Shader fuer Haar noch nicht gab
        andere = [{**{f: x.get(f) for f in ('basis', 'kennung', 'ohne', 'mit', 'grund', 'optik', 'haar', 'ohne_schritte', *(('lesen',) if 'lesen' in x else ()))}, **nie} for x in (alt, *(alt.get('auch') or ()))
                  if gilt_fuer(x) not in (None, basis) and x.get('grund') != self.k['grund'] and x.get('optik') == self.k['optik']]
        namen = lambda ordner: {p.relative_to(ordner) for p in ordner.rglob('*') if p.suffix in ('.dxil', '.ir', '.metallib')}
        return andere[:1] if andere and namen(self.w.fertig) <= namen(neu) else []

    def geprueft(self):
        """Jede Pipeline (als marke), die geprueft im Speicher liegt oder hier gar nicht geht, mit und ohne Korrekturen"""
        def erledigt(name, gilt, *enden):
            return {x for x, z in Merkliste(self.w.werk/(name+'.fertig'), gilt).da.items() if z.endswith(enden)}
        return erledigt('check', self.basis['check'], '\tyes') | erledigt('convert', self.k['umgewandelt'], '\tno') | erledigt('warm', self.k['gewaermt'], '\tno')

    def passt(self, fertig):
        """(Hat der fertige Speicher alles? Fehlt ihm hoechstens, was die Korrekturen aendern? Passt er weiter und haben ihn nur andere Optimierer gebaut?)
        `fertig`: sein WERKSTATT.json. `basis` sagt, was er ohne Korrekturen hat, `ohne` nennt die Pipelines, die er nur mit einer hat, `mit` die, die er auch mit einer hat."""
        saetze = (fertig, *(fertig.get('auch') or ()))
        fertig = next((x for x in saetze if gilt_fuer(x) == self.basis['publish']), None)
        if fertig is None:
            return False, False, any(self.gehoert(x) and (x.get('optik', self.optik_von_frueher()), x.get('haar') or False) != (self.k['optik'], self.haar) for x in saetze)
        ganz = not self.fehlt_einzeln(fertig)
        return ganz, not ganz and set(self.offen()) <= set(fertig.get('ohne') or ()) | set(self.varianten or ()), False

    def fehlt_einzeln(self, satz):
        """Fehlt diesem Satz etwas von dem, was einzeln zaehlt (varianten)? Welche Pipelines es sind, steht danach in `fehlt`, fuer was_fehlt()"""
        v, mit = self.varianten, set(satz.get('mit') or ())
        self.fehlt = [x for x in v or () if self.marke(x) not in mit]
        return v is None or bool(self.fehlt) or not set(satz.get('ohne') or ()) <= set(v)

    def eigener(self, fertig):
        """Der Satz im fertigen Speicher (siehe auch()), der zu diesem Programm, diesem macOS und dieser Grafikkarte gehoert, {} = keiner"""
        return next(filter(self.gehoert, (fertig, *(fertig.get('auch') or ()))), {})

    def gehoert(self, fertig):
        """Gehoert der fertige Speicher zu diesem Programm, diesem macOS und dieser Grafikkarte, gleich mit welchen Optimierern? Frueher stand das nur in der
        Kennung, zusammen mit der Liste und den Optimierern von damals. Solange beide noch da sind, laesst es sich nachrechnen."""
        if 'grund' in fertig:
            return fertig['grund'] == self.k['grund']
        return bool(fertig) and (fertig.get('basis') or fertig.get('kennung')) == kurz(kurz(self.vor_haar, self.optik_von_frueher()), self.archiv_von_frueher())

    def optik_von_frueher(self):
        return Merkliste.kopf(self.w.werk/'verbessert.tsv')

    def archiv_von_frueher(self):
        return kurz(self.optik_von_frueher(), self.w.geraet.get('build'), self.w.kennung)

    def von_frueher(self):
        """Vor dem ersten Schritt: Was eine aeltere Fassung gebaut hat, gilt weiter. Bei ihr gehoerten die Optimierer noch zur Kennung des Archivs."""
        fertig = lies_json(self.w.fertig/'WERKSTATT.json', {}) or {}
        if 'grund' not in fertig and self.gehoert(fertig):
            schreib_json(self.w.fertig/'WERKSTATT.json', dict(fertig, grund=self.k['grund'], optik=self.optik_von_frueher()))
        if self.w.stand().get('archiv') == self.archiv_von_frueher():
            self.w.merke(archiv=self.k['archiv'])

    def was_fehlt(self):
        """Der kleine Rest in Worten (EINZELN). Weiss sie noch nicht, welche Pipelines es sind, nennt sie alles, was in Frage kommt"""
        da = set().union(*([self.warum[x] for x in self.fehlt] or self.arten.values()))
        return ' and '.join(t for a, t in EINZELN.items() if a in da) or EINZELN['korrekturen']

    def gelerntes(self, neu):
        """Was das Spiel bei frueheren Laeufen selbst dazugelernt hat (der Starter hebt es auf), bleibt erhalten."""
        n, frisch = 0, (lies_json(self.w.fertig/'WERKSTATT.json', {}) or {}).get('build') in (None, self.w.geraet.get('build'))
        for quelle in self.w.heim.glob('Gelernt.noindex/*-f%d' % self.w.familie):
            for p in quelle.rglob('*'):
                rel = p.relative_to(quelle)
                if not p.is_file() or p.is_symlink() or rel.parts[0] not in ('shaders', self.w.archive.name) or (neu/rel).exists():
                    continue
                if p.suffix == '.metallib' and not frisch:             # Archive gelten nur fuer das macOS, auf dem sie entstanden sind
                    continue
                (neu/rel).parent.mkdir(parents=True, exist_ok=True)
                datei_klonen(p, neu/rel)
                n += 1
        return n

    def eintragen(self):
        """Den fertigen Speicher in pfade.json eintragen, wenn dort noch keiner steht."""
        p = self.w.heim/'pfade.json'
        d = lies_json(p)
        if not isinstance(d, dict):
            return
        neu = False
        for f in ('klassisch', 'hybrid'):
            if isinstance(d.get(f), dict) and not d[f].get('warmcache'):
                d[f]['warmcache'] = str(self.w.fertig)
                neu = True
        if neu:
            schreib_json(p, d)

    # ---- was sie braucht, und woran sie scheitert ------------------------------------------------------------------
    def braucht(self):
        """GB, die frei sein muessen, nach kennungen(). Beim ersten Mal und fuer die Probe eine feste Zahl. Danach nur, was die offenen Schritte hier noch schreiben, und
        was neben ihnen frei bleiben muss: Fehlen ein paar Programme, sind das gut 2 GB. Fruehere Fassungen verlangten auch dafuer 8."""
        w, alle, fertig = self.w, self.alle_pipelines(), lies_json(self.w.fertig/'WERKSTATT.json', {}) or {}
        if self.probe or not alle or not self.schritt_stand('convert').get('kennung'):
            return PLATZ_WEITER if self.probe else PLATZ_NEU

        def offen(name, gilt):                                         # Anteil der Pipelines, die dieser Schritt noch vor sich hat
            da = set() if Merkliste.kopf(w.werk/(name+'.fertig')) != gilt else {z.split('\t', 1)[0] for z in zeilen(w.werk/(name+'.fertig'))[1:]}
            return sum(self.marke(x) not in da for x in alle)/len(alle)
        aktuell, klein, schneller = self.passt(fertig)
        gb = packen.FREI_BLEIBT/1e9+DAZU_GB
        if not aktuell and not klein:
            teil, liste = self.anteil(fertig) if schneller else dict(translate=1, improve=1), w.werk/'verbessert.tsv'
            dateien = sum(n.endswith('.ir') for n in os.listdir(w.ir)) if w.ir.is_dir() else 0
            alt = 0 if Merkliste.kopf(liste) == self.k['optik'] else IR_GB*dateien      # andere Optimierer schreiben jede Datei neu, und nach "tidy" fehlen dafuer die Originale
            gb += (SATZ_GB['translate']*teil['translate']*(not self.erledigt('translate')) + (SATZ_GB['convert']+SATZ_GB['improve'])*teil['translate']*offen('convert', self.k['umgewandelt'])
                   + alt+SATZ_GB['convert']*(alt > 0 and not w.original.is_dir()) + SATZ_GB['warm']*teil['improve']*offen('warm', self.k['gewaermt']))
        return min(PLATZ_WEITER, gb)

    def zu_voll(self):
        """{braucht, frei, fehlt} in GB, wenn die Platte dafuer zu voll ist, sonst None. Nach kennungen()"""
        return self.w.platz(self.braucht()) if frei_gb(self.w.ordner) < PLATZ_NEU else None      # sonst reicht es fuer alles

    def fassung(self):
        """Wofuer ein Fehler gilt: diese Fassung auf diesem macOS. Mit der naechsten faengt das Zaehlen von vorn an"""
        exe = self.w.programm()[1]
        return kurz((lies_json(exe.parent/'fassung.json', {}) or {}).get('commit') or datei_kennung(exe), self.w.geraet.get('build'))

    def setup_lief(self):
        """Setup schreibt pfade.json jedes Mal neu, zuallerletzt: Daran ist zu sehen, ob es seit einem Fehler lief"""
        with contextlib.suppress(OSError):
            return (self.w.heim/'pfade.json').stat().st_mtime_ns

    def gescheitert(self):
        return sorted(self.w.werk.glob('gescheitert-*.json'))

    def darf_schreiben(self):
        """Gehoert werkstatt/ jemand anderem, etwa nach einem Aufruf mit sudo, kommt sie nicht einmal bis zu dem Zettel, den scheitert() zaehlt"""
        p, sperre = self.w.werk, self.w.sperre
        while not os.path.exists(p):
            p = p.parent
        return os.access(p, os.W_OK) and (os.access(sperre, os.W_OK) or not os.path.exists(sperre))

    @contextlib.contextmanager
    def merkt_fehler(self):
        """Um einen ganzen Durchgang. Der Zettel liegt schon vorher da: Stuerzt alles ab, die Werkstatt oder der Mac, bleibt er liegen und zaehlt. Loeschen geht auch auf
        einer vollen Platte. Wer anhaelt oder selbst etwas dagegen tun kann, scheitert nicht. Ein gutes Ende raeumt alle weg, aber nur, wenn der fertige Speicher danach
        auch passt: Sonst bliebe es Pflicht, obwohl sie jedes Mal "fertig" sagt."""
        gilt, p = self.fassung(), self.w.werk/('gescheitert-%d.json' % time.time_ns())
        for q in self.gescheitert():
            if (lies_json(q, {}) or {}).get('fassung') != gilt:
                q.unlink()
        with contextlib.suppress(OSError):
            schreib_json(p, dict(fassung=gilt))
        try:
            yield
        except BaseException as e:
            voll = getattr(e, 'errno', None) in VOLL or frei_gb(self.w.ordner) < packen.FREI_BLEIBT/1e9
            hilft = 'platz' if voll else getattr(e, 'hilft', '')
            if isinstance(e, (Pause, KeyboardInterrupt, BrokenPipeError)) or hilft not in ('', 'setup'):
                p.unlink(missing_ok=True)
            else:
                with contextlib.suppress(OSError):
                    schreib_json(p, dict(fassung=gilt, hilft=hilft, kurz=getattr(e, 'kurz', repr(e)), setup=self.setup_lief(), am=time.strftime('%Y-%m-%d %H:%M')))
            raise
        self.kennungen()                                               # damit rechnet auch status()
        if self.passt(lies_json(self.w.fertig/'WERKSTATT.json', {}) or {})[0]:
            for q in self.gescheitert():
                q.unlink()

    def scheitert(self, laeuft):
        """(Wie oft hintereinander hat ein Fehler sie beendet, gegen den hier niemand etwas tun kann?, der letzte Fehler oder {}). Gemeint sind Fehler von uns: Ab
        FREI_NACH von ihnen laesst status() das Spiel trotzdem starten, sonst kaeme jemand deswegen gar nicht mehr hinein. Was Setup richten kann, zaehlt nur, wenn Setup
        danach lief und es wieder daran lag."""
        gilt = self.fassung()
        alle = [x for x in (lies_json(p) for p in self.gescheitert()) if isinstance(x, dict) and x.get('fassung') == gilt]
        alle = alle[:-1] if laeuft else alle                           # der letzte Zettel gehoert dem, der gerade arbeitet
        danach = len({x.get('setup') for x in alle if x.get('hilft') == 'setup'}) > 1
        return sum(danach or x.get('hilft') != 'setup' for x in alle), alle[-1] if alle else {}

    # ---- alles der Reihe nach -------------------------------------------------------------------------------------
    def los(self, ab=''):
        w = self.w
        w.paket()                                                      # erst nachsehen, ob Spiel und Programm da sind: Die Pruefung der Grafikkarte dauert zwei Minuten
        w.pruefe_programm()
        w.fest = w.schalter()                                          # bis zum Ende dieselben: Stellt inzwischen jemand "M3/M4 Experimental Shader Speedup" um, mischten sich sonst zwei Saetze
        self.kennungen()
        voll = self.zu_voll()
        if voll:
            raise Abbruch('There is not enough free space for "Make native". It needs %(braucht)g GB, and %(frei)g GB are free. Please free up %(fehlt)g GB more.' % voll, 'platz')
        self.beweis()
        k, t0 = self.kennungen(), time.monotonic()
        self.von_frueher()
        offen = bool(ab)
        for name, titel in SCHRITTE:
            s = self.schritt_stand(name)
            if self.erledigt(name) and not (offen and (name == ab or name in ('check', 'publish'))):
                continue
            self.schritt, t = name, time.monotonic()
            if name == ab:
                w.merke(archiv='')
            if name != 'native':
                self.a.sag('note', titel+' ...', schritt=name, name=titel)
            alt = s.get('sekunden') or 0 if s.get('kennung') == k[name] and not s.get('ende') else 0     # angehalten und fortgesetzt: Zeiten zusammenzaehlen
            self.merke(name, kennung=k[name], ende=None, sekunden=alt)
            self.echt = name not in ('translate', 'convert', 'improve', 'warm')      # die anderen sagen es in gemessen()
            try:
                fertig, gesamt = getattr(self, name)(k[name])
            finally:
                sek = round(alt+time.monotonic()-t, 1)
                self.merke(name, sekunden=sek)
            self.merke(name, ende=time.strftime('%Y-%m-%d %H:%M:%S'), fertig=fertig, gesamt=gesamt, **(dict(voll=sek) if self.echt or alt else {}))
            if name == 'collect':
                k = self.kennungen()                                   # ab hier haengt alles an der Liste, die jetzt da ist
            if name != 'native':
                self.a.fortschritt(name, titel, fertig, gesamt, 0, immer=True)
        return time.monotonic()-t0

    def overlap_offen(self):
        """Fehlt eine Liste, die das Spiel nehmen koennte? Nie, solange noch niemand eine angesehen hat, und nie auf einem Chip, auf dem der Starter sie nicht
        nimmt. Vermerkt wird davon nichts: Nimmt er sie nach einem Update auch dort, macht das naechste `all` sie"""
        return bool(ueberlappung.PROVEN) and ueberlappung_chips.used(self.w.familie) and self.w.stand().get('overlap') != kurz(self.k['translate'], datei_kennung(HIER/'ueberlappung.py'))

    def overlap(self):
        """Die Liste fuer WINMAC_M4_SHADOW_LISTEN (ueberlappung.py). Uebersetzt ist schon alles, unser Programm sagt nur noch einmal, welche Datei zu welchem
        Programm gehoert. Der Starter nimmt die Liste nur, wenn sie eine angesehene ist. Rueckgabe: (ein Satz, Pruefsumme)"""
        k, dateien = self.kennungen()['translate'], {}
        if self.schritt_stand('translate').get('kennung') != k or not self.schritt_stand('translate').get('ende'):
            raise Abbruch('The shaders are not translated yet. Please run "all" first.')

        def zeile(z):
            x = ueberlappung.mapping(z)
            if x:
                dateien.setdefault(x[0], set()).add(x[1])
        self.a.sag('progress', 'Last step: listing the programs the next work need not wait for …', schritt='overlap')      # wie weit es ist, sagt unser Programm dabei nicht
        r, log = self.programm('overlap', {'WINMAC_WARM_SHADERS': 'all', 'WINMAC_SHADER_CACHE_MAP_LOG': '1', 'WINMAC_LOG': 'winmac_gpu::metal=info'}, zeile, pipelines=False)
        if r or not dateien:
            raise self.fehler('translate', log, r)
        arten, alle = {}, [(x, str(self.w.cache/'shaders'/d)) for x, ds in dateien.items() for d in ds]
        with verteilt(self.faeden, arten_von, [alle[i:i+32] for i in range(0, len(alle), 32)], still) as fertige:
            for x, art in itertools.chain.from_iterable(fertige):
                arten.setdefault(x, set()).add(art)
        liste = {x: next(iter(a)) for x, a in arten.items() if len(a) == 1 and a <= set(ueberlappung.KINDS)}
        summe, kaputt = ueberlappung.write(self.w.ordner/ueberlappung.NAME, liste), sum(any((a or '').startswith('error') for a in x) for x in arten.values())
        self.w.merke(overlap=kurz(k, datei_kennung(HIER/'ueberlappung.py')))
        return '%s of %s programs are listed as ones the next work need not wait for%s. %s' % (
            zahl(len(liste)), zahl(len(dateien)), ', %s could not be read' % zahl(kaputt) if kaputt else '', 'Nobody has looked at this list yet, so the game does not use it.'
            if summe not in ueberlappung.PROVEN else 'Somebody has looked at this list, so the game can use it.' if ueberlappung_chips.used(self.w.familie) else
            'Somebody has looked at this list, but the game does not use it on this graphics chip yet.'), summe

    def aufraeumen(self):
        """Nur Eigenes: Wine-Profil, Zwischenspeicher von Apple mit unserem Namen."""
        for art in ('DARWIN_USER_CACHE_DIR', 'DARWIN_USER_TEMP_DIR'):
            o = sp.run(['/usr/bin/getconf', art], capture_output=True, text=True, env=SYSENV).stdout.strip()
            for name in METAL_ORDNER.values() if o else ():
                shutil.rmtree(Path(o)/name, ignore_errors=True)


@contextlib.contextmanager
def wach():
    """Solange sie arbeitet, schlaeft der Mac nicht ein, wie beim Spiel (starter/kern/wache.py). Nur der Bildschirm darf ausgehen. Das aendert keine Einstellung und endet mit
    ihr, auch wenn sie abstuerzt"""
    p = None
    with contextlib.suppress(OSError):
        p = sp.Popen(['/usr/bin/caffeinate', '-i', '-w', str(os.getpid())], env=SYSENV, stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=sp.DEVNULL, start_new_session=True)
    try:
        yield
    finally:
        if p:
            p.kill()
            p.wait()


def still():
    signal.signal(signal.SIGINT, signal.SIG_IGN)
    signal.signal(signal.SIGTERM, signal.SIG_DFL)
    with contextlib.suppress(OSError):         # mit dem niedrigsten Vorrang erlaubt macOS das nicht, und mehr als still geht nicht
        os.nice(5)


def helfer(leitung, tun, start, worte):
    """Ein Prozess von verteilt(). Er endet mit der Werkstatt: Ist sie weg, ist es auch das andere Ende der Leitung"""
    start(*worte)
    with contextlib.suppress(EOFError, OSError):
        leitung.send(None)                     # bereit
        while True:
            leitung.send(tun(leitung.recv()))


@contextlib.contextmanager
def verteilt(anzahl, tun, arbeit, start, *worte):
    """tun(x) fuer jedes x in `arbeit`, auf so viele Prozesse verteilt. Heraus kommt, was fertig ist, wie es kommt. Jeder hat seine eigene Leitung, und keiner wartet auf einen
    anderen: Stirbt einer, endet alles sofort mit einem Fehler (multiprocessing.Pool wartete dann fuer immer). Wer hier hinausgeht, auch angehalten, laesst keinen zurueck."""
    mitte, da, rest = mp.get_context('spawn'), {}, iter(arbeit)

    def ergebnisse():
        laufen = set(da)
        while laufen:
            for leitung in warten(laufen):
                try:
                    x, neu = leitung.recv(), next(rest, None)
                    if neu is None:
                        laufen.discard(leitung)
                    else:
                        leitung.send(neu)
                except (EOFError, OSError) as e:
                    da[leitung].join(5)
                    raise Abbruch('A part of "Make native" was ended too early (code %s), maybe because the memory was full. Quit other programs and click "Make native" again. '
                                  'It goes on where it stopped.' % da[leitung].exitcode) from e
                if x is not None:
                    yield x
    try:
        for _ in range(min(anzahl, len(arbeit))):
            hier, dort = mitte.Pipe()
            p = mitte.Process(target=helfer, args=(dort, tun, start, worte), daemon=True)
            p.start()
            da[hier] = p
            dort.close()                       # sonst merkte hier niemand, dass er tot ist
        yield ergebnisse()
    finally:
        for p in da.values():
            p.kill()                           # nicht terminate(): Wer gerade erst startet, hoert das vielleicht nicht, und dann wartete join() ewig
        for p in da.values():
            p.join()


def arten_von(paare):
    return [*map(ueberlappung.one, paare)]


# ---- Auskunft ohne Arbeit -----------------------------------------------------------------------------------------------
def status(l):
    """Was fertig ist. Startet nichts."""
    w, s = l.w, l.w.stand()
    laeuft = gesperrt(w.sperre) if w.sperre.exists() else False
    fertig_da, gesamt, text = lies_json(w.fertig/'WERKSTATT.json', {}) or {}, s.get('pipelines') or 0, ''
    aus = dict(v=1, gpu=w.kennung, laeuft=laeuft, fertig=0, gesamt=gesamt, bereit=False, klein=False, schneller=False, ungelesen=False, ungepackt=False, text='', ordner=str(w.fertig),
               noetig=False, warum='', hilft='', platz=None, fassung='',      # siehe pflicht()
               schritte=[dict(id=n, name=t, fertig=x.get('fertig') or 0, gesamt=x.get('gesamt') or 0, sekunden=x.get('voll') or x.get('sekunden'), ende=x.get('ende'))      # voll: der letzte echte Durchgang
                         for n, t in SCHRITTE for x in [l.schritt_stand(n)] if n != 'native' or (HIER/'nativ.py').is_file()])
    try:
        k = l.kennungen()
    except Abbruch as e:
        k, text = None, str(e)
    if k:
        aktuell, klein, aus['schneller'] = l.passt(fertig_da)
        aus['klein'], grund = klein, ''
        liste = l.schritt_stand('collect')
        aus['ungelesen'] = liste.get('kennung') != k['collect'] or not liste.get('ende')      # eine neue Fassung kennt vielleicht mehr Pipelines, das sagt erst das Paket
        im_bau = Merkliste.kopf(w.werk/'warm.fertig') == k['gewaermt']      # was je Pipeline erledigt ist, zaehlt auch mit neuen Korrekturen und mit einer laengeren Liste
        liste, offen = set(map(l.marke, l.alle_pipelines())), l.offen()
        nein, warm = (sum(z.endswith(e) and z.split('\t', 1)[0] in liste for z in zeilen(w.werk/n)[1:]) for n, e in (('convert.fertig', '\tno'), ('warm.fertig', '\tyes')))
        warm = warm if im_bau else 0
        aus['gesamt'] = gesamt-nein if gesamt else fertig_da.get('pipelines') or 0
        aus['fertig'] = (aus['gesamt'] if aktuell else min(aus['gesamt'], fertig_da.get('pipelines') or 0) if aus['schneller']
                         else None if aus['klein'] and (l.varianten is None or not im_bau) else warm)      # None: Wie viele es sind, sagt erst das Paket
        aus['ungepackt'] = aktuell and not l.gepackt(fertig_da)
        aus['bereit'] = aktuell and not aus['ungepackt']
        if aus['bereit']:
            text = FERTIG_NEU if aus['ungelesen'] else FERTIG
        elif aktuell:                                                  # gespielt werden kann wie immer
            aus['klein'], text = True, OHNE_PAKET_NEU if aus['ungelesen'] else OHNE_PAKET
        elif aus['klein']:
            text = (KLEIN_NEU if aus['ungelesen'] else KLEIN) % l.was_fehlt()
        elif aus['schneller']:
            haar, einzeln = fehlt_noch(l, fertig_da)
            text = (fuer_chip(l, OHNE_HAAR) if haar else SCHNELLER_OHNE % l.was_fehlt() if einzeln else
                    VERSUCH if l.ohne and l.ohne != l.eigener(fertig_da).get('ohne_schritte') else SCHNELLER)
        elif fertig_da and fertig_da.get('build') != w.geraet.get('build'):
            grund = 'macOS was updated.'
            text = grund+' The pipelines have to be prepared again.'
        elif fertig_da and not warm and l.lesen and not l.m5 and liest(l.lesen) != liest(fertig_da):
            grund = 'You started or ended a trial ("./Start.command trial").'
            text = grund+' It needs shaders of its own, so all have to be prepared again.'
        elif fertig_da and not warm:
            grund = 'The program%s changed.' % (', the game or "M3/M4 Experimental Shader Speedup"' if w.familie == 1009 else ' or the game')
            text = grund+' The shaders have to be prepared again.'
        else:
            text = 'Preparation is running.' if laeuft else 'Preparation was stopped and can continue.' if s.get('schritte') else 'Shaders are not prepared for this graphics chip yet.'
    aus['text'] = text
    if aus['klein']:                                                   # wie lange noch, aus den Messungen auf diesem Mac
        # zuletzt der andere Satz (siehe auch()): Dann geht sie einmal alles durch
        rest = None if aus['ungelesen'] else l.schritt_stand('pack').get('voll') if aktuell else l.rest_klein(len(offen)) if im_bau else None
        if rest:
            aus['rest_s'] = round(rest)
    elif k and not aus['bereit'] and gesamt:
        da = {n: 1 << 40 for n, _ in SCHRITTE if l.erledigt(n)}
        rest = l.schaetzung(aus['gesamt'], dict(da, warm=max(da.get('warm', 0), warm)), l.anteil(fertig_da) if aus['schneller'] else None)
        if rest:
            aus.update(rest_s=round(sum(x for _, x in rest)), hoechstens=aus['schneller'])      # wie viele Pipelines gleich bleiben, weiss erst "improve"
    if k and not aktuell:
        aus.update(pflicht(l, aus, fertig_da, klein, grund), fassung=l.fassung())
    return aus


def pflicht(l, aus, fertig, klein, grund):
    """Startet das Spiel erst nach "Make native"? NUR hier faellt die Entscheidung. Ja, wenn auf diesem Mac schon einmal alles fertig war und jetzt Shader fehlen, die das
    Spiel sonst erst beim Spielen baut, oder deren alte Fassung schaden kann: ein kleiner Teil, die fuer Haar oder alle. Nein beim ersten Mal, und wenn es nur schneller
    ginge, nur die gepackte Datei fehlt, eine neue Fassung mehr kennt (auch, wenn jemand sie schon dazutut und dabei anhaelt) oder jemand etwas ausprobiert ("trial").
    `aus`: was status() schon weiss, `klein`: es fehlen nur Shader, die einzeln zaehlen, `grund`: warum alle neu sein muessen, wenn sie es muessen.
    Rueckgabe: {noetig, warum, hilft, platz}. `hilft`: was der Spieler zuerst selbst tun muss (kern.py, Abbruch)"""
    passt = bool(l.eigener(fertig)) and not klein                      # der fertige Speicher ist der richtige. Ihm fehlt hoechstens, was fehlt_noch() nennt
    haar, einzeln = fehlt_noch(l, fertig) if passt else (False, klein)
    haar = haar and (l.haar == 'order' or l.w.familie != 1008)         # den Befehl der Karte gibt es auf einem M2 nur als Versuch ("trial atomic64"), die Reihenfolge immer
    einzeln = einzeln and bool(l.alle_pipelines())                     # hat jemand werkstatt/ geloescht, kann das niemand mehr nachzaehlen
    if not fertig or passt and not haar and not einzeln:
        return {}
    if not aus['laeuft'] and not l.darf_schreiben():
        return dict(warum=KEIN_RECHT % str(l.w.werk).replace(str(Path.home()), '~'))
    oft, letzter = l.scheitert(aus['laeuft'])
    if FREI_NACH and oft >= FREI_NACH:
        return dict(warum=TROTZDEM % ('twice' if oft == 2 else '%d times' % oft))
    platz = None if aus['laeuft'] else l.zu_voll()
    if platz:
        return dict(noetig=True, hilft='platz', platz=platz, warum=PFLICHT_PLATZ % platz)
    if letzter.get('hilft') == 'setup' and letzter.get('setup') == l.setup_lief():
        return dict(noetig=True, hilft='setup', warum=PFLICHT_SETUP % letzter['kurz'])
    if letzter and letzter.get('hilft') != 'setup':
        return dict(noetig=True, warum=PFLICHT_NOCHMAL)
    m5 = not aus['schneller'] and not klein and l.andersherum in {x.get('grund') for x in (fertig, *(fertig.get('auch') or ()))}
    was = (PFLICHT % (PFLICHT_MEHR if einzeln else PFLICHT_HAAR)+fuer_chip(l, PFLICHT_WEIL) if haar else PFLICHT % l.was_fehlt() if einzeln else
           (PFLICHT_M5 if l.m5 else PFLICHT_M5_WEG) if m5 else PFLICHT_ALLES % grund if grund else PFLICHT_REST)
    if aus.get('rest_s'):
        was += ' It takes %sabout %d min on this Mac.' % ('at most '*bool(aus.get('hoechstens')), max(1, round(aus['rest_s']/60)))
    elif klein:                                                        # wie viele es sind, sagt erst das Paket
        was += ' It takes a few minutes.'
    return dict(noetig=True, warum=was+PFLICHT_M5_AUS*(m5 and l.m5))


def fehlt_noch(l, fertig):
    """(Fehlen dem fertigen Speicher, der sonst passt, die Shader fuer Haar? Fehlt ihm etwas, das einzeln zaehlt?)"""
    satz = l.eigener(fertig)
    da = satz.get('haar')
    wer_weiss = 'haar' in fertig and da is None                        # bis 2026-12-28-4 stand es beim zweiten Satz (auch) nicht. Meistens sind sie da
    da = da == 'order' if l.haar == 'order' else da                    # hat ein M2 sie fuer "trial atomic64" gebaut, fehlen danach die der Reihe nach
    return bool(l.haar) and not da and not wer_weiss, l.fehlt_einzeln(satz)


def fuer_chip(l, satz):
    """OHNE_HAAR und PFLICHT_WEIL fuer diesen Mac. "for seconds" ist auf M3 und M4 gezaehlt. Auf M1 und M2 weiss es niemand, dort steht nur, dass die Karte stehen bleiben kann"""
    return satz.replace(' for seconds', '') if l.haar == 'order' else satz


def bericht(l):
    s = l.w.stand()
    teile = ['%s: %s, %s' % (t, zahl(x['fertig']), dauer(x['sekunden'])) for n, t in SCHRITTE for x in [l.schritt_stand(n)] if x.get('sekunden') and x.get('fertig')]
    extra = ['improved %s of %s shader files (%s keep some of their addresses, %s took the careful recipe, %s kept unchanged)' % tuple(map(zahl, (
        s.get('verbessert', 0), l.schritt_stand('improve').get('gesamt', 0), s.get('adressen_behalten', 0), s.get('vorsichtig', 0),
        s.get('original_behalten', 0))))] if s.get('verbessert') is not None else []
    if s.get('ohne_schluessel'):
        extra.append('%s descriptions in the pack are left out: a shader is missing in it, or this version cannot name a state; the game builds those itself' % zahl(s['ohne_schluessel']))
    return teile, extra


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('tun', choices=['status', 'stand', 'all', 'alles', 'warm', 'vorwaermen', 'trial', 'proof', 'overlap', 'tidy'], metavar='status|all|warm|trial|proof|overlap|tidy')
    ap.add_argument('--json', action='store_true', help='one JSON object per line')
    ap.add_argument('--count', type=int, default=240, help='trial: number of pipelines (default 240)')
    args = ap.parse_args()
    tun = {'stand': 'status', 'alles': 'all', 'vorwaermen': 'warm'}.get(args.tun, args.tun)
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    if signal.getsignal(signal.SIGHUP) == signal.SIG_DFL:              # das Terminalfenster geht zu: wie angehalten. Mit nohup laeuft sie weiter
        signal.signal(signal.SIGHUP, signal.default_int_handler)
    a = Anzeige(args.json)
    try:
        l = Lauf(args.json, probe=max(20, args.count) if tun == 'trial' else 0)
        if tun == 'status':
            x = status(l)
            print(json.dumps(x, ensure_ascii=False) if args.json else '%s: %s\n%s%s of %s pipelines ready.%s\nFolder: %s' % (
                l.w.geraet.get('chip'), x['text'], x['warum'] and x['warum']+'\n', 'All but a few' if x['fertig'] is None else zahl(x['fertig']), zahl(x['gesamt']),
                ' %s %s of work left, measured on this Mac.' % ('At most about' if x.get('hoechstens') else 'About', dauer(x['rest_s'])) if x.get('rest_s') else '', x['ordner']))
            return 0
        with allein(l.w):
            if tun == 'proof':
                l.beweis()
                return 0
            if tun == 'overlap':
                text, summe = l.overlap()
                l.aufraeumen()
                a.sag('done', text, checksum=summe)
                return 0
            if tun == 'tidy':
                vorher = frei_gb(l.w.ordner)
                x = status(l)
                if not x['bereit'] and not x['ungepackt']:             # die gepackte Datei entsteht aus dem fertigen Speicher
                    raise Abbruch('The shaders are not finished yet, so the intermediate files are still needed.')
                for p in (l.w.original, l.w.logs, l.w.ordner/'probe'):
                    shutil.rmtree(p, ignore_errors=True)
                l.aufraeumen()
                a.sag('done', 'Freed about %.1f GB. The finished shaders are untouched. The next "all" makes the originals again.' % max(0, frei_gb(l.w.ordner)-vorher))
                return 0
            with l.merkt_fehler() if tun != 'trial' else contextlib.nullcontext(), wach():
                sek = l.los('warm' if tun == 'warm' else '')
            teile, extra = bericht(l)
            if tun == 'all' and l.overlap_offen():
                try:
                    extra.append(l.overlap()[0])
                except (Abbruch, OSError) as e:                            # die Shader sind fertig, nur eine Ersparnis fehlt
                    extra.append('There is no list of programs the next work need not wait for. %s' % e)
            l.aufraeumen()
            if tun == 'trial':
                extra.append('The whole game has %s pipelines. A sample is too small to say how long they take' % zahl(l.w.stand().get('im_paket')))
                shutil.rmtree(l.w.werk, ignore_errors=True)
            a.sag('done', ('Trial finished' if tun == 'trial' else 'Shaders ready')+' (%s).\n  %s' % (dauer(sek), '\n  '.join(teile+extra)), sekunden=round(sek))
        return 0
    except (Pause, KeyboardInterrupt):
        a.sag('paused', 'Stopped. Everything finished so far is kept; the next call continues here.')
        return 3
    except Abbruch as e:
        a.sag('error', str(e))
        return 1
    except BrokenPipeError:
        raise
    except OSError as e:                                             # voller Datentraeger, fehlende Rechte
        a.sag('error', 'A file could not be read or written: %s%s' % (e.strerror or e, ' (%s)' % e.filename if e.filename else ''))
        return 1
    except Exception as e:                                             # ein Fehler von uns: auch er in einem Satz, und wo es war, steht im Protokoll
        wo = ''
        with contextlib.suppress(Exception):
            l.w.logs.mkdir(parents=True, exist_ok=True)
            (l.w.logs/'error.log').write_text(traceback.format_exc(), encoding='utf-8')
            wo = ' Log: %s' % (l.w.logs/'error.log')
        a.sag('error', 'HybridMac made an error (%r). Click "Make native" again. If it stops at the same place, please report it and add the log.%s' % (e, wo))
        return 1


if __name__ == '__main__':
    with contextlib.suppress(BrokenPipeError):
        sys.exit(main())
