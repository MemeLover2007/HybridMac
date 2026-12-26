"""ways.py: puts WinMac's own ways through FSR 4 into the copy of the port that build.sh has just made (chips before the M5).

Each way has a name and is either put in whole or not at all: where a line of the port does not look as expected (another version of it), the way does not
exist in that bridge, and the port's own steps run as before. Nothing here ends the build. The names a bridge knows are in WINMAC_FSR4_KNOWN; which of them a
game uses says WINMAC_FSR4_WAYS=name,name (nothing by default)."""
from pathlib import Path

from ways_text import DIRECT, METER, ONCE, PREPARE

RUNTIME, SESSION = 'fsr411_runtime.h', 'fsr412_session.inc'
INSIDE = '    bool ensure_helpers(std::string &error) {'                # our parts of the class go in front of this line


def edits(text):
    """{name: [(file, line of the port, what stands there afterwards)]}. Every line must be there exactly once. `text`: the port's runtime."""
    inline = 'inlineColor' if 'const bool inlineColor = ' in text else 'false'
    targets = 'if (!ensure_targets(view, *session, p, frame, options,'
    return {
        # The port has these two itself and uses them on the M5 only. Its author measured the tiled POST slower on an M2 Max in 4K.
        'out_tile': [(RUNTIME, "*forced=='0' : !supportsApple10_) return false;",
                      "*forced=='0' : !(supportsApple10_ || winmac_way(\"out_tile\") || winmac_way(\"in_direct\"))) return false;")],
        'in_tile': [(RUNTIME, "return value && *value ? *value != '0' : supportsApple10_;",
                     "return value && *value ? *value != '0' : supportsApple10_ || winmac_way(\"in_tile\") || winmac_way(\"in_direct\");")],
        # The checked color, the depth and the brightness of the tiles in one step (METER). PRE reads the depth where it is, if it has the right size:
        # A shader may read a depth picture through an ordinary texture, the shaders of a game do so all the time.
        'in_once': [
            (RUNTIME, INSIDE, '#include "ways.inc"\n' + INSIDE),
            (RUNTIME, targets, 'const bool winmacOnce = winmac_once(frame, p, *session, kind == Kernels::Simd && !rgGeom.active && !options.snapshot);\n'
                               '        if (winmacOnce && !%s) p.copyMask &= ~FSR4_INPUT_COPY_COLOR;      // nobody reads the copy\n        ' % inline + targets),
            (RUNTIME, '            if (p.copyMask & FSR4_INPUT_COPY_COLOR) {\n                copy(',
             '            if (winmacOnce) {\n'
             '                const bool copyDepth = p.copyMask & FSR4_INPUT_COPY_DEPTH;\n'
             '                winmac_meter(enc, m4, *slot, frame, p, view, %s, copyDepth);\n'
             '                if (%s) b.color = view.colorCopy;\n'
             '                if (copyDepth) b.depth = view.depthCopy;\n'
             '            } else if (p.copyMask & FSR4_INPUT_COPY_COLOR) {\n                copy(' % (inline, inline)),
            (RUNTIME, 'if ((p.copyMask & FSR4_INPUT_COPY_DEPTH) || depth_format(frame.depth.pixelFormat)) {',
             'if (!winmacOnce && ((p.copyMask & FSR4_INPUT_COPY_DEPTH) || depth_format(frame.depth.pixelFormat))) {'),
            (RUNTIME, 'dispatch(enc, m4, *slot, *session, "ae", ', 'if (!winmacOnce) dispatch(enc, m4, *slot, *session, "ae", '),
            (RUNTIME, '            if (needNetPrepare && !earlyPrepare) {',
             '            if (needNetPrepare && winmacOnce) winmac_prepare(enc, m4, *slot, frame, p, view);\n            else if (needNetPrepare && !earlyPrepare) {'),
            (RUNTIME, '"clearLossyPlane","updateExposure","retire"};', '"clearLossyPlane","updateExposure","retire","winmacMeter","winmacPrepare"};')],
        'in_direct': [
            (RUNTIME, INSIDE, '#include "ways_direct.inc"\n' + INSIDE),
            (RUNTIME, 'const bool inlineColor = pairWide || (',
             'const bool inlineColor = pairWide || winmac_direct(*session, options, p, kind == Kernels::Simd && !rgGeom.active) || ('),
            (SESSION, '    for(const char *name:{"ae","ae_finalize","rcas"})',
             '    if(kind==Kernels::Simd && p.autoExposure && !lossy && winmac_way("in_direct")) winmac_borrow_post(*s,key);\n'
             '    for(const char *name:{"ae","ae_finalize","rcas"})')]}


def apply(out, more=()):
    """Changes the copy in the folder `out`. `more`: names that are in it already (net.py). Returns the names of the ways that fit, those included."""
    out = Path(out)
    files = {n: (out/n).read_text() for n in (RUNTIME, SESSION) if (out/n).is_file()}
    known = []
    for name, changes in edits(files.get(RUNTIME, '')).items():
        after = dict(files)
        for file, old, new in changes:
            if after.get(file, '').count(old) != 1:
                break
            after[file] = after[file].replace(old, new)
        else:
            files = after
            known.append(name)
    if 'in_direct' in known and not {'in_tile', 'out_tile'} <= set(known):      # it needs both tiles
        known.remove('in_direct')
    for n, t in files.items():
        (out/n).write_text(t)
    (out/'ways.inc').write_text(ONCE)
    (out/'ways_direct.inc').write_text(DIRECT)
    known += more
    shader = ''.join('static const char %s[] = R"msl(%s)msl";\n' % x for x in (('kWinmacMeterMetal', METER), ('kWinmacPrepareMetal', PREPARE)))
    (out/'winmac_ways.h').write_text('#define WINMAC_FSR4_KNOWN "%s"\n%s' % (','.join(known), shader))
    return known
