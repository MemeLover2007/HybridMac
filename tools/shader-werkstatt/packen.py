# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Packt die uebersetzten Programme des fertigen Speichers in eine einzige Datei daneben: code.pack.

Das Spiel haelt jedes uebersetzte Programm im Arbeitsspeicher, solange es laeuft. Mit dieser Datei (WINMAC_DXIL_PACK) schlaegt unser Programm dieselben
Bytes hier nach und gibt seine eigene Kopie frei (crates/winmac-gpu/src/pipeline/dxil_pack.rs). Die Seiten einer Datei kann macOS jederzeit fallen lassen,
Arbeitsspeicher nicht. Benutzt wird ein Eintrag nur, wenn jedes Byte stimmt: Eine Datei, die nicht passt, ist nutzlos, nie falsch.

Aufbau, wie ihn der Leser verlangt (Zahlen: 64 Bit, das niedrigste Byte zuerst):
  'DXILPK01', Zahl der Programme | je Programm: BLAKE3 seiner Bytes (32), wo es beginnt, wie lang es ist | die Programme, jedes ab der naechsten durch 16
  teilbaren Stelle, dazwischen und am Ende Nullen
"""
import ctypes
import mmap
import os
import shutil
import struct
import sys
from pathlib import Path

HIER = Path(__file__).resolve().parent
sys.path.insert(0, str(HIER/'optimierer'))
import irbau                                                         # noqa: E402

FASSUNG = 1                                                          # hoeher = auch ein fertiges Paket wird noch einmal gemacht
KOPF, SATZ = b'DXILPK01', 48
HOECHSTENS, PROGRAMME_MAX = 1 << 31, 65536                           # mehr nimmt der Leser nicht (MAX_SIZE, MAX_ENTRIES)
FREI_BLEIBT = 2*10**9                                                # Byte, die auf der Platte neben der Datei frei bleiben muessen
RECHNEN = 7                                                          # Stufe der Rechenprogramme in shader_cache.rs (STAGES)
PROBE = ((b'', 'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262'),
         (bytes(i % 251 for i in range(102400)), 'bc3e3d41a1146b069abffad3c0d44860cf664390afce4d9661f7902e7943e085'))      # aus den Pruefwerten von BLAKE3


class Unmoeglich(Exception):
    """Warum es auf diesem Mac nicht geht, als Teil eines Satzes"""


class Platz(Unmoeglich):
    """Zu wenig frei: Das kann beim naechsten Mal anders sein"""


def blake3():
    """BLAKE3, danach sucht der Leser. Python kennt es nicht. LLVM, das die Werkstatt zum Verbessern ohnehin braucht, bietet es an (llvm-c/blake3.h).
    Geglaubt wird ihm erst nach einer Probe an bekannten Ergebnissen."""
    try:
        lib = ctypes.CDLL(str(Path(irbau.llvm()).parent/'lib/libLLVM.dylib'))
        neu, dazu, ende = lib.llvm_blake3_hasher_init, lib.llvm_blake3_hasher_update, lib.llvm_blake3_hasher_finalize
    except (OSError, AttributeError, RuntimeError) as e:
        raise Unmoeglich('LLVM on this Mac does not offer BLAKE3') from e
    neu.argtypes, dazu.argtypes, ende.argtypes = [ctypes.c_void_p], [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t], [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t]
    neu.restype = dazu.restype = ende.restype = None
    platz, aus = ctypes.create_string_buffer(8192), ctypes.create_string_buffer(32)      # LLVM braucht 1.912 Byte

    def summe(b):
        neu(platz)
        dazu(platz, b, len(b))
        ende(platz, aus, 32)
        return aus.raw
    if any(summe(b).hex() != soll for b, soll in PROBE):
        raise Unmoeglich('BLAKE3 from LLVM gives wrong results on this Mac')
    return summe


def programme(b):
    """[(Stufe, wo es beginnt, wie lang es ist)] in einer Datei des Shader-Speichers (shader_cache.rs, encode_host und encode_linked): 'VSH2' ist ein
    Programm, 'VSL1' ein Mesh-Programm und meist das Pixel-Programm, mit dem es zusammen uebersetzt wurde. Alles andere ist keines."""
    def eins(a, e):                                                  # 'VSH2', Stufe, Laenge, die Bytes selbst; was dahinter kommt, schlaegt niemand nach
        if e-a < 12 or b[a:a+4] != b'VSH2':
            return []
        stufe, n = struct.unpack_from('<II', b, a+4)
        return [(stufe, a+12, n)] if 0 < n <= e-a-12 else []
    if b[:4] != b'VSL1' or len(b) < 9:
        return eins(0, len(b))
    mitte = min(len(b), 8+struct.unpack_from('<I', b, 4)[0])         # dahinter ein Byte (kommt noch ein Pixel-Programm?) und dessen Laenge
    return eins(8, mitte)+eins(mitte+5, len(b))


def dateien(ordner):
    """Die Eintraege eines Shader-Speichers, immer in derselben Reihenfolge. Namen von angefangenen beginnen mit einem Punkt."""
    return sorted(os.path.join(d, n) for d, _, namen in os.walk(ordner) for n in namen if not n.startswith('.'))


def lies(p):
    with open(p, 'rb', buffering=0) as h:
        return h.readall()


def packen(ordner, ziel, werk, sag=lambda fertig, gesamt: None):
    """Jedes Programm aus `ordner` einmal nach `ziel`, geschrieben unter anderem Namen in `werk` und dann umbenannt: Unter seinem Namen steht nie etwas
    Halbes, und wer die Datei davor noch offen hat, behaelt sie. Rueckgabe (Programme, Byte)"""
    summe, alle, wo = blake3(), [p for o in ordner for p in dateien(o)], {}
    for i, p in enumerate(alle):
        b = lies(p)
        for stufe, a, n in programme(b):
            wo.setdefault(summe(b[a:a+n]), (stufe != RECHNEN, i, a, n))      # dieselben Bytes nur einmal: Viele Paare teilen sich ein Programm
        if not (i+1) % 100 or i+1 == len(alle):
            sag(i+1, len(alle))
    # Rechenprogramme zuerst: Das Spiel holt sie gleich beim Start, so liegen sie beisammen. Und sie fehlen als Letzte, wenn nicht alles hineinpasst
    rein, gross = [], 16
    for h, (spaet, i, a, n) in sorted(wo.items(), key=lambda x: x[1]):
        mehr = SATZ+n+(-n % 16)
        if gross+mehr <= HOECHSTENS and len(rein) < PROGRAMME_MAX:
            rein.append((h, i, a, n))
            gross += mehr
    if not rein:
        raise Unmoeglich('there is no translated shader')
    frei = shutil.disk_usage(werk).free
    if frei < gross+FREI_BLEIBT:
        raise Platz('it needs %.1f GB and %d GB have to stay free, but only %.1f GB are' % (gross/1e9, FREI_BLEIBT/1e9, frei/1e9))
    neu = Path(werk)/(Path(ziel).name+'.neu')
    neu.unlink(missing_ok=True)
    try:
        with open(neu, 'xb', buffering=1 << 20) as aus:
            os.fchmod(aus.fileno(), 0o400)                           # der Leser nimmt nur, was niemand mehr aendern kann
            if os.fstat(aus.fileno()).st_mode & 0o222:               # auf einem Datentraeger mit exFAT bleibt jede Datei beschreibbar, ohne eine Meldung
                raise Unmoeglich('this disk does not support read-only files')
            aus.write(KOPF+struct.pack('<Q', len(rein)))
            ab = 16+len(rein)*SATZ
            for h, _, _, n in rein:
                aus.write(h+struct.pack('<QQ', ab, n))
                ab += n+(-n % 16)
            for _, i, a, n in rein:
                aus.write(lies(alle[i])[a:a+n]+bytes(-n % 16))
            aus.flush()
            os.fsync(aus.fileno())
        if lesbar(neu) != len(rein) or neu.stat().st_size != gross:
            raise Unmoeglich('the file came out wrong')
        os.replace(neu, ziel)
    finally:
        neu.unlink(missing_ok=True)
    return len(rein), gross


def lesbar(p):
    """Wie viele Programme der Leser in der Datei faende, 0 = er naehme sie nicht. Dieselben Regeln wie in dxil_pack.rs, parse()"""
    try:
        with open(p, 'rb') as h, mmap.mmap(h.fileno(), 0, access=mmap.ACCESS_READ) as m:
            n = int.from_bytes(m[8:16], 'little')
            ab, da = 16+n*SATZ, set()
            if not 16 <= len(m) <= HOECHSTENS or m[:8] != KOPF or not 1 <= n <= PROGRAMME_MAX or ab > len(m):
                return 0
            for h32, wo, lang in struct.iter_unpack('<32sQQ', m[16:ab]):
                if wo != ab or not lang or wo+lang > len(m) or h32 in da:
                    return 0
                da.add(h32)
                ab = wo+lang+(-lang % 16)
            return n if ab == len(m) else 0
    except (OSError, ValueError):
        return 0
