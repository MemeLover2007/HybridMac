# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""beweisen() builds and runs beweis/beweis.m on this Mac and compares its answers with what the optimizers rely on.

  zeros       every kind of difference that never occurs on the chip the rules were written for must not occur here either
              (beweis/soll.json holds what may occur, measured on an M5 Pro)
  short       must be equal for all 2^32 numbers
  reciprocal  must be equal to the CPU's correctly rounded 1/x for all 2^32 numbers
  halves      must be equal for all 2^32 numbers

gleiche() does the same for beweis/gleich.m, which only builds programs and runs nothing:

  reads       a buffer with a number format, read as whole numbers and as numbers with a point: the finished machine code must be the same,
              and other for programs that really do something else. Every kind of program must have been compared

A proof that is missing, fails or cannot run only means that the optimizer steps that need it are skipped on this Mac."""
import json
import shutil
import struct
import subprocess as sp
import sys
from pathlib import Path

HIER = Path(__file__).resolve().parent
SYSENV = dict(PATH='/usr/bin:/bin:/usr/sbin:/sbin', LC_ALL='C')
ARTEN = ('equal', 'zero sign', 'tiny', 'new NaN', 'NaN gone', 'other')
RECHNEN = ('zeros', 'short', 'reciprocal', 'halves')
BEWEISE = (*RECHNEN, 'reads')
ZEICHNEN = ('_corner', '_pixel', '_mesh')                          # so enden die Namen der Programme in gleich.m, die zeichnen


def bauen(ordner, quelle='beweis'):
    ziel = Path(ordner)/quelle
    ziel.parent.mkdir(parents=True, exist_ok=True)
    r = sp.run(['/usr/bin/xcrun', '--sdk', 'macosx', 'clang', '-O2', '-fobjc-arc', '-framework', 'Foundation', '-framework', 'Metal',
                str(HIER/'beweis'/(quelle+'.m')), '-o', str(ziel)], capture_output=True, text=True, env=SYSENV, timeout=300)
    if r.returncode:
        raise OSError('the check could not be built: %s' % r.stderr.strip()[-300:])
    return ziel


def laufen(programm, was):
    r = sp.run([str(programm), was], capture_output=True, text=True, env=SYSENV, timeout=1200)
    aus = [json.loads(z) for z in r.stdout.splitlines() if z.startswith('{')]
    if r.returncode or not aus or any('error' in x for x in aus):
        raise OSError(next((x['error'] for x in aus if 'error' in x), 'it ended with code %s' % r.returncode))
    return aus


def werte_zeros(aus, soll):
    """Fehlt ein Kern oder kommt eine Abweichung vor, die es auf dem Chip der Regeln nicht gibt?"""
    da = {x['kernel']: [i for i, n in enumerate(x['counts']) if n and i] for x in aus}
    falsch = ['%s: missing' % k for k in soll if k not in da]
    falsch += ['%s: %s' % (k, ARTEN[i]) for k, arten in da.items() for i in arten if i not in soll.get(k, [])]
    return falsch


def beweisen(ordner):
    """({Beweis: bool}, {Beweis: Saetze})"""
    erg, text = {}, {}
    try:
        p = bauen(ordner)
    except (OSError, sp.SubprocessError) as e:
        return dict.fromkeys(RECHNEN, False), {'build': [str(e)]}
    soll = json.loads((HIER/'beweis/soll.json').read_text(encoding='utf-8'))
    for was in RECHNEN:
        try:
            aus = laufen(p, was)
            if was == 'zeros':
                falsch = werte_zeros(aus, soll['zeros'])
            else:
                da = {x['kernel']: x for x in aus}
                falsch = ['%s: missing' % k for k in soll[was] if k not in da]
                falsch += ['%s: %d of %d different' % (k, x['different'], x['checked']) for k, x in da.items() if x['different'] or x['checked'] != 2**32]
        except (OSError, ValueError, KeyError, sp.SubprocessError) as e:
            falsch = [str(e)[:300]]
        erg[was], text[was] = not falsch, falsch or ['passed']
    p.unlink(missing_ok=True)
    return erg, text


def maschinencode(b):
    """Der fertige Maschinencode in einem Pipeline-Archiv: alle Abschnitte __text der Programme darin (jedes ist eine kleine Mach-O-Datei)"""
    da, i = [], b.find(b'\xcf\xfa\xed\xfe')
    while i >= 0:
        o = i+32
        for _ in range(struct.unpack_from('<I', b, i+16)[0]):
            befehl, laenge = struct.unpack_from('<II', b, o)
            if befehl == 0x19:                                     # LC_SEGMENT_64
                for k in range(struct.unpack_from('<I', b, o+64)[0]):
                    a = o+72+80*k
                    gross, ort = struct.unpack_from('<QI', b, a+40)
                    if b[a:a+16].rstrip(b'\0') == b'__text':
                        da.append(b[i+ort:i+ort+gross])
            if laenge < 8:
                raise ValueError('not readable')
            o += laenge
        i = b.find(b'\xcf\xfa\xed\xfe', i+4)
    if not da or not all(da):
        raise ValueError('no machine code found')
    return da


def gleiche(ordner):
    """wie beweisen(), fuer beweis/gleich.m. Auf der Grafikkarte laeuft dabei nichts."""
    ziel = Path(ordner)/'gleich.d'
    try:
        shutil.rmtree(ziel, ignore_errors=True)
        ziel.mkdir(parents=True)
        p = bauen(ziel, 'gleich')
        paare = [x['pair'] for x in laufen(p, str(ziel))]
        falsch = []
        for n in paare:
            a, b = (maschinencode((ziel/(n+endung)).read_bytes()) for endung in ('.whole', '.point'))
            if (a == b) != n.startswith('same_'):
                falsch.append('%s: %s' % (n, 'the same' if a == b else 'different'))
        if any({n.split('_')[0] for n in paare if n.endswith(art)} != {'same', 'other'} for art in ('', *ZEICHNEN)):
            falsch.append('missing')
    except (OSError, ValueError, KeyError, struct.error, sp.SubprocessError) as e:
        falsch = [str(e)[:300]]
    shutil.rmtree(ziel, ignore_errors=True)
    return {'reads': not falsch}, {'reads': falsch or ['passed']}


if __name__ == '__main__':
    e, t = (gleiche if sys.argv[2:] == ['gleich'] else beweisen)(sys.argv[1])
    print(json.dumps(dict(ergebnis=e, einzeln=t), indent=1))
