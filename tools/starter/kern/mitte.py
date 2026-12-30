# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Was aus der Mitte des rohen Protokolls bleibt, wenn rohlog.py sie an die Platte zurueckgibt. Bis 2026-12-29 war sie weg: Wer dreieinhalb Stunden spielte, las danach von 66 Minuten,
und von 93 Aussetzern sagten zwei, wo sie waren.
Vier Fuenftel des Protokolls sind Zeilen mit GPUCLOCK, rund 18 je Bild. Daraus wird hier waehrend des Spiels eine Zeile je Bild (GPUFRAME), gerechnet von derselben Klasse, die es nach dem
Spiel tut (protokoll.Auftraege). Jede andere Zeile bleibt Wort fuer Wort. Beides kommt gepackt neben das Protokoll, rund 8 MB je Stunde, und nach dem Spiel setzt `glaetten` es an
seine Stelle. Darum lesen es alle, die das Protokoll lesen, und keine Zahl ist eine andere, als wenn nie etwas gefehlt haette. Gemessen am 29.12.2026 an dreieinhalb Stunden mit 5,5
Millionen Auftraegen, ohne das Spiel, auf einem M5 Pro: 57 und 71 ms Rechenzeit je Minute (zwei Laeufe), also rund ein Tausendstel eines Kerns, und 12 MB Speicher.
Es steht auf der Platte, bevor das Stueck im Protokoll verschwindet: Stuerzt das Spiel ab, der Starter oder der Mac, geht nichts verloren und zaehlt nichts doppelt."""
import contextlib
import fcntl
import io
import os
import struct
import zlib

NAME = 'Spiel.mitte'
BILD, STAND = b'GPUFRAME ', b'GPUSTATE '
ANLAUF = 2**21          # Bytes vor dem Anfang, die noch einmal gelesen werden: Von welchen Bildern dort schon Auftraege da sind und welche noch fehlen
JE_MAL = 2**24          # so viel liest es hoechstens auf einmal, sonst sind es rund 1,3 MB
HOECHSTENS = 128*2**20  # so gross wird die Datei hoechstens, das sind rund 15 Stunden. Danach fehlt die Mitte wieder, und das Log sagt es
TEXT = 2**30            # und so lang wird das Protokoll daraus hoechstens. Ueblich ist knapp 1 MB je Minute, aber wo sich eine Meldung endlos wiederholt, wird aus 1 MB leicht 100
OHNE_BILD = 10**5       # Auftraege, rund drei Minuten
KOPF = struct.Struct('<4sQQIII')        # Kennung, von, bis (Bytes im Protokoll), Laenge der Zeilen, Laenge des Standes, Pruefsumme von beidem
KENNUNG = b'HMM1'
F_BARRIERFSYNC = 85     # <sys/fcntl.h>: Was bis hierher geschrieben ist, kommt vor allem Spaeteren auf die Platte. Python kennt den Namen nicht


def neben(p):
    return p.with_name(NAME)


class Raffer:
    """Liest mit, waehrend das Spiel schreibt. Geht etwas schief, hoert er auf, und das Protokoll wird trotzdem kurz gehalten (rohlog.kuerzen)."""

    def __init__(self, p):
        self.ziel, self.nummer = neben(p), p.stat().st_ino
        self.heil, self.bis, self.lang, self.h = True, 0, 0, None         # bis: so weit im Protokoll ist alles gelesen und geschrieben, immer am Ende einer Zeile. lang: Bytes Text
        self.a, self.anfang, self.falsch = None, {}, []       # anfang: wann die Ausgabe eines Bildes begann, falsch: Auftraege mit einem Fehler, die noch zu einem spaeteren Bild gehoeren

    def dieselbe(self, fd):
        """Nach dem Spiel macht `glaetten` eine neue Datei daraus. Von der gehoert nichts mehr weg."""
        return os.fstat(fd).st_ino == self.nummer

    def weiter(self, fd, ab, bis):
        """Alles bis vor `bis`, beim ersten Mal ab der Zeile, in der `ab` liegt."""
        if self.heil:
            try:
                self._weiter(fd, ab, bis)
            except Exception:       # die Platte ist voll, oder hier ist ein Fehler: Das Spiel und die Wache merken davon nichts
                self.heil = False

    def _weiter(self, fd, ab, bis):
        from .protokoll import Auftraege
        if self.a is None:
            vorn = max(ab-ANLAUF, 0)
            z = os.pread(fd, ab-vorn, vorn)
            ende = z.rfind(b'\n')+1
            if not ende:
                raise ValueError('no line ends here')
            self.a, self.bis = Auftraege(), vorn+ende
            self.zeilen(z[z.find(b'\n')+1 if vorn else 0:ende])
            self.falsch.clear()
            self.anfang = {x[1]: x[3] for x in self.a.letzte if x[0] == 'p'}
        von = self.bis
        text = os.pread(fd, min(bis-von, JE_MAL), von) if bis > von else b''
        ende = text.rfind(b'\n')+1
        if ende:
            self.schreiben(von, von+ende, b''.join(self.zeilen(text[:ende])))
            self.bis = von+ende
        elif len(text) == JE_MAL:
            raise ValueError('no line ends here')

    def zeilen(self, text):
        """Was von diesen Zeilen bleibt. Nur \\n trennt sie, wie in protokoll_lesen: splitlines() taete es auch an einem \\r, das ein Programm mitten in seine Zeile schrieb."""
        a, aus = self.a, []
        if len(a.offen) > OHNE_BILD:        # Seit Minuten kein Bild, das Fenster ist wohl verdeckt: Hier soll sich nichts ansammeln
            a.offen, a.erste = a.offen[-1000:], {}
        for z in io.BytesIO(text):
            if not z.startswith(b'GPUCLOCK '):
                aus.append(z)
                continue
            fehler, letzter = a.fehler, a.letzte[-1] if a.letzte else None
            a.zeile(z)
            if a.fehler != fehler:
                if a.letzte and a.letzte[-1] is not letzter:       # Die Karte rechnete daran. Steht der Schluss gleich hier, gehoert er noch zum Stand
                    self.falsch.append((a.letzte[-1], z))
                else:
                    aus.append(z)
            if a.bilder:        # nur nach einer Zeile mit p
                self.fertig(aus)
        return aus

    def fertig(self, aus):
        a = self.a
        self.anfang[a.letzte[-1][1]] = a.letzte[-1][3]
        for bild, ende, weite, voll, _, warten, menge, dazu in a.bilder:
            aus.append(b'%s%d %d %d %d %d %d %d %d\n' % (BILD, bild, ende, round(weite*1e6), round(voll*1e6), round(warten*1e6), menge, dazu, self.anfang.pop(bild, 0)))
        a.bilder.clear()
        if self.falsch:
            offen = self.offen()
            aus += [z for x, z in self.falsch if not offen(x)]
            self.falsch = [(x, z) for x, z in self.falsch if offen(x)]
        if len(self.anfang) > 64:
            for alt in sorted(self.anfang)[:-32]:
                del self.anfang[alt]

    def offen(self):
        """Eine Funktion: Zaehlt dieser Auftrag (ein Eintrag aus Auftraege.letzte) noch fuer ein Bild, das erst kommt?"""
        vorher, bilder = self.a.vorher or 0, {bild for bild, _ in self.a.enden}
        letztes = max(bilder, default=0)
        return lambda x: x[4] > vorher or x[1] in bilder or x[1] > letztes > 0

    def stand(self):
        """Die Zeilen, mit denen es an dieser Stelle genauso weitergeht: wann das letzte Bild fertig war, und jeder Auftrag, der erst zu einem spaeteren gehoert."""
        offen, falsch = self.offen(), {id(x): z for x, z in self.falsch}
        aus = [b'%s%d\n' % (STAND, self.a.vorher or 0)]
        for x in filter(offen, self.a.letzte):
            art, bild, gab, an, ende, gut = x
            aus.append(b'GPUCLOCK %s %d %d %d %d %d%s\n' % (art.encode(), bild, gab, an, ende, ende, b'' if art == 'mfx' else b' 1') if gut else falsch.pop(id(x), b''))
        return b''.join([*aus, *falsch.values()])

    def schreiben(self, von, bis, text):
        if self.h is None:
            self.h = self.ziel.open('xb', buffering=0)
        zeilen, stand = zlib.compress(text, 6), zlib.compress(self.stand(), 6)
        stueck = KOPF.pack(KENNUNG, von, bis, len(zeilen), len(stand), zlib.crc32(stand, zlib.crc32(zeilen)))+zeilen+stand
        self.lang += len(text)
        if self.lang > TEXT or self.h.tell()+len(stueck) > HOECHSTENS or self.h.write(stueck) != len(stueck):
            raise OSError('no room')

    def fest(self):
        """Erst danach darf das Stueck im Protokoll weg. Sonst waere nach einem Stromausfall beides fort."""
        try:
            fcntl.fcntl(self.h.fileno(), F_BARRIERFSYNC)
        except (OSError, AttributeError):
            self.heil = False

    def close(self):
        if self.h:
            self.h.close()


class Kette:
    """Die geschriebenen Stuecke, eines hinter dem anderen. Falsch, wenn es keine gibt. Ein halbes am Ende gilt nicht."""

    def __init__(self, p):
        self.h = None
        with contextlib.suppress(OSError):
            self.h = neben(p).open('rb')
        self.stueck = self.naechstes()
        self.ab = self.stueck[0] if self.stueck else 0

    def __bool__(self):
        return bool(self.stueck)

    def naechstes(self):
        kopf = self.h.read(KOPF.size) if self.h else b''
        if len(kopf) < KOPF.size:
            return None
        kennung, von, bis, a, b, summe = KOPF.unpack(kopf)
        rest = self.h.read(a+b) if kennung == KENNUNG and a+b <= HOECHSTENS else b''
        return (von, bis, rest[:a], rest[a:]) if len(rest) == a+b and zlib.crc32(rest) == summe else None

    def schreiben(self, aus, bis):
        """Schreibt die Zeilen mindestens bis zu diesem Byte des Protokolls. Rueckgabe: So weit reichen sie, danach geht es mit dem Protokoll weiter."""
        stelle, stand = self.ab, b''
        while self.stueck and self.stueck[0] == stelle:
            _, stelle, zeilen, stand = self.stueck
            aus.write(zlib.decompress(zeilen))
            if stelle >= bis:
                break
            self.stueck = self.naechstes()
        aus.write(zlib.decompress(stand))
        return stelle

    def close(self):
        if self.h:
            self.h.close()
