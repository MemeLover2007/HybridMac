# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Laesst die Trigger jedes DualSense los, der da ist. Das ruft der Starter nach jedem Ende des Spiels auf (lauf.py).

Wie fest ein Trigger ist, steht nicht im Programm, das es gesagt hat, sondern im Treiber von macOS und im Controller. Endet das Spiel ordentlich, sagt die Bruecke beiden noch ab
(dualsense.m). Stuerzt es ab oder schiesst es jemand ab, sagt das niemand mehr, und ein Trigger kann fest bleiben.

Es ist ein eigener kurzer Prozess: Der Starter wartet nicht darauf (los), und nach ENDE Sekunden beendet macOS ihn, gleich worauf er dann wartet. Ohne DualSense sieht er nur nach und
geht. Vibrieren und klingen tut dabei nichts."""
import contextlib
import ctypes as c
import signal
import subprocess as sp
import sys
import time

RAHMEN = '/System/Library/Frameworks/GameController.framework/GameController'
SUCHT, WIRKT, ENDE = .7, .15, 1.2       # s: so lange sucht er einen Controller, so lange laesst er macOS danach noch Zeit, und dann ist auf jeden Fall Schluss


class Apple:
    """Was davon gebraucht wird. `rahmen`: fuer die Pruefung eine Bibliothek mit nachgemachten Controllern"""
    def __init__(self, rahmen=RAHMEN):
        c.CDLL(rahmen)
        self.o, self.cf = c.CDLL('/usr/lib/libobjc.dylib'), c.CDLL('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation')
        for f in (self.o.objc_getClass, self.o.sel_registerName):
            f.restype, f.argtypes = c.c_void_p, [c.c_char_p]
        self.o.objc_autoreleasePoolPush.restype = c.c_void_p
        self.o.objc_autoreleasePoolPush()
        self.cf.CFRunLoopRunInMode.argtypes = [c.c_void_p, c.c_double, c.c_bool]
        self.modus = c.c_void_p.in_dll(self.cf, 'kCFRunLoopDefaultMode')
        self.klasse, self.art = self.o.objc_getClass(b'GCController'), self.o.objc_getClass(b'GCDualSenseAdaptiveTrigger')
        if self.klasse:
            self.sagen(self.klasse, 'setShouldMonitorBackgroundEvents:', None, (c.c_bool, True))        # wir sind nie das Programm, das vorn ist

    def sagen(self, wem, was, aus=c.c_void_p, *womit):
        ruf = c.CFUNCTYPE(aus, c.c_void_p, c.c_void_p, *[art for art, _ in womit])(c.cast(self.o.objc_msgSend, c.c_void_p).value)
        return ruf(wem, self.o.sel_registerName(was.encode()), *[wert for _, wert in womit]) if wem else None

    def warten(self, sekunden):
        """macOS meldet Controller nur, solange der Hauptfaden zuhoert"""
        ende = time.monotonic()+sekunden
        while time.monotonic() < ende:
            self.cf.CFRunLoopRunInMode(self.modus, .02, False)
            time.sleep(.005)

    def trigger(self):
        """Alle, die einen Widerstand koennen: L2 und R2 jedes DualSense"""
        alle = self.sagen(self.klasse, 'controllers')
        for i in range(self.sagen(alle, 'count', c.c_ulong) or 0):
            pad = self.sagen(self.sagen(alle, 'objectAtIndex:', c.c_void_p, (c.c_ulong, i)), 'extendedGamepad')
            for name in ('leftTrigger', 'rightTrigger'):
                t = self.sagen(pad, name)
                if t and self.art and self.sagen(t, 'isKindOfClass:', c.c_bool, (c.c_void_p, self.art)):
                    yield t

    def frei(self, t):
        """macOS schickt nur, was fuer dieses Programm neu ist. Darum erst ein Widerstand von null und dann aus: Eins von beiden ist immer neu"""
        self.sagen(t, 'setModeFeedbackWithStartPosition:resistiveStrength:', None, (c.c_float, 0), (c.c_float, 0))
        self.sagen(t, 'setModeOff', None)


def alle_los(apple, sucht=SUCHT, wirkt=WIRKT):
    """Rueckgabe: wie viele Trigger es waren. Ein zweiter Controller meldet sich manchmal ein wenig spaeter als der erste, darum sieht es bis zum Schluss nach"""
    ende, schon = time.monotonic()+sucht, set()
    while True:
        for t in apple.trigger():
            if t not in schon:
                schon.add(t)
                apple.frei(t)
        if time.monotonic() >= ende:
            break
        apple.warten(.05)
    if schon:
        apple.warten(wirkt)
    return len(schon)


def los():
    """Fuer den Starter: faengt damit an und wartet nicht. Rueckgabe: der Prozess, None = er liess sich nicht starten"""
    with contextlib.suppress(OSError, ValueError):
        return sp.Popen([sys.executable, '-I', '-B', '-S', __file__], stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=sp.DEVNULL, start_new_session=True)      # Ctrl+C im Terminal gilt nicht ihm
    return None


def main(rahmen=RAHMEN):
    signal.signal(signal.SIGALRM, signal.SIG_DFL)       # auch wenn ein Aufruf von macOS nie zurueckkommt
    signal.setitimer(signal.ITIMER_REAL, ENDE)
    return alle_los(Apple(rahmen))


if __name__ == '__main__':
    main(*sys.argv[1:2])
