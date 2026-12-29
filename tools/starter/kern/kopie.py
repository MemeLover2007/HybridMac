# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Jeder Start spielt auf frischen Kopien: Wine-Profil, Spielstand und vorgewärmter Speicher. APFS legt sie als Klone an,
das dauert Sekunden und kostet fast keinen Platz. Die Originale werden nie beschrieben."""
import contextlib
import ctypes
import filecmp
import hashlib
import os
import re
import subprocess as sp
from pathlib import Path

SYSENV = dict(PATH='/usr/bin:/bin:/usr/sbin:/sbin', LC_ALL='C')
LISTE = 'pipelines/early-pipelines.txt'
LISTE_MAX = 8192        # so viele Einträge liest das Spiel (library.rs, EARLY_MAX)
# Nur fertige Dateien: Solange eine geschrieben wird, steht .tmp in ihrem Namen (metal-bridge.sh, library.rs, cache.rs), und nach einem harten Ende bleibt so etwas liegen
NEU = re.compile(r'(?!.*\.tmp(?:[.-]|$))(metal-cache-v1-f\d+/pipelines-delta-late-\d+-\d+\.metallib|metal-cache-v1-f\d+/ir/.+|shaders/.+)')
GELERNT_MAX = 40000, 4*2**30        # Dateien und Bytes
LIB = ctypes.CDLL('/usr/lib/libSystem.B.dylib', use_errno=True)


def muss(ok, was):
    if not ok:
        raise ValueError(was)


def ordner_kopieren(quelle, ziel, run):
    muss(quelle.resolve() == quelle and quelle.is_dir() and ziel.resolve() == ziel and ziel.is_relative_to(run)
         and not ziel.exists() and not ziel.is_symlink() and run.is_dir() and run.resolve() == run,
         'Not a valid place for a fresh copy.')
    sp.run(['/bin/cp', '-cRp', quelle, ziel], check=True, env=SYSENV)
    muss(ziel.resolve() == ziel and quelle.stat().st_ino != ziel.stat().st_ino, 'The copy is not independent.')


def datei_klonen(quelle, ziel):
    """Eine einzelne Datei als Klon, ohne ein Programm dafür zu starten."""
    if LIB.clonefile(os.fsencode(quelle), os.fsencode(ziel), 0) != 0:
        nr = ctypes.get_errno()
        raise OSError(nr, os.strerror(nr), str(quelle))


def profil_ok(p):
    """Das Wine-Profil hat nur die Laufwerke C und Z und noch keine Spieldaten."""
    muss(p.is_dir() and p.resolve() == p and set((p/'dosdevices').iterdir()) == {p/'dosdevices/c:', p/'dosdevices/z:'} and
         (p/'dosdevices/c:').resolve() == p/'drive_c' and (p/'dosdevices/z:').resolve() == Path('/'),
         'The Wine profile has unexpected drives.')
    muss('"Graphics"=' not in (p/'user.reg').read_text(encoding='utf-8', errors='replace') and
         not any((p/'drive_c/users').glob('*/AppData/Local/winmac')),
         'The Wine profile is not empty, or its window is switched off.')


def abdruck(ordner):
    """Prüfsumme über alle Dateien eines Spielstands. Verweise darin sind nicht erlaubt."""
    summe = hashlib.sha256()
    for q in sorted(ordner.rglob('*')):
        muss(not q.is_symlink(), 'There is a link in the folder with the save.')
        if q.is_file():
            inhalt = hashlib.sha256()
            with q.open('rb') as h:
                for stueck in iter(lambda: h.read(1 << 20), b''):
                    inhalt.update(stueck)
            summe.update(('%s\0%d\0%s\n' % (q.relative_to(ordner), q.stat().st_size, inhalt.hexdigest())).encode())
    return summe.hexdigest()


def im_profil(profil, ziel):
    """Ein Ort unter winmac/data im Benutzerordner dieses Wine-Profils."""
    nutzer = [p for p in (profil/'drive_c/users').iterdir() if p.name not in ('Public', 'Default') and p.is_dir()]
    muss(len(nutzer) == 1, 'The Wine profile does not have exactly one user.')
    return nutzer[0]/'AppData/Local/winmac/data'/ziel


def spielstand_dazu(quelle, profil, ziel, run):
    """Der Spielstand kommt dorthin, wo das Spiel ihn sucht. Die Kopie muss Byte für Byte stimmen."""
    hier = im_profil(profil, ziel)
    hier.parent.mkdir(parents=True, mode=0o700)
    vorher = abdruck(quelle)
    ordner_kopieren(quelle, hier, run)
    muss(abdruck(hier) == vorher, 'The copy of the save does not match the original.')
    for p in (hier, *hier.rglob('*')):
        p.chmod(0o700 if p.is_dir() else 0o600)
    return vorher


def neue_dateien(ordner, ausser=()):
    """Vom Spiel gebaute Grafikprogramme in einem Speicher, die in keinem der Ordner `ausser` liegen. Er hat rund 50.000 Dateien, und nach fast jedem Spiel wird
    nachgesehen: Darum wird je Ordner einmal gefragt, was dort schon liegt, und nicht je Datei."""
    neu = []
    for d, _, namen in os.walk(ordner):
        hier, da = Path(d).relative_to(ordner), set()
        for a in ausser:
            with contextlib.suppress(FileNotFoundError, NotADirectoryError):
                da.update(os.listdir(a/hier))
        neu += [rel for rel in (str(hier/name) for name in namen if name not in da) if NEU.fullmatch(rel) and not (ordner/rel).is_symlink()]
    return neu


def gelernt_ordner(orte, familie):
    """Je Grafikkarte ein eigener Ordner. Er liegt neben pfade.json und kann jederzeit gelöscht werden."""
    return orte.ordner/'Gelernt.noindex'/('hybrid-f%s' % familie)


PROGRAMME = 'shader-containers/programs.bin', 'shader-containers/programs.idx'      # so heissen sie im Speicher (pipeline/containers.rs), der Inhalt zuerst


def programme_ort(orte):
    """Die Programme des Spiels, die unser Programm bis zum ersten Gebrauch auf der Platte haelt (WINMAC_SPILL_SHADERS). Sie haengen nur am Spiel, nicht an
    der Grafikkarte, und der Ordner kann jederzeit geloescht werden: Dann schreibt das Spiel sie beim naechsten Start noch einmal."""
    return orte.ordner/'Gelernt.noindex/programs'


def programme_dazu(speicher, orte):
    """Vor dem Start kommen sie als Klon in den Speicher dieses Laufs. Das kostet keinen Platz, und geschrieben wird nur noch, was neu ist."""
    hier = programme_ort(orte)
    if hier.is_symlink() or not all((hier/Path(n).name).is_file() for n in PROGRAMME):
        return False
    (speicher/PROGRAMME[0]).parent.mkdir(mode=0o700, exist_ok=True)
    for n in PROGRAMME:
        datei_klonen(hier/Path(n).name, speicher/n)
    return True


def programme_aufheben(speicher, orte):
    """Nach dem Spiel, auch nach einem Absturz: Unser Programm glaubt der Datei nichts, was es nicht selbst nachgesehen hat, und eine halbe letzte Zeile
    laesst es weg. Der Inhalt kommt zuerst an seinen Platz: Ein Verzeichnis, das weniger nennt als da ist, passt, umgekehrt nicht. Zurueck: aufgehoben?"""
    hier = programme_ort(orte)
    if hier.is_symlink() or not all((speicher/n).is_file() and not (speicher/n).is_symlink() for n in PROGRAMME):
        return False
    gleich = lambda a, b: b.is_file() and filecmp.cmp(a, b, shallow=False)         # Stueck fuer Stueck
    if gleich(speicher/PROGRAMME[1], hier/Path(PROGRAMME[1]).name) and (hier/Path(PROGRAMME[0]).name).is_file():
        return False                                        # nichts dazugekommen
    hier.mkdir(parents=True, mode=0o700, exist_ok=True)
    for n in PROGRAMME:
        ziel = hier/Path(n).name
        tmp = ziel.with_name(ziel.name+'.neu')
        tmp.unlink(missing_ok=True)
        datei_klonen(speicher/n, tmp)
        tmp.replace(ziel)
    return True


def liste_lesen(p):
    """Die Pipelines, die das Spiel schon beim Laden vorbereitet, die zuletzt gebrauchten vorn."""
    if p.is_symlink() or not p.is_file():
        return []
    return list(dict.fromkeys(re.findall(r'(?m)^[0-9a-f]{32}$', p.read_text(encoding='utf-8', errors='replace'))))


def gelerntes_dazu(speicher, gelernt):
    """Grafikprogramme, die frühere saubere Läufe neu gebaut haben, kommen in den Speicher dieses Laufs, und immer die Liste der
    gebrauchten Pipelines: Ohne sie lädt das Spiel eine Pipeline erst dann, wenn es sie zum ersten Mal zeichnet."""
    if gelernt.is_symlink() or not gelernt.is_dir():
        return 0
    neu = neue_dateien(gelernt, (speicher,))
    for rel in neu:
        (speicher/rel).parent.mkdir(parents=True, exist_ok=True)
        datei_klonen(gelernt/rel, speicher/rel)
    frisch, fest = liste_lesen(gelernt/'early-pipelines.txt'), liste_lesen(speicher/LISTE)
    if frisch:                                              # was gebraucht wurde zuerst, dann der Rest der vorbereiteten Liste
        (speicher/LISTE).write_text('\n'.join(list(dict.fromkeys(frisch+fest))[:LISTE_MAX])+'\n')
    return len(neu)


def lernen(speicher, warm, gelernt):
    """Hebt nach einem sauberen Lauf auf, was das Spiel neu gebaut hat, und seine Liste der gebrauchten Pipelines, auch wenn es
    nichts Neues gebaut hat. Der vorgewärmte Speicher selbst bleibt unverändert. Rückgabe: (neu aufgehoben, Grund, warum nicht)"""
    neu = neue_dateien(speicher, (warm, gelernt))
    alt = [p for p in gelernt.rglob('*') if p.is_file()] if gelernt.is_dir() else []
    voll = bool(neu) and (len(alt)+len(neu) > GELERNT_MAX[0] or
                          sum(p.stat().st_size for p in alt)+sum((speicher/n).stat().st_size for n in neu) > GELERNT_MAX[1])
    if voll:
        neu = []
    gemerkt = gelernt/'early-pipelines.txt'
    liste = liste_lesen(speicher/LISTE)
    dazu = [(LISTE, gemerkt)] if liste and set(liste) != set(liste_lesen(gemerkt) or liste_lesen(warm/LISTE)) else []
    if neu or dazu:
        gelernt.mkdir(parents=True, mode=0o700, exist_ok=True)
    for name, ziel in [(n, gelernt/n) for n in neu]+dazu:
        ziel.parent.mkdir(parents=True, exist_ok=True)
        tmp = ziel.with_name(ziel.name+'.neu')
        tmp.unlink(missing_ok=True)
        datei_klonen(speicher/name, tmp)
        tmp.replace(ziel)
    return len(neu), 'Very many new shaders are kept already. "Make native" moves them into the fixed store.' if voll else ''
