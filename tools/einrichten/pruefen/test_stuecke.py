#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Pruefungen fuer stuecke.py: Dateien und Stuecke daraus laden, pruefen, nach einem Abbruch weitermachen. Das Netz ist ein kleiner Server auf diesem Mac.

  /usr/bin/python3 -I -B tools/einrichten/pruefen/test_stuecke.py"""
import errno
import hashlib
import http.server
import os
import re
import sys
import tempfile
import threading
import unittest
import zlib
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
sys.path[:0] = [str(Path(__file__).resolve().parents[1])]
import stuecke                                                       # noqa: E402
from stuecke import Stueck                                           # noqa: E402

summe = lambda d: hashlib.sha256(d).hexdigest()


def pack(d):
    z = zlib.compressobj(9, zlib.DEFLATED, -15)
    return z.compress(d)+z.flush()


class Netz:
    """Ein Server mit Dateien, der Teile liefert. `stoerung`: was er bei den naechsten Anfragen stattdessen tut"""

    def __init__(self, test):
        self.dateien, self.stoerung, self.gefragt, netz = {}, [], [], self

        class Server(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                was, d = netz.stoerung.pop(0) if netz.stoerung else '', netz.dateien.get(self.path)
                r = re.fullmatch(r'bytes=(\d+)-(\d+)', self.headers.get('Range') or '')
                netz.gefragt.append((self.path, (int(r[1]), int(r[2])+1) if r else None))
                if was == 'fehler' or d is None:
                    return self.send_error(503 if was else 404)
                teil = r and was != 'ganz'
                a, b = (int(r[1]), int(r[2])+1) if teil else (0, len(d))
                self.send_response(206 if teil else 200)
                self.send_header('Content-Length', str(b-a))
                self.end_headers()
                self.wfile.write(d[a:b][:(b-a)//2 if was == 'abgerissen' else None])
        s = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Server)
        s.handle_error = lambda *a: None
        threading.Thread(target=s.serve_forever, daemon=True).start()
        test.addCleanup(lambda: (s.shutdown(), s.server_close()))
        self.ort = 'http://127.0.0.1:%d' % s.server_port
        ohne_warten = mock.patch.object(stuecke.time, 'sleep', lambda s: None)
        ohne_warten.start()
        test.addCleanup(ohne_warten.stop)

    def leg(self, pfad, d):
        self.dateien[pfad] = d
        return self.ort+pfad


class InStuecken(unittest.TestCase):
    def setUp(self):
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.vorrat, self.netz = Path(t.name)/'vorrat', Netz(self)
        self.gross = os.urandom(300_000)
        self.ganz = Stueck('gross.bin', summe(self.gross), len(self.gross), self.netz.leg('/gross.bin', self.gross))
        self.a, self.b, self.c = b'erste Datei'*500, b'zweite Datei'*700, b'weit weg'*300
        archiv = b'K'*1000+pack(self.a)+b'dazwischen'+pack(self.b)+b'x'*200_000+pack(self.c)
        ort = self.netz.leg('/a.zip', archiv)
        self.teile = [Stueck(n, summe(d), len(d), ort, archiv.index(pack(d)), len(pack(d)), True) for n, d in (('a', self.a), ('b', self.b), ('c', self.c))]
        self.mitten = Stueck('mitten', summe(self.gross[5000:9000]), 4000, self.ganz.adresse, 5000, 4000)

    def liegt(self):
        return sorted(p.name for p in self.vorrat.iterdir()) if self.vorrat.is_dir() else []

    def test_nur_was_gebraucht_wird(self):
        """Nahe Teile kommen in einer Anfrage, ferne in einer eigenen, und nichts zweimal"""
        alle = [*self.teile, self.mitten, self.teile[0]]
        n = stuecke.holen(alle, self.vorrat)
        self.assertEqual((n, len(self.netz.gefragt)), (stuecke.ladbar(alle), 3), self.netz.gefragt)
        self.assertLess(n, 10_000)
        self.assertEqual([stuecke.lesen(self.vorrat, s) for s in alle[:4]], [self.a, self.b, self.c, self.gross[5000:9000]])
        self.assertEqual(self.liegt(), sorted(s.sha256 for s in alle[:4]))
        self.assertEqual((stuecke.holen(alle, self.vorrat), len(self.netz.gefragt)), (0, 3))

    def test_abgerissen_geht_es_dort_weiter(self):
        self.netz.stoerung = ['abgerissen', 'fehler', 'abgerissen', 'fehler', 'fehler', 'fehler']      # solange etwas ankommt, gibt es nicht auf
        self.assertEqual(stuecke.holen([self.ganz], self.vorrat), len(self.gross))
        self.assertEqual([b and b[0] for _, b in self.netz.gefragt], [None, 150_000, 150_000, 225_000, 225_000, 225_000, 225_000])
        self.assertEqual((stuecke.lesen(self.vorrat, self.ganz), self.liegt()), (self.gross, [self.ganz.sha256]))

    def test_mitten_drin_abgebrochen(self):
        """Haelt jemand an, liegt nur ein halbes Stueck da, das niemand fuer ein ganzes haelt. Danach geht es dort weiter"""
        echt = stuecke.urllib.request.urlopen

        def urlopen(*a, **k):
            x = echt(*a, **k)
            lesen, mal = x.read, []

            def read(n):
                mal.append(n)
                if len(mal) == 2:
                    raise KeyboardInterrupt
                return lesen(n//4)
            x.read = read
            return x
        with mock.patch.object(stuecke.urllib.request, 'urlopen', urlopen), self.assertRaises(KeyboardInterrupt):
            stuecke.holen([self.ganz], self.vorrat)
        self.assertEqual([p.suffix for p in self.vorrat.iterdir()], ['.teil'])
        self.assertFalse(stuecke.da(self.vorrat, self.ganz))
        da = next(self.vorrat.iterdir()).stat().st_size
        self.assertGreater(da, 0)
        self.assertEqual(stuecke.holen([self.ganz], self.vorrat), len(self.gross)-da)
        self.assertEqual((self.netz.gefragt[-1], self.liegt()), (('/gross.bin', (da, len(self.gross))), [self.ganz.sha256]))

    def test_falsche_summe(self):
        """Etwas anderes am selben Ort nimmt es nicht, und es bleibt nichts davon liegen. Ein altes halbes Stueck, das nicht mehr passt, laedt es einmal neu"""
        self.netz.leg('/gross.bin', os.urandom(300_000))
        with self.assertRaisesRegex(stuecke.Fehler, r'gross.bin is not the expected file \(wrong checksum\)'):
            stuecke.holen([self.ganz], self.vorrat)
        self.assertEqual((len(self.netz.gefragt), self.liegt()), (2, []))
        self.netz.leg('/a.zip', os.urandom(300_000))
        with self.assertRaisesRegex(stuecke.Fehler, 'wrong checksum'):
            stuecke.holen(self.teile, self.vorrat)
        self.assertEqual(self.liegt(), [])
        self.netz.leg('/gross.bin', self.gross)
        self.netz.stoerung = ['abgerissen', *['fehler']*stuecke.VERSUCHE]
        with self.assertRaises(stuecke.Netz):
            stuecke.holen([self.ganz], self.vorrat)
        halb = next(self.vorrat.iterdir())
        halb.write_bytes(b'von gestern')
        self.assertEqual(stuecke.holen([self.ganz], self.vorrat), 2*len(self.gross)-len(b'von gestern'))
        self.assertEqual(self.liegt(), [self.ganz.sha256])
        (self.vorrat/self.ganz.sha256).write_bytes(b'im Vorrat veraendert')
        self.assertFalse(stuecke.da(self.vorrat, self.ganz))
        with self.assertRaisesRegex(stuecke.Fehler, 'was changed afterwards'):
            stuecke.lesen(self.vorrat, self.ganz)

    def test_volle_platte(self):
        """Das halbe Stueck macht wieder Platz, und der Grund bleibt der Grund: Es ist kein Netzfehler"""
        class Voll:
            def __init__(self, *a):
                self.h = open(*a)
            def __enter__(self):
                return self
            def __exit__(self, *a):
                self.h.close()
            def seek(self, n):
                self.h.seek(n)
            def write(self, d):
                self.h.write(d[:10])
                raise OSError(errno.ENOSPC, 'No space left on device')
        with mock.patch.object(stuecke, 'open', Voll, create=True), self.assertRaises(OSError) as x:
            stuecke.holen([self.ganz], self.vorrat)
        self.assertEqual((x.exception.errno, len(self.netz.gefragt), self.liegt()), (errno.ENOSPC, 1, []))
        stuecke.holen([self.ganz], self.vorrat)

    def test_ein_server_ohne_teile(self):
        self.netz.stoerung = ['abgerissen', 'ganz']                    # eine ganze Datei faengt dann von vorn an
        stuecke.holen([self.ganz], self.vorrat)
        self.assertEqual(stuecke.lesen(self.vorrat, self.ganz), self.gross)
        self.netz.stoerung = ['ganz']
        with self.assertRaisesRegex(stuecke.Fehler, 'does not send single parts of mitten'):
            stuecke.holen([self.mitten], self.vorrat)

    def test_niemand_antwortet(self):
        self.netz.stoerung = ['fehler']*stuecke.VERSUCHE
        with self.assertRaisesRegex(stuecke.Netz, 'gross.bin could not be loaded: Service Unavailable'):
            stuecke.holen([self.ganz], self.vorrat)
        self.assertEqual(len(self.netz.gefragt), stuecke.VERSUCHE)
        del self.netz.dateien['/gross.bin']                           # weg ist weg, da hilft kein zweiter Versuch
        with self.assertRaisesRegex(stuecke.Fehler, 'no longer where it was published'):
            stuecke.holen([self.ganz], self.vorrat)
        self.assertEqual(len(self.netz.gefragt), stuecke.VERSUCHE+1)
        with self.assertRaises(stuecke.Netz):
            stuecke.holen([self.ganz._replace(adresse='http://127.0.0.1:9/x')], self.vorrat)

    def test_sagt_unterwegs_wie_weit_es_ist(self):
        gesagt = []
        with mock.patch.object(stuecke, 'MELDEN', 100_000), mock.patch.object(stuecke, 'HAPPEN', 30_000):
            stuecke.holen([self.ganz], self.vorrat, gesagt.append)
        self.assertEqual(len(gesagt), 4)
        self.assertTrue(gesagt[0].startswith('gross.bin: 0 of 0 MB'), gesagt)


if __name__ == '__main__':
    unittest.main()
