#!/usr/bin/env python3
# D. Doors are built as their type says, in 3D and in plan:
#  - a four-leaf bifold has four leaves: inspect lists four leaf boxes, each box's centre probes as the door's leaf and
#    the midpoint between two neighbouring leaves probes as empty (the 6 mm gap), so one slab or two cannot pass;
#  - a panelled leaf's face has its panels: a grid 3 mm inside each face of the leaf finds both leaf (stiles and rails)
#    and empty (the recessed fields), while a slab door's same grid is all leaf (the control that the grid is right);
#  - a half-glazed leaf has exactly one pane, above the leaf's middle: its upper half probes glass, its lower half never;
#  - a dual-swing door draws two arcs in plan, one on each side of the wall.
# A stub fails: today `leaves`, `leaf` and `operation` are ignored (one or two slabs with no gap, no fields, no glass in
# a hinged door, one arc), and inspect has no operation/leaves/leaf/leafBoxes/panes.
# needs: p31-opening-types, p31-cmd-type-params, p31-inspect-types, p31-door-leaves-3d, p31-leaf-construction, p31-plan-symbols-from-type
import os, json, math
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

_INSPECT = cmd('arch.inspect', {"walls": True, "levels": True, "rooms": True, "openings": True, "symbols": True})
SETUP = TY_SETUP + [
    cmd('door', {"wall": "w0", "offset": 2.0, "width": 1.8, "style": "bifold", "leaves": 4}),                # o0
    cmd('door', {"wall": "w1", "offset": 1.2, "width": 0.9, "style": "hinged", "leaf": "panelled"}),        # o1
    cmd('door', {"wall": "w1", "offset": 3.0, "width": 0.9, "style": "hinged"}),                            # o2 slab
    cmd('door', {"wall": "w2", "offset": 2.1, "width": 0.9, "style": "hinged", "leaf": "half-glazed"}),     # o3
    cmd('door', {"wall": "w4", "offset": 3.0, "width": 0.9, "style": "hinged", "operation": "dual-swing"}), # o4
]


def _unit(v, what):
    n = math.sqrt(sum(c * c for c in v))
    if not (n > 1e-9):
        fail(f"{what} is not a direction: {v!r}")
    return [c / n for c in v]


def _frame(box, what):
    """centre, normal, along (horizontal, in the leaf's plane), up of a leafBox or pane."""
    c = ty_vec(box.get('centre'), what + ' centre')
    n = _unit(ty_vec(box.get('normal'), what + ' normal'), what + ' normal')
    a = _unit([-n[1], n[0], 0.0], what + ' along')
    return c, n, a, [0.0, 0.0, 1.0]


def _at(c, n, a, u, dn, da, dz):
    return [c[i] + n[i] * dn + a[i] * da + u[i] * dz for i in range(3)]


def _boxes(row, what):
    b = row.get('leafBoxes')
    if not isinstance(b, list) or not all(isinstance(x, dict) for x in b):
        fail(f"{what}: leafBoxes is not a list of boxes: {b!r}")
    for k, x in enumerate(b):
        for key in ('width', 'height', 'thickness'):
            if num(x.get(key), f"{what} leafBoxes[{k}].{key}") <= 0:
                fail(f"{what} leafBoxes[{k}].{key} is not positive: {x!r}")
    return b


rr = ty_go(SETUP + [_INSPECT], 'five doors (bifold x4, panelled, slab, half-glazed, dual-swing)')
ops = ty_rows(rr)
for oid in ('o0', 'o1', 'o2', 'o3', 'o4'):
    if oid not in ops:
        fail(f"no opening {oid} after placing five doors: {sorted(ops)}")
want = {'o0': ('bifold', 4, 'slab'), 'o1': ('swing', 1, 'panelled'), 'o2': ('swing', 1, 'slab'),
        'o3': ('swing', 1, 'half-glazed'), 'o4': ('dual-swing', 1, 'slab')}
for oid, (op, leaves, leaf) in want.items():
    row = ty_need(ops[oid], ['operation', 'leaves', 'leaf', 'mark', 'leafBoxes', 'panes'], oid)
    got = (row['operation'], row['leaves'], row['leaf'])
    if got != (op, leaves, leaf):
        fail(f"{oid}: type (operation, leaves, leaf) is {got}, expected {(op, leaves, leaf)}")
print('ok: the five doors carry their types')

# --- the four-leaf bifold ---
bif = _boxes(ops['o0'], 'o0 (four-leaf bifold)')
if len(bif) != 4:
    fail(f"o0 (four-leaf bifold) has {len(bif)} leaf boxes, expected 4: {json.dumps(bif)[:400]}")
c0, n0, a0, up = _frame(bif[0], 'o0 leafBoxes[0]')
bif = sorted(bif, key=lambda b: sum((ty_vec(b['centre'], 'centre')[i] - c0[i]) * a0[i] for i in range(3)))
widths = [num(b['width'], 'leaf width') for b in bif]
if sum(widths) > 1.8 + 1e-6 or min(widths) < 0.3:
    fail(f"o0's four leaves are {widths} wide: they must share the 1.8 m opening, each at least 0.3 m")
centres = [ty_vec(b['centre'], 'o0 leaf centre') for b in bif]
mids = [[(centres[k][i] + centres[k + 1][i]) / 2 for i in range(3)] for k in range(3)]

# --- panelled leaf grid and its slab control ---
def _face_grid(row, what):
    b = _boxes(row, what)
    if len(b) != 1:
        fail(f"{what} has {len(b)} leaf boxes, expected 1")
    c, n, a, u = _frame(b[0], what + ' leaf')
    w, h, t = num(b[0]['width'], 'w'), num(b[0]['height'], 'h'), num(b[0]['thickness'], 't')
    faces = []
    for s in (1.0, -1.0):
        faces.append([_at(c, n, a, u, s * (t / 2 - 0.003), w * (i / 8 - 0.5) * 0.8, h * (j / 14 - 0.5) * 0.9)
                      for i in range(9) for j in range(15)])
    return faces

pan_faces = _face_grid(ops['o1'], 'o1 (panelled)')
slab_faces = _face_grid(ops['o2'], 'o2 (slab)')

# --- half-glazed ---
hg = ops['o3']
hb = _boxes(hg, 'o3 (half-glazed)')
panes = hg.get('panes')
if not isinstance(panes, list) or len(panes) != 1 or not isinstance(panes[0], dict):
    fail(f"o3 (half-glazed): expected exactly one pane, got {json.dumps(panes)[:400]}")
if len(hb) != 1:
    fail(f"o3 (half-glazed) has {len(hb)} leaf boxes, expected 1")
lc, ln, la, up = _frame(hb[0], 'o3 leaf')
pc, pn, pa, up = _frame(panes[0], 'o3 pane')
lh, lw = num(hb[0]['height'], 'o3 leaf height'), num(hb[0]['width'], 'o3 leaf width')
if pc[2] <= lc[2] + 0.05:
    fail(f"o3 (half-glazed): its pane's centre z {pc[2]:.3f} is not in the leaf's upper half (leaf centre z {lc[2]:.3f})")
pw, ph = num(panes[0].get('width'), 'o3 pane width'), num(panes[0].get('height'), 'o3 pane height')
upper = [_at(pc, pn, pa, up, 0.0, pw * (i / 4 - 0.5) * 0.7, ph * (j / 4 - 0.5) * 0.7) for i in range(5) for j in range(5)]
z_lo, z_hi = lc[2] - lh / 2 + 0.1, lc[2] - 0.1
lower = [[pc[0] + pa[0] * lw * (i / 4 - 0.5) * 0.7, pc[1] + pa[1] * lw * (i / 4 - 0.5) * 0.7, z_lo + (z_hi - z_lo) * j / 4]
         for i in range(5) for j in range(5)]

# --- one probe run for all of it ---
pts = centres + mids + pan_faces[0] + pan_faces[1] + slab_faces[0] + slab_faces[1] + upper + lower
hits = ty_probe(pts, SETUP, 'probing the doors')
k = 0
def take(n):
    global k
    out = hits[k:k + n]; k += n
    return out

for j, h in enumerate(take(4)):
    if ty_part(h) != 'leaf' or (isinstance(h, dict) and h.get('id') not in (None, 'o0')):
        fail(f"o0 leaf {j + 1} of 4: its centre {centres[j]} probes {h!r}, expected o0's leaf")
for j, h in enumerate(take(3)):
    if ty_part(h) == 'leaf':
        fail(f"o0: the point between leaves {j + 1} and {j + 2} ({mids[j]}) probes leaf: the leaves are not separate")
print('ok: the bifold has four separate leaves')
for side, face in (('one face', take(135)), ('the other face', take(135))):
    nl = sum(1 for h in face if ty_part(h) == 'leaf')
    ne = sum(1 for h in face if h is None)
    if nl < 14 or ne < 14:
        fail(f"o1 (panelled), {side}: 3 mm inside the face {nl} of 135 points are leaf and {ne} empty; a panelled face "
             "has both (stiles and rails, recessed fields) — this face is flat")
for side, face in (('one face', take(135)), ('the other face', take(135))):
    nl = sum(1 for h in face if ty_part(h) == 'leaf')
    ne = sum(1 for h in face if h is None)
    if ne or nl < 120:
        fail(f"o2 (slab control), {side}: 3 mm inside the face {nl} of 135 points are leaf and {ne} empty; a slab is "
             "solid there (so the leafBox is not where the leaf is)")
print('ok: the panelled leaf has recessed fields on both faces; the slab is flat')
up_h, lo_h = take(25), take(25)
ng = sum(1 for h in up_h if ty_part(h) == 'glass')
if ng < 23:
    fail(f"o3 (half-glazed): only {ng} of 25 points of its pane probe glass")
bad = [p for p, h in zip(lower, lo_h) if ty_part(h) == 'glass']
if bad:
    fail(f"o3 (half-glazed): its lower half has glass at {bad[:3]}")
if sum(1 for h in lo_h if ty_part(h) == 'leaf') < 13:
    fail(f"o3 (half-glazed): its lower half is not leaf: {[ty_part(h) for h in lo_h]}")
print('ok: the half-glazed leaf has glass in its upper half only')

# --- the dual-swing door in plan ---
sym = ops['o4'].get('symbol')
if not isinstance(sym, list):
    fail(f"o4 has no plan symbol: {json.dumps(ops['o4'])[:300]}")
arcs = [pl for pl in sym if isinstance(pl, list) and len(pl) >= 8]
if len(arcs) != 2:
    fail(f"o4 (dual-swing) draws {len(arcs)} arcs in plan, expected 2 (one on each side of the wall)")
sides = sorted(sum(num(p[1], 'arc y') for p in a) / len(a) - 6.0 for a in arcs)
if not (sides[0] < -0.05 and sides[1] > 0.05):
    fail(f"o4 (dual-swing): both arcs lie on the same side of wall w4 (mean offsets from the wall line {sides})")
print('ok: the dual-swing door draws an arc on each side of the wall')
print("PASS 03")
