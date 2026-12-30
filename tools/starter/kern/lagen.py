# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Was die Knoepfe des Spiels wo tun: zu Fuss, im Auto, auf dem Rad, im Wasser … Nur fuer die Seite "Controls" im Fenster, gerechnet wird damit nirgends.

Am Spiel abgelesen (Steuerungsschema, 29.12.2026): dieselben Lagen, und was dort bei einem Knopf fehlt, fehlt auch hier. Nur aus oeffentlichen Anleitungen: die Lage "phone", der Motor, der weiterlaeuft
(zweimal Y im Auto), das Anpoebeln (RS im Auto), der schwere Schlag und in Classic das Ausruhen. Das Spiel hat noch ein drittes Schema, "Left-handed", das Menue unter F10 kennt es nicht: Dort sind die
Sticks, LS und RS, LB und RB, LT und RT getauscht, und auf dem Rad klingelt A, und RS sprintet.

`place`: Welche eigenen Knoepfe dort gelten, die zu Fuss oder die im Auto (controller.py). So trennt es auch das Programm: Die Fahrtasten gelten in allem, was faehrt oder fliegt."""
from . import controller, f10


def t(tap='', hold='', twice=''):
    """Druecken, halten, zweimal druecken"""
    return {k: v for k, v in (('tap', tap), ('hold', hold), ('twice', twice)) if v}


IMMER = dict(View=t('Map'), Menu=t('Pause'), RightStick=t('Camera'))
BEREIT = dict(IMMER, RS=t(hold='Look behind'), LB=t('Put weapon away', 'Weapon wheel'), Down=t('Show the goal', 'Quick navigation'), Right=t(hold='Partner'))       # so ist es ueberall ausser im Nahkampf
FUSS = dict(BEREIT, LeftStick=t('Walk'), LS=t('Run'), LT=t(hold='Aim'), RT=t('Shoot'), RB=t('Cover'), A=t('Jump, climb'), B=t('Crouch', 'Rest, sit down'), X=t('Hit'), Y=t('Get in, interact'),
            Up=t('Phone', 'WAiNK app'), Left=t('Radio', 'Radio menu'), Right=t('Set off explosives', 'Partner'))
NAHKAMPF = dict(IMMER, LeftStick=t('Walk'), LT=t(hold='Lock on'), RT=t('Grab'))
# {Kennung: (Titel, place, im Schema Default, was in Classic anders ist)}
LAGEN = {
    'foot': ('On foot', 'foot', FUSS, dict(A=t('Run'), B=t('Hit'), X=t('Jump, climb'), LS=t('Crouch', 'Rest, sit down'))),
    'aim': ('Aiming', 'foot', dict(FUSS, RS=t('Zoom, throw path'), RB=t('Cover', 'Quick throw'), A=t(), B=t('Crouch'), Y=t('Other weapon'), Up=t('Zoom in'), Down=t('Zoom out'), Left=t('Other shoulder'),
                                   Right=t('Set off explosives')), dict(A=t('Run'), B=t('Hit'), X=t('Jump, climb'), LS=t('Crouch'))),
    'fight': ('Melee', 'foot', dict(NAHKAMPF, A=t('Block, dodge'), X=t('Punch, kick', 'Heavy hit')), dict(A=t(), X=t('Block, dodge'), B=t('Punch, kick', 'Heavy hit'))),
    'car': ('Car, motorbike, boat', 'car', dict(BEREIT, LeftStick=t('Steer'), LS=t('Horn, nitro'), RS=t('Shout', 'Look behind'), LT=t('Brake, reverse'), RT=t('Gas'), RB=t('Shoot'), A=t('Handbrake'),
                                                B=t('Headlights', 'Duck'), X=t('Hit'), Y=t('Get out', twice='Leave the engine on'), Up=t('Phone', 'Interact'), Left=t('Turn signal', 'Vehicle menu'),
                                                Right=t('Turn signal', 'Partner')), dict(X=t('Headlights', 'Duck'), B=t('Hit'))),
    'air': ('Aircraft', 'car', dict(BEREIT, LeftStick=t('Tilt and roll'), LS=t('Landing gear'), LT=t('Less thrust, sink'), RT=t('More thrust, climb'), RB=t('Shoot'), B=t('Turn right'), X=t('Turn left'),
                                    Y=t('Get out'), Up=t('Phone'), Left=t('Radio', 'Vehicle menu')), {}),
    'bike': ('Bicycle', 'car', dict(BEREIT, LeftStick=t('Steer, lean'), LS=t('Bell'), LT=t('Brake, back up'), RT=t('Pedal'), RB=t('Shoot'), A=t('Sprint'), B=t('Hop'), X=t('Hit'), Y=t('Get off'),
                                    Up=t('Phone', 'Interact')), dict(LT=t('Rear brake, back up'), RT=t('Front brake'), A=t('Pedal, sprint'), B=t('Hit'), X=t('Hop'))),
    'water': ('Swimming', 'foot', dict(BEREIT, LeftStick=t('Swim'), LS=t('Swim faster'), LT=t(hold='Keep in view'), RT=t('Shoot'), RB=t('Dive'), A=t('Come up'), X=t('Hit'), Left=t('Radio', 'Radio menu')),
              dict(A=t('Swim faster'), B=t('Hit'), X=t('Come up'), LS=t())),
    'parachute': ('Parachute', 'foot', dict(BEREIT, LeftStick=t('Steer'), LT=t('Brake left'), RT=t('Brake right'), RB=t('Shoot'), A=t('Open'), Y=t('Let go of it'), Up=t('Phone', 'WAiNK app'),
                                            Left=t('Radio', 'Radio menu')), {}),
    'phone': ('Phone and partner', 'foot', dict(IMMER, LeftStick=t('Move'), A=t('Choose'), B=t('Back', 'Hang up'), RB=t('Other character'), Up=t('Open the phone', 'WAiNK app'), Down=t('Down'), Left=t('Left'),
                                                Right=t('Right', 'Partner menu')), {})}
SCHEMATA = {'default': 'Default', 'classic': 'Classic'}


def knoepfe(lage, schema):
    _, _, default, classic = LAGEN[lage]
    return {k: was for k, was in dict(default, **(classic if schema == 'classic' else {})).items() if was}


def dazu(orte, blatt, hinweis=''):
    """Was controller.anzeige sagt, dazu die Lagen, was dort jeder Knopf des Spiels tut, das Schema, und wann die Einblendungen des Spiels eine Aenderung zeigen (`hinweis`)"""
    schema, sofort = f10.gewaehlt(orte, 'control_scheme') or 'default', blatt.get('note') == controller.SOFORT
    return dict(blatt, note=(controller.SOFORT+' '+hinweis).strip() if sofort else blatt.get('note', ''), situations=[dict(id=k, title=x[0], place=x[1]) for k, x in LAGEN.items()], actions={k: knoepfe(k, schema) for k in LAGEN},
                scheme=schema if schema in SCHEMATA else 'default', schemes=[dict(id=k, name=n) for k, n in SCHEMATA.items()])
