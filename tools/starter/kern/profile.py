# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Profile aus profiles.json und welches davon zu diesem Mac passt. Neue Profile brauchen nur einen Eintrag dort.
`recommend`: Es gilt die erste Zeile, die passt. `cores_from` und `cores_to` zaehlen die Kerne der Grafikkarte: Sind sie unbekannt, passt so eine Zeile nie. `needs` nennt
Einstellungen, die hier gehen muessen: Ohne FSR 4 zum Beispiel gilt die naechste, die ohne auskommt.
`earlier`: was fuer einen Mac empfohlen war, bevor sich das am 29.12.2026 aenderte. Wer noch genau das eingestellt hat, wird einmal gefragt (popups.py, bessere)."""
import json
import re
from pathlib import Path

from . import optionen as o

DATEI = Path(__file__).resolve().parents[1]/'profiles.json'
DATEN = json.loads(DATEI.read_text(encoding='utf-8'))
PROFILE = {p['id']: p for p in DATEN['profiles']}
NEUESTE = 1010      # Apple10 (M5). Darueber hat noch nie etwas gelaufen, was hier steht, ausser auf dem einfachen M6: Dort haben Spieler gemessen
GEMESSEN_NEU = {(1011, 'base')}
EIGENE = 'custom'
FRUEHER = {'classic-max': 'metalfx-max', 'classic': 'metalfx'}      # so hiessen zwei Profile in der ersten Fassung


def heutige(kennung):
    """Kennung eines Profils, auch wenn jemand noch die fruehere nennt."""
    return FRUEHER.get(kennung, kennung)


def anwenden(kennung, wahl):
    """Die Wahl mit den Einstellungen dieses Profils. Was zu keinem Profil gehoert (Controller, Anzeige ...), bleibt."""
    return dict(wahl, **PROFILE[kennung]['settings'])


def profil_von(wahl):
    """Kennung des Profils, dem diese Wahl entspricht, sonst 'custom'."""
    return next((k for k, p in PROFILE.items() if all(wahl[n] == p['settings'][n] for n in o.IM_PROFIL)), EIGENE)


def name(kennung):
    return PROFILE[kennung]['name'] if kennung in PROFILE else 'Custom'


def notiz(kennung, notizen=True):
    """Der Satz zum Profil. Ohne die privaten Angaben zum Spiel (lage.py, notizen) verspricht er nur, was dann noch geht."""
    p = PROFILE[kennung]
    return p['note'] if notizen else p.get('note_without_title_notes', p['note'])


def _passt(r, geraet):
    kerne = geraet.get('gpu_kerne') or 0
    return (r.get('family_from', 0) <= (geraet.get('familie') or 0) <= r.get('family_to', 9999) and
            (not r.get('classes') or klasse(geraet) in r['classes']) and r.get('gb_from', 0) <= (geraet.get('ram_gib') or 0) <= r.get('gb_to', 9999) and
            (not {'cores_from', 'cores_to'} & set(r) or r.get('cores_from', 1) <= kerne <= r.get('cores_to', 9999)))


def neu_und_ungeprueft(geraet):
    """Ein Chip, auf dem noch niemand etwas hiervon gemessen hat"""
    familie = geraet.get('familie')
    return bool(familie and familie > NEUESTE and (familie, klasse(geraet)) not in GEMESSEN_NEU)


def fruehere(geraet):
    """Kennung des Profils, das hier bis zum 29.12.2026 empfohlen war, '' = es ist dasselbe geblieben"""
    return next((r['profile'] for r in DATEN['earlier'] if _passt(r, geraet)), '')


def empfehlung(geraet, notizen=True, geht=None):
    """(Kennung, ein Satz warum) fuer dieses Geraet. `geraet` kommt aus der Geraetepruefung, `notizen` wie oben. `geht(einstellungen, namen)` sagt, ob hier alles da ist, was eine
    Zeile braucht (lage.geht). Ohne `geht` ist alles da."""
    familie, gb = geraet.get('familie'), geraet.get('ram_gib')
    r = next(r for r in DATEN['recommend'] if _passt(r, geraet) and (not geht or geht(PROFILE[r['profile']]['settings'], r.get('needs', ()))))
    if familie is None and r['profile'] == 'basic':
        r = DATEN['recommend'][-1]
    chip = str(geraet.get('chip') or 'this chip').replace('Apple ', '')
    wer = '%s (%s%s)' % (geraet.get('modell_kurz') or 'Mac', chip, ', %d GB' % gb if gb else '')
    neu = ' This is a new chip, nothing was tested on it.' if neu_und_ungeprueft(geraet) else ''
    warum = r['why'] if notizen else r.get('why_without_title_notes', r['why'])
    return r['profile'], 'Recommended for your %s: %s. %s%s' % (wer, name(r['profile']), warum.format(gb=gb, cores=geraet.get('gpu_kerne')), neu)


def fuer(lage, wahl=None):
    """empfehlung() fuer diesen Mac, so wie er gerade eingerichtet ist. Fehlt nur FSR 4 und laesst es sich holen, steht dabei, was es dann waere und wo der Knopf ist: Nichts wird still
    durch das Schwaechere ersetzt. `wahl`: was gerade gilt. Als Series X ohne Angaben zum Spiel hat die Seite diesen Knopf nicht, dann nennt ihn auch niemand"""
    kennung, satz = empfehlung(lage.geraet, lage.notizen, lage.geht)
    dann, titel = mit_fsr4(lage)
    if not dann or not lage.orte.da:
        return kennung, satz
    return kennung, satz+' With FSR 4 I recommend %s%s.' % (name(dann), ': "%s" is on the tab Picture' % titel if not wahl or lage.amd_knopf('fsr4', wahl) else '')


def mit_fsr4(lage):
    """(Kennung des Profils, das hier mit FSR 4 empfohlen waere, der Knopf, der es holt). ('', '') = es ist schon da, es geht hier nicht, oder es aendert nichts"""
    dann = empfehlung(lage.geraet, lage.notizen, lambda einstellungen, namen: lage.geht(einstellungen, [n for n in namen if n != 'fsr4']))[0]
    titel = lage.amd_knopf('fsr4', anwenden(dann, o.STANDARD)) if dann != empfehlung(lage.geraet, lage.notizen, lage.geht)[0] else ''
    return (dann, titel) if titel else ('', '')


def klasse(geraet):
    m = re.search(r'M\d+(?: (Pro|Max|Ultra))?', geraet.get('chip') or '')
    return geraet.get('klasse') or ((m[1] or 'base').lower() if m else None)
