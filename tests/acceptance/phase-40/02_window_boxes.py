#!/usr/bin/env python3
# Window boxes with brackets and plants (phase 40, item B2). A window in the south wall of
# Box B gets a box under its sill with brackets and plants from the library. A stub fails:
# opening.edit knows no `windowBox`, no probe ever hits a box, or a plant that is not in the
# library is accepted silently.
import json, os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p40lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p40-b2-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')
os.environ['SOURCE_DATE_EPOCH'] = '1793556000'   # 2026-11-01T18:00:00: exports are byte-stable

WIN = sh_window('w0', 5.0)                       # o0: 1.2 x 1.2, sill 0.9, no casing
BOX_WIN = SH_BOX + [WIN]
DEFAULT = {}                                     # frame width, 0.2 deep, 0.2 high, no plants
PLANTS = {"plants": {"item": "plant-small", "count": 5}}

def sh_window_box(oid, box=None):
    """opening.edit setting `box` (a dict, or None to take the box away) on `oid`."""
    return cmd('opening.edit', {"id": oid, "windowBox": box})


def sh_box_row(rows, oid='o0', nth=-1):
    row = sh_openings(rows, nth).get(oid)
    if row is None or 'windowBox' not in row:
        fail(f"{oid} reports no windowBox: {row}")
    return row['windowBox']


def sh_no_box(rows, oid='o0', nth=-1):
    row = sh_openings(rows, nth).get(oid)
    if row is None or row.get('windowBox') is not None:
        fail(f"{oid} has a window box {row.get('windowBox') if row else None} and should not")
    return row


# 1. Default box: as wide as the frame (4.37..5.63), 0.2 deep (y -0.1..-0.3), 0.2 high,
#    its top at the sill's underside 0.88, so it stands from 0.68 to 0.88.
rr = sh_go(BOX_WIN + [sh_window_box('o0', DEFAULT), SH_INSPECT,
                      probe_cmd([[5.0, -0.2, 0.78], [5.0, -0.35, 0.78], [5.0, -0.2, 0.5],
                                 [5.0, -0.2, 0.92], [4.3, -0.2, 0.78], [5.7, -0.2, 0.78]])], "default window box")
row = sh_box_row(rr)
if row.get('width') is not None or row.get('depth') is not None or row.get('height') is not None:
    fail(f"the default box reads no size of its own: {row}")
sh_probe(rr, [([5.0, -0.2, 0.78], 'window-box'), ([5.0, -0.35, 0.78], None),
              ([5.0, -0.2, 0.5], None), ([5.0, -0.2, 0.92], None), ([4.3, -0.2, 0.78], None),
              ([5.7, -0.2, 0.78], None)], "default box: frame wide, 0.2 deep, 0.68..0.88")
print("ok: default box 4.37..5.63, y -0.1..-0.3, z 0.68..0.88")

# 2. The glTF boxes say the same numbers, and the brackets are meshes of their own.
glb_path = sh_export(BOX_WIN + [sh_window_box('o0', DEFAULT)], os.path.join(TMP, 'box.glb'), 'glb')
j, _b = glb(glb_path)
sh_box_of(sh_node_bounds(j, 'window-box-o0'), ((4.37, -0.3, 0.68), (5.63, -0.1, 0.88)))
(lo, hi) = sh_node_bounds(j, 'window-box-bracket-o0')
if not (lo[0] > 4.37 and hi[0] < 5.63 and lo[2] < 0.68 and hi[2] <= 0.88 + 1e-6 and lo[1] < -0.2 and hi[1] >= -0.11):
    fail(f"two brackets under the box, inside its span, reaching down from it: {lo}..{hi}")
print("ok: glTF box and brackets")

# 3. Sizes of its own, and three brackets over 1.5 m.
rr = sh_go(BOX_WIN + [sh_window_box('o0', {"width": 1.6, "depth": 0.25, "height": 0.15}),
                      probe_cmd([[4.2, -0.22, 0.75], [5.8, -0.22, 0.75], [5.0, -0.36, 0.75]])], "a box of its own")
sh_probe(rr, [([4.2, -0.22, 0.75], 'window-box'), ([5.8, -0.22, 0.75], 'window-box'), ([5.0, -0.36, 0.75], None)],
         "box 1.6 wide, 0.25 deep, 0.15 high (0.73..0.88)")
glb_path = sh_export(BOX_WIN + [sh_window_box('o0', {"width": 1.6})], os.path.join(TMP, 'box16.glb'), 'glb')
j, _b = glb(glb_path)
sh_box_of(sh_node_bounds(j, 'window-box-o0'), ((4.2, -0.3, 0.68), (5.8, -0.1, 0.88)))
(lo, hi) = sh_node_bounds(j, 'window-box-bracket-o0')
if not (lo[0] > 4.2 + 0.1 and hi[0] < 5.8 - 0.1):
    fail(f"three brackets over 1.5 m, spread from the ends: {lo}..{hi}")
print("ok: a size of its own, three brackets over 1.5 m")

# 4. Five plants of a kind from the library: they stand in the box, feet at the soil 3 cm
#    under the rim, none through the glass, and no ground plant is added.
rr = sh_go((BOX_WIN + [sh_window_box('o0', PLANTS), SH_INSPECT,
                                 probe_cmd([[5.0, -0.2, 0.87], [5.0, -0.2, 1.05], [5.0, -0.2, 0.6]])]), "plants in the box")
row = sh_box_row(rr)
if row.get('plants') != {"item": "plant-small", "symbol": row['plants']['symbol'], "count": 5}:
    fail(f"the box keeps the library item and its count: {row}")
if not row['plants']['symbol']:
    fail(f"the box keeps the plant's symbol key: {row}")
# arch.inspect with plants: the ground-plant list is empty; the box plants are not furnishings.
rr2 = sh_go((BOX_WIN + [sh_window_box('o0', PLANTS), cmd('arch.inspect', {"plants": True, "furnishings": True})]),
            "no ground plants, no furnishings")
insp = inspected(rr2)
if insp.get('plants') or insp.get('furnishings'):
    fail(f"box plants are neither ground plants nor furnishings: plants={insp.get('plants')} furnishings={insp.get('furnishings')}")
# The plants share one symbol (one furnishing node, not five models) and reach from
# the soil (0.85) up, but stay outside the wall face (y < -0.1).
glb_path = sh_export((BOX_WIN + [sh_window_box('o0', PLANTS)]), os.path.join(TMP, 'plants.glb'), 'glb')
j, binc = glb(glb_path)
plant_nodes = [nd for nd in j.get('nodes', []) if nd.get('name', '').startswith(('sym:', 'furnishing-')) and 'mesh' in nd]
if len(plant_nodes) != 1:
    fail(f"the five plants share one symbol node: {[nd.get('name') for nd in j.get('nodes', [])]}")
zs, ys = [], []
for nd in plant_nodes:
    prim = j['meshes'][nd['mesh']]['primitives'][0]
    acc = j['accessors'][prim['attributes']['POSITION']]
    zs.extend([acc['min'][2], acc['max'][2]]); ys.extend([acc['min'][1], acc['max'][1]])
if min(zs) > 0.85 + 1e-3 or max(zs) < 0.85:
    fail(f"plant feet at the soil, 3 cm under the rim: z {min(zs)}..{max(zs)}")
if max(ys) > -0.1 + 1e-3:
    fail(f"no plant reaches through the glass: y up to {max(ys)}")
print("ok: five library plants, feet at 0.85, outside the wall face, no ground plants")

# 5. With shutters on the same window the box ends where the shutters begin.
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT), sh_window_box('o0', DEFAULT),
                      probe_cmd([[4.36, -0.2, 0.78], [5.64, -0.2, 0.78], [4.38, -0.2, 0.78], [4.36, -0.125, 1.5]])], "box with shutters")
sh_probe(rr, [([4.36, -0.2, 0.78], None), ([5.64, -0.2, 0.78], None), ([4.38, -0.2, 0.78], 'window-box'),
              ([4.36, -0.125, 1.5], 'shutter')],
         "the box ends at the frame edges, the shutters begin there")
sh_refused(BOX_WIN + [sh_shutters('o0', DEFAULT)], sh_window_box('o0', {"width": 1.6}),
           ['shutters'], "a box wider than the frame with shutters")
print("ok: with shutters the box ends where they begin")

# 6. The box is listed in a schedule column and shows in the elevation.
rr = sh_go(BOX_WIN + [sh_window_box('o0', PLANTS),
                      cmd('schedule', {"kind": "window", "columns": ["number", "count", "width", "windowBox"]}), SH_INSPECT],
           "a window schedule with windowBox")
sched = next((s for s in inspected(rr).get('schedules') or [] if s.get('id') == 'sc0'), None)
if not sched or sched.get('columns') != ['number', 'count', 'width', 'windowBox']:
    fail(f"the window schedule takes the windowBox column: {sched}")
cells = {tuple(r.get('members') or []): r.get('cells') for r in sched.get('rows') or []}
if cells.get(('o0',)) != ['W01', '1', '1.200', '5 × plant-small']:
    fail(f"the windowBox column reads the plants: {cells}")
rr = sh_go(BOX_WIN + [sh_window_box('o0', DEFAULT), cmd('elevation', {"side": "south", "dimensions": False}), SH_INSPECT],
           "the front elevation")
view = next((v for v in inspected(rr).get('views') or [] if v.get('id') == 'v0'), None)
if not view:
    fail(f"no elevation view v0: {[v.get('id') for v in inspected(rr).get('views') or []]}")
ends = []
for line in view.get('lines') or []:
    if line.get('id') == 'o0':
        ends.extend([line.get('a'), line.get('b')])
us = sorted({round(p[0], 3) for p in ends if isinstance(p, list) and len(p) == 2})
zs_e = sorted({round(p[1], 3) for p in ends if isinstance(p, list) and len(p) == 2})
if not any(abs(u - 4.37) <= 0.01 for u in us) or not any(abs(u - 5.63) <= 0.01 for u in us):
    fail(f"the elevation draws the box's ends at 4.37 and 5.63: {us}")
if not any(abs(z - 0.68) <= 0.01 for z in zs_e) or not any(abs(z - 0.88) <= 0.01 for z in zs_e):
    fail(f"the elevation draws the box from 0.68 to 0.88: {zs_e}")
print("ok: schedule column, elevation draws the box")

# 7. IFC: one element for the box, with its plants; no box, no element.
ifc_path = sh_export((BOX_WIN + [sh_window_box('o0', PLANTS)]), os.path.join(TMP, 'box.ifc'), 'ifc')
text = open(ifc_path).read()
if text.count('=IFCBUILDINGELEMENTPROXY(') != 1 or "'window-box-o0'" not in text:
    fail(f"one IFC element for the box: proxies={text.count('=IFCBUILDINGELEMENTPROXY(')}")
if "CADCraft_WindowBox" not in text or "IFCLABEL('plant-small')" not in text:
    fail("the IFC box carries its plants")
plain = sh_export(BOX_WIN, os.path.join(TMP, 'plain.ifc'), 'ifc')
if '=IFCBUILDINGELEMENTPROXY(' in open(plain).read():
    fail("a house without boxes has no proxies")
print("ok: IFC has one element for the box")

# 8. A box over a door, or on a window of the storey below, is refused; a dormer/bay
#    window takes no box (stated, not silent).
sh_refused(SH_BOX + [cmd('door', {"wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1})],
           sh_window_box('o0', DEFAULT), ['window'], "a box on a door")
sh_refused(SH_BOX + [sh_window('w0', 5.0, sill=0.1)], sh_window_box('o0', DEFAULT),
           ['floor', '0.100'], "a box on a window whose sill is 0.1 above the ground")
sh_refused(SH_BOX + [sh_window('w0', 1.0)], sh_window_box('o0', {"width": 2.4}), ['wall'], "a box wider than the room before it")
sh_refused(BOX_WIN, sh_window_box('o0', {"plants": {"item": "local:Plants/nope", "count": 5}}),
           ['nope'], "an unknown plant")
sh_refused(BOX_WIN, sh_window_box('o0', {"plants": {"item": "plant:Boxwood", "count": 5}}),
           ['not a 3D model'], "a ground-plant species is not a box plant")
sh_refused(SH_BOX + [sh_window('w0', 5.0, projection='bay')], sh_window_box('o0', DEFAULT),
           ['bay'], "a box on a bay window")
print("ok: hostile boxes are refused whole")

# 9. Copy, move, undo and reopen keep the box and its plants.
rr = sh_go((BOX_WIN + [sh_window_box('o0', PLANTS), SH_INSPECT, 'undo {}', SH_INSPECT, 'redo {}', SH_INSPECT]),
           "undo and redo")
sh_no_box(rr, nth=1)
sh_box_row(rr, nth=2)
print("ok: one undo step, redo")
dxf = os.path.join(TMP, 'boxed.dxf')
rc, rr, so, se = run((BOX_WIN + [sh_window_box('o0', PLANTS)]), save=dxf, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"saving the boxed house: {' | '.join(errors(se)) or se[-400:]}")
rr = sh_go([SH_INSPECT], "reopen the boxed house", file=dxf)
if sh_box_row(rr).get('plants', {}).get('count') != 5:
    fail(f"reopen keeps the box and its plants: {sh_box_row(rr)}")
print("ok: save and reopen keep the box")

# 11. On the storey of its window: the box stands at the level's floor plus the sill.
UPPER = [cmd('level', {"name": "Upper", "above": 0}),
         cmd('wall', {"points": [[0, 0], [10, 0]], "thickness": 0.2, "height": 2.7, "level": "Upper"}),
         cmd('window', {"wall": "w0", "offset": 5.0, "width": 1.2, "height": 1.2, "sill": 0.9,
                        "casingSides": "none", "level": "Upper"}),
         sh_window_box('o0', DEFAULT),
         probe_cmd([[5.0, -0.2, 3.48], [5.0, -0.2, 0.78]])]
rr = sh_go(UPPER, "a box on the upper storey")
sh_probe(rr, [([5.0, -0.2, 3.48], 'window-box'), ([5.0, -0.2, 0.78], None)], "the box follows its window's level")
print("ok: upper storey, box at 2.7 + 0.68..0.88")

# 10. A house without boxes keeps its bytes and digest; incremental digests agree.
rr = sh_go(BOX_WIN + [SH_DIGEST_INC, SH_DIGEST], "incremental against fresh, no boxes")
if reply_with(rr, 'digest', 0)['digest'] != reply_with(rr, 'digest', 1)['digest']:
    fail("the incremental digest is the fresh one with no boxes")
rr = sh_go((BOX_WIN + [sh_window_box('o0', PLANTS), SH_DIGEST_INC, SH_DIGEST]), "incremental with a box")
if reply_with(rr, 'digest', 0)['digest'] != reply_with(rr, 'digest', 1)['digest']:
    fail("the incremental digest is the fresh one with a box")
print("ok: incremental and fresh digests agree, with and without boxes")
print("PASS 02")
