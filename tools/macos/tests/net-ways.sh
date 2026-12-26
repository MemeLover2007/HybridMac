#!/bin/sh
# net.py puts our own kernels for the network of FSR 4 into a copy of the port, all of it or nothing. Checked with a made-up file, without the port and without a GPU.
set -eu
here="$(cd "$(dirname "$0")/../fsr4" && pwd)"
exec python3 -B - "$here" <<'PY'
import sys, tempfile
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import net, net_text

with tempfile.TemporaryDirectory() as d:
    d, whole = Path(d), '\n'.join(old for old, _ in net.EDITS)
    file = d/net.RUNTIME
    assert net.apply(d) == [], 'no file, no way'
    for wrong in [whole.replace(old, 'something else', 1) for old, _ in net.EDITS] + [whole + '\n' + net.EDITS[0][0]]:
        file.write_text(wrong)
        assert net.apply(d) == [] and file.read_text() == wrong and not (d/'winmac_net.h').exists(), 'another version stays as it is'
    file.write_text(whole)
    assert net.apply(d) == net.NAMES and all(new in file.read_text() for _, new in net.EDITS)
    shader, host = net_text.METAL, net_text.HOST
    assert (d/'winmac_net.h').read_text().endswith(host) and shader in (d/'winmac_net.h').read_text() and ')msl"' not in shader
    assert all('winmac_way("%s")' % n in host for n in net.NAMES)
print('net-ways: ok')
PY
