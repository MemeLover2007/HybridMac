# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Why our program refused pipelines, read from its log and said in plain words. It writes the reason of each one down when it happens
(winmac-gpu, pipeline/metal.rs; tools/macos/metal-bridge.sh). Its last lines, all that a message used to show, never name one."""
import collections
import re
from pathlib import Path

FARBEN = re.compile(r'\x1b\[[0-9;]*m')
ZEILEN = [(re.compile(x), eine) for x, eine in (                       # the reason in a line, and whether it is the one of a single pipeline
    (r'winmac_metal: (the shader converter did not load: .+)', False),
    (r'no Metal backend: (.+)', False),
    (r'metal: .+ error=(.+?)(?: shaders=.*)?$', True),                 # the message first, then its fields in the order of the source
    (r'does not translate; .+ error=(.+?) cached=', True),
    (r'\[archive-save\] .*\berr=(.+)', False),
    (r'\[archive-queue\] .*\berr=(.+)', True))]
GESAGT = re.compile(r"tried: '[^']*' \((.*?)\)(?:, '|$)")             # dlopen: what is wrong with the first file it tried. The rest repeats long paths
TOOLKIT = ('Restart the Mac and click "Make native" again. If that does not help, get Apple\'s toolkit once more: In the Finder choose Go > Go to Folder, '
           'enter ~/Library/Application Support/WinMac-Hybrid/apple and put the folder "gptk" in the Trash. Put the toolkit file in Downloads there too. '
           'Then run Setup. It asks for the newest toolkit.')
# (what the line says, does it stop every pipeline?, in plain words, what to do, and what of it the player can do: kern.py, Abbruch). The first that fits counts
ARTEN = [(re.compile(x), *rest) for x, *rest in (
    (r'^the shader converter did not load|^dlopen |^missing IR', True, "Apple's shader converter did not load. It is a part of Apple's toolkit, and every shader needs it.", TOOLKIT, 'setup'),
    (r'^the library has ABI ', True, 'Two parts of HybridMac do not belong together.', 'Run Setup again. It puts them right.', 'setup'),
    (r'no Metal device|did not load|unix library|__wine_unix_call', True, 'HybridMac could not reach the graphics chip.', 'Restart the Mac and click "Make native" again. If that does not help, run Setup.', 'setup'),
    (r'No space left|not enough space|[Dd]isk full', True, 'The disk is full.', 'Make room on the disk and click "Make native" again.', 'platz'),
    (r'^the converter refused it', False, "Apple's shader converter did not take a single shader.", TOOLKIT, 'setup'),
    (r'^newLibraryWithData', False, "macOS could not read what Apple's shader converter made.", 'Install the newest macOS. '+TOOLKIT, 'setup'))]
KURZ = 'Restart the Mac and click "Make native" again. If that does not help, the guide says how to get Apple\'s toolkit once more.'      # statt TOOLKIT, wo wenig Platz ist
SONST = (False, '', 'Restart the Mac and click "Make native" again. If it stops at the same place, please report it and add the log.', '')


class Gruende:
    """What a log says about refused pipelines: `alle` = it stops every one of them, not only those that were tried. With `einzelne` off, the reasons of single
    pipelines do not count: Some go nowhere on every Mac, and when the program crashed they do not say why."""

    def __init__(self, log, einzelne=True):
        je, nur_eine = collections.Counter(), set()
        try:
            with open(log, encoding='utf-8', errors='replace') as h:
                for z in h:
                    z = FARBEN.sub('', z).rstrip()
                    for r, eine in ZEILEN:
                        m = r.search(z)
                        if m:
                            je[m[1].strip()] += 1
                            if eine:
                                nur_eine.add(m[1].strip())
                            break
        except OSError:
            pass
        arten = {z: next((a[1:] for a in ARTEN if a[0].search(z)), SONST) for z in je}
        # a cause that stops every pipeline comes first, however often its line is there: some are written only once
        zaehlt = [z for z in je if einzelne or arten[z][0] or z not in nur_eine]
        self.zeile = max(zaehlt, key=lambda z: (arten[z][0], z not in nur_eine, je[z]), default='')
        self.alle, self.satz, self.rat, self.hilft = arten.get(self.zeile, SONST)

    def kurz(self):
        """What happened and what to do, in two or three sentences"""
        return ('%s %s' % (self.satz, KURZ if TOOLKIT in self.rat else self.rat)).strip()

    def wortlaut(self):
        """The line itself, short and without the name of the home folder"""
        m = GESAGT.search(self.zeile)
        return (m[1] if m and m[1] else self.zeile).replace(str(Path.home()), '~')[:300]
