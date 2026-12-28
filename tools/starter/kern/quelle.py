# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Aus welchem Quelltext ist das Fenster? app/build.sh schreibt die Summe in HybridMac.app, und das Fenster gibt sie dem Starter mit (WINMAC_HYBRID_WINDOW). Der Commit taugt
dafuer nicht: Ein Update baut das Fenster nur neu, wenn sich darin etwas geaendert hat."""
import hashlib
from pathlib import Path

APP = Path(__file__).resolve().parents[1]/'app'


def quelle(ort=APP):
    summe = hashlib.sha256()
    for p in sorted(ort.glob('*.swift'), key=lambda p: p.name):
        summe.update(p.name.encode()+b'\0'+p.read_bytes())
    return summe.hexdigest()[:12]


def vom_fenster(umgebung, ort=APP):
    """'same', 'other' oder '': kein Fenster, das Terminal. Ein Fenster von frueher nennt nur seine Knoepfe (WINMAC_HYBRID_BUTTONS)"""
    seine = umgebung.get('WINMAC_HYBRID_WINDOW')
    if seine:
        return 'same' if seine == quelle(ort) else 'other'
    return 'other' if umgebung.get('WINMAC_HYBRID_BUTTONS') else ''


if __name__ == '__main__':
    print(quelle())
