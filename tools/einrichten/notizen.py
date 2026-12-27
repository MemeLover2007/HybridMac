#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Title notes, for Series X above all: a title profile, the file our program reads with WINMAC_TITLE_PROFILE (its form is described in
crates/winmac-core/src/profile.rs and crates/winmac-game/src/profile.rs).

With Series X the game chooses its upscaler itself. FSR 4 and MetalFX only get a picture if our program changes that choice, and for that
it has to know places in the game. With every console it helps to know the program after which the game forgets a barrier: then the graphics
chip only waits where the game asks for it, and every frame is ready a little earlier. And the game has a first-person view of its own: to
switch it, our program has to know where the game chooses its camera. To show PlayStation's symbols or keys in the game's own hints, it has to know
how the game finds the movie with its button symbols. This repository contains none of this. The author of the original WinMac
publishes it in seven files of its source (GPL-3.0-or-later). Setup asks, gets the seven files, checks their checksums and writes the notes from
them, on this Mac and only here. This program knows how to read them, and nothing that is in them. It never runs the third one, a shell script.

  notizen.py make FIXES UPSCALER START PLACES VIEW RUN SYMBOLS TARGET     those seven files (title_fixes.rs, upscaler.rs, play-main-mac.sh, hooks.rs,
                                                                          firstperson.rs, run.rs, prompts.rs), TARGET: the notes"""
import hashlib
import re
import sys
from pathlib import Path

HIER = Path(__file__).resolve().parent
sys.path.insert(0, str(HIER))
from korrekturen import KONSTANTE, Fehler, hinstellen, summe         # noqa: E402

ORDNER, DATEI = 'notizen', 'titel.toml'                               # im Ordner nur-lokal. Eine eigene titel.toml liegt direkt in nur-lokal und geht immer vor
# Die Dateien des Originals (Pfad, Groesse, Pruefsumme), und was daraus wird. Alles ist fest: Etwas anderes wird nie benutzt.
MARKE = 'v0.1.15'
QUELLEN = (('apps/winmac/src/title_fixes.rs', 9451, '81638b062e7b1f2781b580d0d0c5338ba18b512e810161c0d63c54d976a91afa'),
           ('crates/winmac-loader/src/upscaler.rs', 30177, 'eb8bdec6133018143e8b368ec1d0b221c5f6ae99ad28561113654a34ffd5d7e2'),
           ('tools/macos/play-main-mac.sh', 31964, '74006805958857b6b866003e2dc829917341315d2900d0375bad0b41066e9679'),
           ('crates/winmac-game/src/hooks.rs', 18653, '3e63b8ba3623b40b0825f8e33b303ff8e591dade69d01fe6393fc16f756ca42e'),
           ('crates/winmac-hle/src/firstperson.rs', 2517, 'a4cefcd20b691d9bd79996c1c67ce0c069b2c7dca261b77ecc6c429789b8fe52'),
           ('apps/winmac/src/run.rs', 63115, 'ecb2b054cdd84ac4a57aeba0420184dd69f4e09253971a7ce382c38a6177918a'),
           ('crates/winmac-game/src/prompts.rs', 98436, '9d5caf8558c28dc682c3b69a4f82f6054cf3cb2992eaef7057873d5de496f074'))
ERGEBNIS = 'c5585bfd91f6b35a2b4ec67b072e9014b3f75493736599e2bb86240ee2e23bb6'
BAU = HIER.parents[1]/'apps/winmac/src/hooks.rs'                      # hier nennt unser Programm die eine Fassung des Spiels, fuer die seine Eingriffe gemacht sind
# Die Knoepfe, fuer die unser Programm ein eigenes Bild hat: wie das Original sie nennt, und wie sie in der Notiz heissen (winmac-game, prompts/mod.rs, from_word)
KNOEPFE = dict(A='a', B='b', X='x', Y='y', LeftShoulder='lb', RightShoulder='rb', LeftTrigger='lt', RightTrigger='rt', LeftStick='ls', RightStick='rs', View='view', Menu='menu')
SPRUNG = 5                                                            # so viele Byte braucht unser Programm am Anfang einer Funktion (profile.rs, ENTRY_MIN)


# ---- Was in den Dateien steht -----------------------------------------------------------------------------------------------
def ohne_bemerkungen(text):
    return re.sub(r'//[^\n]*', '', text.split('\n#[cfg(test)]')[0])


def zahlen(t, was, anzahl, hoechstens=0xff, ab=0):
    """Die Zahlen einer Liste der Reihe nach. Etwas anderes als Zahlen, Klammern und Kommas darf nicht darin stehen."""
    muster = r'\b(?:0x[0-9a-fA-F_]+|[0-9]+)\b'
    z = [int(x, 16 if x.startswith('0x') else 10) for x in re.findall(muster, t)]
    if re.sub(muster+r'|[\s,()\[\]]', '', t) or len(z) != anzahl or not all(ab <= x <= hoechstens for x in z):
        raise Fehler('%s: not %d number%s from %d to %d' % (was, anzahl, 's'*(anzahl != 1), ab, hoechstens))
    return z


def ort(t, was):
    """Ein Ort im Spiel. Sein erstes Stueck ist nur der Kopf der Datei"""
    return zahlen(t, was, 1, 2**31-1, 0x1000)[0]


def anfang(code):
    """(Laenge der ersten ganzen Befehle, die zusammen genug Platz fuer unseren Sprung haben; wo darin ein Abstand zum Befehlszaehler steht). Kennt
    nur Befehle, die eine Zahl von 8 Bit mit einem Register oder mit einer Stelle im Spiel verrechnen: Etwas anderes am Anfang wird nicht geraten."""
    i, abstaende = 0, []
    while i < SPRUNG:
        i += 0x40 <= code[i] <= 0x4f                                  # Vorsatz fuer 64 Bit
        art = code[i+1]
        if code[i] not in (0x80, 0x83) or not (art >= 0xc0 or art & 0xc7 == 5):
            raise Fehler('the function begins with an instruction this program does not know')
        if art < 0xc0:
            abstaende.append(i+2)
        i += 3 if art >= 0xc0 else 7
    return i, abstaende


def merkmal(rva, code):
    """(Ort, Bit): das Byte im Spiel, das die Funktion laedt, um gleich danach ein Bit davon zu pruefen. Beides steht in ihren Befehlen."""
    funde = [(rva+m.end(2)+int.from_bytes(m[2], 'little', signed=True), m[4][0]) for m in re.finditer(rb'\x8a([\x05\r\x15\x1d%\-5=])(.{4})\x80(.)(.)', code, re.S)
             if m[3][0] == 0xe0 | m[1][0] >> 3 & 7]
    if len(funde) != 1 or bin(funde[0][1]).count('1') != 1:
        raise Fehler('the function does not test one bit of one byte')
    return funde[0]


def bau():
    """BLAKE3 der einen Fassung des Spiels, die unser Programm kennt. Es nimmt die Notiz nur, wenn die Datei des Spiels genau diese hat."""
    da = re.findall(r'(?m)^const RENDER_BUILD: &str = "([0-9a-f]{64})";', BAU.read_text(encoding='utf-8'))
    if len(da) != 1:
        raise Fehler('This version of HybridMac does not say which version of the game the notes are for, so none are written.')
    return da[0]


def schranken(start):
    """Die Programme, nach denen das Spiel eine Schranke vergisst. Das Original nennt sie im Startskript, und gleich davor, dass sonst nur die Schranken
    des Spiels gelten: Nur zusammen ist beides richtig. Das Skript wird nur gelesen."""
    vorgabe = lambda name: re.findall(r'(?m)^[ \t]*d WINMAC_METAL_%s (\S+)[ \t]*$' % name, start)
    nach = vorgabe('BARRIER_AFTER_PIPES')
    if vorgabe('SERIAL_COMPUTE') != ['0'] or len(nach) != 1 or not re.fullmatch('[0-9a-f]{16}(?:,[0-9a-f]{16})*', nach[0]):
        raise Fehler('the start script does not say once which programs need a barrier')
    return nach[0].split(',')


def kamera(stellen, ansicht):
    """Wo das Spiel seine Kamera waehlt: (Ort und erste Befehle der Funktion, Abstaende darin, Ort der Funktion, die den Zustand der Ansicht gibt, wo darin
    ihre Nummer steht, die Nummer der Ichperspektive). Die ersten vier stehen zusammen in einer Tabelle, die Nummer in der Datei, die sie setzt."""
    funde = re.findall(r'\bfirst_person:\s*Some\(FirstPerson\s*\{([^{}]*)\{([^{}]*)\}([^{}]*)\}\)', ohne_bemerkungen(stellen))
    if len(funde) != 1:
        raise Fehler('first_person: found %d times, not once' % len(funde))
    vorn, funktion, hinten = (re.sub(r'\s', '', x) for x in funde[0])
    f = re.fullmatch(r'rva:(\w+),entry:&\[([^\]]*)\],rip_relative:&\[([^\]]*)\],?', funktion)
    h = re.fullmatch(r',view_state:(\w+),view_mode_at:(\w+),?', hinten)
    nummer = [w for name, typ, w in KONSTANTE.findall(ohne_bemerkungen(ansicht)) if (name, re.sub(r'\s', '', typ)) == ('FIRST_PERSON', 'u32')]
    if vorn != 'select:Function' or not f or not h or len(nummer) != 1:
        raise Fehler('first_person: not in the form this program knows')
    code = zahlen(f[2], 'first_person', f[2].count('0x'))
    if not SPRUNG <= len(code) <= 32:
        raise Fehler('first_person: the function does not begin with 5 to 32 bytes')
    abstaende = zahlen(f[3], 'first_person', len([x for x in f[3].split(',') if x]), len(code)-4)
    return ort(f[1], 'first_person'), code, abstaende, ort(h[1], 'view_state'), zahlen(h[2], 'view_mode_at', 1, 0xfff, 8)[0], zahlen(nummer[0], 'FIRST_PERSON', 1, 0xff)[0]


def symbole(lauf, liste):
    """Wie die Oberflaeche des Spiels ihre Knopfsymbole findet: (Ort des Zeigers auf die Funktion, die sagt, wo ein Film liegt, Ort der Funktion, die einem
    Text der Oberflaeche einen Inhalt gibt, {Nummer eines Symbols: Knopf}). Was mehrere Knoepfe zeigt oder eine Richtung, heisst other und bleibt, wie es ist."""
    funde = re.findall(r'\bHookOffsets\s*\{\s*movie_address_builder:\s*(?:\w+::)*PointerOffset\((\w+)\),\s*string_assign:\s*(?:\w+::)*CodeOffset\((\w+)\),', ohne_bemerkungen(lauf))
    if len(funde) != 1:
        raise Fehler('the place of the button symbols: found %d times, not once' % len(funde))
    block = re.findall(r'\bconst ICONS: &\[\(u32, &\[PadControl\]\)\] = \{(.*?)\n\};', ohne_bemerkungen(liste), re.S)
    zeilen = re.findall(r'\(\s*([0-9]+),\s*(?:&\[([^\]]*)\]|[A-Z]+)\s*\)', block[0]) if len(block) == 1 else []
    aus = {int(nummer): KNOEPFE.get(re.sub(r'^\s*C::|[\s,]+$', '', knoepfe), 'other') for nummer, knoepfe in zeilen}
    if len(aus) != len(zeilen) or max(aus, default=256) > 255 or sorted(w for w in aus.values() if w != 'other') != sorted(KNOEPFE.values()):
        raise Fehler('the list of the button symbols is not in the form this program knows')
    return ort(funde[0][0], 'movie_address_builder'), ort(funde[0][1], 'string_assign'), dict(sorted(aus.items()))


def umwandeln(korrekturen, skalierer, start, stellen, ansicht, lauf, liste, blake3):
    """Der Text der Notiz aus den sieben Dateien des Originals"""
    k, s = ohne_bemerkungen(korrekturen), ohne_bemerkungen(skalierer)
    da = {}
    for name, typ, wert in KONSTANTE.findall(k):
        da.setdefault(name, []).append((re.sub(r'\s', '', typ), wert))

    def wert(name, typ):
        w = da.get(name, [])
        if len(w) != 1 or w[0][0] != typ:
            raise Fehler('%s: not there once as %s' % (name, typ))
        return w[0][1]
    stelle = lambda name, typ='usize': '0x%x' % ort(wert(name, typ), name)
    kette = lambda b: '[%s]' % ', '.join('0x%02x' % x for x in b)
    folge = lambda name, n: kette(zahlen(wert(name, '[u8;%d]' % n), name, n))
    # Zwei Aufrufe: je ein Ort und fuenf Byte
    lesungen = zahlen(wert('RAIN_READS', '[(usize,[u8;5]);2]'), 'RAIN_READS', 12, 2**31-1)
    funde = re.findall(r'\bpicker:\s*\(\s*(\w+),\s*vec!\[([^\]]*)\]', s)
    if len(funde) != 1:
        raise Fehler('picker: found %d times, not once' % len(funde))
    rva, code = ort(funde[0][0], 'picker'), bytes(zahlen(funde[0][1], 'picker', funde[0][1].count('0x')))
    laenge, abstaende = anfang(code+bytes(16))
    ort_merkmal, bit = merkmal(rva, code)
    if laenge > len(code):
        raise Fehler('picker: too short')
    film, zuweisen, bilder = symbole(lauf, liste)
    waehlt, waehlt_anfang, waehlt_abstaende, zustand, nummer_bei, nummer = kamera(stellen, ansicht)
    # Die Namen, unter denen WINMAC_UPSCALER im Original eine Wahl erzwingt: "own" ist der eigene Skalierer des Spiels, "fsr" der Weg ueber FidelityFX
    wahl = {name: int(z) for namen, z in re.findall(r'((?:"\w+"\s*\|\s*)*"\w+")\s*=>\s*Ok\((\d+)\)', s) for name in re.findall(r'\w+', namen)}
    if not {'own', 'fsr'} <= set(wahl) or wahl['own'] == wahl['fsr']:
        raise Fehler('the two upscalers are not named')
    return '''# Made by Setup (tools/einrichten/notizen.py) from seven files of the original WinMac %(marke)s: %(dateien)s.
# They are GPL-3.0-or-later and say whom their content comes from. This file names places in the game: it stays on this Mac.
format = 1
title = "places from the original WinMac %(marke)s"

[image]
blake3 = "%(blake3)s"

[functions]
slot_ensure = { rva = %(slot)s, entry = %(slot_anfang)s }
allocator_lock = { rva = %(zu)s }
allocator_unlock = { rva = %(auf)s }
rain_prepare = { rva = %(regen)s, entry = %(regen_anfang)s }
choose_upscaler = { rva = 0x%(rva)x, entry = %(anfang)s, rip_relative = %(abstaende)s }
choose_camera = { rva = 0x%(waehlt)x, entry = %(waehlt_anfang)s, rip_relative = %(waehlt_abstaende)s }
view_state = { rva = 0x%(zustand)x }
assign_text = { rva = 0x%(zuweisen)x }

[globals]
allocator_lock_object = %(schloss)s
upscaler_features = 0x%(merkmal)x
movie_address = 0x%(film)x

[patches.free_node]
sites = [{ rva = %(knoten)s, old = %(alt)s, new = %(neu)s }]

[range_fix]
slot_ensure = "slot_ensure"
lock_object = "allocator_lock_object"
lock = "allocator_lock"
unlock = "allocator_unlock"
free_node = "free_node"

[rain_fix]
prepare = "rain_prepare"
reads = [%(lesungen)s]
range_at = 0x%(bereich)x

[series_x_temporal]
choose = "choose_upscaler"
features = "upscaler_features"
feature = 0x%(bit)x
from = %(von)d
to = %(nach)d

[first_person]
choose = "choose_camera"
view = "view_state"
number_at = 0x%(nummer_bei)x
number = %(nummer)d

[prompts]
address = "movie_address"
assign = "assign_text"
icons = { %(bilder)s }

[compute]
barrier_after = [%(schranken)s]
''' % dict(marke=MARKE, dateien=', '.join(p for p, _, _ in QUELLEN), blake3=blake3, schranken=', '.join('"%s"' % x for x in schranken(start)), slot=stelle('SLOT_ENSURE'), slot_anfang=folge('SLOT_ENSURE_ENTRY', 15), zu=stelle('LOCK'), auf=stelle('UNLOCK'),
           regen=stelle('RAIN_PREPARE'), regen_anfang=folge('RAIN_PREPARE_ENTRY', 6), rva=rva, anfang=kette(code[:laenge]), abstaende=abstaende, schloss=stelle('ALLOCATOR_LOCK_OBJECT'),
           merkmal=ort_merkmal, knoten=stelle('FREE_NODE_HEAD', 'u32'), alt=folge('FREE_NODE_OLD', 9), neu=folge('FREE_NODE_NEW', 9),
           lesungen=', '.join('{ rva = 0x%x, bytes = %s }' % (ort(str(lesungen[i]), 'RAIN_READS'), kette(zahlen(str(lesungen[i+1:i+6]), 'RAIN_READS', 5))) for i in (0, 6)),
           waehlt=waehlt, waehlt_anfang=kette(waehlt_anfang), waehlt_abstaende=waehlt_abstaende, zustand=zustand, nummer_bei=nummer_bei, nummer=nummer,
           film=film, zuweisen=zuweisen, bilder=', '.join('%d = "%s"' % x for x in bilder.items()),
           bereich=zahlen(wert('RANGE_AT', 'usize'), 'RANGE_AT', 1, 0xffff)[0], bit=bit, von=wahl['own'], nach=wahl['fsr'])


def quellen():
    """Die Dateien des Originals, die es dafuer braucht: (Pfad, Groesse, Pruefsumme)"""
    return QUELLEN


def machen(*dateien_und_ziel):
    """Die Notiz aus den sieben Dateien des Originals, in der Reihenfolge von QUELLEN. Zuletzt steht, wohin sie kommt"""
    *dateien, ziel = dateien_und_ziel
    if [summe(p) for p in dateien] != [s for _, _, s in QUELLEN]:
        raise Fehler('A file for the title notes is not the expected one (wrong checksum). It is not used.')
    b = umwandeln(*(Path(p).read_text(encoding='utf-8') for p in dateien), bau()).encode()
    if hashlib.sha256(b).hexdigest() != ERGEBNIS:
        raise Fehler('The title notes did not come out as expected. They are not used.')
    hinstellen(ziel, b)


if __name__ == '__main__':
    try:
        if len(sys.argv) != len(QUELLEN)+3 or sys.argv[1] != 'make':
            sys.exit(__doc__)
        machen(*sys.argv[2:])
    except (Fehler, OSError) as e:
        sys.exit('error: %s' % e)
