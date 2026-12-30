# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
"""Die Tasten: was welche ab Werk tut, welche jemand umgestellt hat, und was das Fenster davon zeigt.

Das Spiel kennt nur Controllerknoepfe. Welche Taste welcher Knopf ist, steht im Programm (gameinput.rs), und das bleibt so. Was jemand hier umstellt, uebersetzt das Programm davor
(gameinput_bindings.rs): Aus der gedrueckten Taste wird die, die ab Werk fuer diese Handlung dasteht. HANDLUNGEN ist dieselbe Tabelle wie dort, test_tasten.py vergleicht beide und
das Tastenblatt mit GUIDE.md.

Umgestelltes steht in tasten.json neben auswahl.json und nicht darin: Eine fruehere Fassung lehnt dort ein fremdes Feld ab, und alle Einstellungen waeren weg. Das Spiel bekommt es als
tasten.txt in seinem Laufordner (WINMAC_KEY_BINDINGS) und sieht dort jede Sekunde nach. Darum gilt eine Aenderung auch in einem Spiel, das schon laeuft.

Eine Taste heisst nach ihrem Ort auf einer US-Tastatur. Was auf diesem Mac darauf steht, sagt die App (app/Keyboard.swift, Letters). Im Terminal sagt es niemand."""
import contextlib
import json
import os
from typing import NamedTuple

from . import f10

SCHALTER, FUERS_SPIEL = 'WINMAC_KEY_BINDINGS', 'tasten.txt'
BUCHSTABEN = 'WINMAC_HYBRID_LETTERS'        # {Ort: was auf dieser Tastatur dort steht}, als JSON
MEISTENS = 3                # so viele Tasten hat eine Handlung hoechstens
HALTEN = ' (hold)'


class Handlung(NamedTuple):
    text: str
    tasten: tuple           # ab Werk. Die erste steht im Tastenblatt
    kurz: str = ''          # fuer die schmale Leiste im Spiel, hoechstens 12 Zeichen (kurztext). '' = der Text ist schon kurz genug


# In dieser Reihenfolge zeigt sie das Fenster
HANDLUNGEN = {
    'foot.forward': Handlung('Walk forward', ('W',)),
    'foot.back': Handlung('Walk back', ('S',)),
    'foot.left': Handlung('Walk left', ('A',)),
    'foot.right': Handlung('Walk right', ('D',)),
    'foot.slow': Handlung('Walk slowly (hold)', ('LeftAlt',)),
    'foot.run': Handlung('Run', ('LeftShift', 'RightShift')),
    'foot.jump': Handlung('Jump', ('Space',)),
    'foot.crouch': Handlung('Crouch', ('C', 'LeftControl')),
    'foot.use': Handlung('Get in, interact', ('F', 'E'), 'Get in'),
    'foot.shoot': Handlung('Shoot', ('MouseLeft', 'O')),
    'foot.aim': Handlung('Aim', ('MouseRight', 'U')),
    'foot.hit': Handlung('Hit', ('R',)),
    'foot.cover': Handlung('Cover', ('Q', 'WheelUp')),
    'foot.wheel': Handlung('Weapon wheel (hold)', ('Tab', 'WheelDown'), 'Weapons'),
    'foot.behind': Handlung('Look behind (hold)', ('Z', 'MouseMiddle')),
    'car.gas': Handlung('Gas', ('W', 'O')),
    'car.brake': Handlung('Brake, reverse', ('S', 'U'), 'Brake'),
    'car.left': Handlung('Steer left', ('A',)),
    'car.right': Handlung('Steer right', ('D',)),
    'car.slow': Handlung('Steer gently (hold)', ('LeftAlt',)),
    'car.handbrake': Handlung('Handbrake', ('Space',)),
    'car.horn': Handlung('Horn', ('E', 'LeftShift', 'RightShift')),
    'car.lights': Handlung('Headlights', ('C', 'LeftControl'), 'Lights'),
    'car.out': Handlung('Get out', ('F',)),
    'car.shoot': Handlung('Shoot', ('MouseLeft', 'Q', 'WheelUp')),
    'car.hit': Handlung('Hit', ('R',)),
    'car.wheel': Handlung('Weapon wheel (hold)', ('Tab', 'WheelDown'), 'Weapons'),
    'car.behind': Handlung('Look behind (hold)', ('Z', 'MouseMiddle')),
    'both.phone': Handlung('Phone, up', ('ArrowUp',), 'Phone'),
    'both.down': Handlung('Down', ('ArrowDown',)),
    'both.dleft': Handlung('Left', ('ArrowLeft',)),
    'both.dright': Handlung('Right', ('ArrowRight',)),
    'both.confirm': Handlung('Confirm', ('Enter',)),
    'both.cancel': Handlung('Back, cancel', ('Backspace',), 'Back'),
    'both.map': Handlung('Map', ('V', 'M')),
    'both.pause': Handlung('Pause', ('Escape', 'P')),
    'both.camleft': Handlung('Camera left', ('J',)),
    'both.camright': Handlung('Camera right', ('L',)),
    'both.camup': Handlung('Camera up', ('I',)),
    'both.camdown': Handlung('Camera down', ('K',)),
    'both.driving': Handlung('Driving keys on or off by hand', ('G', 'F5'), 'Driving keys'),
}
# Welchen Knopf des Spiels eine Handlung drueckt, im Schema Default und, wo es anders ist, in Classic (gameinput.rs, pc_buttons). Das Fenster sagt damit, was eine Taste auf dem
# Fahrrad oder im Wasser tut: dasselbe wie dieser Knopf dort
KNOPF = {
    **dict.fromkeys(('foot.forward', 'foot.back', 'foot.left', 'foot.right', 'foot.slow', 'car.left', 'car.right', 'car.slow'), 'LeftStick'),
    **dict.fromkeys(('both.camleft', 'both.camright', 'both.camup', 'both.camdown'), 'RightStick'),
    'foot.run': ('LS', 'A'), 'foot.jump': ('A', 'X'), 'foot.crouch': ('B', 'LS'), 'foot.hit': ('X', 'B'), 'car.lights': ('B', 'X'), 'car.hit': ('X', 'B'),
    'foot.use': 'Y', 'foot.shoot': 'RT', 'foot.aim': 'LT', 'foot.cover': 'RB', 'foot.wheel': 'LB', 'foot.behind': 'RS', 'car.gas': 'RT', 'car.brake': 'LT', 'car.handbrake': 'A', 'car.horn': 'LS',
    'car.out': 'Y', 'car.shoot': 'RB', 'car.wheel': 'LB', 'car.behind': 'RS', 'both.phone': 'Up', 'both.down': 'Down', 'both.dleft': 'Left', 'both.dright': 'Right', 'both.confirm': 'A',
    'both.cancel': 'B', 'both.map': 'View', 'both.pause': 'Menu', 'both.driving': ''}
GRUPPEN = {'foot': 'On foot', 'car': 'In a car', 'both': 'Menus, phone and camera'}
# Diese drei behalten ihre Handlung immer. Sonst kaeme niemand mehr ins Pausemenue, oder darin nicht weiter
BLEIBT = {'both.pause': 'Escape', 'both.confirm': 'Enter', 'both.cancel': 'Backspace'}

# Was sich belegen laesst: {Name: wie es im Fenster heisst}. Ein Buchstabe oder Zeichen heisst dort so, wie es auf der Tastatur dieses Macs steht (beschriftung)
ZEICHEN = dict({c: c for c in 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'}, Minus='-', Equal='=', BracketLeft='[', BracketRight=']', Backslash='\\', Semicolon=';', Quote="'", Backquote='`',
               Comma=',', Period='.', Slash='/', IntlBackslash='§')
NAMEN = dict(ZEICHEN, Space='Space', Enter='Return', Tab='Tab', Backspace='Delete', Escape='Esc', LeftShift='Left Shift', RightShift='Right Shift', LeftControl='Left Control',
             RightControl='Right Control', LeftAlt='Left ⌘', ArrowUp='↑', ArrowDown='↓', ArrowLeft='←', ArrowRight='→', Insert='Insert', Delete='Fwd Delete', Home='Home', End='End',
             PageUp='Page Up', PageDown='Page Down', **{'F%d' % n: 'F%d' % n for n in (*range(1, 7), *range(11, 20))}, **{'Num%d' % n: 'Num %d' % n for n in range(10)}, NumAdd='Num +',
             NumSubtract='Num −', NumMultiply='Num ×', NumDivide='Num ÷', NumDecimal='Num .', MouseLeft='Left click', MouseRight='Right click', MouseMiddle='Middle click', Mouse4='Mouse 4',
             Mouse5='Mouse 5', WheelUp='Wheel up', WheelDown='Wheel down')
GESPROCHEN = {'Left click': 'left mouse button', 'Right click': 'right mouse button', 'Middle click': 'middle mouse button', 'Mouse 4': 'mouse button 4', 'Mouse 5': 'mouse button 5',
              'Wheel up': 'mouse wheel up', 'Wheel down': 'mouse wheel down', '↑': 'Up arrow', '↓': 'Down arrow', '←': 'Left arrow', '→': 'Right arrow', 'Fwd Delete': 'Forward Delete',
              'Left ⌘': 'Left Command'}
# Was nichts anderes tun kann, und warum. Den Satz liest, wer im Fenster gerade so eine Taste drueckt. LeftAlt ist auf dem Mac die linke Befehlstaste, und die Wahltasten gibt Wine nicht weiter
COMMAND = 'Command belongs to macOS.'
FEST = {'F7': 'F7 switches the first person view.', 'F8': 'F8 gives the pointer back.', 'F9': 'F9 shows and hides the button guide.', 'F10': "F10 opens HybridMac's menu.",
        'Escape': 'Esc always pauses the game.', 'Enter': 'Return always confirms.', 'NumEnter': 'This is the same key as Return, which always confirms.', 'Backspace': 'Delete always goes back.',
        'LeftAlt': COMMAND, 'RightAlt': COMMAND, 'Option': 'The Option key does not reach the game.', 'CapsLock': 'Caps Lock cannot be held down.'}

HINWEISE = ('Click into the game once, then the mouse moves the camera. **F8** gives the pointer back.',
            'Back in the game, keys and mouse work at once, or after a click.',
            '**F10** opens a menu: Controls shows which key is which button.')
# Das Tastenblatt: die wichtigsten, so wie sie ab Werk sind. ZEILEN sagt zu jeder Zeile, welche Handlungen sie zeigt: Ist eine davon umgestellt, stehen dort ihre ersten Tasten
TAFEL = {
    'On foot': (('W A S D', 'Walk'), ('Shift', 'Run'), ('Space', 'Jump'), ('C', 'Crouch'), ('F', 'Get in, interact'), ('Left click', 'Shoot'),
                ('Right click', 'Aim'), ('R', 'Hit'), ('Q', 'Cover'), ('hold Tab', 'Weapon wheel'), ('Z', 'Look behind')),
    'In a car': (('W', 'Gas'), ('S', 'Brake, reverse'), ('Space', 'Handbrake'), ('E', 'Horn'), ('Left click', 'Shoot'), ('F', 'Get out'),
                 ('G', 'Only if W gives no gas')),
    'On foot and in a car': (('↑', 'Phone'), ('V', 'Map'), ('Esc', 'Pause'))}
ZEILEN = {
    'On foot': (('foot.forward', 'foot.left', 'foot.back', 'foot.right'), ('foot.run',), ('foot.jump',), ('foot.crouch',), ('foot.use',), ('foot.shoot',),
                ('foot.aim',), ('foot.hit',), ('foot.cover',), ('foot.wheel',), ('foot.behind',)),
    'In a car': (('car.gas',), ('car.brake',), ('car.handbrake',), ('car.horn',), ('car.shoot',), ('car.out',), ('both.driving',)),
    'On foot and in a car': (('both.phone',), ('both.map',), ('both.pause',))}
FUSSNOTE = 'On a MacBook hold fn for F8 and F10.'
KEINE = 'no key'
UNLESBAR = 'Your own keys could not be read, so the first keys count. Changing one here makes a new file.'
ORIGINAL = 'The original WinMac has its own keys.'
SOFORT = 'A change counts at once, in a running game too.'
# Wann die Einblendungen des Spiels die neue Taste oder den neuen Knopf zeigen (einblendungen)
GLEICH, SPAETER = "The game's own hints change with it.", "The game's own hints show it the next time the game loads them."
ERST_DANN = 'The game that is running was started without this. A change counts from its next start on.'


def gezeigt(orte):
    """Eine leere Datei neben auswahl.json: Gibt es sie, hat das Fenster die Tasten schon einmal von selbst gezeigt. In auswahl.json darf das nicht stehen:
    Eine fruehere Fassung des Starters lehnt mit einem Feld, das sie nicht kennt, die ganze Datei ab, und alle Einstellungen waeren weg."""
    return orte.ordner/'tasten-gezeigt'


# Umstellen: Ein Stand ist {Handlung: Tasten}, immer mit allen Handlungen

def datei(orte):
    return orte.ordner/'tasten.json'


def ab_werk(handlung):
    return HANDLUNGEN[handlung].tasten


def werk():
    return {a: ab_werk(a) for a in HANDLUNGEN}


def eigene(stand):
    """Nur was anders ist als ab Werk"""
    return {a: t for a, t in stand.items() if t != ab_werk(a)}


def bereich(handlung):
    return handlung.partition('.')[0]


def stoert(a, b):
    """Kann eine Taste nicht beides zugleich tun? Zu Fuss und im Auto darf sie Verschiedenes, was in beiden gilt, nicht."""
    return a != b and (bereich(a) == bereich(b) or 'both' in (bereich(a), bereich(b)))


def pruefen(handlung, tasten):
    """Die Tasten, wie sie gespeichert werden. Was nicht geht, ist ein Fehler, und der sagt, warum."""
    if handlung not in HANDLUNGEN:
        raise ValueError('There is no action "%s". ./Start.command keys shows all of them.' % handlung)
    tasten, bleibt = list(dict.fromkeys(tasten)), BLEIBT.get(handlung)
    for t in tasten:
        if t in FEST and t not in ab_werk(handlung):
            raise ValueError(FEST[t]+' Please take another key.')
        if t not in NAMEN:
            raise ValueError('There is no key "%s". ./Start.command keys names shows what they are called.' % t)
    if bleibt and bleibt not in tasten:
        tasten.insert(0, bleibt)
    if len(tasten) > MEISTENS:
        raise ValueError('One action can have %d keys, not more.' % MEISTENS)
    return tuple(tasten)


def vergeben(stand, neu):
    """Legt `neu` auf den Stand. Eine Taste, die jemand neu vergibt, verliert die andere Handlung, die sie hatte. Zurueck kommt der ganze Stand, und was verloren ging:
    [(Taste, Handlung, durch welche)]. Nennt `neu` selbst eine doppelt, behaelt sie die letzte."""
    stand, verloren = {**stand, **neu}, []
    for a in reversed(list(neu)):
        for b in (b for b in HANDLUNGEN if stoert(a, b)):
            weg = [t for t in stand[b] if t in stand[a]]
            stand[b] = tuple(t for t in stand[b] if t not in weg)
            verloren += [(t, b, a) for t in weg]
    return stand, verloren


def lesen(orte):
    """(Stand, ob die Datei nicht zu lesen war). Eine Handlung oder Taste, die hier niemand kennt, zaehlt nicht: Vielleicht ist die Datei von einer spaeteren Fassung. Eine Handlung, von
    der nichts uebrig bleibt, ist dann wie ab Werk, so macht es auch das Spiel. Hat jemand von Hand eine Taste doppelt vergeben, geht vor, was in der Datei steht."""
    try:
        z = json.loads(datei(orte).read_text(encoding='utf-8'))
        if z['format'] != 1:
            return werk(), True
        neu = {}
        for a, tasten in z['keys'].items():
            gut = [t for t in tasten if isinstance(t, str) and geht(a, t)] if a in HANDLUNGEN and isinstance(tasten, list) else None
            if gut or tasten == []:
                neu[a] = pruefen(a, gut[:MEISTENS-(a in BLEIBT and BLEIBT[a] not in gut)])
        return vergeben(werk(), neu)[0], False
    except FileNotFoundError:
        return werk(), False
    except (OSError, ValueError, LookupError, TypeError, AttributeError, RecursionError):
        return werk(), True


def geht(handlung, taste):
    with contextlib.suppress(ValueError):
        return bool(pruefen(handlung, [taste]))
    return False


def in_einem_zug(ziel, text):
    neu = ziel.with_name('%s.%d' % (ziel.name, os.getpid()))
    try:
        neu.write_text(text, encoding='utf-8')
        os.replace(neu, ziel)
    finally:
        neu.unlink(missing_ok=True)


def fuers_spiel(stand):
    """tasten.txt: eine Zeile je umgestellter Handlung. Nichts hinter dem = heisst, sie hat keine Taste"""
    return ''.join('%s=%s\n' % (a, ','.join(t)) for a, t in eigene(stand).items())


def mitgeben(orte, lauf):
    """In den Laufordner, vor dem Start. Auch wenn nichts umgestellt ist: Nur mit der Datei gilt eine spaetere Aenderung schon in diesem Spiel."""
    in_einem_zug(lauf/FUERS_SPIEL, fuers_spiel(lesen(orte)[0]))


def laufendes(orte):
    """Der Ordner des Spiels, das gerade laeuft, None = keins"""
    from . import lauf, protokoll
    run = next(iter(protokoll.unsere_laeufe(orte)), None) if lauf.belegt(orte) else None
    return run if run and (run/'env.json').is_file() and not (run/'Ende.json').is_file() else None


def schreiben(orte, stand):
    """Merkt sich den Stand und sagt ihn dem Spiel, das gerade laeuft"""
    if eigene(stand):
        orte.ordner.mkdir(parents=True, exist_ok=True)
        in_einem_zug(datei(orte), json.dumps(dict(format=1, keys=eigene(stand)), indent=1)+'\n')
    else:
        datei(orte).unlink(missing_ok=True)
    run = laufendes(orte)
    if run and (run/FUERS_SPIEL).is_file():
        with contextlib.suppress(FileNotFoundError):        # es war gerade zu Ende
            in_einem_zug(run/FUERS_SPIEL, fuers_spiel(stand))


def umstellen(orte, neu):
    """`neu`: {Handlung: Tasten}, alles in einem Zug. Zurueck kommt der Satz fuer das Fenster: '' oder welche andere Handlung dabei eine Taste verlor."""
    stand, verloren = vergeben(lesen(orte)[0], {a: pruefen(a, t) for a, t in neu.items()})
    schreiben(orte, stand)
    return verlust(stand, verloren)


def zuruecksetzen(orte, handlung=''):
    """Eine Handlung wie ab Werk, oder alle"""
    if handlung:
        return umstellen(orte, {handlung: ab_werk(handlung) if handlung in HANDLUNGEN else ()})
    schreiben(orte, werk())
    return ''


# Was jemand liest

def beschriftung():
    """{Ort: Zeichen}, was auf der Tastatur dieses Macs steht. {} = niemand nennt es, dann heissen sie wie auf einer US-Tastatur"""
    with contextlib.suppress(ValueError, AttributeError):
        return {k: w for k, w in json.loads(os.environ.get(BUCHSTABEN) or '{}').items() if k in ZEICHEN and isinstance(w, str) and 0 < len(w) < 4 and w.isprintable() and not w.isspace()}
    return {}


def heisst(taste):
    return beschriftung().get(taste) or NAMEN[taste]


def text_von(handlung):
    return HANDLUNGEN[handlung].text.replace(HALTEN, '')


def kurztext(handlung):
    return HANDLUNGEN[handlung].kurz or text_von(handlung)


def aufzaehlen(namen):
    return ' and '.join(filter(None, (', '.join(namen[:-1]), namen[-1]))) if namen else KEINE


def verlust(stand, verloren):
    """'C was Crouch. Crouch has only Left Control now.' Gilt die neue Handlung ueberall, steht dabei, wo es die alte war: Shoot gibt es zu Fuss und im Auto."""
    je = {}
    for t, handlung, durch in verloren:
        je.setdefault((handlung, durch), []).append(heisst(t))
    saetze = []
    for (handlung, durch), tasten in je.items():
        text, rest = text_von(handlung), [heisst(t) for t in stand[handlung]]
        wo = {'foot': ' on foot', 'car': ' in a car', 'both': ''}[bereich(handlung)] if bereich(durch) == 'both' else ''
        saetze.append('%s %s %s%s. %s has %s%s now.' % (aufzaehlen(tasten), 'was' if len(tasten) == 1 else 'were', text, wo, text, 'only '*(len(rest) == 1), aufzaehlen(rest)))
    return ' '.join(saetze)


def gesperrt(lage, wahl):
    """Warum es eigene Tasten hier gerade nicht gibt, '' = es gibt sie. Sonst gelten die ab Werk, und die zeigt das Fenster dann auch."""
    return ORIGINAL if wahl['version'] == 'original' else lage.einmal('ohne_eigene_tasten', lage.orte.hybrid.ohne_eigene_tasten)


def einblendungen(lage):
    """Der Satz dazu, wann die Einblendungen des Spiels eine neue Taste oder einen neuen Knopf zeigen, fuer die Tastatur und fuer die Controller (lagen.py). Sofort geht es nur mit
    Titelnotizen, in denen [prompts_live] steht, also seit dem 29.12.2026. Ohne [prompts], oder mit einem aelteren Programm, behaelt das Spiel seine eigenen: Dann gibt es nichts zu sagen."""
    if not lage.knopfsymbole or lage.einmal('ohne_knopfsymbole', lage.orte.hybrid.ohne_knopfsymbole):
        return ''
    return GLEICH if lage._in_den_notizen('[prompts_live]') else SPAETER


def aendern(orte, stand, unlesbar, grund, hinweis=''):
    """Das Blatt "Change keys". `blocked`: warum es hier gerade nicht geht. `stays`: Diese Taste behaelt ihre Handlung. `refused`: was nichts anderes tun kann, und warum.
    `told`: welche andere Handlung gerade eine Taste verlor (starter.py)."""
    taste = lambda a, t: dict(id=t, name=heisst(t), spoken=GESPROCHEN.get(heisst(t), heisst(t)), stays=t == BLEIBT.get(a))
    run, klassisch = laufendes(orte), f10.gewaehlt(orte, 'control_scheme') == 'classic'
    knopf = lambda a: KNOPF[a] if isinstance(KNOPF[a], str) else KNOPF[a][klassisch]
    return dict(blocked=grund, own=len(eigene(stand)), most=MEISTENS, told='', refused=FEST,
                note=UNLESBAR if unlesbar else ERST_DANN if run and not (run/FUERS_SPIEL).is_file() else (SOFORT+' '+hinweis).strip(),
                groups=[dict(id=b, title=titel, rows=[dict(id=a, text=text_von(a), short=kurztext(a), hold=HALTEN in HANDLUNGEN[a].text, keys=[taste(a, t) for t in stand[a]], changed=stand[a] != ab_werk(a), button=knopf(a))
                                                      for a in HANDLUNGEN if bereich(a) == b]) for b, titel in GRUPPEN.items()])


def anzeige(orte, grund='', hinweis=''):
    """`grund`: warum es keine eigenen Tasten gibt (gesperrt). `hinweis`: der Satz zu den Einblendungen des Spiels (einblendungen)"""
    stand, unlesbar = lesen(orte)
    gilt = werk() if grund else stand
    return dict(shown=gezeigt(orte).exists(), hints=HINWEISE, note=FUSSNOTE, change=aendern(orte, stand, unlesbar, grund, hinweis),
                groups=[dict(title=titel, rows=[aus_der_tafel(gilt, *z, a) for z, a in zip(zeilen, ZEILEN[titel])]) for titel, zeilen in TAFEL.items()])


def aus_der_tafel(stand, tasten, text, handlungen):
    """Eine Zeile des Tastenblatts, wie sie jetzt stimmt"""
    if text == 'Only if W gives no gas':
        text = 'Only if %s gives no gas' % heisst(stand['car.gas'][0]) if stand['car.gas'] else 'Driving keys on or off'
    if any(stand[a] != ab_werk(a) for a in handlungen):
        namen = [heisst(stand[a][0]) if stand[a] else KEINE for a in handlungen]
        return dict(keys=namen, hold=tasten.startswith('hold '), text=text, spoken='%s, %s' % (text, ' '.join(GESPROCHEN.get(n, n) for n in namen)))
    da = beschriftung()
    return zeile(' '.join(da.get(t, t) for t in tasten.split(' ')), text)


def zeile(tasten, text):
    """`keys` wird gezeichnet, jede fuer sich. `spoken` liest VoiceOver vor, dem eine gezeichnete Taste nichts sagt."""
    _, halten, name = tasten.rpartition('hold ')
    buchstaben = name.split()
    return dict(keys=buchstaben if max(map(len, buchstaben)) == 1 else [name], hold=bool(halten), text=text, spoken='%s, %s' % (text, GESPROCHEN.get(tasten, tasten)))


def tabelle(stand):
    """Fuer das Terminal, mit den Namen, die "keys set" versteht. Ein * ist umgestellt"""
    for b, titel in GRUPPEN.items():
        yield titel
        for a in (a for a in HANDLUNGEN if bereich(a) == b):
            yield ' %s %-14s %-31s %s' % ('*' if stand[a] != ab_werk(a) else ' ', a, HANDLUNGEN[a].text, ', '.join(stand[a]) or KEINE)
