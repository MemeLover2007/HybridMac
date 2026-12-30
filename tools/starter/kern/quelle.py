# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Aus welchem Quelltext ist das Fenster? app/build.sh schreibt die Summe in HybridMac.app, und das Fenster gibt sie dem Starter mit (WINMAC_HYBRID_WINDOW). Der Commit taugt
dafuer nicht: Ein Update baut das Fenster nur neu, wenn sich darin etwas geaendert hat."""
import contextlib
import hashlib
import os
import plistlib
from pathlib import Path

APP = Path(__file__).resolve().parents[1]/'app'
REPO = APP.parents[2]
NAME, KENNUNG = 'HybridMac.app', 'local.winmac-hybrid.starter'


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


def angaben(app):
    """Was in der App auf der Platte steht, {} = keine von uns. Auch waehrend sie laeuft, steht hier die, die am Platz liegt, und nicht die, die laeuft"""
    try:
        z = plistlib.loads((app/'Contents/Info.plist').read_bytes())
    except (OSError, ValueError, plistlib.InvalidFileException):
        return {}
    return z if isinstance(z, dict) and z.get('CFBundleIdentifier') == KENNUNG else {}


def hierher(app):
    """Ist diese App fuer diesen Ordner gebaut? Verglichen wird der Ordner und nicht sein Name: Das Fenster gibt einen Umlaut darin in zwei Zeichen weiter, und auf der Platte steht
    er oft als eines"""
    dort = angaben(app).get('WinMacRepo') or ''
    with contextlib.suppress(OSError):
        return dort == str(REPO) or os.path.samefile(dort, REPO)
    return False


def plaetze():
    """Wohin app/applications.sh sie stellt, in seiner Reihenfolge"""
    return [Path(os.environ.get('WINMAC_HYBRID_APPS') or '/Applications')/NAME, Path.home()/'Applications'/NAME, REPO/'aus'/NAME]


def auf_der_platte():
    """Die App, die zu diesem Starter passt: aus genau diesem Quelltext und fuer diesen Ordner gebaut. None: Es gibt sie nicht"""
    summe = quelle()
    return next((p for p in plaetze() if not p.is_symlink() and os.access(p/'Contents/MacOS/HybridMac', os.X_OK)
                 and angaben(p).get('HybridMacSource') == summe and hierher(p)), None)


def kurz(ort):
    return str(ort).replace(str(Path.home()), '~', 1)


def wo(app):
    """Fuer einen Satz: wo sie liegt"""
    return 'your Applications folder' if app == plaetze()[0] else kurz(app.parent)


def warum(umgebung):
    """Weshalb ein Fenster nicht passt. 'open': Das richtige liegt auf der Platte, offen ist noch das von vorher. 'disk': Es liegt nirgends, das Fenster liess sich
    also nicht bauen oder nicht ersetzen. '': Es passt, oder es ist keines"""
    return '' if vom_fenster(umgebung) != 'other' else 'open' if auf_der_platte() else 'disk'


if __name__ == '__main__':
    print(quelle())
