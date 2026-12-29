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
SEHR_BREIT = 2.6                # ab hier (32:9 hat 3,56) bleiben auch bei 21:9 Balken links und rechts
SEHR_HOCH = 1.55                # darunter (3:2, 4:3, 5:4, so auch ein iPad neben dem Mac) bleiben auch bei 16:10 Balken oben und unten, aber kleinere als bei 16:9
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


def art(s):
    """'macbook' (der eingebaute Schirm), 'high' (ein anderer, der etwa 16:10 hat), 'square' (einer, der noch hoeher ist), 'wide', 'ultra' (32:9) oder 'flat' (16:9, so auch der
    eines iMac)"""
    if s.form >= BREIT and not s.eingebaut:
        return 'ultra' if s.form >= SEHR_BREIT else 'wide'
    return 'flat' if s.form >= HOCH else 'macbook' if s.eingebaut else 'high' if s.form >= SEHR_HOCH else 'square'


def arten(umgebung):
    """Was da ist, das MacBook zuerst"""
    da = {art(s) for s in schirme(umgebung)}
    return [a for a in ('macbook', 'high', 'square', 'wide', 'ultra', 'flat') if a in da]


def breit(umgebung):
    """Ist ein breiter Schirm da: aussen, nicht gespiegelt, ab 2,2?"""
    return bool({'wide', 'ultra'} & {*arten(umgebung)})


def angebot(umgebung):
    """16:10 und 16:9 gibt es immer, 21:9 mit einem breiten Schirm. In dieser Reihenfolge stehen sie im Fenster, vom hoechsten Bild zum breitesten."""
    return ['16x10', '16x9', *['21x9']*breit(umgebung)]


def vorgewaehlt(umgebung):
    return '21x9' if breit(umgebung) else '16x10'


def lohnt(umgebung):
    """Fuellt hier ein anderes Format einen Schirm besser als 16:9? Ohne einen solchen Schirm (iMac), oder wenn niemand sie nennt, gibt es nichts zu fragen."""
    return bool({*arten(umgebung)}-{'flat'})


NAMEN = dict(macbook='the MacBook', high='the taller screen', square='the squarer screen', wide='the wide screen', ultra='the very wide screen', flat='the other screen')
FUELLT = {'16x10': ('macbook', 'high'), '16x9': ('flat',), '21x9': ('wide',)}


def saetze(kennung, da):
    """(In wenigen Worten, der Satz darunter) zu einem Format mit diesen Schirmen (arten)"""
    voll, balken = [a for a in da if a in FUELLT[kennung]], [a for a in da if a not in FUELLT[kennung]]
    allein = 'left and right' if da[0] in ('wide', 'ultra') else 'above and below'
    if kennung == o.NORMAL:
        if 'flat' in da:
            wo = 'on '+(NAMEN[balken[0]] if len(balken) == 1 else 'every screen that is not 16:9')
        else:
            wo = allein if len(da) == 1 else 'on both screens' if len(da) == 2 else 'on every screen'
        return "The game's own shape", 'Black bars stay %s. %s' % (wo, WENIGER)
    if not balken:
        return 'Fills the whole screen' if len(da) == 1 else 'Fills both screens', MEHR
    # Neben 16:10 sind sie auf einem Schirm mit 16:9 duenn, je 5 % der Breite, und auf einem mit 4:3 kleiner als bei 16:9 (je 8 statt 13 % der Hoehe)
    dick = kennung == '21x9' or bool({'wide', 'ultra'} & {*balken})
    wie = 'thick ' if dick else 'smaller ' if balken == ['square'] else '' if 'square' in balken else 'thin '
    if len(da) == 1:
        satz = '%sblack bars stay %s.' % (wie.capitalize(), allein)
    else:
        satz = 'On %s %sblack bars stay.' % (NAMEN[balken[0]] if len(balken) == 1 else 'the other screens' if voll else 'every screen', wie)
    kurz = 'Fills '+NAMEN[voll[0]] if voll else 'Wider than 16:9' if kennung == '21x9' else 'Taller than 16:9'
    return kurz, 'It has more pixels than 16:9%s. %s' % (' too'*(kennung == '21x9' and len(da) > 1), satz)


def gezeichnet(umgebung):
    """Die Schirme, die das Fenster zeichnet, hoechstens zwei: das MacBook und den breitesten, ohne beide den mit 16:10 oder den hoeheren. Ein MacBook hat unter der Kamera
    16:10, und ein breiter Schirm genau 21:9: Die paar Pixel, die einem davon fehlen, saehen in der Zeichnung wie ein Fehler aus."""
    da, form = arten(umgebung), {k: f.ausgabe['1080p'][1][0]/f.ausgabe['1080p'][1][1] for k, f in o.FORMATE.items()}
    aus = [dict(laptop=True, ratio=form['16x10'])]*('macbook' in da)
    if breit(umgebung):
        aus.append(dict(laptop=False, ratio=min(3.6, max(s.form for s in schirme(umgebung))) if 'ultra' in da else form['21x9']))
    return aus or [dict(laptop=False, ratio=form['16x10'] if 'high' in da else max(1.25, *(s.form for s in schirme(umgebung) if art(s) == 'square')))]


def frage(umgebung, macht):
    """Was das Auswahlfenster zeichnet und sagt. `macht`: was in jedem Format, das es anbietet, aus der gewaehlten Frame generation wird. Bleibt AMD Redstone nur in manchen, steht es
    dabei, und was in den anderen kommt."""
    da, mit, statt = arten(umgebung), [o.FORMATE[k].name for k, w in macht.items() if w == 'redstone'], [w for w in macht.values() if w != 'redstone']
    groesse = lambda k: o.FORMATE[k].ausgabe['1080p'][1]
    werte = [dict(id=k, name=o.FORMATE[k].name, ratio=groesse(k)[0]/groesse(k)[1], lead=kurz, text=satz) for k in angebot(umgebung) for kurz, satz in [saetze(k, da)]]
    return dict(screens=gezeichnet(umgebung), chosen=vorgewaehlt(umgebung), values=werte,
                note=REDSTONE % (' or '.join(mit), STATT[statt[0]]) if mit and statt else '')


def hinweis(kennung, umgebung):
    """Der Satz im Reiter Picture zum gewaehlten Format, meistens keiner: Was es kostet, steht bei den Groessen (fenster.py, groessenhinweis). Ohne breiten Schirm bleibt 21:9
    gewaehlt, und hier steht, wie es dann aussieht."""
    return 'No wide screen is connected, so black bars stay.' if kennung == '21x9' and SCHIRME in umgebung and not breit(umgebung) else ''
