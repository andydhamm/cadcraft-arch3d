#!/usr/bin/env python3
# D. Bay, box and bow windows stand out from the wall's exterior face:
#  - each reports projection, projectionDepth (0.6 by default) and sideAngle (bay 45, box 90);
#  - bay: three panes, the centre one parallel to the wall 0.6 m beyond its exterior face, the side ones at 45 degrees;
#    box: the side panes at 90 degrees; bow: five panes on one arc whose deepest pane is about 0.6 m out;
#  - every pane's centre probes glass; inside each projection a seat board at sill height probes seat, and over it a
#    roof probes roof;
#  - plan draws the outline 0.6 m out; the room's floor area is the same with and without them;
#  - projectionDepth 0.9 moves the bay's centre pane 0.9 m out; a depth that leaves the bay's centre panel under 0.3 m
#    is refused, naming projectionDepth.
# A stub fails: today a bay, box or bow is a flat window in the wall (one pane on the wall's glass plane, nothing beyond
# the exterior face, no seat or roof), projectionDepth is ignored and inspect has no projection or panes.
# needs: p31-opening-types, p31-cmd-type-params, p31-inspect-types, p31-window-sashes, p31-projecting-3d, p31-projecting-plan, p31-part-names
import os, json, math
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

_INSPECT = cmd('arch.inspect', {"walls": True, "levels": True, "rooms": True, "openings": True, "symbols": True})
WIN = {"width": 2.4, "height": 1.2, "sill": 0.9}
SILL, HEAD = 0.9, 2.1
SETUP = ROOM + [_INSPECT,
                cmd('window', dict(WIN, wall="w0", offset=2.0, style="bay")),    # o0, south, out = -y
                cmd('window', dict(WIN, wall="w2", offset=2.1, style="box")),    # o1, north, out = +y
                cmd('window', dict(WIN, wall="w1", offset=2.1, style="bow"))]    # o2, east, out = +x
WALL_OF = {'o0': ('w0', 2.0), 'o1': ('w2', 2.1), 'o2': ('w1', 2.1)}


def _wall(insp, wid):
    w = by_id(objects_named(insp, 'walls', 'walls'), wid, 'walls')
    s, e = [num(v, wid + ' start') for v in w['start']], [num(v, wid + ' end') for v in w['end']]
    L = math.hypot(e[0] - s[0], e[1] - s[1])
    d = [(e[0] - s[0]) / L, (e[1] - s[1]) / L]
    return {'s': s, 'd': d, 'e': [d[1], -d[0]], 't': num(w['thickness'], wid + ' thickness')}   # e: exterior side


def _local(wall, p):
    """(along the wall from its start, out beyond its exterior face) of a plan point."""
    q = [p[0] - wall['s'][0], p[1] - wall['s'][1]]
    return q[0] * wall['d'][0] + q[1] * wall['d'][1], q[0] * wall['e'][0] + q[1] * wall['e'][1] - wall['t'] / 2


def _world(wall, along, out, z):
    k = out + wall['t'] / 2
    return [wall['s'][0] + wall['d'][0] * along + wall['e'][0] * k, wall['s'][1] + wall['d'][1] * along + wall['e'][1] * k, z]


def _angle(wall, n):
    """Degrees between a pane's (horizontal) normal and the wall's normal, 0..90."""
    h = math.hypot(n[0], n[1])
    if not (h > 1e-9):
        fail(f"a pane's normal {n} is not horizontal")
    c = abs((n[0] * wall['e'][0] + n[1] * wall['e'][1]) / h)
    return math.degrees(math.acos(min(1.0, c)))


def _panes(row, n, what):
    p = row.get('panes')
    if not isinstance(p, list) or len(p) != n or not all(isinstance(x, dict) for x in p):
        fail(f"{what}: expected {n} panes, got {json.dumps(p)[:400]}")
    return [(ty_vec(x.get('centre'), what + ' pane centre'), ty_vec(x.get('normal'), what + ' pane normal')) for x in p]


def _circle_residual(pts):
    """Least-squares circle through plan points: (max |r_i - r|, r)."""
    # x^2 + y^2 + D x + E y + F = 0, solved by normal equations.
    A = [[p[0], p[1], 1.0] for p in pts]
    b = [-(p[0] ** 2 + p[1] ** 2) for p in pts]
    M = [[sum(A[k][i] * A[k][j] for k in range(len(A))) for j in range(3)] for i in range(3)]
    v = [sum(A[k][i] * b[k] for k in range(len(A))) for i in range(3)]
    det = lambda m: (m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                     + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]))
    d0 = det(M)
    if abs(d0) < 1e-12:
        return float('inf'), 0.0
    sol = []
    for c in range(3):
        Mc = [[v[i] if j == c else M[i][j] for j in range(3)] for i in range(3)]
        sol.append(det(Mc) / d0)
    cx, cy = -sol[0] / 2, -sol[1] / 2
    r = math.sqrt(max(0.0, cx * cx + cy * cy - sol[2]))
    return max(abs(math.hypot(p[0] - cx, p[1] - cy) - r) for p in pts), r


rr = ty_go(SETUP + [_INSPECT], 'a bay, a box and a bow window')
insp = inspected(rr)
ops = ty_rows(rr)
before, after = ty_rows(rr, 'rooms', 0), ty_rows(rr, 'rooms', -1)
want = {'o0': ('fixed', 'bay', 3, 45.0), 'o1': ('fixed', 'box', 3, 90.0), 'o2': ('fixed', 'bow', 5, None)}
for oid, (op, proj, sashes, angle) in want.items():
    if oid not in ops:
        fail(f"no opening {oid}: {sorted(ops)}")
    row = ty_need(ops[oid], ['operation', 'projection', 'sashes', 'projectionDepth', 'sideAngle', 'mark', 'panes'], oid)
    if (row['operation'], row['projection'], row['sashes']) != (op, proj, sashes):
        fail(f"{oid}: type (operation, projection, sashes) is {(row['operation'], row['projection'], row['sashes'])}, expected {(op, proj, sashes)}")
    near(row['projectionDepth'], 0.6, 1e-6, oid + ' projectionDepth')
    if angle is not None:
        near(row['sideAngle'], angle, 1e-6, oid + ' sideAngle')
walls = {oid: _wall(insp, WALL_OF[oid][0]) for oid in WALL_OF}

probe_pts, probe_what = [], []
# bay and box: a centre pane parallel to the wall 0.6 out, two side panes at the side angle, one each side
for oid, side_angle in (('o0', 45.0), ('o1', 90.0)):
    w, mid = walls[oid], WALL_OF[oid][1]
    panes = _panes(ops[oid], 3, oid)
    loc = sorted([(_local(w, c), _angle(w, n), c) for c, n in panes], key=lambda t: -t[0][1])
    (ca, co), cang, cc = loc[0]
    if abs(co - 0.6) > 0.05 or abs(ca - mid) > 0.05 or cang > 2.0:
        fail(f"{oid} ({want[oid][1]}): the centre pane is {co:.3f} m out at {ca:.3f} along, {cang:.1f} degrees to the wall; "
             f"expected 0.6 m out at {mid}, parallel")
    sides = loc[1:]
    for (sa, so), sang, sc in sides:
        if abs(sang - side_angle) > 2.0:
            fail(f"{oid} ({want[oid][1]}): a side pane is at {sang:.1f} degrees to the wall, expected {side_angle}")
        if not (0.05 < so < 0.55):
            fail(f"{oid} ({want[oid][1]}): a side pane's centre is {so:.3f} m out, expected between the wall and the front")
    if not (min(s[0][0] for s in sides) < mid - 0.3 and max(s[0][0] for s in sides) > mid + 0.3):
        fail(f"{oid} ({want[oid][1]}): the side panes are not one each side of the centre")
    for c, n in panes:
        probe_pts.append(c); probe_what.append((oid + ' pane centre', 'glass'))
# bow: five panes on one arc, the deepest about 0.6 out
w = walls['o2']
bow = _panes(ops['o2'], 5, 'o2 (bow)')
res, r = _circle_residual([c for c, n in bow])
if res > 0.02:
    fail(f"o2 (bow): the five pane centres are not on one arc (off a fitted circle by up to {res:.3f} m)")
outs = [_local(w, c)[1] for c, n in bow]
if abs(max(outs) - 0.6) > 0.06 or min(outs) < 0.02:
    fail(f"o2 (bow): its panes are {[round(o, 3) for o in outs]} m out; expected the deepest about 0.6 and all beyond the wall")
for c, n in bow:
    probe_pts.append(c); probe_what.append(('o2 pane centre', 'glass'))
# seat and roof, halfway out
roof_cols = {}
for oid in ('o0', 'o1', 'o2'):
    w, mid = walls[oid], WALL_OF[oid][1]
    probe_pts.append(_world(w, mid, 0.3, SILL - 0.01)); probe_what.append((oid + ' seat board', 'seat'))
    col = [_world(w, mid, 0.3, HEAD + 0.01 * i) for i in range(1, 51)]
    roof_cols[oid] = (len(probe_pts), len(col))
    probe_pts += col; probe_what += [(oid + ' roof', None)] * len(col)
# plan outline 0.6 out
for oid in ('o0', 'o1', 'o2'):
    sym = ops[oid].get('symbol')
    pts = [p for pl in (sym or []) if isinstance(pl, list) for p in pl if isinstance(p, list) and len(p) == 2]
    if not pts:
        fail(f"{oid} has no plan symbol")
    far = max(_local(walls[oid], [num(p[0], 'x'), num(p[1], 'y')])[1] for p in pts)
    if not (0.55 <= far <= 0.65):
        fail(f"{oid} ({want[oid][1]}): its plan symbol reaches {far:.3f} m beyond the exterior face; the outline is 0.6 m out")
# the room's area does not change
for key in ('interiorArea', 'standardArea'):
    near(after['r0'].get(key), num(before['r0'].get(key), 'r0 ' + key + ' before'), 1e-6, 'r0 ' + key + ' with the projecting windows')
print('ok: bay, box and bow stand out by their depth at their angles; plan outline; room area unchanged')

hits = ty_probe(probe_pts, SETUP, 'probing the projecting windows')
for p, h, (what, part) in zip(probe_pts, hits, probe_what):
    if part is not None and ty_part(h) != part:
        fail(f"{what} at {[round(v, 3) for v in p]} probes {h!r}, expected {part}")
for oid, (k, n) in roof_cols.items():
    if not any(ty_part(h) == 'roof' for h in hits[k:k + n]):
        fail(f"{oid} ({want[oid][1]}): no roof over the projection (probed halfway out from {HEAD} to {HEAD + 0.5} m): "
             f"{sorted(set(str(ty_part(h)) for h in hits[k:k + n]))}")
print('ok: every pane is glass; each projection has a seat board and a roof')
rr = ty_go(SETUP + [cmd('opening.edit', {"id": "o0", "projectionDepth": 0.9}), _INSPECT], 'projectionDepth 0.9 on the bay')
o0 = ty_rows(rr)['o0']
near(o0.get('projectionDepth'), 0.9, 1e-6, 'o0 projectionDepth after opening.edit')
c = max((_local(walls['o0'], c)[1] for c, n in _panes(o0, 3, 'o0 at depth 0.9')))
if abs(c - 0.9) > 0.05:
    fail(f"o0 at projectionDepth 0.9: its centre pane is {c:.3f} m out, expected 0.9")
err = ty_refused(ROOM, cmd('window', dict(WIN, wall="w0", offset=2.0, style="bay", projectionDepth=1.2)),
                 'a 2.4 m bay 1.2 m deep at 45 degrees (no room left for its centre panel)')
if 'projectionDepth' not in err:
    fail('the refusal of a bay with no centre panel must name projectionDepth: ' + err)
print('ok: projectionDepth moves the bay; an impossible depth is refused')
print("PASS 05")
