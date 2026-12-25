#!/usr/bin/python3 -IBS
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Ein Wine zum Pruefen: Es antwortet wie `winmac.exe translate --cache`, uebersetzt aber nichts und braucht weder Spiel noch
Grafikkarte. Einstellungen und Aufrufzaehler liegen in schein.json neben dieser Datei."""
import hashlib
import json
import os
import signal
import struct
import sys
import time
from pathlib import Path

HIER = Path(__file__).resolve().parent
S = json.loads((HIER/'schein.json').read_text())
E = os.environ
mac = lambda p: Path(p[2:].replace('\\', '/'))
schluessel = lambda n, art: hashlib.md5(('%s%d' % (art, n)).encode()).hexdigest()
SATZ = 'ohne-pruefung' if E.get('WINMAC_METAL_BOUNDS') == '0' else ''     # "M3/M4 Experimental Shader Speedup": Damit ist jeder Shader ein anderer
FIXES = {}                                                            # Korrekturen einzelner Programme (WINMAC_CODE_FIXES): {Programm: ihre Zeilen}
for z in mac(E['WINMAC_CODE_FIXES']).read_text().splitlines() if E.get('WINMAC_CODE_FIXES', '0') != '0' else ():
    if z.startswith('program '):
        wer = FIXES.setdefault(z.split()[1], [])
    elif z.startswith(('replace ', 'check ')):
        wer.append(z)


def ergebnis(k):
    """Was aus einer Pipeline wird. Mit einer Korrektur oder einem Ersatzprogramm kommt etwas anderes heraus, je nach dem Inhalt"""
    ersatz = mac(E['WINMAC_SHADER_REPLACE_DIR'])/(k[:16]+'.compute.dxil') if 'WINMAC_SHADER_REPLACE_DIR' in E else None
    anders = FIXES.get(k[:16], [])+([ersatz.read_text()] if ersatz and ersatz.is_file() else [])
    return k+SATZ+('+'+hashlib.md5('\n'.join(anders).encode()).hexdigest() if anders else '')


def uebersetzt(i):
    """Was der Uebersetzer fuer Programm i in den Speicher legt (Format: shader_cache.rs): meist ein Programm, jedes siebte Mal Mesh und Pixel zusammen, jedes
    hundertste Mal eine Absage. Zehn aufeinander folgende Paare teilen sich ihr Pixel-Programm. Mit SATZ ist jedes ein anderes."""
    programm = lambda stufe, n: b'VSH2'+struct.pack('<II', stufe, 20+n % 50+len(SATZ))+SATZ.encode()+b'%020d' % n+b'\xee' * (n % 50)+b'Angaben'
    if i % 100 == 99:
        return b'VSHE'+b'geht nicht'
    if i % 7:
        return programm(7 if i % 2 else 5, i)
    mesh = programm(6, i)
    return b'VSL1'+struct.pack('<I', len(mesh))+mesh+(b'\1'+struct.pack('<I', len(programm(5, 10**6+i//70)))+programm(5, 10**6+i//70) if i % 21 else b'\0')


def aufruf(was):
    with open(E['WINMAC_METAL_CACHE']+'/../aufrufe.txt', 'a') as h:
        h.write(was+'\n')


def neu(p, inhalt):
    p.parent.mkdir(parents=True, exist_ok=True)
    if p.exists():
        return False
    p.write_bytes(inhalt if isinstance(inhalt, bytes) else inhalt.encode())
    return True


signal.signal(signal.SIGTERM, lambda *_: os._exit(143))
assert sys.argv[2:4] == ['translate', '--cache'] and mac(sys.argv[-1]).name == 'shaders.rpf'
assert not any(k.startswith('WINMAC_DXIL_PACK') for k in E) and E['WINMAC_NATIVE_MSL'] == '0'
cache = Path(E['WINMAC_METAL_CACHE'])
if 'WINMAC_PREBUILD_KEYS' in E:
    aufruf('index')
    z = ['{0}\tCompute({1})\t["compute {0:.16}"]\t'.format(schluessel(i, 'c'), i) for i in range(S['rechnen'])]
    # `pixel` different pixel programs, so several pipelines share one
    z += ['{0}\tGraphics({1}, 0, Own)\t["mesh {0:.16}", "pixel {2:.16}"]\tstate'.format(schluessel(i, 'g'), i, schluessel(i % S['pixel'], 'p')) for i in range(S['zeichnen'])]
    # A record whose pixel shader lies in two containers gives two lines, and two records can be the same pipeline
    z += ['{0}\tGraphics({1}, 1, Own)\t["mesh {0:.16}", "pixel {2:.16}"]\tstate'.format(schluessel(i, 'g'), i, schluessel(i % S['pixel'], 'p')) for i in range(S['doppelt'])]
    mac(E['WINMAC_PREBUILD_KEYS']).write_text('\n'.join(z+['-\tGraphics\tno name for its state']*S['ohne'])+'\n')
elif 'WINMAC_WARM_SHADERS' in E:
    aufruf('list' if E.get('WINMAC_SHADER_CACHE_MAP_LOG') == '1' else 'shaders '+E['WINMAC_WARM_SHADERS'])
    n, frisch = S['programme'], 0
    teil = range(n) if E['WINMAC_WARM_SHADERS'] == 'all' else range(0, n, int(E['WINMAC_WARM_SHADERS'].split('/')[1]))
    print('STAGE BEGIN v=1 index=0 total=1 workers=1', file=sys.stderr, flush=True)
    for i in teil:
        f = neu(cache/('shaders/0123456789abcdef/%016x%s.dxil' % (i, SATZ)), uebersetzt(i))
        frisch += f
        print('STAGE ITEM %016x compute %d 1' % (i, not f), file=sys.stderr, flush=True)
        if E.get('WINMAC_SHADER_CACHE_MAP_LOG') == '1' and 'winmac_gpu::metal=info' in E.get('WINMAC_LOG', ''):      # mit den Farben, die unser Programm schreibt
            print('\x1b[32m INFO\x1b[0m winmac_gpu::metal: WINMAC_SHADER_CACHE_MAP_LOG: guest->cache mapping \x1b[3mkind\x1b[0m="VSH2" guest_hash="%016x" pixel_guest="" stage="Cs" '
                  'cache_path=Z:%s\\shaders\\0123456789abcdef\\%016x.dxil from_cache=true' % (i, str(cache).replace('/', '\\'), i), file=sys.stderr, flush=True)
        time.sleep(S['langsam'] if f else 0)
    print('cache        Z:%s (0 MB)' % str(cache/'shaders/0123456789abcdef').replace('/', '\\'), flush=True)
    print('STAGE END v=1 unique=%d hits=%d translated=%d refused=0' % (n, len(teil)-frisch, frisch), file=sys.stderr, flush=True)
elif E.get('WINMAC_WARM_METAL') == 'part':
    liste, nur_ir = mac(E['WINMAC_WARM_METAL_LIST']).read_text().split(), E.get('WINMAC_METAL_IR_ONLY') == '1'
    aufruf('%s %d' % ('convert' if nur_ir else 'warm', len(liste)))
    if S.get('umstellen'):                                            # jemand stellt den Schalter um, waehrend sie arbeitet
        p = HIER.parents[1]/'schalter.json'
        p.write_text(json.dumps(dict(json.loads(p.read_text()), WINMAC_METAL_BOUNDS=S['umstellen'])))
    ordner, frisch = cache/('metal-cache-v1-f%d' % S['familie']), []
    ordner.mkdir(parents=True, exist_ok=True)
    print(S.get('vorweg', ''), file=sys.stderr, flush=True)             # was es nur einmal sagt, etwa dass der Umwandler sich nicht laden liess
    da = {k for p in ordner.glob('*.metallib') for k in p.read_text().split()}
    for k in liste:
        time.sleep(S['langsam'])
        if k in S['absturz']:
            os._exit(9)
        if k in S['geht_nicht'] or S.get('pruefen_geht_nicht') and not nur_ir and ergebnis(k) in da:
            if S.get('warum'):                                            # so schreibt unser Programm den Grund, mit seinen Farben
                print('\x1b[2m2026-12-26T08:00:00.000000Z\x1b[0m \x1b[33m WARN\x1b[0m \x1b[2mwinmac_gpu::pipeline::metal\x1b[0m\x1b[2m:\x1b[0m metal: compute pipeline refused '
                      '\x1b[3merror\x1b[0m\x1b[2m=\x1b[0m%s \x1b[3mshaders\x1b[0m\x1b[2m=\x1b[0m[compute %.16s]' % (S['warum'], k), file=sys.stderr, flush=True)
            print('PREP REFUSED '+k, flush=True)
            continue
        neu(ordner/('ir/%s.ir' % hashlib.sha256(ergebnis(k).encode()).hexdigest()), 'RIMV '+ergebnis(k)) if nur_ir else None
        if not nur_ir and ergebnis(k) not in da:
            frisch.append(ergebnis(k))
        print('PREP RESOLVED '+k, flush=True)
    if frisch:
        neu(ordner/('pipelines-delta-late-%d-%d.metallib' % (time.time_ns()//10**6, os.getpid())), '\n'.join(frisch))
    nein = len(liste) if S.get('pruefen_geht_nicht') and not nur_ir and {*map(ergebnis, liste)} <= da else len(set(liste) & set(S['geht_nicht']))
    print('      2  skipped: stages other than vertex, mesh and pixel\nPREP END v=1 made=%d failed=%d ok=1 dirty=%d pending=0' % (len(liste)-nein, nein, len(frisch)), flush=True)
    if nein == len(liste):
        sys.exit('Error: archive not confirmed')
else:
    sys.exit('unbekannter Aufruf')
