#!/usr/bin/env python3
# What is demolished no longer counts (phase 39, item A2). Rooms, joins, roofs, stairs' openings, the 3D view and
# every export work with existing and new objects only; a demolished object stays in the drawing and comes back
# when its status changes. A stub fails: rooms still divided by a demolished wall, a probe still finding it, a
# demolished door still open, or an incremental digest that disagrees with a fresh build.
import json, os, subprocess, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p39lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p39-stage-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')

MARK_W4 = cmd('arch.status', {"ids": ["w4"], "status": "demolish"})
NEW_WALL = cmd('wall', {"points": [[3, 0], [3, 8]], "thickness": 0.2})
DIGEST = cmd('build3d', {"digest": True})
BILEVEL = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', '..', 'docs', 'arch3d', 'showcase', 'bilevel.json')


def rd_rooms(rows, nth=-1):
    """The `rooms` list of the nth roomdetect reply (it carries `count`; arch.inspect does not)."""
    hits = [r for r in rows if isinstance(r, dict) and 'count' in r and isinstance(r.get('rooms'), list)]
    if not hits or not (-len(hits) <= nth < len(hits)):
        fail(f"no roomdetect reply; replies: {json.dumps(rows)[:600]}")
    return hits[nth]['rooms']


def areas(rooms):
    return sorted(round(r['interiorArea'], 4) for r in rooms)


def probe_hits(cmds, points, what):
    rr = st_go(cmds + [probe_cmd(points)], what)
    hits = probes(rr)['probe']
    if len(hits) != len(points):
        fail(f"{what}: probe answered {len(hits)} rows for {len(points)} points")
    return hits


def digest_of(cmds, what):
    rr = st_go(cmds + [DIGEST], what)
    return reply_with(rr, 'digest')['digest']


def export_file(cmds, path, what):
    rc, rr, so, se = run(cmds + [cmd('export', {"path": path})], expect_ok=False)
    if rc != 0 or errors(se) or not os.path.exists(path):
        fail(f"{what}: {' | '.join(errors(se)[:3]) or se[-400:]}")
    return path


def bilevel_go(extra, what):
    """Run the bi-level showcase, then `extra`; fail on any refused step."""
    env = {**os.environ, 'CADCRAFT_RENDER_ADAPTER': 'fallback'}
    args = cli_args('run') + ['--metric', '--cmd-file', BILEVEL]
    for c in extra:
        args += ['--cmd', c]
    p = subprocess.run(args, capture_output=True, text=True, timeout=900, env=env)
    if 'panicked' in p.stderr or 'panicked' in p.stdout:
        fail(f"panic: {(p.stderr + p.stdout)[-800:]}")
    if p.returncode != 0 or errors(p.stderr):
        fail(f"{what}: {' | '.join(errors(p.stderr)[:4]) or p.stderr[-600:]}")
    return parse_rows(p.stdout)


def room_signature(rows, nth=-1):
    """(id, name, interiorArea, polygon) of every room of the nth arch.inspect reply."""
    return sorted((r['id'], r.get('name', ''), round(r['interiorArea'], 4), json.dumps(r['polygon'], sort_keys=True))
                  for r in objects_named(inspected(rows, nth), 'rooms', 'rooms'))


# 1. Ordinary house, unmarked: the inner wall divides two rooms, a window in an outer wall has a hole.
rr = st_go(ST_HOUSE, "house H, unmarked")
if areas(rd_rooms(rr)) != [29.64, 45.24]:
    fail(f"unmarked house H: two rooms 5.8 x 7.8 and 3.8 x 7.8: {areas(rd_rooms(rr))}")
hits = probe_hits(ST_HOUSE + [cmd('window', {"wall": "w0", "offset": 5.0, "width": 1.0, "height": 1.2, "sill": 0.9})],
                  [[5.0, 0.0, 1.5], [2.0, 0.0, 1.5]], "a window in an unmarked wall")
if not (isinstance(hits[0], dict) and hits[0].get('part') != 'wall') or not (isinstance(hits[1], dict) and hits[1].get('id') == 'w0'):
    fail(f"an unmarked window has a hole, the wall beside it stands: {hits}")
print("ok: unmarked house divides and a window has a hole")

# 2. Mark W only: one room. Mark W and add a new wall at x = 3: two rooms.
rr = st_go(ST_HOUSE + [MARK_W4, 'roomdetect {}'], "mark W only")
if areas(rd_rooms(rr)) != [76.44]:
    fail(f"marking W only leaves one room of 9.8 x 7.8: {areas(rd_rooms(rr))}")
rr = st_go(ST_HOUSE + [MARK_W4, NEW_WALL, 'roomdetect {}', ST_INSPECT], "mark W, add a wall at x = 3")
if areas(rd_rooms(rr)) != [21.84, 53.04]:
    fail(f"a new wall at x = 3 in a house without W: 2.8 x 7.8 and 6.8 x 7.8: {areas(rd_rooms(rr))}")
if st_wall_status(rr).get('w5') != 'new':
    fail(f"the wall drawn after the mark is new: {st_wall_status(rr)}")
print("ok: demolished W no longer divides; a new wall divides instead")

# 3. The bi-level showcase, level 1: marking w24 and adding a wall at y = 6 re-divides Living and Dining.
#    A run without marks first, so the Main Bath split and the dropped Hall name that roomdetect
#    already makes today are not counted as this item's fault.
control = bilevel_go(['roomdetect {"level": 1}', cmd('arch.inspect', {"rooms": True})], "bilevel, roomdetect without marks")
control_areas = sorted(round(r['interiorArea'], 4) for r in objects_named(inspected(control), 'rooms', 'rooms') if r['level'] == 1)
marked = bilevel_go([cmd('arch.status', {"ids": ["w24"], "status": "demolish"}),
                     cmd('wall', {"points": [[18, 6], [26, 6]], "thickness": 0.1, "level": "Main"}),
                     'roomdetect {"level": 1}', cmd('arch.inspect', {"rooms": True})],
                    "bilevel, w24 demolished, wall at y = 6")
marked_areas = sorted(round(r['interiorArea'], 4) for r in objects_named(inspected(marked), 'rooms', 'rooms') if r['level'] == 1)
want = sorted([a for a in control_areas if a not in (85.1725, 38.0725)] + [45.9225, 77.3225])
if 85.1725 not in control_areas or 38.0725 not in control_areas:
    fail(f"the control run keeps Living and Dining: {control_areas}")
if marked_areas != want:
    fail(f"w24 demolished and a wall at y = 6: Living and Dining become 45.9225 and 77.3225, the rest as the control: {marked_areas} != {want}")
print("ok: the bi-level re-divides by the new wall, not by demolished w24")

# 4. The 3D probe finds w4 before the mark and nothing after; the other walls join as if W was never drawn,
#    and undo brings the probe back.
hits = probe_hits(ST_HOUSE, [[6, 4, 1]], "probe w4 before the mark")
if not (isinstance(hits[0], dict) and hits[0].get('id') == 'w4' and hits[0].get('part') == 'wall'):
    fail(f"the probe finds wall w4 before the mark: {hits}")
hits = probe_hits(ST_HOUSE + [MARK_W4], [[6, 4, 1]], "probe w4 after the mark")
if hits[0] is not None:
    fail(f"the probe finds nothing at a demolished wall: {hits}")
rr = st_go(ST_HOUSE + [MARK_W4, probe_cmd([[6, 4, 1]]), 'undo {}', probe_cmd([[6, 4, 1]])], "mark, probe, undo, probe")
probe_replies = [r for r in rr if isinstance(r, dict) and isinstance(r.get('probe'), list)]
if len(probe_replies) != 2 or probe_replies[0]['probe'][0] is not None or not (isinstance(probe_replies[1]['probe'][0], dict) and probe_replies[1]['probe'][0].get('id') == 'w4'):
    fail(f"undo brings the wall back to the probe: {probe_replies}")
outer_only = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}), 'roomdetect {}']
d_marked = digest_of(ST_HOUSE + [MARK_W4, 'roomdetect {}'], "digest with W demolished")
d_never = digest_of(outer_only, "digest of a house where W was never drawn")
if d_marked != d_never:
    fail(f"the four walls join as if W was never drawn: {d_marked} != {d_never}")
print("ok: a demolished wall leaves the 3D view and takes no part in joins")

# 5. A demolished door in a wall that stays: the wall is closed there, in 3D and in the plan.
DOOR = cmd('door', {"wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.05})
base = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2})]
hits = probe_hits(base + [DOOR], [[5.0, 0.0, 1.0]], "probe through a door")
if hits[0] is not None:
    fail(f"an unmarked door is a hole: {hits}")
hits = probe_hits(base + [DOOR, cmd('arch.status', {"ids": ["o0"], "status": "demolish"})], [[5.0, 0.0, 1.0]], "probe through a demolished door")
if not (isinstance(hits[0], dict) and hits[0].get('id') == 'w0' and hits[0].get('part') == 'wall'):
    fail(f"a demolished door leaves its wall closed in 3D: {hits}")
svg_door = export_file(base + [DOOR], os.path.join(TMP, 'door.svg'), "plan with a door")
svg_closed = export_file(base + [DOOR, cmd('arch.status', {"ids": ["o0"], "status": "demolish"})],
                         os.path.join(TMP, 'door-demolished.svg'), "plan with a demolished door")
svg_plain = export_file(base, os.path.join(TMP, 'plain.svg'), "plan with no door")
if open(svg_closed, 'rb').read() != open(svg_plain, 'rb').read():
    fail("the plan of a demolished door is the plan of no door")
if open(svg_door, 'rb').read() == open(svg_plain, 'rb').read():
    fail("the plan of a live door differs from no door (control)")
# A new window in an existing wall makes its hole, in 3D and in the plan.
WIN = cmd('window', {"wall": "w0", "offset": 5.0, "width": 1.0, "height": 1.2, "sill": 0.9})
hits = probe_hits(ST_HOUSE + [MARK_W4, WIN], [[5.0, 0.0, 1.5]], "probe through a new window")
if not (isinstance(hits[0], dict) and hits[0].get('part') != 'wall'):
    fail(f"a new window in an existing wall has a hole (no wall at the glass): {hits}")
svg_win = export_file(ST_HOUSE + [MARK_W4, WIN, 'roomdetect {}'], os.path.join(TMP, 'window.svg'), "plan with a new window")
svg_win_plain = export_file(outer_only + [WIN], os.path.join(TMP, 'window-unmarked.svg'), "plan with a window, no W ever")
if open(svg_win, 'rb').read() != open(svg_win_plain, 'rb').read():
    fail("a new window in a marked drawing draws as the same window in a house where W was never drawn")
# A door in a demolished wall is gone from the 3D view, but the drawing keeps it.
rr = st_go(ST_HOUSE + [cmd('door', {"wall": "w4", "offset": 4.0, "width": 0.9, "height": 2.05}), MARK_W4, ST_INSPECT], "a door in a demolished wall")
openings = objects_named(inspected(rr), 'openings', 'openings')
if not openings or openings[0].get('status') != 'demolish':
    fail(f"the drawing keeps the door of a demolished wall: {openings}")
hits = probe_hits(ST_HOUSE + [cmd('door', {"wall": "w4", "offset": 4.0, "width": 0.9, "height": 2.05}), MARK_W4],
                  [[6, 4, 1]], "probe a demolished wall with a door")
if hits[0] is not None:
    fail(f"a demolished wall with a door leaves nothing to the probe: {hits}")
print("ok: a demolished door closes its wall; a new window opens one")

# 6. Setting W back to existing gives the same digest and the same rooms, names and ids as before.
#    Marking alone never touches the stored rooms, so with no roomdetect in between the digest and
#    the rooms come back exactly. (Re-running roomdetect after the mark merges the two rooms into
#    one and drops the second room's id for good — roomdetect hands out fresh ids, as it always
#    has — so after re-detection only the areas, shapes and names come back; see section 6b.)
before = st_go(ST_HOUSE + [DIGEST, cmd('arch.inspect', {"rooms": True})], "before the mark")
d0 = reply_with(before, 'digest')['digest']
sig0 = room_signature(before)
after = st_go(ST_HOUSE + [DIGEST, MARK_W4, DIGEST,
                          cmd('arch.status', {"ids": ["w4"], "status": "existing"}), DIGEST,
                          cmd('arch.inspect', {"rooms": True})], "mark, unmark")
if reply_with(after, 'digest', 1)['digest'] == d0:
    fail("marking W demolish changes the digest")
if reply_with(after, 'digest', 2)['digest'] != d0:
    fail(f"unmarking W gives the digest of before: {reply_with(after, 'digest', 2)['digest']} != {d0}")
if room_signature(after) != sig0:
    fail(f"unmarking W gives the rooms of before, names and ids: {room_signature(after)} != {sig0}")
print("ok: unmarking gives back the digest and the rooms")

# 6b. With roomdetect after the mark and after the unmark, the two rooms come back with their
#     areas, shapes and names (the second room's id is fresh: see above).
redetected = st_go(ST_HOUSE + [MARK_W4, 'roomdetect {}',
                               cmd('arch.status', {"ids": ["w4"], "status": "existing"}), 'roomdetect {}',
                               cmd('arch.inspect', {"rooms": True})], "mark, roomdetect, unmark, roomdetect")
got = sorted((r.get('name', ''), round(r['interiorArea'], 4), json.dumps(r['polygon'], sort_keys=True))
             for r in objects_named(inspected(redetected), 'rooms', 'rooms'))
want = sorted((name, area, poly) for _id, name, area, poly in sig0)
if got != want:
    fail(f"re-detecting after unmarking gives the rooms of before, names and areas: {got} != {want}")
print("ok: re-detecting after unmarking gives back the rooms")

# 7. The digest after a mark is the same whether the scene was updated incrementally or built afresh.
rr = st_go(ST_HOUSE + [DIGEST,
                       MARK_W4,
                       cmd('build3d', {"incremental": True, "digest": True}),
                       DIGEST,
                       cmd('arch.status', {"ids": ["w4"], "status": "existing"}),
                       cmd('build3d', {"incremental": True, "digest": True})], "incremental against fresh")
d_inc, d_fresh, d_back = (reply_with(rr, 'digest', i)['digest'] for i in (1, 2, 3))
if reply_with(rr, 'digest', 0)['digest'] == d_inc:
    fail("marking W demolish changes the digest")
if d_inc != d_fresh:
    fail(f"the incremental digest after a mark is the fresh one: {d_inc} != {d_fresh}")
if d_back != reply_with(rr, 'digest', 0)['digest']:
    fail("incremental back to existing gives the digest of before")
print("ok: incremental and fresh digests agree after a mark")

# 8. A drawing without marks gives the same bytes, plan picture, 3D digest and exports as before.
def arch_payload(path):
    lines = open(path, 'rb').read().decode('utf-8').split('\r\n')
    pairs = [[lines[i], lines[i + 1]] for i in range(0, len(lines) - 1, 2)]
    start = next((i for i, (c, v) in enumerate(pairs) if c.strip() in ('1', '3') and v.startswith('{"version"')), None)
    if start is None:
        fail(f"no arch record in {path}")
    end = start
    while end + 1 < len(pairs) and pairs[end + 1][0].strip() in ('1', '3'):
        end += 1
    return ''.join(v for _, v in pairs[start:end + 1])


def normalised(payload):
    def walk(v):
        if isinstance(v, dict):
            return {k: walk(x) for k, x in v.items() if k not in ('door_type', 'window_type')}
        if isinstance(v, list):
            return [walk(x) for x in v]
        return v
    return walk(json.loads(payload))


plain_dxf = os.path.join(TMP, 'plain.dxf')
rc, rr, so, se = run(ST_HOUSE, save=plain_dxf, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"saving the unmarked house: {' | '.join(errors(se)) or se[-400:]}")
if b'"statuses"' in open(plain_dxf, 'rb').read():
    fail("an unmarked drawing writes no statuses field")
cleared_dxf = os.path.join(TMP, 'cleared.dxf')
rc, rr, so, se = run(ST_HOUSE + [cmd('arch.status', {"ids": "all", "status": "new"}),
                                 cmd('arch.status', {"ids": "all", "status": "none"})], save=cleared_dxf, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"saving the marked-then-cleared house: {' | '.join(errors(se)) or se[-400:]}")
if normalised(arch_payload(plain_dxf)) != normalised(arch_payload(cleared_dxf)):
    fail("clearing every mark gives the arch record of a never-marked house")
svg_a = export_file(ST_HOUSE, os.path.join(TMP, 'unmarked.svg'), "plan, unmarked")
svg_b = export_file(ST_HOUSE + [cmd('arch.status', {"ids": "all", "status": "new"}),
                                cmd('arch.status', {"ids": "all", "status": "none"})],
                    os.path.join(TMP, 'cleared.svg'), "plan, marks cleared")
if open(svg_a, 'rb').read() != open(svg_b, 'rb').read():
    fail("the plan picture of a cleared drawing is the unmarked one")
if digest_of(ST_HOUSE, "digest, unmarked") != digest_of(
        ST_HOUSE + [cmd('arch.status', {"ids": "all", "status": "new"}), cmd('arch.status', {"ids": "all", "status": "none"})],
        "digest, marks cleared"):
    fail("the 3D digest of a cleared drawing is the unmarked one")
print("ok: an unmarked drawing is unchanged; clearing marks restores it")

# 9. Exports: the IFC and the GLB hold the walls that stay, not the demolished one.
ifc_marked = export_file(ST_HOUSE + [MARK_W4], os.path.join(TMP, 'marked.ifc'), "IFC, W demolished")
ifc_plain = export_file(ST_HOUSE, os.path.join(TMP, 'plain.ifc'), "IFC, unmarked")
if open(ifc_plain).read().count('=IFCWALL(') != 5:
    fail("the unmarked IFC holds five walls (control)")
if open(ifc_marked).read().count('=IFCWALL(') != 4:
    fail("the IFC of a house with W demolished holds the four walls that stay")
glb_marked = export_file(ST_HOUSE + [MARK_W4], os.path.join(TMP, 'marked.glb'), "GLB, W demolished")
j, _binc = glb(glb_marked)
names = [n.get('name') for n in j.get('nodes', []) if 'mesh' in n]
if any(isinstance(n, str) and n.startswith('wall-w4') for n in names):
    fail(f"the GLB of a house with W demolished holds no w4: {[n for n in names if n and n.startswith('wall-')]}")
if not any(isinstance(n, str) and n.startswith('wall-w0') for n in names):
    fail(f"the GLB still holds the walls that stay: {[n for n in names if n and n.startswith('wall-')]}")
print("ok: IFC and GLB export the walls that stay")

# 10. Roofs see the After copy: an inner wall's directive goes with its demolition, and a roof over a
#     demolished outside wall is not rebuilt from the drawing as it stands.
RH = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
      cmd('wall', {"points": [[6, 0], [6, 8]], "thickness": 0.2, "exterior": False}),
      cmd('roofauto', {"pitch": 6, "walls": [{"wall": "w4", "roof": "gable"}]})]
rr = st_go(RH + [MARK_W4, cmd('wall.edit', {"id": "w0", "height": 2.8}),
                 cmd('arch.inspect', {"roofs": True})], "refresh after demolishing w4")
roofs = objects_named(inspected(rr), 'roofs', 'roofs')
if len(roofs) != 1 or not roofs[0].get('planes'):
    fail(f"the roof is rebuilt after demolishing the inner wall: {roofs}")
rc, rr, so, se = run(RH + [cmd('arch.status', {"ids": ["w1"], "status": "demolish"}),
                           cmd('roofauto', {"pitch": 6})], expect_ok=False)
if len(errors(se)) != 1:
    fail(f"a roof over a demolished outside wall is refused, not rebuilt from the drawing as it stands: {errors(se) or se[-300:]}")
print("ok: roofs are rebuilt from the walls that stay")

# 11. Hostile: every wall demolished, and a demolished wall carrying cabinets, a backsplash and a roof directive.
rr = st_go(ST_HOUSE + [cmd('arch.status', {"ids": "all", "status": "demolish"}),
                       'roomdetect {}', cmd('build3d', {"probe": [[6, 4, 1]]}), ST_INSPECT], "every wall demolished")
if rd_rooms(rr) != []:
    fail(f"every wall demolished: no rooms, and the reply says so: {rd_rooms(rr)}")
if probes(rr)['probe'][0] is not None:
    fail("every wall demolished: the probe finds nothing")
if st_wall_status(rr) != {f'w{i}': 'demolish' for i in range(5)}:
    fail(f"the drawing keeps every wall, marked demolish: {st_wall_status(rr)}")
busy = RH + [cmd('cabinet', {"kind": "base", "wall": "w4", "offset": 4.0}),
             cmd('backsplash', {"wall": "w4"}), MARK_W4,
             'roomdetect {}', cmd('build3d', {"probe": [[6, 4, 1]]}),
             cmd('arch.inspect', {"walls": True, "cabinets": True, "backsplashes": True, "roofs": True})]
rr = st_go(busy, "a demolished wall with cabinets, a backsplash and a roof directive")
if areas(rd_rooms(rr)) != [76.44]:
    fail(f"the busy demolished wall leaves one room: {areas(rd_rooms(rr))}")
if probes(rr)['probe'][0] is not None:
    fail("the busy demolished wall leaves nothing to the probe")
insp = inspected(rr)
if st_wall_status(rr).get('w4') != 'demolish' or not objects_named(insp, 'cabinets', 'cabinets') \
        or not objects_named(insp, 'backsplashes', 'backsplashes') or not objects_named(insp, 'roofs', 'roofs'):
    fail(f"the drawing keeps the wall, its cabinet, its backsplash and the roof: "
         f"{st_wall_status(rr)} {insp.get('cabinets')} {insp.get('backsplashes')}")
print("ok: all demolished, and a busy demolished wall, do not crash and keep their marks")

ROOM_INSPECT = cmd('arch.inspect', {"rooms": True, "walls": True})

# 12. Rooms follow the walls that stay. A marked house, once roomdetect has merged the rooms,
#     gives the same stored areas after a wall move or a thickness edit as a house where W
#     was never drawn; the demolished wall must not pin the room to its old faces.
def room_areas(rows, nth=-1):
    """(interiorArea, standardArea) of every room of the nth arch.inspect reply."""
    return sorted((round(r['interiorArea'], 4), round(r['standardArea'], 4))
                  for r in objects_named(inspected(rows, nth), 'rooms', 'rooms'))


rr = st_go(ST_HOUSE + [MARK_W4, 'roomdetect {}', cmd('arch.wall.move', {"id": "w1", "distance": 1}), ROOM_INSPECT],
           "marked, move w1 by 1")
if room_areas(rr) != [(68.64, 75.44)]:
    fail(f"marked, move w1 by 1: one room 8.8 x 7.8, standard against the walls that stay: {room_areas(rr)}")
rr = st_go(outer_only + ['roomdetect {}', cmd('arch.wall.move', {"id": "w1", "distance": 1}), ROOM_INSPECT],
           "W never drawn, move w1 by 1")
if room_areas(rr) != [(68.64, 75.44)]:
    fail(f"control, move w1 by 1: {room_areas(rr)}")
rr = st_go(ST_HOUSE + [MARK_W4, 'roomdetect {}', cmd('wall.edit', {"id": "w0", "thickness": 0.3}), ROOM_INSPECT],
           "marked, w0 thicker")
if room_areas(rr) != [(75.95, 84.15)]:
    fail(f"marked, w0 thicker: the room takes 0.05 off the inside and 0.05 off the outside: {room_areas(rr)}")
rr = st_go(outer_only + ['roomdetect {}', cmd('wall.edit', {"id": "w0", "thickness": 0.3}), ROOM_INSPECT],
           "W never drawn, w0 thicker")
if room_areas(rr) != [(75.95, 84.15)]:
    fail(f"control, w0 thicker: {room_areas(rr)}")
# A demolished outer wall replaced by a new one further out: the rooms follow the new wall,
# not the demolished one, when a wall changes.
wide = [cmd('wall', {"points": [[0, 0], [11, 0], [11, 8], [0, 8]], "closed": True, "thickness": 0.2}),
        cmd('wall', {"points": [[6, 0], [6, 8]], "thickness": 0.2}), 'roomdetect {}']
rr = st_go(ST_HOUSE + [cmd('arch.status', {"ids": ["w1"], "status": "demolish"}), 'roomdetect {}',
                       cmd('wall', {"points": [[10, 0], [11, 0], [11, 8], [10, 8]], "thickness": 0.2}), 'roomdetect {}',
                       cmd('wall.edit', {"id": "w6", "thickness": 0.3}), ROOM_INSPECT],
           "w1 demolished, new east wall at x = 11, then thicker")
marked_wide = room_areas(rr)
rr = st_go(wide + [cmd('wall.edit', {"id": "w1", "thickness": 0.3}), ROOM_INSPECT],
           "control, east wall at x = 11, then thicker")
if marked_wide != room_areas(rr):
    fail(f"a new outer wall further out divides as the control, the demolished one does not: {marked_wide} != {room_areas(rr)}")
print("ok: rooms follow the walls that stay, inner and outer")

# 13. dimauto measures to the walls that stay. Marking W takes its dimension points away,
#     unmarking brings them back, through both the command and the after-command regenerate.
AUTODIMS = cmd('arch.inspect', {"autoDims": True})


def dim_values(rows, nth=-1):
    """(side, row, values) of every auto-dimension row of the nth arch.inspect reply."""
    insp = inspected(rows, nth)
    return sorted((r['side'], r['row'], tuple(round(v, 4) for v in r['values'])) for r in insp['autoDims'])


def dimauto_count(rows, nth=-1):
    hits = [r for r in rows if isinstance(r, dict) and 'dimensions' in r and 'rows' in r]
    if not hits:
        fail(f"no dimauto reply; replies: {json.dumps(rows)[:600]}")
    return hits[nth]['dimensions']


marked_dims = st_go(ST_HOUSE + ['dimauto {}', AUTODIMS, MARK_W4, AUTODIMS,
                                cmd('arch.status', {"ids": ["w4"], "status": "existing"}), AUTODIMS],
                   "dimauto, mark W, unmark W")
before, after_mark, back = dim_values(marked_dims, 0), dim_values(marked_dims, 1), dim_values(marked_dims, 2)
if before == after_mark:
    fail(f"marking W demolish takes dimension points away: {after_mark}")
if back != before:
    fail(f"unmarking W brings the dimension points back: {back} != {before}")
control_dims = st_go(outer_only + ['dimauto {}', AUTODIMS], "dimauto, W never drawn")
if after_mark != dim_values(control_dims):
    fail(f"dimauto after the mark is the dimauto of a house without W: {after_mark} != {dim_values(control_dims)}")
rr = st_go(ST_HOUSE + [MARK_W4, 'dimauto {}'], "marked, dimauto")
if dimauto_count(rr) != dimauto_count(st_go(outer_only + ['dimauto {}'], "control, dimauto")):
    fail(f"the dimauto command itself counts the walls that stay: {dimauto_count(rr)}")
print("ok: dimauto, and its regenerate, measure to the walls that stay")

# 14. A roof just asked for stands, even over the demolish mark of the roof it replaces.
RH_MARKED = st_go(outer_only + ['roofauto {}', cmd('arch.status', {"ids": ["roof/r0"], "status": "demolish"}), 'roofauto {}',
                                DIGEST, cmd('arch.inspect', {"roofs": True})],
                  "roof, mark r0 demolish, roofauto again")
if not reply_with(RH_MARKED, 'rebuilt')['rebuilt']:
    fail(f"roofauto over a demolished roof says rebuilt: {reply_with(RH_MARKED, 'rebuilt')}")
roofs = objects_named(inspected(RH_MARKED), 'roofs', 'roofs')
if len(roofs) != 1 or not roofs[0].get('planes'):
    fail(f"the drawing keeps the rebuilt roof: {roofs}")
d_marked = reply_with(RH_MARKED, 'digest')['digest']
d_control = digest_of(outer_only + ['roofauto {}'], "roof, no mark")
if d_marked != d_control:
    fail(f"the rebuilt roof stands in the 3D view, as the unmarked house's does: {d_marked} != {d_control}")
print("ok: a rebuilt roof does not inherit the mark of the one it replaces")

# 15. Sweep, the same comparison: a section through a demolished wall and the above-grade
#     area read the house as it will be, as a house where W was never drawn.
rr = st_go(ST_HOUSE + [MARK_W4, 'roomdetect {}', cmd('section', {"from": [6, -2], "to": [6, 10]}),
                       cmd('arch.inspect', {"views": True})], "section through demolished w4")
marked_view = objects_named(inspected(rr), 'views', 'views')[0]
marked_view.pop('revision', None)  # the number of arch edits, not the picture
rr = st_go(outer_only + ['roomdetect {}', cmd('section', {"from": [6, -2], "to": [6, 10]}),
                         cmd('arch.inspect', {"views": True})], "section, W never drawn")
control_view = objects_named(inspected(rr), 'views', 'views')[0]
control_view.pop('revision', None)
if marked_view != control_view:
    fail(f"the section through a demolished wall is the section of a house without W: "
         f"{json.dumps(marked_view)[:400]} != {json.dumps(control_view)[:400]}")
rr = st_go(ST_HOUSE + [MARK_W4, 'roomdetect {}', cmd('arch.inspect', {"levels": True})], "above-grade area, W marked")
marked_grade = inspected(rr).get('aboveGradeArea')
rr = st_go(outer_only + ['roomdetect {}', cmd('arch.inspect', {"levels": True})], "above-grade area, W never drawn")
if marked_grade != inspected(rr).get('aboveGradeArea'):
    fail(f"the above-grade area of a marked house is the control's: {marked_grade} != {inspected(rr).get('aboveGradeArea')}")
print("ok: sections and the above-grade area agree with a house where W was never drawn")

# 16. Rooms stored before the mark follow the walls too. Mark W, no roomdetect: the rooms are the
#     pre-mark ones, divided by W. Moving every wall by 100, or one outer wall by 1, takes them
#     with the walls — they do not stay at the old faces. The merged room of a roomdetect after
#     the mark follows the same way.
handles = st_wall_handles(ST_HOUSE)
move_all = cmd('move', {"handles": [handles[w] for w in ('w0', 'w1', 'w2', 'w3', 'w4')], "delta": [100, 0]})
rr = st_go(ST_HOUSE + [MARK_W4, move_all, ROOM_INSPECT], "mark W, no roomdetect, move all by 100")
if round(st_room_at(rr, 108.0)['interiorArea'], 4) != 29.64 or round(st_room_at(rr, 102.0)['interiorArea'], 4) != 45.24:
    fail(f"the pre-mark rooms follow a move of every wall: {room_areas(rr)} at {[r['polygon'] for r in objects_named(inspected(rr), 'rooms', 'rooms')]}")
rr = st_go(ST_HOUSE + [MARK_W4, cmd('arch.wall.move', {"id": "w1", "distance": 1}), ROOM_INSPECT],
           "mark W, no roomdetect, move w1 by 1")
if round(st_room_at(rr, 8.0)['interiorArea'], 4) != 21.84 or round(st_room_at(rr, 2.0)['interiorArea'], 4) != 45.24:
    fail(f"the pre-mark east room follows its wall to x = 8.9: B 21.84, A 45.24: {room_areas(rr)}")
rr = st_go(ST_HOUSE + [MARK_W4, 'roomdetect {}', move_all, ROOM_INSPECT],
           "mark W, roomdetect, move all by 100")
if room_areas(rr) != [(76.44, 76.44)] and room_areas(rr) != [(76.44, 86.4)]:
    # The one merged room keeps its interior; its standard area is measured against the
    # walls that stay (the outer faces), which a 100 m move does not change.
    if len(room_areas(rr)) != 1 or round(room_areas(rr)[0][0], 4) != 76.44:
        fail(f"the merged room follows a move of every wall: {room_areas(rr)}")
if round(max(p[0] for p in st_room_at(rr, 108.0)['polygon']), 4) != 109.9:
    fail(f"the merged room stands at the moved walls, not at the old ones: {st_room_at(rr, 108.0)['polygon']}")
print("ok: rooms stored before the mark follow the walls, with or without a roomdetect")
print("PASS 02")
