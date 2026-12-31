#!/usr/bin/env python3
# Gutters that meet at outside corners (phase 40, item B3). A hip roof's gutters run round
# the corners on a mitre, reaching the outside corner; a gable's two straight runs keep
# closed ends; an L's inside corner is cut on the mitre; eaves whose gutters stand at
# different heights do not join. A stub fails: square-ended runs leave the diagonal square
# past each corner empty, or the runs overlap at the inside corner.
# The gutter's length is taken along the roof's edge (the eave polyline), not on the outer
# edge of the gutter: for Box B that is 2 x (11.2 + 9.2) = 40.8 m, not 41.664 m.
import json, math, os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p40lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p40-b3-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')
os.environ['SOURCE_DATE_EPOCH'] = '1793556000'   # 2026-11-01T18:00:00: exports are byte-stable

HIP = {"style": "hip", "pitch": 6, "overhang": 0.5, "gutters": True}
OUT = 0.108   # the gutter past the roof's edge: 0.12 wide, the board 0.012 inside the edge


def house(pts, height=2.7):
    return [cmd('wall', {"points": pts, "closed": True, "thickness": 0.2, "height": height}), cmd('roomdetect', {})]


def gutter_positions(cmds, what='gutter export'):
    """The POSITION triples of the one `roof-r0-gutter` node (or None when there is none)."""
    path = sh_export(cmds, os.path.join(TMP, what.replace(' ', '_') + '.glb'), 'glb')
    j, binc = glb(path)
    nodes = [nd for nd in j.get('nodes', []) if nd.get('name') == 'roof-r0-gutter' and 'mesh' in nd]
    if len(nodes) != 1:
        fail(f"{what}: one roof-r0-gutter node: {[nd.get('name') for nd in j.get('nodes', []) if 'gutter' in str(nd.get('name'))]}")
    prim = j['meshes'][nodes[0]['mesh']]['primitives'][0]
    return _acc(j, binc, prim['attributes']['POSITION'])


def has_vertex(pts, x, y, tol=0.01):
    return any(abs(p[0] - x) <= tol and abs(p[1] - y) <= tol for p in pts)


def all_finite(pts):
    return all(math.isfinite(c) for p in pts for c in p)


# 1. Box B hip: the gutter reaches the outside corner at all four corners, and nothing
#    stands past the outer edge. The length is along the roof's edge: arch.inspect's
#    eave edges are 11.2 and 9.2 m, 2 x (11.2 + 9.2) = 40.8 m.
HIP_BOX = SH_BOX + [cmd('roomdetect', {}), cmd('roofauto', HIP), cmd('arch.inspect', {"roofs": True})]
roofs = inspected(sh_go(HIP_BOX, "Box B hip, inspect")).get('roofs') or []
eave_len = sum(math.hypot(b[0] - a[0], b[1] - a[1]) for e in roofs[0]['edges'] if e['kind'] == 'eave'
               for a, b in [(e['a'], e['b'])])
if abs(eave_len - 40.8) > 1e-6:
    fail(f"the roof's edge is 2 x (11.2 + 9.2) = 40.8 m: {eave_len}")
pts = gutter_positions(SH_BOX + [cmd('roomdetect', {}), cmd('roofauto', HIP)], 'hip corners')
for corner in [(10.708, -0.708), (10.708, 8.708), (-0.708, 8.708), (-0.708, -0.708)]:
    if not has_vertex(pts, *corner):
        fail(f"the gutter reaches the outside corner {corner}")
if any(p[0] > 10.708 + 1e-3 or p[0] < -0.708 - 1e-3 or p[1] > 8.708 + 1e-3 or p[1] < -0.708 - 1e-3 for p in pts):
    fail("the gutter stands past its outer edge")
print("ok: hip gutters meet at all four outside corners, length along the roof's edge 40.8 m")

# 2. A gable roof: two straight gutters, each with two closed ends, no corner piece.
pts = gutter_positions(house([[0, 0], [10, 0], [10, 8], [0, 8]]) + [cmd('roofauto', {"style": "gable", "pitch": 6, "overhang": 0.5, "gutters": True})], 'gable')
if any(p[0] > 10.6 + 1e-3 or p[0] < -0.6 - 1e-3 for p in pts):
    fail("a gable gutter runs past its gable end")
if any(p[1] > -0.588 + 1e-3 and p[1] < 8.588 - 1e-3 for p in pts):
    fail("a gable gutter stands between its two eaves")
if has_vertex(pts, 10.708, -0.708) or has_vertex(pts, -0.708, 8.708):
    fail("a gable gutter has a corner piece")
print("ok: gable gutters are two straight runs with closed ends")

# 3. An L-shaped house: the outside corners meet, and at the inside corner the two
#    gutters are cut on the mitre and do not overlap (nothing beyond the mitre point).
pts = gutter_positions(house([[0, 0], [10, 0], [10, 4], [6, 4], [6, 8], [0, 8]]) + [cmd('roofauto', HIP)], 'L house')
for corner in [(10.708, -0.708), (10.708, 4.708), (-0.708, 8.708), (-0.708, -0.708), (6.708, 4.708)]:
    if not has_vertex(pts, *corner):
        fail(f"the L gutter reaches the corner {corner}")
if any(p[0] > 6.708 + 1e-3 and p[1] > 4.708 + 1e-3 for p in pts):
    fail("the L gutters overlap at the inside corner")
print("ok: L house gutters meet outside and are cut on the mitre inside")

# 4. Eaves whose gutters stand at different heights do not join: both ends are closed.
#    The east plane is pitched steeper, so its gutter hangs higher than its neighbours'.
pts = gutter_positions(SH_BOX + [cmd('roomdetect', {}), cmd('roofauto', HIP), cmd('roofplane.edit', {"id": "r0p1", "pitch": 9})], 'different pitches')
if has_vertex(pts, 10.708, -0.708) or has_vertex(pts, 10.708, 8.708):
    fail("eaves of different heights join at the corner")
if not has_vertex(pts, -0.708, -0.708) or not has_vertex(pts, -0.708, 8.708):
    fail("like pitches still meet at the west corners")
print("ok: different heights keep closed ends, like pitches meet")

# 5. A roof without gutters: no gutter node, and the same digest as `gutters: false`.
rr = sh_go(SH_BOX + [cmd('roomdetect', {}), cmd('roofauto', {"style": "hip", "pitch": 6, "overhang": 0.5}), SH_DIGEST], "hip without gutters")
plain = reply_with(rr, 'digest')['digest']
rr = sh_go(SH_BOX + [cmd('roomdetect', {}), cmd('roofauto', {"style": "hip", "pitch": 6, "overhang": 0.5, "gutters": False}), SH_DIGEST], "hip, gutters false")
if reply_with(rr, 'digest')['digest'] != plain:
    fail("a roof without gutters is the same with or without the flag")
path = sh_export(SH_BOX + [cmd('roomdetect', {}), cmd('roofauto', {"style": "hip", "pitch": 6, "overhang": 0.5})],
                 os.path.join(TMP, 'nogutter.glb'), 'glb')
j, _b = glb(path)
if any('gutter' in str(nd.get('name')) for nd in j.get('nodes', [])):
    fail("a roof without gutters exports no gutter")
print("ok: no gutters, no gutter node, same digest")

# 6. Turned 30 degrees: the corners follow the roof's edge. Mirrored with the mirror
#    command on the walls and the roof: both houses are measured, before and after.
def rotated(pts, deg):
    a = math.radians(deg)
    return [[round(x * math.cos(a) - y * math.sin(a), 6), round(x * math.sin(a) + y * math.cos(a), 6)] for x, y in pts]

def outer_corners(pts):
    # The roof's edge is 0.6 past each wall line and the gutter's outside face 0.108 past
    # that: the outside corner is the wall corner pushed out by 0.708 along both edges'
    # outward normals (n1 + n2).
    area = sum(pts[i][0] * pts[(i + 1) % len(pts)][1] - pts[(i + 1) % len(pts)][0] * pts[i][1] for i in range(len(pts)))
    s = 1.0 if area > 0 else -1.0   # CCW: outward is right of travel
    def normal(a, b):
        d = (b[0] - a[0], b[1] - a[1])
        l = math.hypot(*d)
        return (s * d[1] / l, -s * d[0] / l)
    out = []
    for i, p in enumerate(pts):
        n1, n2 = normal(pts[i - 1], p), normal(p, pts[(i + 1) % len(pts)])
        out.append((p[0] + 0.708 * (n1[0] + n2[0]), p[1] + 0.708 * (n1[1] + n2[1])))
    return out

def check_corners(pts, what):
    got = gutter_positions(house(pts) + [cmd('roofauto', HIP)], what)
    for corner in outer_corners(pts):
        if not has_vertex(got, *corner, tol=0.02):
            fail(f"{what}: the gutter reaches the outside corner {corner}")
    print(f"ok: gutters meet at the corners, {what}")

check_corners(rotated([[0, 0], [10, 0], [10, 8], [0, 8]], 30), "turned 30 degrees")
# The house as drawn, then the same house mirrored over x = 0 with the mirror command
# taking the walls and the roof together; the mirrored house stands at x -10..0.
BASE = SH_BOX + [cmd('roomdetect', {}), cmd('roofauto', HIP)]
rr = sh_go(BASE + [cmd('arch.inspect', {"walls": True, "roofs": True})], "handles before the mirror")
handles = [row['handle'] for row in objects_named(inspected(rr), 'walls', 'walls')]
handles += [row['handle'] for row in objects_named(inspected(rr), 'roofs', 'roofs')]
check_corners([[0, 0], [10, 0], [10, 8], [0, 8]], "as drawn")
got = gutter_positions(BASE + [cmd('mirror', {"handles": handles, "p1": [0, 0], "p2": [0, 1], "erase": True})], "mirrored")
for corner in outer_corners([[0, 0], [0, 8], [-10, 8], [-10, 0]]):
    if not has_vertex(got, *corner, tol=0.02):
        fail(f"mirrored: the gutter reaches the outside corner {corner}")
print("ok: gutters meet at the corners, mirrored with the mirror command on walls and roof")

# 7. A copy that joins two houses under one roof: copy the house beside itself, take
#    away the two walls that touch, and one hip roof covers the joined outline.
rc, rr, so, se = run([cmd('wall', {"points": [[0, 0], [5, 0], [5, 4], [0, 4]], "closed": True, "thickness": 0.2, "height": 2.7}),
                      cmd('arch.inspect', {"walls": True})], expect_ok=False)
handles = [row['handle'] for row in objects_named(inspected(rr), 'walls', 'walls')]
TWO = [cmd('wall', {"points": [[0, 0], [5, 0], [5, 4], [0, 4]], "closed": True, "thickness": 0.2, "height": 2.7}),
       cmd('copy', {"handles": handles, "delta": [5, 0]}),
       cmd('erase', {"handles": [handles[1], 'a0000007']}),  # the east wall of the first, the west wall of the copy
       cmd('roomdetect', {}), cmd('roofauto', HIP), cmd('arch.inspect', {"roofs": True})]
if len(inspected(sh_go(TWO, "two houses, one roof")).get('roofs') or []) != 1:
    fail("the copy joins the two houses under one roof")
pts = gutter_positions(TWO, 'two houses')
for corner in [(-0.708, -0.708), (10.708, -0.708), (10.708, 4.708), (-0.708, 4.708)]:
    if not has_vertex(pts, *corner):
        fail(f"the joined roof's gutter reaches {corner}")
print("ok: a copy joins two houses under one roof, gutters meet")

# 8. Hostile: a corner whose inside angle is 20 degrees (the vertex at [14, 0]), a 5 cm
#    eave at the end of a slot, and a 5 cm jog in an eave. The slot's four outside
#    corners still meet: only the corner that cannot be mitred is broken.
for what, pts in [("20 degree corner", [[0, 0], [14, 0], [0, 5.1]]),
                  ("5 cm eave in the slot", [[0, 0], [4, 0], [4, 3], [5.25, 3], [5.25, 0], [10, 0], [10, 8], [0, 8]]),
                  ("5 cm jog", [[0, 0], [5, 0], [5, -0.05], [10, -0.05], [10, 8], [0, 8]])]:
    got = gutter_positions(house(pts) + [cmd('roofauto', HIP)], what)
    if not got or not all_finite(got):
        fail(f"{what}: finite gutter positions")
    if what == "5 cm eave in the slot":
        for corner in [(10.708, -0.708), (10.708, 8.708), (-0.708, 8.708), (-0.708, -0.708)]:
            if not has_vertex(got, *corner):
                fail(f"the slot: the gutter reaches the outside corner {corner}")
    print(f"ok: hostile {what} builds finite gutters")
HAND = [cmd('roofplane', {"polygon": [[0, 0], [10, 0], [5, 4]], "baseEdge": [0, 0, 10, 0], "pitch": 6, "thickness": 0.2, "gutters": True}),
        cmd('roofplane', {"polygon": [[10, 0], [10, 8], [5, 4]], "baseEdge": [10, 0, 10, 8], "pitch": 6, "thickness": 0.2, "gutters": True}),
        cmd('roofplane', {"polygon": [[10, 8], [0, 8], [5, 4]], "baseEdge": [10, 8, 0, 8], "pitch": 6, "thickness": 0.2, "gutters": True}),
        cmd('roofplane', {"polygon": [[0, 8], [0, 0], [5, 4]], "baseEdge": [0, 8, 0, 0], "pitch": 6, "thickness": 0.2, "gutters": True})]
path = sh_export(HAND, os.path.join(TMP, 'hand.glb'), 'glb')
j, binc = glb(path)
gutters = [nd for nd in j.get('nodes', []) if 'gutter' in str(nd.get('name')) and 'mesh' in nd]
if len(gutters) != 4:
    fail(f"a hand-drawn roof has one gutter per plane: {[nd.get('name') for nd in j.get('nodes', []) if 'gutter' in str(nd.get('name'))]}")
for nd in gutters:
    prim = j['meshes'][nd['mesh']]['primitives'][0]
    if not all_finite(_acc(j, binc, prim['attributes']['POSITION'])):
        fail("a hand-drawn gutter is finite")
print("ok: a roof of planes by hand has finite gutters")
print("PASS 03")
