# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Nach einem Update liegt das neue Fenster an seinem Platz, aber offen ist noch das alte: Der rote Knopf schliesst nur ein Fenster, HybridMac laeuft weiter, und ein Klick im
Dock zeigt wieder dasselbe Programm. Ein Fenster, das app/Renewal.swift hat, startet sich dann selbst neu und sagt das hier mit KENNT_ES. Die davor koennen das nicht, aber sie
rufen nach dem Update schon diesen Starter. Er tauscht sie aus: bittet das alte Fenster, sich zu beenden, wie mit Cmd+Q, und oeffnet dann das neue.

Getauscht wird nur, wenn das alles stimmt, und sonst bleibt alles, wie es ist:
  - Unser Elternprozess ist HybridMac.app, vom selben Benutzer, und macOS kennt ihn unter unserer Kennung.
  - Auf der Platte liegt die App aus genau dem Quelltext, der hier liegt.
  - Zu genau dieser wurde noch nicht gewechselt (fenster.json). So wird daraus nie eine Schleife.
  - Drei Sekunden lang lief nichts: kein Spiel, kein "Make native", kein Setup, kein Update, auch keine Frage an diesen Starter.
  - HybridMac ist vorn, und offen ist nur sein Hauptfenster: keine Frage, kein Blatt, kein Menue, keine Anleitung. Und darin steht nicht gerade das Ergebnis eines Benchmarks.
  - Die Grafikkarte hing nicht: Sonst soll dieser Mac gleich neu starten, und danach geht ohnehin das neue auf.
Dabei haelt es dieselbe Sperre wie ein Start. Wer in diesem Augenblick noch auf "Start game" klickt, startet nichts, was gleich ohne Fenster dastuende."""
import contextlib
import ctypes as c
import fcntl
import json
import os
import plistlib
import re
import subprocess as sp
import sys
import time
from pathlib import Path

from . import lauf, protokoll, quelle, wache
from .orte import ORDNER

KENNT_ES = 'WINMAC_HYBRID_RENEWS'       # setzt ein Fenster, das sich selbst neu startet (app/Core.swift)
RUHE, TAKT, HOECHSTENS = 3, .5, 600     # s. Nach zehn Minuten hoert es auf. Es beginnt von vorn, sobald das Fenster wieder etwas fragt
ENDE = 30                               # so lange hat das alte Fenster Zeit, sich zu beenden
GEDULD = 10, 1800                       # so oft gefragt und so lange her (s): Dann kam der Augenblick nie
LEISTE = 60                             # niedriger ist kein Fenster, sondern eine Leiste von macOS
ERGEBNIS = 600                          # so lange (s) sieht sich vielleicht noch jemand das Ergebnis eines Benchmarks an


def merker(orte):
    """Zu welchem Fenster zuletzt gewechselt wurde. Schreibt auch app/Renewal.swift. Weg ist er, wenn jemand gelesen hat, was neu ist"""
    return orte.ordner/'fenster.json'


def gemerkt(orte):
    try:
        z = json.loads(merker(orte).read_text(encoding='utf-8'))
        return z if isinstance(z, dict) else {}
    except (OSError, ValueError):
        return {}


def echt(orte):
    """Vorschauen und Tests haben ihren eigenen Ordner, und ihre App bleibt in aus/ (applications.sh). Dort wird nichts getauscht"""
    return bool(os.environ.get('WINMAC_HYBRID_APPS')) or orte.ordner == ORDNER and not os.environ.get('WINMAC_HYBRID_PFADE')


def app_von(pid):
    """(seit wann sie laeuft, ihr Pfad), wenn dieser Prozess ein HybridMac.app dieses Benutzers ist, sonst (). Der Pfad ist der von seinem Start: Dort kann laengst eine
    andere App liegen"""
    z = sp.run(['/bin/ps', '-o', 'uid=,lstart=,comm=', '-p', str(pid)], env=wache.SYSENV, capture_output=True, text=True, errors='replace', timeout=8).stdout.strip()
    m = re.fullmatch(r'(\d+)\s+(\w{3} \w{3} +\d+ [\d:]{8} \d{4})\s+(/.*/HybridMac\.app)/Contents/MacOS/HybridMac', z)
    return (m[2], Path(m[3])) if m and int(m[1]) == os.getuid() else ()


def fenster(pid):
    """Dasselbe, aber nur fuer das Fenster dieses Ordners. Die App zum Laden nennt keinen: Sie richtet nur ein und reicht selbst weiter (app/Installer.swift)"""
    f = app_von(pid)
    return f if f and (quelle.hierher(f[1]) or not f[1].exists()) else ()


def steht_an(orte, pid=0):
    """(Prozess, seit wann er laeuft) des alten Fensters, das gerade fragt und gleich getauscht wird, sonst None"""
    with contextlib.suppress(OSError, ValueError, sp.SubprocessError):
        if os.environ.get(KENNT_ES) or quelle.vom_fenster(os.environ) == 'same' or not echt(orte):
            return None
        pid = pid or os.getppid()
        f = fenster(pid)
        if f and quelle.auf_der_platte() and gemerkt(orte).get('source') != quelle.quelle() and not lauf.belegt(orte) and not wache.gesperrt(orte):
            return pid, f[0]
    return None


def dauert(orte, zaehlen=True):
    """Zaehlt mit, wie oft das alte Fenster schon fragte, waehrend der Tausch ansteht. True: Er findet seinen Augenblick nicht, also sagt es selbst, was hilft. Wer nach einem Update
    weggeht und erst nach Stunden zurueckkommt, hat erst zweimal gefragt"""
    z, summe = gemerkt(orte), quelle.quelle()
    if z.get('wanted') != summe or not all(isinstance(z.get(n), int) for n in ('since', 'asked')):       # ein kaputter Zettel haelt das Fenster nicht auf
        z = dict(z, wanted=summe, since=int(time.time()), asked=0)
    if zaehlen:
        z['asked'] += 1
        with contextlib.suppress(OSError):
            lauf.schreiben(merker(orte), z)
    return z['asked'] >= GEDULD[0] and time.time()-z['since'] >= GEDULD[1]


def anstossen(starter, pfade, wer):
    """Der Tausch laeuft fuer sich: Diese Antwort hier wartet nicht darauf, und er ueberlebt das alte Fenster (eigene Sitzung)"""
    with contextlib.suppress(OSError):
        sp.Popen([sys.executable, '-I', '-B', '-S', str(starter), *(['--pfade', str(pfade)] if pfade else []), 'renew', *map(str, wer)], cwd='/', stdin=sp.DEVNULL, stdout=sp.DEVNULL,
                 stderr=sp.DEVNULL, start_new_session=True)


def kinder(pid):
    zeilen = sp.run(['/bin/ps', '-A', '-o', 'ppid='], env=wache.SYSENV, capture_output=True, text=True, timeout=8).stdout.split()
    return zeilen.count(str(pid))


def zu_sehen(pid):
    """So viele Fenster dieses Programms sind auf dem Bildschirm, mit jeder Frage, jedem Blatt und jedem offenen Menue. -1: unbekannt. Dafuer braucht niemand eine Erlaubnis,
    nur Titel und Inhalt gaebe macOS nicht her"""
    cg, cf = (c.CDLL('/System/Library/Frameworks/%s.framework/%s' % (n, n)) for n in ('CoreGraphics', 'CoreFoundation'))
    cg.CGWindowListCopyWindowInfo.restype, cg.CGWindowListCopyWindowInfo.argtypes = c.c_void_p, [c.c_uint32, c.c_uint32]
    cf.CFPropertyListCreateData.restype, cf.CFPropertyListCreateData.argtypes = c.c_void_p, [c.c_void_p, c.c_void_p, c.c_long, c.c_ulong, c.c_void_p]
    cf.CFDataGetBytePtr.restype, cf.CFDataGetBytePtr.argtypes = c.c_void_p, [c.c_void_p]
    cf.CFDataGetLength.restype, cf.CFDataGetLength.argtypes = c.c_long, [c.c_void_p]
    cf.CFRelease.argtypes = [c.c_void_p]
    liste = cg.CGWindowListCopyWindowInfo(1, 0)                                   # nur was zu sehen ist
    daten = liste and cf.CFPropertyListCreateData(None, liste, 200, 0, None)      # 200: binaer
    try:
        if not daten:
            return -1
        alle = plistlib.loads(c.string_at(cf.CFDataGetBytePtr(daten), cf.CFDataGetLength(daten)))
        return sum(x.get('kCGWindowOwnerPID') == pid and x['kCGWindowBounds']['Height'] >= LEISTE for x in alle)
    finally:
        for p in filter(None, (daten, liste)):
            cf.CFRelease(p)


def programm(pid):
    """Eine Funktion, die dem Programm dieses Prozesses etwas sagt, None = macOS kennt dort keines unter unserer Kennung"""
    c.CDLL('/System/Library/Frameworks/AppKit.framework/AppKit')
    o = c.CDLL('/usr/lib/libobjc.dylib')
    for f in (o.objc_getClass, o.sel_registerName):
        f.restype, f.argtypes = c.c_void_p, [c.c_char_p]

    def sagen(wem, was, aus=c.c_void_p, *zahl):
        return wem and c.CFUNCTYPE(aus, c.c_void_p, c.c_void_p, *[c.c_int]*len(zahl))(c.cast(o.objc_msgSend, c.c_void_p).value)(wem, o.sel_registerName(was), *zahl)
    app = sagen(o.objc_getClass(b'NSRunningApplication'), b'runningApplicationWithProcessIdentifier:', c.c_void_p, pid)
    kennung = sagen(sagen(app, b'bundleIdentifier'), b'UTF8String', c.c_char_p)
    return (lambda was: sagen(app, was, c.c_bool)) if kennung == quelle.KENNUNG.encode() else None


def oeffnen(app):
    """Gerade nach dem Ende des alten haelt macOS es manchmal noch fuer offen, dann geht es beim naechsten Mal. `open` gibt seine Umgebung an das Fenster weiter, und das an alles,
    was es startet: Sie soll dieselbe sein wie nach einem Klick im Dock, also ohne das LC_ALL aus SYSENV"""
    for i in range(5):
        time.sleep(TAKT)
        if not sp.run(['/usr/bin/open', str(app)], env=dict(PATH=wache.SYSENV['PATH']), stdin=sp.DEVNULL, capture_output=True, timeout=60).returncode:
            return True
    return False


def ergebnis_offen(orte):
    """Steht im alten Fenster wohl noch das Ergebnis eines Benchmarks? Es ist kein eigenes Fenster, sondern eine Seite im Hauptfenster (app/Result.swift): zu_sehen() zaehlt es nicht,
    und wann es jemand zumacht, erfaehrt hier niemand. Also bleibt es eine Weile. Eine Notiz dazu schreibt das Log neu, dann zaehlt die Zeit von vorn"""
    with contextlib.suppress(OSError):
        return any(0 <= time.time()-p.stat().st_mtime < ERGEBNIS and bool(protokoll.sagt(p, 'benchmark_run')) for p in protokoll.alle(orte)[:1])
    return False


def ungestoert(pid):
    """Laeuft oder steht dort gerade nichts, was jemand noch braucht? None: Niemand sitzt davor, also hoert es auf. Kommt jemand zurueck, fragt das Fenster wieder"""
    offen = zu_sehen(pid)
    if offen < 2 and wache.vorn()[0] != pid:
        return None
    return offen == 1 and not kinder(pid)


def tauschen(orte, pid, seit):
    """Wartet auf den richtigen Augenblick und tauscht dann. False: Es blieb alles, wie es war"""
    def noch_da():
        f = fenster(pid)
        return bool(f) and f[0] == seit
    if ergebnis_offen(orte):
        return False
    ziel, ruhig, ende = quelle.quelle(), None, time.monotonic()+HOECHSTENS
    with (orte.ordner/'fenster.lock').open('w') as sperre:
        try:
            fcntl.flock(sperre, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:         # einer wartet schon
            return False
        while ruhig is None or time.monotonic()-ruhig < RUHE:
            gut = ungestoert(pid)
            if gut is None or time.monotonic() > ende or lauf.belegt(orte) or not noch_da():
                return False
            ruhig = (ruhig or time.monotonic()) if gut else None
            time.sleep(TAKT if gut else 1)
        try:
            with lauf.allein(orte):
                app, sagen = quelle.auf_der_platte(), programm(pid)
                if not app or not sagen or quelle.quelle() != ziel or gemerkt(orte).get('source') == ziel or not ungestoert(pid) or not noch_da():
                    return False
                lauf.schreiben(merker(orte), dict(source=ziel, at=int(time.time())))       # zuerst: Geht das nicht, wird nicht getauscht
                sagen(b'terminate')
                ende = time.monotonic()+ENDE
                while noch_da():
                    if time.monotonic() > ende:
                        return False
                    time.sleep(.1)
        except (RuntimeError, ValueError):          # jetzt laeuft doch etwas
            return False
        return oeffnen(app)


def gewechselt(orte):
    """Kam dieses Fenster gerade an die Stelle eines alten?"""
    return quelle.vom_fenster(os.environ) == 'same' and gemerkt(orte).get('source') == quelle.quelle()


def erledigt(orte):
    """Dieses Fenster passt, und der Zettel nennt noch ein anderes: Er ist von einem Wechsel davor, etwa nach "Go back" zu einer Version, die ihn nicht kannte. Bliebe er, wechselte
    HybridMac dorthin nie wieder (app/Renewal.swift)"""
    return quelle.vom_fenster(os.environ) == 'same' and merker(orte).exists() and gemerkt(orte).get('source') != quelle.quelle()


def bleibt_alt(orte, gleich):
    """'open' oder 'disk' (quelle.warum), wenn das Fenster nicht passt und es dabei bleibt, solange niemand etwas tut, sonst ''. `gleich`: steht_an(). Einmal je Fenster,
    das passen wuerde"""
    z, summe = gemerkt(orte), quelle.quelle()
    grund = quelle.warum(os.environ) if echt(orte) and not gleich and z.get('told') != summe else ''
    if grund == 'open' and os.environ.get(KENNT_ES) and z.get('source') != summe:       # Es tauscht sich selbst, sobald an seinem Platz ein anderes liegt
        f = app_von(os.getppid())
        return grund if f and quelle.angaben(f[1]).get('HybridMacSource') == os.environ.get('WINMAC_HYBRID_WINDOW') else ''
    return grund


def gelesen(orte):
    """Jemand hat auf eines der beiden Fenster dazu geantwortet (popups.py)"""
    with contextlib.suppress(OSError):
        if quelle.vom_fenster(os.environ) == 'same':
            merker(orte).unlink(missing_ok=True)
        else:
            lauf.schreiben(merker(orte), dict(gemerkt(orte), told=quelle.quelle()))
