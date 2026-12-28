# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Wer die Grafikkarte neben dem Spiel benutzt, ab der Stufe Medium alle fuenf Sekunden: karte.tsv. Einmal hing sie wegen eines Videos im Browser, und im Log sah es aus, als waere
es das Spiel gewesen. macOS zaehlt je Programm mit, wie lange die Karte fuer es rechnete, hier wird das nur gelesen (17 ms Rechenzeit je Blick, 0,3 % eines Kerns).
Das Log liest spaeter jeder. Darum steht dort nur, was fuer ein Programm es war, ausser es gehoert zu macOS: Das hat jeder Mac."""
import collections
import ctypes as c
import re
import subprocess as sp
import time

TAKT, AB = 5, 2.        # s; ab so viel Prozent der Karte steht ein Programm da
SPALTEN = 'monotonic_ns', 'who', 'pct'
SPIEL = 'the game'
ARTEN = [(name, re.compile(muster)) for name, muster in (
    ("HybridMac's window", r'/HybridMac\.app/'),
    ('a web browser', r'/com\.apple\.WebKit\.|/(?:Safari|Google Chrome|Chromium|[Ff]irefox|Microsoft Edge|Brave Browser|Opera|Vivaldi|Arc|Zen|Orion|DuckDuckGo|Tor Browser)[^/]*\.app/'),
    ('a screen recorder', r'/(?:OBS|ScreenFlow|CleanShot|Screen Studio|Loom|Kap|QuickTime Player)[^/]*\.app/|/(?:screencapture|screencaptureui|replayd)$'),
    ('a chat or a call', r'/(?:Discord|zoom\.us|Microsoft Teams|Slack|FaceTime|WhatsApp|Telegram|Signal|Webex|Skype)[^/]*\.app/'),
    ('a video player', r'/(?:VLC|IINA|mpv|Infuse|Plex|Movist|TV)[^/]*\.app/'),
    ('a moving wallpaper', r'[Ww]allpaper[^/]*$'),
    ('an app of macOS', r'^/System/Applications/'))]
VON_MACOS = re.compile(r'^/(?:System/|s?bin/|usr/(?!local/)|Library/Apple/).*?([^/]+)$')
LIB = c.CDLL('/usr/lib/libSystem.B.dylib', use_errno=True)


def pfad(pid):
    p = c.create_string_buffer(4096)
    n = LIB.proc_pidpath(c.c_int(pid), p, c.c_uint32(len(p)))
    return p.raw[:n].decode('utf-8', 'replace') if n > 0 else ''


def art(p):
    """Was fuer ein Programm, nach seinem Pfad. Sein Name geht niemanden etwas an."""
    p = re.sub(r'^/System/Volumes/(?:Data|Preboot/Cryptexes/\w+)(?=/)', '', p)
    wie = next((name for name, muster in ARTEN if muster.search(p)), None)
    macos = VON_MACOS.match(p)
    return wie or ('macOS: '+macos[1] if macos else 'another program')


def lesen(text):
    """{Kennung der Verbindung zur Karte: (Prozess, bisherige Rechenzeit in ns)}. Ein Programm hat oft mehrere, und sie kommen und gehen einzeln"""
    aus = {}
    for block in text.split('+-o ')[1:]:
        wer, nr = re.search(r'"IOUserClientCreator" = "pid (\d+),', block), re.search(r'\bid (0x[0-9a-f]+)', block)
        if wer and nr:
            aus[nr[1]] = int(wer[1]), sum(map(int, re.findall(r'"accumulatedGPUTime"=(\d+)', block)))
    return aus


def anteile(vorher, jetzt, ns, spiel, pfad=pfad):
    """[(wer, Prozent)] in den `ns` dazwischen: das Spiel, danach alle anderen ab AB Prozent"""
    summe = collections.Counter()
    for nr, (pid, bis) in jetzt.items():
        summe[pid] += max(bis-vorher.get(nr, (pid, 0))[1], 0)
    arten = collections.Counter()
    for pid, n in summe.items():
        if pid != spiel and n:
            arten[art(pfad(pid))] += 100*n/ns
    return [(SPIEL, 100*summe[spiel]/ns)]+[(wer, p) for wer, p in arten.most_common() if p >= AB]


def ioreg():
    return sp.run(['/usr/sbin/ioreg', '-r', '-c', 'AGXDeviceUserClient', '-d', '1'], capture_output=True, text=True, errors='replace', timeout=20).stdout


def aufschreiben(pid, ordner, schluss, holen=ioreg):
    """Laeuft als eigener Faden, bis `schluss` gesetzt ist: Haengt die Karte, laesst auch diese Antwort auf sich warten, und dann soll keine andere Aufzeichnung mitwarten."""
    try:
        with (ordner/'karte.tsv').open('x', encoding='utf-8') as aus:
            aus.write('\t'.join(SPALTEN)+'\n')
            vorher, t0 = lesen(holen()), time.clock_gettime_ns(time.CLOCK_UPTIME_RAW)
            while not schluss.wait(TAKT):
                jetzt, t = lesen(holen()), time.clock_gettime_ns(time.CLOCK_UPTIME_RAW)
                for wer, p in anteile(vorher, jetzt, max(t-t0, 1), pid):
                    aus.write('%d\t%s\t%.1f\n' % (t, wer, p))
                aus.flush()
                vorher, t0 = jetzt, t
    except (OSError, ValueError, sp.SubprocessError):
        pass            # die Aufzeichnung darf ausfallen, das Spiel nicht


def ergebnis(tafel, anfang):
    """Wer wie viel brauchte: {'samples': …, 'others': [dict(who, average_pct, most_pct, minute)]}, die fleissigsten zuerst. {}: nicht aufgezeichnet"""
    zeiten, je = {z['monotonic_ns'] for z in tafel}, collections.defaultdict(list)
    for z in tafel:
        if z['who'] != SPIEL:
            je[z['who']].append((float(z['pct']), int((int(z['monotonic_ns'])-anfang)/6e10)+1))
    andere = [dict(who=wer, average_pct=round(sum(p for p, _ in werte)/len(zeiten), 1), most_pct=max(werte)[0], minute=max(werte)[1]) for wer, werte in je.items()]
    return dict(samples=len(zeiten), others=sorted(andere, key=lambda x: (-x['average_pct'], x['who']))) if zeiten else {}


def text(e, ab=0., spitze=0.):
    """Ein Satz fuer Menschen: alle, die im Mittel `ab` Prozent brauchten oder einmal `spitze`. '' = niemand, oder nicht aufgezeichnet"""
    return ', '.join('%s %.0f %% on average, at most %.0f %% in minute %d' % (x['who'], x['average_pct'], x['most_pct'], x['minute'])
                     for x in (e or {}).get('others', ()) if x['average_pct'] >= ab or x['most_pct'] >= spitze > 0)
