# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Was die Knoepfe des Spiels wo tun: zu Fuss, im Auto, auf dem Rad, im Wasser … Nur fuer die Seite "Controls" im Fenster, gerechnet wird damit nirgends.

Aus oeffentlichen Anleitungen zum Spiel, nicht am Spiel geprueft. Steht dort zu einem Knopf nichts oder Verschiedenes, steht er hier nicht. `place`: Welche eigenen Knoepfe dort gelten, die zu Fuss oder
die im Auto (controller.py). So trennt es auch das Programm: Die Fahrtasten gelten in allem, was faehrt, schwimmt oder fliegt."""
from . import controller, f10, tasten


def t(tap='', hold='', twice=''):
    """Druecken, halten, zweimal druecken"""
    return {k: v for k, v in (('tap', tap), ('hold', hold), ('twice', twice)) if v}


IMMER = dict(View=t('Map'), Menu=t('Pause'), RightStick=t('Camera'))
FUSS = dict(IMMER, LeftStick=t('Walk'), LS=t('Run'), RS=t(hold='Look behind'), A=t('Jump, climb'), B=t('Crouch', 'Rest, sit down'), X=t('Hit'), Y=t('Get in, interact'), LB=t('Put weapon away', 'Weapon wheel'),
            RB=t('Cover'), LT=t(hold='Aim'), RT=t('Shoot'), Up=t('Phone', 'WAiNK app'), Down=t('Show the goal', 'Quick navigation'), Left=t('Radio', 'Radio menu'), Right=t('Set off explosives', 'Partner'))
AUTO = dict(IMMER, LeftStick=t('Steer'), LS=t('Horn'), RS=t('Shout', 'Look behind'), A=t('Handbrake'), B=t('Headlights', 'Duck'), X=t('Hit with the door'), Y=t('Get out', twice='Leave the engine on'),
            LB=t(hold='Weapon wheel'), RB=t('Shoot'), LT=t('Brake, reverse'), RT=t('Gas'), Up=t('Phone', 'Talk to people'), Down=t('Show the goal', 'Camera'), Left=t('Turn signal', 'Car and radio menu'),
            Right=t('Turn signal', 'Partner'))
UNTERWEGS = dict(IMMER, LB=t(hold='Weapon wheel'), RB=t('Shoot'), RS=t(hold='Look behind'), Up=t('Phone'), Down=t('Show the goal', 'Camera'), Left=t('Radio', 'Radio menu'), Right=t(hold='Partner'))
# {Kennung: (Titel, place, im Schema Default, was in Classic anders ist)}
LAGEN = {
    'foot': ('On foot', 'foot', FUSS, dict(A=t('Run'), X=t('Jump, climb'), B=t('Hit'), LS=t('Crouch', 'Rest, sit down'))),
    'fight': ('Aim and fight', 'foot', dict(FUSS, LT=t(hold='Aim, lock on'), RS=t('Through the sight'), A=t('Dodge', 'Block'), B=t('Crouch'), X=t('Hit', 'Heavy hit'), Y=t('Other weapon'), RB=t('Cover', 'Quick throw'),
                                            Up=t('Zoom in'), Down=t('Zoom out'), Left=t('Other shoulder')), dict(A=t('Run'), X=t('Dodge', 'Block'), B=t('Hit', 'Heavy hit'), LS=t('Crouch'))),
    'car': ('Car and motorbike', 'car', AUTO, dict(X=t('Headlights', 'Duck'), B=t('Hit with the door'))),
    'bike': ('Bicycle', 'car', dict(UNTERWEGS, LeftStick=t('Steer'), LS=t('Bell'), A=t('Pedal faster'), B=t('Hop'), X=t('Hit'), Y=t('Get off'), LT=t('Brake'), RT=t(hold='Pedal')), dict(X=t('Hop'), B=t('Hit'))),
    'boat': ('Boat', 'car', dict(UNTERWEGS, LeftStick=t('Steer'), LS=t('Horn'), B=t('Lights', 'Duck'), Y=t('Leave the wheel', twice='Keep moving'), LT=t('Reverse'), RT=t('Gas')), dict(X=t('Lights', 'Duck'), B=t())),
    'air': ('Air', 'car', dict(UNTERWEGS, LeftStick=t('Tilt and roll'), LS=t('Landing gear'), X=t(hold='Turn left'), B=t(hold='Turn right'), Y=t('Jump out'), LT=t('Less thrust, sink'), RT=t('More thrust, climb')), {}),
    'water': ('Water', 'foot', dict(IMMER, LeftStick=t('Swim'), LS=t('Swim faster'), RS=t(hold='Look behind'), A=t('Come up'), X=t('Hit'), LB=t(hold='Weapon wheel'), RB=t(hold='Dive'), LT=t(hold='Aim'), RT=t('Shoot'),
                                    Down=t('Show the goal')), dict(A=t('Swim faster'), X=t('Come up'), B=t('Hit'), LS=t())),
    'parachute': ('Parachute', 'foot', dict(IMMER, LeftStick=t('Steer'), RS=t(hold='Look behind'), A=t('Open'), Y=t('Let go of it'), RB=t('Shoot'), LT=t(hold='Brake left'), RT=t(hold='Brake right'), Up=t('Phone'),
                                            Down=t('Show the goal'), Left=t('Radio')), {}),
    'phone': ('Phone and partner', 'foot', dict(IMMER, LeftStick=t('Move'), A=t('Choose'), B=t('Back', 'Hang up'), RB=t('Other character'), Up=t('Open the phone', 'WAiNK app'), Down=t('Down'), Left=t('Left'),
                                                Right=t('Right', 'Partner menu')), {})}
SCHEMATA = {'default': 'Default', 'classic': 'Classic'}         # ein drittes, fuer Linkshaender, kennt das Menue unter F10 nicht


def knoepfe(lage, schema):
    _, _, default, classic = LAGEN[lage]
    return {k: was for k, was in dict(default, **(classic if schema == 'classic' else {})).items() if was}


def dazu(orte, blatt):
    """Was controller.anzeige sagt, dazu die Lagen, was dort jeder Knopf des Spiels tut, und das Schema"""
    schema, sofort = f10.gewaehlt(orte, 'control_scheme') or 'default', blatt.get('note') == controller.SOFORT
    return dict(blatt, note=tasten.SOFORT if sofort else blatt.get('note', ''), situations=[dict(id=k, title=x[0], place=x[1]) for k, x in LAGEN.items()], actions={k: knoepfe(k, schema) for k in LAGEN},
                scheme=schema if schema in SCHEMATA else 'default', schemes=[dict(id=k, name=n) for k, n in SCHEMATA.items()])
