#!/usr/bin/env python3
# D. Windows are built as their type says, sash by sash, and their icons show the same parts:
#  - a double-hung window has two panes, one above the other: each pane's centre probes glass, and at the unit's
#    mid-height each pane's plane probes as sash (the meeting rail);
#  - a slider has two panes side by side, and at the unit's centre line each pane's plane probes as sash (the meeting
#    stile);
#  - a two-panel casement has two panes side by side and a mullion between them;
#  - the built-in double-hung's icon, seen square on, has a bar across its glass at mid-height drawn like the frame
#    (a part of the model), and the picture window's icon has none.
# A stub fails: today a window is one pane with glass the whole way up (no sash at mid-height, no mullion), `sashes`
# is ignored, inspect has no panes, and the double-hung icon's bar is phase 30's dark mark (sRGB 51), not a sash.
# needs: p31-opening-types, p31-cmd-type-params, p31-inspect-types, p31-window-sashes, p31-part-names, p31-icons-from-geometry
import os, json, math, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

SETUP = ROOM + [
    cmd('window', {"wall": "w0", "offset": 1.0, "width": 1.2, "height": 1.2, "sill": 0.9, "style": "double-hung"}),           # o0
    cmd('window', {"wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9, "style": "slider"}),                # o1
    cmd('window', {"wall": "w2", "offset": 2.1, "width": 1.2, "height": 1.2, "sill": 0.9, "style": "casement", "sashes": 2}),  # o2
]
MID = 0.9 + 1.2 / 2


def _wall(insp, wid):
    w = by_id(objects_named(insp, 'walls', 'walls'), wid, 'walls')
    s, e = [num(v, wid + ' start') for v in w['start']], [num(v, wid + ' end') for v in w['end']]
    L = math.hypot(e[0] - s[0], e[1] - s[1])
    return s, [(e[0] - s[0]) / L, (e[1] - s[1]) / L]


def _along(p, wall):
    s, d = wall
    return (p[0] - s[0]) * d[0] + (p[1] - s[1]) * d[1]


def _world(wall, along, plane_pt, z):
    """The point `along` the wall at height z, on the vertical plane through plane_pt parallel to the wall."""
    s, d = wall
    k = along - _along(plane_pt, wall)
    return [plane_pt[0] + d[0] * k, plane_pt[1] + d[1] * k, z]


def _panes(row, n, what):
    p = row.get('panes')
    if not isinstance(p, list) or len(p) != n or not all(isinstance(x, dict) for x in p):
        fail(f"{what}: expected {n} panes, got {json.dumps(p)[:400]}")
    return [ty_vec(x.get('centre'), what + ' pane centre') for x in p]


rr = ty_go(SETUP + [TY_INSPECT], 'a double-hung, a slider and a two-panel casement')
insp = inspected(rr)
ops = ty_rows(rr)
want = {'o0': ('double-hung', 'flat', 2), 'o1': ('slider', 'flat', 2), 'o2': ('casement', 'flat', 2)}
for oid, w in want.items():
    if oid not in ops:
        fail(f"no opening {oid}: {sorted(ops)}")
    row = ty_need(ops[oid], ['operation', 'projection', 'sashes', 'mark', 'panes'], oid)
    if (row['operation'], row['projection'], row['sashes']) != w:
        fail(f"{oid}: type (operation, projection, sashes) is {(row['operation'], row['projection'], row['sashes'])}, expected {w}")
south, north = _wall(insp, 'w0'), _wall(insp, 'w2')

# double-hung: two panes stacked
dh = sorted(_panes(ops['o0'], 2, 'o0 (double-hung)'), key=lambda c: c[2])
for c in dh:
    if abs(_along(c, south) - 1.0) > 0.05:
        fail(f"o0 (double-hung): a pane's centre {c} is not on the unit's centre line (1.0 along w0)")
if not (0.9 < dh[0][2] < MID < dh[1][2] < 2.1):
    fail(f"o0 (double-hung): the panes are not one above the other about mid-height {MID}: centre z {dh[0][2]:.3f}, {dh[1][2]:.3f}")
dh_probe = dh + [_world(south, 1.0, dh[0], MID - 0.01), _world(south, 1.0, dh[1], MID + 0.01)]

# slider: two panes side by side
sl = sorted(_panes(ops['o1'], 2, 'o1 (slider)'), key=lambda c: _along(c, south))
if abs(sl[0][2] - sl[1][2]) > 0.05 or not (_along(sl[0], south) < 3.0 - 0.15 and _along(sl[1], south) > 3.0 + 0.15):
    fail(f"o1 (slider): the panes are not side by side about the centre line (3.0 along w0): {sl}")
sl_probe = sl + [_world(south, 3.0 - 0.01, sl[0], MID), _world(south, 3.0 + 0.01, sl[1], MID)]

# casement with two panels: a mullion between them
cs = sorted(_panes(ops['o2'], 2, 'o2 (casement, 2 sashes)'), key=lambda c: _along(c, north))
if abs(cs[0][2] - cs[1][2]) > 0.05 or not (_along(cs[0], north) < 2.1 - 0.15 and _along(cs[1], north) > 2.1 + 0.15):
    fail(f"o2 (casement): the panes are not side by side about the centre line (2.1 along w2): {cs}")
plane = [(cs[0][i] + cs[1][i]) / 2 for i in range(3)]
cs_probe = cs + [_world(north, 2.1, plane, MID)]

hits = ty_probe(dh_probe + sl_probe + cs_probe, SETUP, 'probing the windows')
names = ['o0 lower pane centre', 'o0 upper pane centre', 'o0 meeting rail (lower sash)', 'o0 meeting rail (upper sash)',
         'o1 left pane centre', 'o1 right pane centre', 'o1 meeting stile (left sash)', 'o1 meeting stile (right sash)',
         'o2 left pane centre', 'o2 right pane centre', 'o2 between the panes']
expect = ['glass', 'glass', 'sash', 'sash', 'glass', 'glass', 'sash', 'sash', 'glass', 'glass', 'mullion']
for name, p, h, part in zip(names, dh_probe + sl_probe + cs_probe, hits, expect):
    if ty_part(h) != part:
        fail(f"{name} at {[round(v, 3) for v in p]} probes {h!r}, expected {part}")
print('ok: double-hung meeting rail, slider meeting stile and casement mullion are in the model')


# --- icons: the double-hung's bar is a model part drawn like the frame; the picture window has none ---
def _lum(px):
    return 0.299 * px[0] + 0.587 * px[1] + 0.114 * px[2]


def _median(v):
    v = sorted(v)
    return v[len(v) // 2] if v else None


def _bar(item):
    """(bar rows, bar luminance, frame luminance, glass box) of a square-on 256 px icon of a built-in window."""
    rr = ty_go([cmd('library.icon', {'item': item, 'cache': False, 'size': 256, 'yaw': 0, 'pitch': 0})], item + ' icon')
    data, r = icon_png(rr)
    path = os.path.join(tempfile.mkdtemp(), item.replace(':', '_') + '.png')
    open(path, 'wb').write(data)
    w, h, nch, rows = png(path)
    if nch != 4:
        fail(f"{item}: the icon has no alpha channel")
    px = lambda x, y: rows[y][x * 4:(x + 1) * 4]
    glass = lambda p: p[3] > 0 and p[2] > p[0] + 25
    g = [(x, y) for y in range(h) for x in range(w) if glass(px(x, y))]
    if len(g) < 2000:
        fail(f"{item}: the icon shows almost no glass ({len(g)} pixels)")
    x0, x1 = min(p[0] for p in g), max(p[0] for p in g)
    y0, y1 = min(p[1] for p in g), max(p[1] for p in g)
    gw, gh = x1 - x0 + 1, y1 - y0 + 1
    bar = [y for y in range(y0 + int(0.3 * gh), y1 - int(0.3 * gh) + 1)
           if sum(1 for x in range(x0, x1 + 1) if glass(px(x, y))) < 0.3 * gw]
    cols = [x for x in range(x0 + gw // 10, x1 - gw // 10) if abs(x - (x0 + x1) / 2) > 0.08 * gw]
    bar_l = _median([_lum(px(x, y)) for y in bar for x in cols if px(x, y)[3] > 0 and not glass(px(x, y))])
    frame_l = _median([_lum(px(x, y)) for y in (bar or [(y0 + y1) // 2]) for x in range(max(0, x0 - 8), x0)
                       if px(x, y)[3] > 0 and not glass(px(x, y))])
    return bar, bar_l, frame_l, (x0, x1, y0, y1), path


bar, bar_l, frame_l, box, path = _bar('window:double-hung')
if len(bar) < 3:
    artifact(path, 'phase-31-double-hung-icon.png')
    fail(f"the double-hung icon has no bar across its glass at mid-height (glass box {box})")
if bar_l is None or frame_l is None or abs(bar_l - frame_l) > 40:
    artifact(path, 'phase-31-double-hung-icon.png')
    fail(f"the bar across the double-hung icon's glass has luminance {bar_l} but its frame {frame_l}: it is drawn as a "
         "mark, not as the sash (a part of the model drawn like the frame)")
bar, bar_l, frame_l, box, path = _bar('window:picture')
if bar:
    artifact(path, 'phase-31-picture-icon.png')
    fail(f"the picture window's icon has a bar across its glass (rows {bar[:5]}…): it has one pane")
print('ok: the double-hung icon shows its meeting rail like the frame; the picture icon has none')
print("PASS 04")
