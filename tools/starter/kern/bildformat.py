# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Welches Bildformat zu den Bildschirmen dieses Macs passt, und was das Fenster sagt, das ein Mal danach fragt (popups.py, bildwahl). Welche Schirme da sind, weiss nur die App
(app/Screens.swift), entschieden wird hier. Die Groessen dazu stehen in optionen.py, FORMATE.

Die App nennt jeden Schirm so:  built-in 1512x982;external 3440x1440;external 1920x1080 mirrored  (Punkte, nicht Pixel: Es geht nur um die Form).
Im Terminal nennt sie niemand. Dort gibt es keine Frage, und waehlen kann man trotzdem jedes Format."""
import re
from typing import NamedTuple

from . import optionen as o

SCHIRME = 'WINMAC_HYBRID_SCREENS'
BREIT, HOCH = 2.2, 1.69         # Breite durch Hoehe: Ab hier fuellt 21:9 mehr als 16:9 (2,37 gegen 1,78), und darunter 16:10 (1,6). Ein MacBook hat mit dem Rand neben der Kamera 1,54
FRAGE, SPAETER = 'How should the game fill your screen?', 'You can change this later on the tab Picture.'
MEHR = 'It has more pixels than 16:9, so the graphics chip needs more time for each picture.'
WENIGER = 'It is less work for the graphics chip.'
REDSTONE = 'AMD Redstone only works with %s. With any other choice %s.'
STATT = dict(on='Apple MetalFX makes the pictures in between', off='there are no pictures in between')


class Schirm(NamedTuple):
    eingebaut: bool
    gespiegelt: bool
    form: float


def schirme(umgebung):
    """Alle, die eine eigene Form haben. Ein gespiegelter zeigt nur, was ein anderer zeigt, und auf einem hochkant gestellten spielt niemand."""
    aus = []
    for teil in umgebung.get(SCHIRME, '').split(';'):
        m = re.fullmatch(r'(built-in|external) ([1-9]\d{1,5})x([1-9]\d{1,5})( mirrored)?', teil)
        if m:
            aus.append(Schirm(m[1] == 'built-in', bool(m[4]), int(m[2])/int(m[3])))
    return [s for s in aus if s.form > 1 and (s.eingebaut or not s.gespiegelt)]


def arten(umgebung):
    """Was da ist, das MacBook zuerst: 'macbook' (der eingebaute Schirm), 'high' (ein anderer, der etwa 16:10 hat), 'wide' und 'flat' (16:9, so auch der eines iMac)"""
    da = {'wide' if s.form >= BREIT and not s.eingebaut else 'flat' if s.form >= HOCH else 'macbook' if s.eingebaut else 'high' for s in schirme(umgebung)}
    return [a for a in ('macbook', 'high', 'wide', 'flat') if a in da]


def angebot(umgebung):
    """16:10 und 16:9 gibt es immer, 21:9 mit einem breiten Schirm. In dieser Reihenfolge stehen sie im Fenster, vom hoechsten Bild zum breitesten."""
    return ['16x10', '16x9', *['21x9']*('wide' in arten(umgebung))]


def vorgewaehlt(umgebung):
    return angebot(umgebung)[-1] if 'wide' in arten(umgebung) else '16x10'


def lohnt(umgebung):
    """Fuellt hier ein anderes Format einen Schirm besser als 16:9? Ohne einen solchen Schirm (iMac), oder wenn niemand sie nennt, gibt es nichts zu fragen."""
    return bool({*arten(umgebung)}-{'flat'})


NAMEN = dict(macbook='the MacBook', high='the taller screen', wide='the wide screen', flat='the other screen')
FUELLT = {'16x10': ('macbook', 'high'), '16x9': ('flat',), '21x9': ('wide',)}


def saetze(kennung, da):
    """(In wenigen Worten, der Satz darunter) zu einem Format mit diesen Schirmen (arten)"""
    voll, balken = [a for a in da if a in FUELLT[kennung]], [a for a in da if a not in FUELLT[kennung]]
    if kennung == o.NORMAL:
        if 'flat' in da:
            wo = 'on '+(NAMEN[balken[0]] if len(balken) == 1 else 'every screen that is not 16:9')
        elif len(da) == 1:
            wo = 'left and right' if da[0] == 'wide' else 'above and below'
        else:
            wo = 'on both screens' if len(da) == 2 else 'on every screen'
        return "The game's own shape", 'Black bars stay %s. %s' % (wo, WENIGER)
    if not balken:
        return 'Fills the whole screen', MEHR
    if not voll and balken == ['wide']:
        satz = 'Thick black bars stay left and right.'
    else:
        dick = kennung == '21x9' or 'wide' in balken          # auf einem Schirm mit 16:9 sind sie neben 16:10 duenn, je 5 % der Breite
        wo = NAMEN[balken[0]] if len(balken) == 1 else 'the other screens' if voll else 'every screen'
        satz = 'On %s %s black bars stay.' % (wo, 'thick' if dick else 'thin')
    return 'Fills '+NAMEN[voll[0]] if voll else 'Taller than 16:9', 'It has more pixels than 16:9%s. %s' % (' too'*(kennung == '21x9'), satz)


def frage(umgebung, statt=''):
    """Was das Auswahlfenster zeichnet und sagt. `statt`: AMD Redstone macht hier gerade die Zwischenbilder und kann das im vorgewaehlten Format nicht. Dann macht sie das hier
    (ein Wert von frame_generation), '' = daran aendert sich nichts"""
    da = arten(umgebung)
    werte = [(k, *saetze(k, da)) for k in angebot(umgebung)]
    form = lambda k: round(o.FORMATE[k].ausgabe['1080p'][1][0]/o.FORMATE[k].ausgabe['1080p'][1][1], 4)
    return dict(laptop='macbook' in da, wide='wide' in da, chosen=vorgewaehlt(umgebung),
                note=REDSTONE % (' or '.join(o.FORMATE[k].name for k in o.REDSTONE_FORMATE), STATT[statt]) if statt else '',
                values=[dict(id=k, name=o.FORMATE[k].name, ratio=form(k), lead=kurz, text=satz) for k, kurz, satz in werte])


def hinweis(kennung, umgebung):
    """Der Satz im Reiter Picture unter dem gewaehlten Format, bei 16:9 keiner. Ohne breiten Schirm bleibt 21:9 gewaehlt, und hier steht, wie es dann aussieht."""
    if kennung == o.NORMAL:
        return ''
    ohne = kennung == '21x9' and SCHIRME in umgebung and 'wide' not in arten(umgebung)
    return '%d %% more pixels than 16:9, and they cost time.%s' % (o.mehr_pixel(kennung), ' No wide screen is connected: black bars stay above and below.'*ohne)
