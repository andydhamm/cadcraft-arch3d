#!/usr/bin/env python3
# Corner windows without a post (phase 40, item B6). Two windows at the corner of two walls meet
# glass to glass, or with a thin post, and the roof or floor above keeps its support. A stub fails:
# opening.corner does not move the windows to the corner, a probe at the corner finds wall, or the
# frame puts a stud in the corner band.
import json, os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p40lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p40-b6-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')
os.environ['SOURCE_DATE_EPOCH'] = '1793556000'   # 2026-11-01T18:00:00: exports are byte-stable

def corner(ids=("o0", "o1"), post=None):
    p = {"ids": list(ids)}
    if post is not None:
        p["post"] = post
    return cmd('opening.corner', p)

CORNER_PAIR = SH_BOX + [sh_window('w0', 9.0), sh_window('w1', 2.0)]
CORNERED = CORNER_PAIR + [corner()]

# 1. Today a window at 9.3 is refused: its rough span runs past the end of the wall. Joining
#    moves both windows to the corner, each keeping its width.
sh_refused(SH_BOX, sh_window('w0', 9.3), ['rough span extends past the end of the wall'],
           "a window at 9.3 does not fit")
rr = sh_go(CORNERED + [SH_INSPECT], "joining two windows at the corner")
rows = sh_openings(rr)
near(rows['o0']['offset'], 9.4, 1e-9, "o0 reaches the corner of w0")
near(rows['o1']['offset'], 0.6, 1e-9, "o1 reaches the corner of w1")
if rows['o0'].get('corner') != {"other": "o1", "end": "end", "post": 0.0} or rows['o1'].get('corner') != {"other": "o0", "end": "start", "post": 0.0}:
    fail(f"the corner links answer each other: {rows['o0'].get('corner')} / {rows['o1'].get('corner')}")
print("ok: joined at the corner, offsets 9.4 and 0.6, links answer each other")

# 2. The glass meets at the corner: the panes stand on y = -0.05 and x = 10.05, crossing at
#    (10.05, -0.05), so probes on those planes near the crossing find glass at 1.1, 1.5 and
#    1.9; at 0.5 and 2.5 the same crossing point finds wall. (The old probe at (10.03, -0.03)
#    hit a diagonal pane built only for it; no such pane is built now.)
rr = sh_go(CORNERED + [probe_cmd([[9.95, -0.05, 1.1], [9.95, -0.05, 1.5], [9.95, -0.05, 1.9],
                                  [10.05, -0.05, 0.5], [10.05, -0.05, 2.5],
                                  [9.8, -0.05, 1.5], [10.05, 0.3, 1.5]])], "the corner glass")
sh_probe(rr, [([9.95, -0.05, 1.1], ('glass', 'o0')), ([9.95, -0.05, 1.5], ('glass', 'o0')),
              ([9.95, -0.05, 1.9], ('glass', 'o0')), ([10.05, -0.05, 0.5], 'wall'),
              ([10.05, -0.05, 2.5], 'wall'), ([9.8, -0.05, 1.5], ('glass', 'o0')),
              ([10.05, 0.3, 1.5], ('glass', 'o1'))], "glass meets glass at the corner")
print("ok: probes on the glass planes find glass at 1.1, 1.5, 1.9 and wall at 0.5, 2.5")

# 3. With a post of 0.05 the probe at the corner finds the post, and glass on both sides.
rr = sh_go(CORNER_PAIR + [corner(post=0.05), probe_cmd([[10.03, -0.03, 1.5], [9.99, -0.05, 1.5], [10.05, 0.01, 1.5]])],
           "a post of 0.05")
sh_probe(rr, [([10.03, -0.03, 1.5], 'post'), ([9.99, -0.05, 1.5], ('glass', 'o0')),
              ([10.05, 0.01, 1.5], ('glass', 'o1'))], "post and glass")
print("ok: post 0.05 at the corner, glass on both sides")

# 4. The room keeps its interior area of 9.8 x 7.8 = 76.44 m2.
rr = sh_go(CORNERED + ['roomdetect {}', cmd('arch.inspect', {"rooms": True})], "the room")
rooms = objects_named(inspected(rr), 'rooms', 'rooms')
if len(rooms) != 1:
    fail(f"one room: {rooms}")
near(rooms[0].get('interiorArea'), 76.44, 1e-6, "the room keeps 76.44 m2")
print("ok: the room keeps its area of 76.44 m2")

# 5. With framing on: the reply says the corner has no post and nothing was calculated, and
#    neither window is complained about for want of a trimmer.
rr = sh_go(CORNERED + [cmd('framing', {"show": "house"})], "framing the corner")
framing = reply_with(rr, 'enabled')
notes = [n for n in framing.get('notes') or [] if n.get('id') in ('o0', 'o1')]
if len(notes) != 2 or any('no post' not in str(n.get('note')) or 'nothing here is calculated' not in str(n.get('note')) for n in notes):
    fail(f"both corner windows say the corner has no post: {notes}")
print("ok: framing says 'the corner has no post: nothing here is calculated' for both")

# 6. Widened to 1.5, o0 grows away from the corner (offset 9.25); deleted, o1 becomes an
#    ordinary window at the least distance from the end.
rr = sh_go(CORNERED + [cmd('opening.edit', {"id": "o0", "width": 1.5}), SH_INSPECT], "widened to 1.5")
rows = sh_openings(rr)
near(rows['o0']['offset'], 9.25, 1e-9, "o0 grows away from the corner")
if rows['o0'].get('corner') is None:
    fail("o0 stays joined when widened")
rr = sh_go(CORNERED + [cmd('opening.delete', {"id": "o1"}), SH_INSPECT], "o1 deleted")
rows = sh_openings(rr)
if 'o1' in rows or rows['o0'].get('corner') is not None:
    fail(f"deleting o1 frees o0: {rows}")
near(rows['o0']['offset'], 9.19, 1e-9, "o0 keeps the least distance from the end")
print("ok: widening grows away from the corner; deleting frees the other at 9.19")

# 7. The whole corner moved 1 m east and 0.5 m south stays closed, at the same offsets.
rr = sh_go(CORNERED + [SH_INSPECT], "before the move")
handles = {row['id']: row['handle'] for row in objects_named(inspected(rr), 'walls', 'walls')}
o_handles = {k: v['handle'] for k, v in sh_openings(rr).items()}
rr = sh_go(CORNERED + [cmd('move', {"handles": [handles['w0'], handles['w1'], o_handles['o0'], o_handles['o1']],
                                    "delta": [1.0, -0.5]}),
                     probe_cmd([[10.95, -0.55, 1.5]]), SH_INSPECT], "the corner moved")
sh_probe(rr, [([10.95, -0.55, 1.5], ('glass', 'o0'))], "the moved corner")
rows = sh_openings(rr)
near(rows['o0']['offset'], 9.4, 1e-9, "o0 keeps its offset when moved")
near(rows['o1']['offset'], 0.6, 1e-9, "o1 keeps its offset when moved")
print("ok: a moved corner stays closed")

# 8. Plan, both elevations, the schedule, glTF and IFC show it.
rr = sh_go(CORNERED + [cmd('arch.inspect', {"openings": True, "symbols": True})], "the plan")
row = sh_openings(rr)['o0']
mitre = any(abs(p[0] - 10.1) < 0.01 and abs(p[1] + 0.1) < 0.01 for poly in row.get('symbol') or [] for p in poly) and \
        any(abs(p[0] - 9.9) < 0.01 and abs(p[1] - 0.1) < 0.01 for poly in row.get('symbol') or [] for p in poly)
if not mitre:
    fail(f"the plan draws the mitre (10.1, -0.1) to (9.9, 0.1): {row.get('symbol')}")
for side, reaches in (("south", lambda u: u >= 9.99), ("east", lambda u: u <= 0.01)):
    rr = sh_go(CORNERED + [cmd('elevation', {"side": side, "dimensions": False}), SH_INSPECT], f"the {side} elevation")
    view = next((v for v in inspected(rr).get('views') or [] if v.get('id') == 'v0'), None)
    if not view:
        fail(f"no {side} elevation view: {[v.get('id') for v in inspected(rr).get('views') or []]}")
    ends = [line.get('a')[0] for line in view.get('lines') or [] if line.get('id') in ('o0', 'o1') and line.get('a')]
    ends += [line.get('b')[0] for line in view.get('lines') or [] if line.get('id') in ('o0', 'o1') and line.get('b')]
    if not any(reaches(u) for u in ends):
        fail(f"the {side} elevation runs the window to the wall's end: {sorted(set(round(u, 3) for u in ends))}")
print("ok: plan mitre, south and east elevations run to the wall's end")
rr = sh_go(CORNERED + [cmd('schedule', {"kind": "window", "columns": ["number", "count", "width", "corner"]}), SH_INSPECT],
           "a window schedule with a corner column")
sched = next((s for s in inspected(rr).get('schedules') or [] if s.get('id') == 'sc0'), None)
if not sched or sched.get('columns') != ['number', 'count', 'width', 'corner']:
    fail(f"the window schedule takes the corner column: {sched}")
cells = {tuple(r.get('members') or []): r.get('cells') for r in sched.get('rows') or []}
if cells.get(('o0',)) != ['W01', '1', '1.200', 'o1'] or cells.get(('o1',)) != ['W02', '1', '1.200', 'o0']:
    fail(f"each row names the other window: {cells}")
glb_path = sh_export(CORNER_PAIR + [corner(post=0.05)], os.path.join(TMP, 'corner.glb'), 'glb')
jj, _b = glb(glb_path)
for name in ('window-glass-o0', 'window-glass-o1', 'window-post-o0'):
    if not any(nd.get('name') == name for nd in jj.get('nodes', [])):
        fail(f"glTF has {name}: {[nd.get('name') for nd in jj.get('nodes', []) if 'window' in nd.get('name', '')]}")
ifc_path = sh_export(CORNERED, os.path.join(TMP, 'corner.ifc'), 'ifc')
text = open(ifc_path).read()
if text.count('CADCraft_CornerWindow') < 2 or "IFCIDENTIFIER('o1')" not in text or "IFCIDENTIFIER('o0')" not in text:
    fail("IFC sets CADCraft_CornerWindow naming each partner")
print("ok: schedule rows name each other, glTF post and glass, IFC corner set")

# 9. A drawing without a corner keeps its bytes: incremental and fresh digests agree.
rr = sh_go(CORNER_PAIR + [SH_DIGEST_INC, SH_DIGEST], "incremental against fresh")
if reply_with(rr, 'digest', 0)['digest'] != reply_with(rr, 'digest', 1)['digest']:
    fail("the incremental digest is the fresh one without a corner")
dxf = os.path.join(TMP, 'corner.dxf')
rc, _rr, _so, se = run(CORNERED, save=dxf, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"saving the corner house: {' | '.join(errors(se)) or se[-400:]}")
rr = sh_go([SH_INSPECT], "reopen the corner house", file=dxf)
if sh_openings(rr)['o0'].get('corner') != {"other": "o1", "end": "end", "post": 0.0}:
    fail("save and reopen keep the corner")
print("ok: no corner keeps the digest; save and reopen keep the corner")

# 10. Hostile: refused with the reason, and nothing changes.
def two(w0, w1, **kw):
    return SH_BOX + [sh_window('w0', w0, **kw), sh_window('w1', w1, **kw)]
sh_refused(SH_BOX + [sh_window('w0', 9.0, sill=0.9), sh_window('w1', 2.0, sill=0.95)], corner(), ['sill'], "different sills")
sh_refused(SH_BOX + [sh_window('w0', 9.0, height=1.2), sh_window('w1', 2.0, height=1.4)], corner(), ['head'], "different heads")
sh_refused(CORNER_PAIR, corner(post=0.01), ['post'], "a post of 0.01")
sh_refused(CORNER_PAIR, corner(post=0.4), ['post'], "a post of 0.4")
sh_refused(CORNER_PAIR, corner(ids=("o0", "o0")), ['two'], "a window joined to itself")
sh_refused(SH_BOX + [sh_window('w0', 5.0, projection='bay'), sh_window('w1', 2.0)], corner(), ['bay'], "a bay window")
sh_refused(SH_BOX + [cmd('door', {"wall": "w0", "offset": 9.0, "width": 0.9, "height": 2.1}),
                     sh_window('w1', 2.0)], corner(), ['only windows'], "a door at the corner")
sh_refused(SH_BOX + [sh_window('w0', 8.0), sh_shutters('o0', {"kind": "louvred"}), sh_window('w1', 2.0)],
           corner(), ['shutters'], "shutters at the corner")
sh_refused(CORNERED, corner(), ['already'], "joining twice")
print("ok: hostile corners are refused whole")

# 11. Angles: a 30-degree and a 170-degree corner are refused; 60 and 135 are joined.
def angled(a_deg, length=6.0):
    import math
    d = math.radians(a_deg)
    return [cmd('wall', {"points": [[0, 0], [length, 0], [length + length * math.cos(d), length * math.sin(d)]],
                         "closed": False, "thickness": 0.2, "height": 2.7})]
for deg in (150, 10):  # turning angles giving 30 and 170 degrees between the walls
    setup = angled(deg) + [sh_window('w0', 5.0), sh_window('w1', 2.0)]
    sh_refused(setup, corner(), ['degrees'], f"a {deg}-degree corner")
for deg in (120, 45):  # turning angles giving 60 and 135 degrees between the walls
    rr = sh_go(angled(deg) + [sh_window('w0', 5.0), sh_window('w1', 2.0), corner(), SH_INSPECT], f"a {180-deg}-degree corner")
    if sh_openings(rr)['o0'].get('corner') is None:
        fail(f"a {deg}-degree corner joins")
print("ok: 30 and 170 refused, 60 and 135 joined")

# 12. An inside corner is refused; a third wall at the corner is refused; walls of
#     different thickness join.
L_SHAPE = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 5], [5, 5], [5, 8], [0, 8]], "closed": True, "thickness": 0.2, "height": 2.7})]
# The notch at (5, 5) is wall w2 (to (10, 5)) and wall w3 (to (5, 8)).
sh_refused(L_SHAPE + [sh_window('w2', 4.0), sh_window('w3', 2.0)], corner(), ['outside corners'], "an inside corner")
THREE = SH_BOX + [cmd('wall', {"points": [[10, 0], [10, -4]], "thickness": 0.2, "height": 2.7})]
sh_refused(THREE + [sh_window('w0', 9.0), sh_window('w1', 2.0)], corner(), ['third wall'], "three walls at the corner")
MIXED = [cmd('wall', {"points": [[0, 0], [10, 0]], "thickness": 0.2, "height": 2.7}),
         cmd('wall', {"points": [[10, 0], [10, 8]], "thickness": 0.3, "height": 2.7}),
         cmd('wall', {"points": [[10, 8], [0, 8]], "thickness": 0.2, "height": 2.7}),
         cmd('wall', {"points": [[0, 8], [0, 0]], "thickness": 0.2, "height": 2.7})]
rr = sh_go(MIXED + [sh_window('w0', 9.0), sh_window('w1', 2.0), corner(),
                    probe_cmd([[9.95, -0.05, 1.5]])], "walls of 0.2 and 0.3")
sh_probe(rr, [([9.95, -0.05, 1.5], ('glass', 'o0'))], "unequal thicknesses meet at the glass crossing")
print("ok: inside corner and third wall refused; 0.2 and 0.3 join")
print("PASS 06")
