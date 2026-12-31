#!/usr/bin/env python3
# Shutters on windows and doors (phase 40, item B1). A window in the south wall of Box B gets a pair of
# shutters beside its frame, on the wall's outside face; their size, kind, material and hardware are
# its own, and the command refuses what does not fit. A stub fails: opening.edit knows no `shutters`,
# no probe ever hits a shutter, or a neighbour that does not fit is accepted silently.
# Decision taken here (the item allows either): a pair that would overlap a neighbour is REFUSED, the
# reply names the neighbour and the missing metres, and nothing is applied.
import json, os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p40lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p40-b1-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')
os.environ['SOURCE_DATE_EPOCH'] = '1793556000'   # 2026-11-01T18:00:00: exports are byte-stable

WIN = sh_window('w0', 5.0)                       # o0: 1.2 x 1.2, sill 0.9, no casing
BOX_WIN = SH_BOX + [WIN]
DEFAULT = {}                                     # louvred, half the width, no hardware

# 1. Default shutters: half the window's width (0.6), beside the frame (4.37..5.63), sill to top,
#    their backs 5 mm off the outer face (y = -0.105), fronts at -0.145.
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT), SH_INSPECT,
                      probe_cmd([[4.07, -0.125, 1.5], [6.0, -0.125, 1.5], [4.30, -0.125, 1.5], [4.45, -0.125, 1.5],
                                 [3.70, -0.125, 1.5], [4.07, -0.102, 1.5], [4.07, -0.15, 1.5], [4.07, -0.125, 0.85],
                                 [4.07, -0.125, 2.15]])], "default shutters on o0")
row = sh_shutter_row(rr)
if row.get('kind') != 'louvred' or row.get('width') is not None or row.get('hardware') is not False:
    fail(f"default shutters read louvred, no size of their own, no hardware: {row}")
sh_probe(rr, [([4.07, -0.125, 1.5], ('shutter', 'o0')), ([6.0, -0.125, 1.5], ('shutter', 'o0')),
              ([4.30, -0.125, 1.5], ('shutter', 'o0')), ([4.45, -0.125, 1.5], None),
              ([3.70, -0.125, 1.5], None), ([4.07, -0.102, 1.5], None), ([4.07, -0.15, 1.5], None),
              ([4.07, -0.125, 0.85], None), ([4.07, -0.125, 2.15], None)], "default shutters sit beside the frame, outside")
print("ok: default shutters, 0.6 wide, from the frame's edges, 5 mm off the face")

# 2. The glTF boxes say the same numbers, and the two leaves are meshes of their own.
glb_path = sh_export(BOX_WIN + [sh_shutters('o0', DEFAULT)], os.path.join(TMP, 'default.glb'), 'glb')
j, _b = glb(glb_path)
sh_box_of(sh_node_bounds(j, 'window-shutter-louvred-left-o0'), ((3.77, -0.145, 0.9), (4.37, -0.105, 2.1)))
sh_box_of(sh_node_bounds(j, 'window-shutter-louvred-right-o0'), ((5.63, -0.145, 0.9), (6.23, -0.105, 2.1)))
print("ok: glTF leaves at 3.77..4.37 and 5.63..6.23, y -0.145..-0.105, z 0.9..2.1")

# 3. A width of its own: 0.4, 3.97..4.37 and 5.63..6.03.
rr = sh_go(BOX_WIN + [sh_shutters('o0', {"width": 0.4}), probe_cmd([[4.1, -0.125, 1.5], [3.9, -0.125, 1.5],
                                                                   [5.9, -0.125, 1.5], [6.1, -0.125, 1.5]])], "a width of 0.4")
if sh_shutter_row(sh_go(BOX_WIN + [sh_shutters('o0', {"width": 0.4}), SH_INSPECT], "a width of 0.4, inspect")).get('width') != 0.4:
    fail("the width of its own is stored")
sh_probe(rr, [([4.1, -0.125, 1.5], 'shutter'), ([3.9, -0.125, 1.5], None),
              ([5.9, -0.125, 1.5], 'shutter'), ([6.1, -0.125, 1.5], None)], "shutters of 0.4")
print("ok: a width of its own, 3.97..4.37 and 5.63..6.03")

# 4. With outside casing they start at the casing's outer edge (frame 4.37 less casing 0.05).
rr = sh_go(SH_BOX + [sh_window('w0', 5.0, casingSides='right', casingWidth=0.05), sh_shutters('o0', DEFAULT),
                     probe_cmd([[4.0, -0.125, 1.5], [4.35, -0.125, 1.5]])], "outside casing")
sh_probe(rr, [([4.0, -0.125, 1.5], 'shutter'), ([4.35, -0.125, 1.5], None)], "shutters start at the casing")
print("ok: with outside casing the shutters start at its outer edge")

# 5. Each kind has meshes of its own; louvred ones have slats inside the shutter's box; hardware
#    shows hinges and a holdback.
for kind in ('louvred', 'panelled', 'boardAndBatten'):
    path = sh_export(BOX_WIN + [sh_shutters('o0', {"kind": kind, "material": "oak", "hardware": True})],
                     os.path.join(TMP, f'{kind}.glb'), 'glb', kind)
    jj, bb = glb(path)
    for side in ('left', 'right'):
        sh_box_of(sh_node_bounds(jj, f'window-shutter-{kind}-{side}-o0'),
                  ((3.77 if side == 'left' else 5.63, -0.145, 0.9), (4.37 if side == 'left' else 6.23, -0.105, 2.1)))
        for hardware_part in ('hinge', 'holdback'):
            (lo, hi) = sh_node_bounds(jj, f'window-shutter-{hardware_part}-{side}-o0')
            want_lo = (3.77 if side == 'left' else 5.63, -0.16, 0.9)
            want_hi = (4.37 if side == 'left' else 6.23, -0.09, 2.1)
            if any(lo[i] < want_lo[i] - 1e-3 or hi[i] > want_hi[i] + 1e-3 for i in range(3)):
                fail(f"the {hardware_part} of the {side} shutter stays on its shutter: {lo}..{hi} in {want_lo}..{want_hi}")
    if kind == 'boardAndBatten':
        # Battens stand 16 mm proud of the boards' front (y -0.161, the leaf ends at -0.145).
        for side in ('left', 'right'):
            lo, _hi = sh_node_bounds(jj, f'window-shutter-battens-{side}-o0')
            if lo[1] > -0.16:
                fail(f"the {side} battens stand proud of the boards: y min {lo[1]}")
    if kind == 'louvred':
        for side in ('left', 'right'):
            bounds = sh_node_bounds(jj, f'window-shutter-louvred-slats-{side}-o0')
            (lo, hi), want = bounds, ((3.77 if side == 'left' else 5.63, -0.145, 0.9), (4.37 if side == 'left' else 6.23, -0.105, 2.1))
            if any(lo[i] < want[0][i] - 1e-3 or hi[i] > want[1][i] + 1e-3 for i in range(3)):
                fail(f"the {side} slats stay inside the shutter's box: {bounds} in {want}")
            zs = sorted({round(p[2], 4) for p in sh_node_positions(jj, bb, f'window-shutter-louvred-slats-{side}-o0')})
            if len(zs) < 6:
                fail(f"the {side} slats are several bars, not one sheet: {zs}")
print("ok: louvred, panelled and board-and-batten, slats inside the box, hinges and holdbacks")

# 6. Two windows at 3 and 5: the frames leave 0.74 m between them, two shutters need 1.2. The second
#    pair is refused, naming o0 and the missing 0.46 m, and nothing is applied.
TWO = SH_BOX + [sh_window('w0', 3.0), sh_window('w0', 5.0)]
sh_go(TWO + [sh_shutters('o0', DEFAULT)], "first pair fits")
msg = sh_refused(TWO + [sh_shutters('o0', DEFAULT)], sh_shutters('o1', DEFAULT),
                 ['o0', '0.46'], "second pair does not fit between the frames")
print(f"ok: the neighbour and the missing 0.46 m are named ({msg})")

# 7. The schedule can show a shutters column; the front elevation draws them.
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT), sh_window('w0', 8.0, width=1.0),
                      cmd('schedule', {"kind": "window", "columns": ["number", "count", "width", "shutters"]}), SH_INSPECT],
           "a window schedule with shutters")
sched = next((s for s in inspected(rr).get('schedules') or [] if s.get('id') == 'sc0'), None)
if not sched or sched.get('columns') != ['number', 'count', 'width', 'shutters']:
    fail(f"the window schedule takes the shutters column: {sched}")
cells = {tuple(r.get('members') or []): r.get('cells') for r in sched.get('rows') or []}
if cells.get(('o0',)) != ['W01', '1', '1.200', 'louvred 0.600'] or cells.get(('o1',)) != ['W02', '1', '1.000', '']:
    fail(f"the shutters column reads the kind and the width: {cells}")
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT), cmd('elevation', {"side": "south", "dimensions": False}), SH_INSPECT],
           "the front elevation")
view = next((v for v in inspected(rr).get('views') or [] if v.get('id') == 'v0'), None)
if not view:
    fail(f"no elevation view v0: {[v.get('id') for v in inspected(rr).get('views') or []]}")
ends = []
for line in view.get('lines') or []:
    if line.get('id') == 'o0':
        ends.extend([line.get('a'), line.get('b')])
us = sorted({round(p[0], 3) for p in ends if isinstance(p, list) and len(p) == 2})
if not any(abs(u - 3.77) <= 0.01 for u in us) or not any(abs(u - 6.23) <= 0.01 for u in us):
    fail(f"the elevation draws the shutters' outer edges at 3.77 and 6.23: {us}")
print("ok: schedule column louvred 0.600, elevation draws the shutter edges")

# 8. IFC: one IfcShadingDevice per shutter (PredefinedType .SHUTTER.), with
#    Pset_ShadingDeviceCommon (IsExternal) and our own set for kind/material/hardware.
ifc_path = sh_export(BOX_WIN + [sh_shutters('o0', {"material": "oak", "hardware": True})], os.path.join(TMP, 'shutters.ifc'), 'ifc')
text = open(ifc_path).read()
if text.count('=IFCSHADINGDEVICE(') != 2 or text.count('.SHUTTER.') != 2:
    fail(f"one IfcShadingDevice .SHUTTER. per shutter: {text.count('=IFCSHADINGDEVICE(')}")
if '=IFCBUILDINGELEMENTPROXY(' in text:
    fail("shutters are no longer proxies")
for side in ('left', 'right'):
    if f"'window-shutter-louvred-{side}-o0'" not in text:
        fail(f"the IFC names the {side} shutter")
if text.count('Pset_ShadingDeviceCommon') < 2 or "IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.T.),$)" not in text:
    fail("the IFC shutters carry Pset_ShadingDeviceCommon with IsExternal")
if text.count('CADCraft_Shutter') < 2 or "IFCLABEL('oak')" not in text:
    fail("the IFC shutters carry their material")
if "IFCPROPERTYSINGLEVALUE('Hardware',$,IFCBOOLEAN(.T.),$)" not in text:
    fail("the IFC shutters carry their hardware in our own set")
print("ok: IFC has one IfcShadingDevice .SHUTTER. per shutter, material oak")

# 9. Widened to 1.6 the default shutters become 0.8; mirrored they stay outside; copy, paste, undo
#    and reopen keep them.
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT), cmd('opening.edit', {"id": "o0", "width": 1.6}),
                      probe_cmd([[3.5, -0.125, 1.5], [6.5, -0.125, 1.5], [4.3, -0.125, 1.5]])], "widened to 1.6")
sh_probe(rr, [([3.5, -0.125, 1.5], 'shutter'), ([6.5, -0.125, 1.5], 'shutter'), ([4.3, -0.125, 1.5], None)],
         "default shutters follow the width")
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT), SH_INSPECT, 'undo {}', SH_INSPECT, 'redo {}', SH_INSPECT],
           "undo and redo")
sh_no_shutters(rr, nth=1)
sh_shutter_row(rr, nth=2)
print("ok: widening, one undo step, redo")

# Mirror the south wall and its window over y = 4: the new wall runs [10,8]..[0,8], outside above y = 8.
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT), SH_INSPECT], "before the mirror")
handles = {row['id']: row['handle'] for row in objects_named(inspected(rr), 'walls', 'walls')}
o_handle = sh_openings(rr)['o0']['handle']
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT),
                      cmd('mirror', {"handles": [handles['w0'], o_handle], "p1": [0, 4], "p2": [1, 4], "erase": True}),
                      probe_cmd([[4.07, 8.125, 1.5], [4.07, 7.85, 1.5], [4.07, -0.125, 1.5]])], "mirrored over y = 4")
sh_probe(rr, [([4.07, 8.125, 1.5], 'shutter'), ([4.07, 7.85, 1.5], None), ([4.07, -0.125, 1.5], None)],
         "mirrored shutters stay outside")
print("ok: mirrored, the shutters stay on the outside")

# Copy the wall and its window 20 m east; the copy keeps its shutters.
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT), SH_INSPECT], "before the copy")
handles = {row['id']: row['handle'] for row in objects_named(inspected(rr), 'walls', 'walls')}
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT),
                      cmd('copy', {"handles": [handles['w0'], sh_openings(rr)['o0']['handle']], "delta": [20.0, 0.0]}),
                      SH_INSPECT, probe_cmd([[24.07, -0.125, 1.5]])], "copied 20 m east")
sh_probe(rr, [([24.07, -0.125, 1.5], 'shutter')], "the copy keeps its shutters")
print("ok: copy keeps the shutters")

# Paste the window into a new drawing: it comes with its wall and its shutters.
dxf = os.path.join(TMP, 'shuttered.dxf')
rc, rr, so, se = run(BOX_WIN + [sh_shutters('o0', DEFAULT)], save=dxf, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"saving the shuttered house: {' | '.join(errors(se)) or se[-400:]}")
rr = sh_go([SH_INSPECT], "reopen the shuttered house", file=dxf)
sh_shutter_row(rr)
print("ok: save and reopen keep the shutters")

# 10. A house without shutters saves as before: incremental digests agree with fresh ones.
rr = sh_go(BOX_WIN + [SH_DIGEST_INC, SH_DIGEST], "incremental against fresh")
if reply_with(rr, 'digest', 0)['digest'] != reply_with(rr, 'digest', 1)['digest']:
    fail("the incremental digest is the fresh one with no shutters")
rr = sh_go(BOX_WIN + [sh_shutters('o0', DEFAULT), SH_DIGEST_INC, SH_DIGEST], "incremental with shutters")
if reply_with(rr, 'digest', 0)['digest'] != reply_with(rr, 'digest', 1)['digest']:
    fail("the incremental digest is the fresh one with shutters")
print("ok: incremental and fresh digests agree, with and without shutters")

# 11. A door beside a window: the door's shutters and the window's do not both fit into the same gap.
DOOR_WIN = SH_BOX + [cmd('door', {"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1}), sh_window('w0', 5.0)]
# Door frame 2.52..3.48, window frame 4.37..5.63: 0.89 m between, door needs 0.45, window 0.6 -> 1.05.
sh_go(DOOR_WIN + [sh_shutters('o0', {"kind": "panelled"})], "door shutters fit")
sh_refused(DOOR_WIN + [sh_shutters('o0', {"kind": "panelled"})], sh_shutters('o1', DEFAULT),
           ['o0', '0.16'], "window shutters do not fit beside the door's")
print("ok: a door beside a window counts against the same gap")

# 12. Round a corner: windows on the south and the east wall, both shuttered, both outside.
CORNER = SH_BOX + [sh_window('w0', 8.5), sh_window('w1', 2.0)]
rr = sh_go(CORNER + [sh_shutters('o0', DEFAULT), sh_shutters('o1', DEFAULT),
                     probe_cmd([[7.57, -0.125, 1.5], [10.125, 1.07, 1.5], [10.125, 0.4, 1.5]])], "round the corner")
sh_probe(rr, [([7.57, -0.125, 1.5], 'shutter'), ([10.125, 1.07, 1.5], 'shutter'), ([10.125, 0.4, 1.5], None)],
         "both walls keep their shutters outside")
print("ok: round a corner, shutters on both walls, outside")

# 13. Status follows: shutters on a window in a demolished wall are stored (the After house has
#     neither), and on one in a new wall they build.
rr = sh_go(SH_BOX + [cmd('arch.status', {"ids": ["w0"], "status": "demolish"}), sh_window('w0', 5.0),
                     sh_shutters('o0', DEFAULT), SH_INSPECT, probe_cmd([[4.07, -0.125, 1.5]])], "demolished wall")
if sh_shutter_row(rr).get('kind') != 'louvred' or sh_openings(rr)['o0'].get('status') != 'demolish':
    fail(f"the window in a demolished wall keeps its shutters and its status: {sh_openings(rr)['o0']}")
sh_probe(rr, [([4.07, -0.125, 1.5], None)], "the After house has neither wall nor shutters")
rr = sh_go(SH_BOX + [cmd('arch.status', {"ids": ["w0"], "status": "new"}), sh_window('w0', 5.0),
                     sh_shutters('o0', DEFAULT), SH_INSPECT, probe_cmd([[4.07, -0.125, 1.5]])], "new wall")
if sh_openings(rr)['o0'].get('status') != 'new':
    fail(f"the window in a new wall reads new: {sh_openings(rr)['o0']}")
sh_probe(rr, [([4.07, -0.125, 1.5], 'shutter')], "a new wall's shutters build")
print("ok: demolished and new walls keep the shutters with their status")

# 14. Cladding by wall type: a 0.318 m brick veneer wall's outer face is 0.159 m off its line, so
#     the shutter's back is at 0.164 and its front at 0.204.
VENeer = [cmd('walltype', {"name": "Brick veneer", "layers": [
    {"material": "brick", "thickness": 0.090, "function": "finish"},
    {"material": "air", "thickness": 0.025, "function": "air"},
    {"material": "osb", "thickness": 0.012, "function": "sheathing"},
    {"material": "wood", "thickness": 0.140, "function": "structure"},
    {"material": "mineral wool", "thickness": 0.038, "function": "insulation"},
    {"material": "drywall", "thickness": 0.013, "function": "board"}]}),
    cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "type": "Brick veneer", "height": 2.7}),
    sh_window('w0', 5.0)]
rr = sh_go(VENeer + [sh_shutters('o0', DEFAULT), SH_INSPECT,
                     probe_cmd([[4.07, -0.184, 1.5], [4.07, -0.161, 1.5], [4.07, -0.21, 1.5]])], "brick veneer")
near(next(r['thickness'] for r in objects_named(inspected(rr), 'walls', 'walls') if r['id'] == 'w0'),
     0.318, 1e-6, "the wall is as thick as its type")
sh_probe(rr, [([4.07, -0.184, 1.5], 'shutter'), ([4.07, -0.161, 1.5], None), ([4.07, -0.21, 1.5], None)],
         "the shutter stands off the veneer's outer face")
print("ok: cladding by wall type, back at 0.164 m off the wall's line")

# 15. Hostile: refused with the reason, and nothing changes.
INSIDE = SH_BOX + [cmd('wall', {"points": [[5, 0], [5, 8]], "thickness": 0.12, "exterior": False}),
                   cmd('door', {"wall": "w4", "offset": 3.0, "width": 0.9, "height": 2.1})]
sh_refused(INSIDE, sh_shutters('o0', DEFAULT), ['inside'], "shutters on an inside door")
sh_refused(SH_BOX + [cmd('garagedoor', {"wall": "w0", "offset": 5.0, "width": 2.4, "height": 2.1})],
           sh_shutters('o0', DEFAULT), ['window', 'door'], "shutters on a garage door")
sh_refused(SH_BOX + [sh_window('w0', 5.0, projection='bay')], sh_shutters('o0', DEFAULT), ['bay'], "shutters on a bay window")
sh_refused(SH_BOX + [sh_window('w0', 1.0)], sh_shutters('o0', DEFAULT), ['wall'], "a window too near the wall's end")
sh_refused(BOX_WIN, sh_shutters('o0', {"width": 0}), ['width'], "a width of 0")
sh_refused(BOX_WIN, sh_shutters('o0', {"width": 5}), ['width'], "a width of 5 m")
sh_refused(BOX_WIN, sh_shutters('o0', {"width": "wide"}), ['width'], "a width that is not a number")
sh_refused(BOX_WIN, sh_shutters('o0', {"kind": "roller"}), ['roller'], "an unknown kind")
sh_refused(BOX_WIN, sh_shutters('o9', DEFAULT), ['o9'], "an unknown opening")
print("ok: hostile shutters are refused whole")

# 16. A window placed or moved into a shutter's span is refused naming the shutters and the
#     missing metres, even when its rough span also runs into the neighbour's (the generic
#     overlap must not speak first).
sh_refused(BOX_WIN + [sh_shutters('o0', DEFAULT)], sh_window('w0', 4.0),
           ['shutters of o0', '0.600'], "placing a window into the shutters")
sh_refused(BOX_WIN + [sh_shutters('o0', DEFAULT), sh_window('w0', 8.0)],
           cmd('arch.opening.move', {"id": "o1", "offset": 4.0}),
           ['shutters of o0', '0.600'], "moving a window into the shutters")
print("ok: placing and moving name the shutters, not the generic overlap")

# 17. A wall.split or a stretch that would leave a shutter without wall is refused whole.
sh_refused(BOX_WIN + [sh_shutters('o0', DEFAULT)], cmd('wall.split', {"id": "w0", "at": [3.9, 0]}),
           ['shutter', '0.280'], "wall.split inside the left shutter's span")
sh_refused(BOX_WIN + [sh_shutters('o0', DEFAULT)], cmd('arch.wall.stretch', {"id": "w0", "end": "end", "to": [6.0, 0]}),
           ['shutter', '0.380'], "stretching the end past the right shutter")
sh_refused(BOX_WIN + [sh_shutters('o0', DEFAULT)], cmd('wall.split', {"id": "w0", "height": 1.5}),
           ['shutters of o0'], "a pony split through the shutters' height")
print("ok: wall.split and arch.wall.stretch keep the shutters on wall")
print("PASS 01")
