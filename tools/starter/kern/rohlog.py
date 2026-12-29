# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Haelt das rohe Protokoll eines Laufs unter 200 MB, auch wenn jemand stundenlang spielt (rund 2,5 MB je Minute, gemessen am
24.12.2026). Waehrend des Spiels gibt `kuerzen` die Mitte der Datei an die Platte zurueck. Ihre Laenge bleibt dabei gleich, darum
schreibt das Spiel einfach weiter. Was darin stand, hebt mitte.py vorher auf. Nach dem Spiel macht `glaetten` aus beidem wieder eine gewoehnliche Textdatei."""
import contextlib
import fcntl
import os
import struct
import threading
import time

from . import mitte

HOECHSTENS, KOPF, ENDE = 180*2**20, 16*2**20, 80*2**20      # Bytes; der Rest bis 200 MB ist fuer die uebrigen Aufzeichnungen
TAKT = 30               # s
BLOCK = 2**16
F_PUNCHHOLE = 99        # <sys/fcntl.h>; Python 3.9 kennt den Namen noch nicht
LUECKE = b'[cut by HybridMac]'
LUECKEN = (LUECKE, b'[cut by WinMac Hybrid]')      # die zweite schrieben die Fassungen bis zum 24.12.2026; ihre Protokolle lassen sich weiter packen
EINER = threading.Lock()        # am Spielende darf `kuerzen` nicht in die Datei greifen, die `glaetten` gerade liest


def kuerzen(p, raffer=None):
    """Anfang (dort stehen die Einstellungen) und Ende bleiben. `raffer`: Er hebt auf, was dazwischen steht, bei jedem Mal das neue Stueck, damit nie viel auf einmal zu tun
    ist. Rueckgabe: ob etwas wegzunehmen war."""
    with EINER, p.open('r+b') as h:
        s = os.fstat(h.fileno())
        ab, bis = KOPF, (s.st_size-ENDE)//BLOCK*BLOCK
        if raffer and not raffer.dieselbe(h.fileno()):
            return False
        if raffer and bis > ab:
            raffer.weiter(h.fileno(), ab, bis)
        if s.st_blocks*512 <= HOECHSTENS or bis <= ab:
            return False
        if raffer and raffer.heil:
            raffer.fest()
            raffer.heil &= s.st_blocks*512 <= 2*HOECHSTENS      # Ein Sturm von Meldungen: So schnell liest er nicht. Lieber fehlt die Mitte von hier an, als dass die Platte volllaeuft
        if raffer and raffer.heil:
            bis = min(bis, raffer.bis//BLOCK*BLOCK)
            if bis <= ab:
                return False
        fcntl.fcntl(h, F_PUNCHHOLE, struct.pack('=IIqq', 0, 0, ab, bis-ab))
        return True


def aufpassen(p, job):
    """Laeuft als eigener Faden neben dem Spiel. Ein Fehler hier darf weder das Spiel noch die Wache stoeren."""
    with contextlib.suppress(OSError):
        with contextlib.closing(mitte.Raffer(p)) as raffer:
            while job.poll() is None:
                with contextlib.suppress(OSError):      # beim naechsten Mal geht es vielleicht wieder
                    kuerzen(p, raffer)
                time.sleep(TAKT)


def glaetten(p):
    """Schreibt die Datei ohne ihre Luecken neu: mit dem, was von dort aufgehoben ist, sonst mit einem Hinweis an der Stelle. Rueckgabe: Bytes, von denen nichts blieb."""
    with EINER:
        weg = _glaetten(p)
        mitte.neben(p).unlink(missing_ok=True)      # erst jetzt: Bis hierher gilt noch die alte Datei
        return weg


def _glaetten(p):
    fd = os.open(p, os.O_RDONLY)
    neu, kette = p.with_name(p.name+'.neu'), None
    try:
        os.fsync(fd)        # was noch nicht auf der Platte ist, koennte sonst als Luecke gelten
        groesse, stelle, stuecke = os.fstat(fd).st_size, 0, []
        while stelle < groesse:
            try:
                ab = os.lseek(fd, stelle, os.SEEK_DATA)
            except OSError:         # dahinter kommt nichts mehr
                break
            stelle = os.lseek(fd, ab, os.SEEK_HOLE)
            stuecke.append((ab, stelle))
        if len(stuecke) < 2:
            return 0
        weg, kette = 0, mitte.Kette(p)
        passt = bool(kette) and stuecke[0][0] <= kette.ab <= stuecke[0][1]
        if passt:
            stuecke[0] = stuecke[0][0], kette.ab        # die Zeile, in der die Luecke anfaengt, steht ganz im Aufgehobenen
        with neu.open('wb') as aus:
            for nr, (ab, bis) in enumerate(stuecke):
                davor = stuecke[nr-1][1] if nr else 0
                if nr == 1 and passt:
                    davor = kette.schreiben(aus, ab)
                    ab = max(ab, davor)
                if nr and ab > davor:
                    fehlt = ab-davor
                    weg += fehlt
                    aus.write(b'\n%s %.1f MB were left out here to save disk space.\n' % (LUECKE, fehlt/1e6))
                    ab += os.pread(fd, BLOCK, ab).find(b'\n')+1     # die angeschnittene Zeile
                while ab < bis:
                    teil = os.pread(fd, min(2**20, bis-ab), ab)
                    aus.write(teil)
                    ab += len(teil)
            aus.flush()
            with contextlib.suppress(OSError):
                fcntl.fcntl(aus, mitte.F_BARRIERFSYNC)      # erst auf die Platte: Gleich darauf ist beides weg, woraus sie entstand
        os.replace(neu, p)
        return weg
    finally:
        os.close(fd)
        if kette is not None:
            kette.close()
        neu.unlink(missing_ok=True)
