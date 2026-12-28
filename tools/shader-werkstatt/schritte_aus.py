# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Improving the shaders without some of the optimizer steps, for a test: `./Start.command trial rules` and `trial as-before` name them in WINMAC_SHADER_STEPS_OFF
(starter/kern/umgebung.py, VERSUCHE). By itself nothing is left out.
It has a file of its own because every change to the optimizers, or to their recipes, asks every Mac to improve all its shaders again."""


def wanted(switches):
    return sorted({s for s in switches.get('WINMAC_SHADER_STEPS_OFF', '').split(',') if s})


def start(steps, first):
    """For each process that improves shaders: from here on these steps run nowhere. A step whose fact is never given stands in no recipe (kette.py, rezept_fuer)"""
    first()
    if steps:
        import verbessern                   # puts the folder of the optimizers on the path
        verbessern.kette.CHIP = {**verbessern.kette.CHIP, **dict.fromkeys(steps, 'on trial')}
