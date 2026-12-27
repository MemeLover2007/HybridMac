#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""plan.py: der Plan eines Zwischenbilds, plan.json: welches Programm mit welchen Bildern, Puffern und Gruppen, in welcher Reihenfolge. Die Bruecke (redstone-net.h) fuehrt ihn
nur aus. Drei Wege: m5 (Matrix-Einheiten in den Kernen des M5), simd (M3, M4) und simd32 (M1, M2: ohne 64-Bit-Atomics in Bildern)."""
import struct

import layout
from layout import BORDERS, DISPLAY, FLOW, LAYERS, LIFTS, MIDDLE, RENDER

EIGHT = [8, 8, 1]
TEXTURES = {'motion_now': ('RG16Float', MIDDLE), 'motion_before': ('RG16Float', MIDDLE), 'depth_now': ('R32Float', MIDDLE), 'depth_before': ('R32Float', MIDDLE),
            'motion_back': ('RG16Float', MIDDLE), 'splat_now': ('RG32Uint', MIDDLE), 'splat_before': ('RG32Uint', MIDDLE), 'flow_before': ('RG16Float', FLOW),
            'flow_now': ('RG16Float', FLOW), 'clean_near': ('RGBA16Float', (60, 34)), 'clean_nearest': ('RGBA16Float', (60, 34))}


def bind(textures=(), buffers=(), sampler=None):
    out = [list(b) for b in buffers]+[['texture', i, t] for i, t in textures]
    return out+([['sampler', 0, sampler]] if sampler else [])


def splat(amount, back):
    """Um welchen Teil der Bewegung ein Punkt geht und ob sie andersherum gemeint ist (Felder des Programms 392; der Rest ist fest)"""
    return struct.pack('<4ifi4fI5I', *MIDDLE, *RENDER, amount, back, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0).hex()


def before(way):
    """Bewegung und Tiefe in der Mitte zwischen den Bildern"""
    out = [{'at': '388', 'source': 'picture', 'kernel': 'rs_dilate', 'jitter': 'rs_dilate_jitter', 'groups': [80, 45, 1], 'threads': EIGHT,
            'bind': bind([(0, 'motion'), (1, 'depth'), (3, 'motion_now'), (4, 'depth_now')], [('frame', 0, 'dilate')], 'nearest')}]

    def spread(motion, depth, target, amount):
        step = {'source': 'picture-32' if way == 'simd32' else 'picture-64', 'groups': [80, 45, 1], 'threads': EIGHT}
        inputs = bind([(0, motion), (1, depth)], [('const', 0, amount)], 'nearest')
        if way == 'simd32':
            planes = [['buffer', 1, 'splat32']]
            out.extend([dict(step, at='392 clear', kernel='rs_splat_clear_32', bind=planes), dict(step, at='392 near', kernel='rs_splat_near_32', bind=inputs+planes),
                        dict(step, at='392 motion', kernel='rs_splat_motion_32', bind=inputs+planes),
                        dict(step, at='392 out', kernel='rs_splat_out_32', bind=planes+[['texture', 0, target]])])
        else:
            out.extend([dict(step, at='392 clear', kernel='rs_splat_clear', bind=[['texture', 0, target]]),
                        dict(step, at='392', kernel='rs_splat', bind=inputs+[['texture', 2, target]])])
    spread('motion_now', 'depth_now', 'splat_now', 'splat_full')
    out.append({'at': '391', 'source': 'picture', 'kernel': 'rs_carry', 'groups': [80, 45, 1], 'threads': EIGHT,
                'bind': bind([(0, 'motion_before'), (1, 'depth_before'), (2, 'splat_now'), (3, 'motion_back')], [('buffer', 0, 'camera')])})
    spread('motion_back', 'depth_before', 'splat_before', 'splat_back')
    spread('motion_now', 'depth_now', 'splat_now', 'splat_half')
    return out


def network(way, where):
    """Die Schritte 0 bis 188. where: Orte der Baenke in der Datei der Gewichte"""
    m5 = way == 'm5'
    net = 'net-m5' if m5 else 'net-simd'
    steps = {}

    def own(at, kernel, groups, threads, bank):
        steps[at] = {'at': str(at), 'source': net, 'kernel': '%s_%d' % (kernel, at), 'groups': list(groups), 'threads': [threads, 1, 1],
                     'bind': [['buffer', 0, 'weights', where[bank]], ['buffer', 1, 'scratch']]}

    def amd(at, kernel, groups, threads, textures=(), buffers=(), sampler=None):
        steps[at] = {'at': str(at), 'source': 'picture', 'kernel': kernel, 'groups': groups, 'threads': threads,
                     'bind': bind(textures, [('buffer', 0, 'scratch')]+list(buffers), sampler)}
    lane = [32, 1, 1]
    amd(0, 'rs_look', [32, 20, 1], EIGHT, [(0, 'color_before'), (1, 'color')], [('frame', 1, 'net')], 'color')
    amd(18, 'rs_join', [8, 5, 1], EIGHT)
    amd(54, 'rs_warp_64', [4, 80, 1], [128, 1, 1])
    amd(83, 'rs_warp_128', [8, 160, 1], lane)
    amd(112, 'rs_warp_256', [8, 160, 1], lane)
    amd(149, 'rs_flow', [8, 160, 1], lane)
    amd(150, 'rs_flow_edge', [189, 1, 1], lane)
    amd(151, 'rs_flow_out', [30, 17, 1], EIGHT, [(0, 'flow_before'), (1, 'flow_now')], [('const', 1, 'sizes')])
    amd(152, 'rs_second', [60, 34, 1], EIGHT, [(0, 'color_before'), (1, 'color'), (2, 'flow_before'), (3, 'flow_now'), (4, 'splat_before'), (5, 'splat_now')],
        [('frame', 1, 'net')], 'color')
    for at, fields in BORDERS.items():
        steps[at] = {'at': str(at), 'source': net, 'kernel': 'rs_border_%d' % at, 'groups': [sum((layout.border(f)[0]+31)//32 for f in fields), 1, 1], 'threads': lane,
                     'bind': [['buffer', 1, 'scratch']]}
    for at in range(2, 17, 2):
        own(at, 'rs_pyramid', (8 if at % 8 == 0 else 4, 80, 1) if m5 else (8, 80, 1), 32, 'pyramid' if m5 else 'model')
    for l in LAYERS:
        lift = l.step in LIFTS
        double = 2 if l.up else 1
        if m5:
            points, deep = layout.tile(l) if not lift else (16 if l.width < 256 else 32, 32)
            groups = l.width//(points*double), l.height//double, l.outputs*double*double//deep
            own(l.step, 'rs_lift' if lift else 'rs_block', groups, 32*max(l.parts, 1), 'lift' if lift else 'blocks')
        else:
            points, phases = layout.simd_tile(l)
            groups = l.width//(points*double), l.height//double, l.outputs*double*double//(16*phases)
            own(l.step, 'rs_block', groups, 64 if l.parts == 4 else 32, 'model')
    own(154, 'rs_edge', (15, 272, 1), 32 if m5 else 128, 'edge')
    own(188, 'rs_edge', (15, 272, 1), 32, 'edge')
    for at, groups in ((156, (8, 136, 1)), (166, (4, 68, 1)), (176, (8, 68, 1)), (186, (15, 136, 2))):
        own(at, 'rs_decode', groups, 32, 'decoder')
    for at in (158, 160, 162, 164, 168, 170, 172, 174, 178, 180, 182, 184):
        own(at, 'rs_small', (8, 68, 1) if 168 <= at <= 174 else (15, 136, 1), 32, 'residual' if m5 else 'model')
    return [steps[at] for at in sorted(steps)]


def last():
    """Das Zwischenbild: ohne Verlauf AMDs letzter Schritt, der dann nur das Bild zeigt, sonst unser eigener"""
    seen = [(0, 'color_before'), (1, 'color'), (2, 'flow_before'), (3, 'flow_now'), (4, 'splat_before'), (5, 'splat_now')]
    out = [{'at': '190', 'source': 'picture', 'kernel': 'rs_blend', 'groups': [240, 135, 1], 'threads': EIGHT, 'when': 'first',
            'bind': bind(seen+[(7, 'output')], [('buffer', 0, 'scratch'), ('frame', 1, 'net')], 'color')}]
    game = [(8, 'depth'), (10, 'motion')]
    lists, tiles, camera, hard = ('buffer', 20, 'clean_lists'), ('buffer', 21, 'clean_tiles'), ('buffer', 22, 'camera'), ('buffer', 23, 'clean_hard')

    def own(kernel, how, threads, textures, buffers, sampler=None):
        # Nur rs_clean_other rechnet mit den Nachbarn in seiner SIMD-Gruppe und braucht sie 32 breit.
        wide = {} if kernel == 'rs_clean_other' else {'any_width': True}
        out.append(dict({'at': 'clean', 'source': 'clean', 'kernel': kernel, 'threads': threads, 'when': 'history', 'bind': bind(textures, buffers, sampler)}, **how, **wide))
    own('rs_clean_begin', {'grid': [8, 1, 1]}, [8, 1, 1], [], [('buffer', 0, 'clean_lists')])
    own('rs_clean_near', {'grid': [60, 34, 1]}, EIGHT, game+[(12, 'clean_near')], [])
    own('rs_clean_spread', {'grid': [60, 34, 1]}, EIGHT, [(12, 'clean_near'), (13, 'clean_nearest')], [])
    own('rs_clean_sort', {'grid': [240, 135, 1]}, EIGHT, [(0, 'color_before'), (1, 'color'), (4, 'splat_before'), (5, 'splat_now')]+game, [lists, tiles, camera, hard])
    own('rs_clean_calm', {'indirect': ['clean_lists', 0]}, EIGHT, [(0, 'color_before'), (1, 'color'), (5, 'splat_now'), (7, 'output')]+game, [lists, tiles, camera, hard])
    own('rs_clean_other', {'indirect': ['clean_lists', 12]}, EIGHT, seen+[(7, 'output'), (8, 'depth'), (9, 'depth_before_full'), (10, 'motion'), (13, 'clean_nearest')],
        [('buffer', 0, 'scratch'), camera, hard], 'color')
    return out


def plan(banks, sources):
    """banks: {'m5': {Bank: Ort}, 'simd': ...}"""
    ways = {}
    for way, family, bank in (('m5', 10, 'm5'), ('simd', 9, 'simd'), ('simd32', 7, 'simd')):
        steps = before(way)+network(way, banks[bank])+last()
        ways[way] = {'family': family, 'weights': 'weights-%s.bin' % bank, 'steps': [dict({'when': 'always'}, **s) for s in steps]}
    ways['m5']['check'] = ['net-m5', 'rs_layout']
    textures = {name: {'format': f, 'size': list(size)} for name, (f, size) in TEXTURES.items()}
    for name in ('splat_now', 'splat_before'):
        textures[name]['atomic'] = True
    return {'v': 1, 'render': list(RENDER), 'display': list(DISPLAY), 'sources': sources,
            'buffers': {'scratch': layout.SCRATCH, 'splat32': 2*4*MIDDLE[0]*MIDDLE[1], 'clean_lists': 32, 'clean_tiles': 240*135*8, 'clean_hard': 240*135*32},
            'textures': textures, 'constants': {'sizes': b''.join(struct.pack('<4I', w, h, 0, 0) for w, h in layout.sizes()).hex(), 'splat_full': splat(1.0, 0), 'splat_back': splat(0.5, 1), 'splat_half': splat(0.5, 0)},
            'frame': {'dilate': {'bytes': 80, 'start': bytes(80).hex(), 'fields': {'jitter_fix': 0, 'motion_scale': 32}},
                      'net': {'bytes': 80, 'start': bytes(80).hex(), 'fields': {'reset': 16}}},
            'swap': [['motion_now', 'motion_before'], ['depth_now', 'depth_before']], 'ways': ways}
