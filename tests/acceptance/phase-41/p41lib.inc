# Phase-41 check helpers (irradiance probes, `illuminance` method probes). A fixture, not a check (the gate runs
# only *.sh and *.py): exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())
# It loads phase 31's library, so run, cmd, fail, near, num, errors, was_refused, reply_with and ROOT are available.
#
# What phase 41 adds:
#   illuminance {at, normal?, method: "probes", threads?: 1..8, sun?, sky?} -> {"lux", "rgb", "method": "probes",
#       "inRoom", "point", "normal", "seconds", "rays", "probes", "rooms", "threads", "sun", "moon", "lights",
#       "contributions"}: the lux of the probe grid plus the direct light at the point. A point in no room says
#       "inRoom": false and gives the direct light alone.
# Room R: walls [0,0] [5,0] [5,4] [0,4] closed, roofauto flat, roomdetect: inside 4.8 x 3.8 x 2.4, 6 x 5 x 3 = 90 probes.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')).read())

R_WALLS = cmd('wall', {"points": [[0, 0], [5, 0], [5, 4], [0, 4]], "closed": True, "thickness": 0.2, "height": 2.4})
R_ROOF = cmd('roofauto', {"style": "flat"})
R_DETECT = cmd('roomdetect', {})
R_ROOM = [R_WALLS, R_ROOF, R_DETECT]
R_WINDOW = cmd('window', {"wall": "w0", "offset": 2.5, "width": 1.5, "height": 1.2, "sill": 0.9})
R_SETUP = R_ROOM + [R_WINDOW]

# The sun and sky the item's numbers were tried with: sun on (the default direction), sky on.
def ill(at, normal=None, **k):
    """An illuminance reply for `at`; method is a keyword (path / probes / direct)."""
    p = {"at": at, "method": k.pop('method', 'path'), "sky": True, "sun": {"on": True}}
    if normal is not None:
        p["normal"] = normal
    p.update(k)
    return cmd('illuminance', p)

def path(at, normal=None, **k):
    return ill(at, normal, method='path', spp=1024, bounces=8, **k)

def path4096(at, normal=None, **k):
    return ill(at, normal, method='path', spp=4096, bounces=8, **k)

def probes_q(at, normal=None, **k):
    return ill(at, normal, method='probes', **k)

def rgb_luminance(rgb):
    return 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]

def p41_go(cmds, what, **kw):
    rc, rr, so, se = run(cmds, expect_ok=False, **kw)
    if rc != 0 or errors(se):
        fail(f"{what}: {' | '.join(errors(se)[:4]) or se[-600:]}")
    return rr

def ill_replies(rows, method):
    out = [r for r in rows if isinstance(r, dict) and r.get('method') == method]
    if not out:
        fail(f"no illuminance reply with method {method!r}: {json.dumps(rows)[-600:]}")
    return out

def within(got, want, frac, what):
    g, w = num(got, what + ' (got)'), num(want, what + ' (want)')
    if w == 0:
        if g != 0:
            fail(f"{what}: want 0, got {g}")
        return g
    if abs(g - w) > frac * abs(w):
        fail(f"{what}: {g} is not within {frac:.0%} of {w}")
    return g
