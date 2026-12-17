#!/usr/bin/env python3
# The word trap: a casement window labelled "Glass Box Double Bay Fixed" (fields casement / flat / 1 sash, mark W40101)
# builds, draws, schedules and exports exactly as its fields say, and exactly like the same casement with no label:
#  - inspect: the fields, the label kept, mark W40101; one glass pane, which a probe finds;
#  - plan: its symbol stays on the wall (no bay or box outline) and equals the unlabelled casement's;
#  - elevation: one swing triangle (not none as for a fixed window, not two as for a pair), equal to the unlabelled one's;
#  - 3D: nothing beyond the wall's exterior face (no projection, seat board or roof), nothing inside at the sill;
#  - schedule: its row's style is "casement" and its Type W40101;
#  - IFC: the IfcWindow's PartitioningType is SINGLE_PANEL;
#  - icon: library.icon {"object": "o0"} draws it like the built-in casement item of the same size (nearer to it than
#    to any other window item's icon).
# A stub fails: no type fields or label; any of bay/box projection, fixed (no swing), double (two sashes or panes) or
# glass words read from the label; no Type column; NOTDEFINED partitioning; no icon of a placed object.
# needs: p31-opening-types, p31-style-table, p31-marks, p31-cmd-type-params, p31-inspect-types, p31-elevation-from-type, p31-plan-symbols-from-type, p31-window-sashes, p31-projecting-3d, p31-projecting-plan, p31-schedule-type, p31-ifc-operation, p31-icons-from-geometry, p31-library-types
import os, base64
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

TRAP = "Glass Box Double Bay Fixed"
WIN = {"wall": "w0", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "style": "casement"}
INSP = cmd('arch.inspect', {"walls": True, "levels": True, "openings": True, "symbols": True, "views": True})
STYLES = list(TY_WINDOW_TABLE)
tmp = sh_tmp()


def _scene(label):
    w = dict(WIN, label=label) if label else dict(WIN)
    return ROOM + [cmd('window', w)]


rc, rr, so, se = run(_scene(TRAP) + [cmd('elevation', {"side": "south", "dimensions": False}), INSP,
                                     cmd('schedule', {"kind": "window", "columns": ["number", "count", "style", "type"]}),
                                     cmd('library.icon', {"object": "o0", "cache": False})]
                     + [cmd('library.icon', {"item": f"window:{s}", "cache": False}) for s in STYLES], expect_ok=False)
if rc != 0 and not rr:
    fail(f"the labelled casement: {se[-600:]}")
row = ty_rows(rr).get('o0')
if row is None:
    fail("the labelled casement o0 was not placed: " + ' | '.join(errors(se)))
if tuple(ty_fields(row, 'o0')) != ('casement', 'flat', 1, 1):
    fail(f"the casement labelled {TRAP!r}: fields casement/flat/1/01, got {ty_fields(row, 'o0')}")
if row.get('label') != TRAP or row.get('mark') != 'W40101' or row.get('style') != 'casement':
    fail(f"label {TRAP!r}, mark W40101, style casement: got {row.get('label')!r}, {row.get('mark')!r}, {row.get('style')!r}")
panes = row.get('panes')
if not isinstance(panes, list) or len(panes) != 1:
    fail(f"one casement sash has one glass pane: panes = {panes!r}")
pc = ty_vec(panes[0].get('centre'), 'pane centre')

# plan
sym = row.get('symbol')
if not isinstance(sym, list) or not sym:
    fail(f"o0 has a plan symbol: {sym!r}")
ys = [p[1] for poly in sym for p in poly]
if min(ys) < -0.2 - 0.12 or max(ys) > 0.12:
    fail(f"the plan symbol stays on the wall (y -0.2..0, no projection outline): y spans {min(ys):.3f}..{max(ys):.3f}")
# elevation
view = sh_view(inspected(rr), 'v0')
sw = sh_items(view, 'indicators', 'o0')
if len(sw) != 2:
    fail(f"a casement has one swing triangle in elevation (2 lines): {sw}")
# schedule
sched = sh_reply(rr, 'rows', -1, 'the window schedule')
cols = sched.get('columns')
if cols != ["number", "count", "style", "type"]:
    fail(f"the window schedule takes the Type column: columns {cols!r} ({' | '.join(errors(se))})")
srows = sched.get('rows') or []
if len(srows) != 1 or (srows[0].get('cells') or [None] * 4)[2:] != ['casement', 'W40101']:
    fail(f"the schedule row reads style casement, Type W40101: {srows}")
# icon
icons = [r for r in rr if isinstance(r, dict) and isinstance(r.get('png'), str)]
if len(icons) != len(STYLES) + 1:
    fail(f"library.icon draws the placed window ({{\"object\": \"o0\"}}) and every built-in window item "
         f"({len(STYLES)} styles, hopper included): {len(icons)} icons; {' | '.join(errors(se))}")


def _pixels(r, name):
    data = base64.b64decode(r['png'])
    p = os.path.join(tmp, name + '.png')
    open(p, 'wb').write(data)
    return png(p)


def _diff(a, b):
    (w, h, n, ra), (w2, h2, n2, rb) = a, b
    if (w, h, n) != (w2, h2, n2):
        return 1.0
    bad = 0
    for y in range(h):
        x1, x2 = ra[y], rb[y]
        for x in range(0, w * n, n):
            if any(abs(x1[x + k] - x2[x + k]) > 8 for k in range(n)):
                bad += 1
    return bad / float(w * h)


mine = _pixels(icons[0], 'o0')
items = {r.get('item'): r for r in icons[1:]}
if 'window:casement' not in items:
    fail(f"the built-in window:casement item draws an icon: {sorted(items)}")
dist = {k: _diff(mine, _pixels(r, k.replace(':', '-'))) for k, r in items.items()}
near_id = min(dist, key=dist.get)
if near_id != 'window:casement' or dist['window:casement'] > 0.01:
    fail(f"the labelled casement's icon is drawn like window:casement (pixel share differing: "
         f"{ {k: round(v, 4) for k, v in sorted(dist.items())} })")

# the same casement without a label draws the same plan and elevation
rb = ty_go(_scene(None) + [cmd('elevation', {"side": "south", "dimensions": False}), INSP], "the unlabelled casement")
plain = ty_rows(rb)['o0']
if plain.get('symbol') != sym:
    fail(f"the label changed the plan symbol: {sym} vs {plain.get('symbol')}")
if sh_items(sh_view(inspected(rb), 'v0'), 'indicators', 'o0') != sw:
    fail("the label changed the elevation's swing lines")
if plain.get('panes') != panes:
    fail(f"the label changed the panes: {panes} vs {plain.get('panes')}")

# 3D: the pane is glass; nothing stands beyond the exterior face (y = -0.2) or on the sill inside
x, sill, head = pc[0], 0.9, 2.1
pts = [pc, [x, -0.5, 1.5], [x, -0.75, 1.5], [x, -0.5, sill - 0.02], [x, -0.5, head + 0.08], [x, 0.3, sill - 0.02]]
hits = ty_probe(pts, _scene(TRAP), 'probing the labelled casement')
if ty_part(hits[0]) != 'glass':
    fail(f"a probe at the pane's centre {pc} finds glass: {hits[0]}")
if any(h is not None for h in hits[1:]):
    fail(f"nothing beyond the exterior face or on the sill inside (no bay, box, seat or roof): {list(zip(pts[1:], hits[1:]))}")

# IFC
out = os.path.join(tmp, 'trap.ifc')
export(_scene(TRAP), out)
hdr, inst = step_file(out)
wins = of_type(inst, 'IFCWINDOW')
if len(wins) != 1:
    fail(f"one IfcWindow: {len(wins)}")
args = wins[0][1]
part = str(args[11]).strip('.') if len(args) > 11 else None
if part != 'SINGLE_PANEL':
    fail(f"the casement's IfcWindow PartitioningType is SINGLE_PANEL, got {part!r}")
print(f"ok: the casement labelled {TRAP!r} is a casement everywhere (W40101, one pane, one triangle, flat, SINGLE_PANEL, "
      f"casement icon)")
print("PASS 02")
