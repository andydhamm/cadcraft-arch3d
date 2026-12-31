#!/usr/bin/env python3
# The house as built is kept (phase 39, item A3). The drawing remembers the rooms and roofs from before the
# remodel: arch.inspect / build3d / render take stage "asBuilt" and answer with what stood before the first
# mark, however the After state has since been redrawn. A stub fails: no stage, the After rooms under
# asBuilt, a digest that follows the new wall, or a snapshot that is reset by the second mark.
import json, os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p39lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p39-asbuilt-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')

DIGEST = cmd('build3d', {"digest": True})
DIGEST_AB = cmd('build3d', {"digest": True, "stage": "asBuilt"})
INSPECT_RR = cmd('arch.inspect', {"rooms": True, "roofs": True})
INSPECT_AB = cmd('arch.inspect', {"rooms": True, "roofs": True, "stage": "asBuilt"})
MARK_W4 = cmd('arch.status', {"ids": ["w4"], "status": "demolish"})
NEW_WALL = cmd('wall', {"points": [[3, 0], [3, 8]], "thickness": 0.2})


def rooms_of(rows, nth=-1):
    return objects_named(inspected(rows, nth), 'rooms', 'rooms')


def room_sig(rows, nth=-1):
    """(id, name, floorFinish, interiorArea, polygon) of every room, in id order."""
    return sorted((r['id'], r.get('name', ''), r.get('floorFinish'), round(r['interiorArea'], 4),
                   json.dumps(r['polygon'], sort_keys=True)) for r in rooms_of(rows, nth))


def room_areas(rows, nth=-1):
    return sorted(round(r['interiorArea'], 4) for r in rooms_of(rows, nth))


def room_by_x(rows, x, nth=-1):
    """The room whose polygon contains the point (x, 4) — the two rooms of House H run north-south."""
    for r in rooms_of(rows, nth):
        poly = [(p[0], p[1]) for p in r['polygon']]
        # Point in polygon (ray casting); the rooms are rectangles here.
        inside, j = False, len(poly) - 1
        for i in range(len(poly)):
            (xi, yi), (xj, yj) = poly[i], poly[j]
            if (yi > 4) != (yj > 4) and x < (xj - xi) * (4 - yi) / (yj - yi) + xi:
                inside = not inside
            j = i
        if inside:
            return r
    fail(f"no room contains x = {x} at y = 4: {[r['id'] for r in rooms_of(rows, nth)]}")


def named_house():
    """House H with roomdetect, the west room A (wood) and the east room B (tile). Returns (setup, pre-mark rows)."""
    pre = st_go(ST_HOUSE + [INSPECT_RR], "house H, roomdetect")
    west, east = room_by_x(pre, 2.0), room_by_x(pre, 8.0)
    if (round(west['interiorArea'], 4), round(east['interiorArea'], 4)) != (45.24, 29.64):
        fail(f"house H before naming: west 45.24, east 29.64: {west['interiorArea']}, {east['interiorArea']}")
    setup = ST_HOUSE + [
        cmd('room.edit', {"id": west['id'], "name": "A"}),
        cmd('room.edit', {"id": east['id'], "name": "B"}),
        cmd('material', {"rooms": [west['id']], "finish": "wood"}),
        cmd('material', {"rooms": [east['id']], "finish": "tile"}),
    ]
    return setup, west['id'], east['id']


def digest_of(cmds, what, digest=DIGEST):
    return reply_with(st_go(cmds + [digest], what), 'digest')['digest']


def probe_hits(cmds, points, what, stage=None):
    p = {"probe": points}
    if stage:
        p["stage"] = stage
    rr = st_go(cmds + [cmd('build3d', p)], what)
    return probes(rr)['probe']


# 1. The rooms as built keep ids, names, finishes and areas; the After rooms are the new ones.
setup, west_id, east_id = named_house()
before = st_go(setup + [INSPECT_RR, DIGEST], "named house, before the first mark")
pre_sig = room_sig(before)
if [(s[0], s[1], s[2], s[3]) for s in pre_sig] != [(west_id, 'A', 'wood', 45.24), (east_id, 'B', 'tile', 29.64)]:
    fail(f"before the mark, A is wood 45.24 and B is tile 29.64: {pre_sig}")
pre_digest = reply_with(before, 'digest')['digest']
remodel = setup + [MARK_W4, NEW_WALL, 'roomdetect {}', INSPECT_RR]
live = st_go(remodel, "mark W, new wall at x = 3, roomdetect")
if room_areas(live) != [21.84, 53.04]:
    fail(f"the After rooms are 2.8 x 7.8 and 6.8 x 7.8: {room_areas(live)}")
# Rename the new rooms and give them other finishes: the as-built rooms must not follow.
live_west, live_east = room_by_x(live, 2.0), room_by_x(live, 8.0)
renamed = remodel + [
    cmd('room.edit', {"id": live_west['id'], "name": "New West"}),
    cmd('room.edit', {"id": live_east['id'], "name": "New East"}),
    cmd('material', {"rooms": [live_west['id']], "finish": "carpet"}),
    cmd('material', {"rooms": [live_east['id']], "finish": "wood"}),
    INSPECT_RR, INSPECT_AB,
]
rr = st_go(renamed, "rename the new rooms")
# The remodel's own inspect is nth 0; the renamed live rooms are nth 1, asBuilt nth 2.
if room_sig(rr, 1) != [(live_west['id'], 'New West', 'carpet', 21.84,
                        json.dumps(live_west['polygon'], sort_keys=True)),
                       (live_east['id'], 'New East', 'wood', 53.04,
                        json.dumps(live_east['polygon'], sort_keys=True))]:
    fail(f"the live rooms are the renamed new ones: {room_sig(rr, 1)}")
if room_sig(rr, 2) != pre_sig:
    fail(f"asBuilt gives the rooms of before the first mark, ids, names, finishes and areas: {room_sig(rr, 2)} != {pre_sig}")
if room_areas(rr, 2) != [29.64, 45.24]:
    fail(f"asBuilt areas are 45.24 and 29.64, not the After areas: {room_areas(rr, 2)}")
print("ok: asBuilt keeps the rooms of before the mark; the After rooms are renamed freely")

# 2. build3d asBuilt has the digest of before the first mark, and sees the demolished wall, not the new one.
if digest_of(renamed, "asBuilt digest, after the remodel", DIGEST_AB) != pre_digest:
    fail("build3d stage asBuilt has the digest of before the first mark")
if digest_of(renamed, "After digest, after the remodel") == pre_digest:
    fail("the After digest differs from the as-built one (control)")
hits = probe_hits(renamed, [[6, 4, 1], [3, 4, 1]], "asBuilt probes", stage="asBuilt")
if not (isinstance(hits[0], dict) and hits[0].get('id') == 'w4' and hits[0].get('part') == 'wall') or hits[1] is not None:
    fail(f"asBuilt: the demolished wall stands, the new wall is not there: {hits}")
hits = probe_hits(renamed, [[6, 4, 1], [3, 4, 1]], "After probes")
if hits[0] is not None or not (isinstance(hits[1], dict) and hits[1].get('id') == 'w5'):
    fail(f"After: the new wall stands, the demolished one is gone: {hits}")
# Incremental and fresh asBuilt builds agree, and an After build in between does not mix the caches.
rr = st_go(renamed + [DIGEST_AB, DIGEST, cmd('build3d', {"digest": True, "stage": "asBuilt", "incremental": True}),
                      cmd('build3d', {"digest": True, "incremental": True})],
           "asBuilt, After, incremental asBuilt")
digests = [reply_with(rr, 'digest', i)['digest'] for i in range(4)]
if digests[0] != pre_digest or digests[2] != pre_digest or digests[1] == digests[0] or digests[3] != digests[1]:
    fail(f"incremental asBuilt is the fresh asBuilt, and After stays After: {digests}")
print("ok: build3d asBuilt is the house of before the mark, fresh and incremental")

# 3. A gable roof house: the long south wall demolished and set 1 m further out; asBuilt keeps the old roof.
ROOF_HOUSE = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
              cmd('roofauto', {"style": "gable", "pitch": 6,
                               "walls": [{"wall": "w1", "roof": "gable"}, {"wall": "w3", "roof": "gable"}]}),
              'roomdetect {}']
roof_before = st_go(ROOF_HOUSE + [INSPECT_RR, DIGEST], "gable house, before the mark")
roofs_before = objects_named(inspected(roof_before), 'roofs', 'roofs')
if len(roofs_before) != 1 or not roofs_before[0].get('planes'):
    fail(f"the gable house has one roof with planes: {roofs_before}")
def roof_sig(rows, nth=-1):
    return json.dumps(objects_named(inspected(rows, nth), 'roofs', 'roofs'), sort_keys=True)
roof_pre_digest = reply_with(roof_before, 'digest')['digest']
# Demolish the long south wall w0 and draw a new south side 1 m further out, closing the footprint.
roof_remodel = ROOF_HOUSE + [cmd('arch.status', {"ids": ["w0"], "status": "demolish"}),
                             cmd('wall', {"points": [[0, 0], [0, -1], [10, -1], [10, 0]], "thickness": 0.2}),
                             'roofauto {}', 'roomdetect {}', INSPECT_RR, INSPECT_AB]
rr = st_go(roof_remodel, "south wall demolished and set 1 m out, roof made again")
if roof_sig(rr, 1) != roof_sig(roof_before):
    fail(f"asBuilt keeps the roof of before the mark: {roof_sig(rr, 1)[:300]} != {roof_sig(roof_before)[:300]}")
if digest_of(roof_remodel, "roof house asBuilt digest", DIGEST_AB) != roof_pre_digest:
    fail("the roof house asBuilt digest is the digest of before the first mark")
if digest_of(roof_remodel, "roof house After digest") == roof_pre_digest:
    fail("the roof house After digest differs from the as-built one (control)")
hits = probe_hits(roof_remodel, [[5, 0, 1], [5, -1, 1]], "roof house asBuilt probes", stage="asBuilt")
if not (isinstance(hits[0], dict) and hits[0].get('id') == 'w0') or hits[1] is not None:
    fail(f"asBuilt: the old south wall stands, the new side is not there: {hits}")
hits = probe_hits(roof_remodel, [[5, 0, 1], [5, -1, 1]], "roof house After probes")
if hits[0] is not None or hits[1] is None:
    fail(f"After: the new south side stands, the demolished wall is gone: {hits}")
print("ok: a demolished long wall and its roof come back in asBuilt")

# 4. An existing wall moved after the remodel began: both the as-built and the After rooms follow it.
#    The south wall w0 moves 1 m north, so every room loses 1 m of height in both states.
moved = renamed + [cmd('arch.wall.move', {"id": "w0", "distance": 1}), INSPECT_RR, INSPECT_AB]
rr = st_go(moved, "south wall w0 moved by 1 after the remodel")
# The last two replies are the live and the as-built rooms of the moved house.
if room_areas(rr, -1) != [25.84, 39.44]:
    fail(f"asBuilt follows the moved wall: west 5.8 x 6.8 = 39.44, east 3.8 x 6.8 = 25.84: {room_areas(rr, -1)}")
if room_areas(rr, -2) != [19.04, 46.24]:
    fail(f"the After rooms follow the moved wall: 2.8 x 6.8 = 19.04, 6.8 x 6.8 = 46.24: {room_areas(rr, -2)}")
if sorted((s[1], s[2]) for s in room_sig(rr, -1)) != [('A', 'wood'), ('B', 'tile')]:
    fail(f"the as-built rooms keep their names and finishes when the wall moves: {room_sig(rr, -1)}")
# Against houses drawn that way from the start.
control_ab = st_go([cmd('wall', {"points": [[0, 1], [10, 1], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
                    cmd('wall', {"points": [[6, 1], [6, 8]], "thickness": 0.2}), 'roomdetect {}', INSPECT_RR],
                   "control, south wall at y = 1 from the start")
if sorted((round(r['interiorArea'], 4), json.dumps(r['polygon'], sort_keys=True)) for r in rooms_of(control_ab)) != \
        sorted((s[3], s[4]) for s in room_sig(rr, -1)):
    fail("the as-built rooms after the move are the rooms of a house drawn at y = 1")
control_after = st_go([cmd('wall', {"points": [[0, 1], [10, 1], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
                       cmd('wall', {"points": [[3, 1], [3, 8]], "thickness": 0.2}), 'roomdetect {}', INSPECT_RR],
                      "control, south wall at y = 1 and a wall at x = 3 from the start")
if sorted((round(r['interiorArea'], 4), json.dumps(r['polygon'], sort_keys=True)) for r in rooms_of(control_after)) != \
        sorted((round(r['interiorArea'], 4), json.dumps(r['polygon'], sort_keys=True)) for r in rooms_of(rr, -2)):
    fail("the After rooms after the move are the rooms of a house drawn that way from the start")
# Undo and redo of the move take both states with them.
rr = st_go(moved + ['undo {}', INSPECT_AB, 'redo {}', INSPECT_AB], "undo and redo the move")
if room_areas(rr, -2) != [29.64, 45.24] or room_areas(rr, -1) != [25.84, 39.44]:
    fail(f"undo restores the as-built rooms, redo moves them again: {room_areas(rr, -2)}, {room_areas(rr, -1)}")
print("ok: both states follow an existing wall that moves after the remodel")

# 5. A thicker existing wall takes from both rooms in both states; editing a live room leaves asBuilt alone.
rr = st_go(moved + [cmd('wall.edit', {"id": "w0", "thickness": 0.3}), INSPECT_RR, INSPECT_AB],
           "south wall w0 thicker after the remodel")
if room_areas(rr, -1) != [25.65, 39.15] or room_areas(rr, -2) != [18.9, 45.9]:
    fail(f"both states take 0.05 off the inside: asBuilt {room_areas(rr, -1)}, After {room_areas(rr, -2)}")
live_west = room_by_x(rr, 2.0, -2)
rr = st_go(moved + [cmd('wall.edit', {"id": "w0", "thickness": 0.3}), INSPECT_AB,
                    cmd('room.edit', {"id": live_west['id'], "name": "Renamed West", "ceilingHeight": 3.1}),
                    INSPECT_AB], "edit a live room")
if room_sig(rr, -2) != room_sig(rr, -1) or any(s[1] == 'Renamed West' for s in room_sig(rr, -1)):
    fail(f"editing a live room does not rename an as-built room: {room_sig(rr, -1)}")
print("ok: thickness and a live room edit leave the as-built rooms to themselves")

# 6. The as-built roof follows an existing wall that moves: the north wall goes 1 m further out,
#    so the kept roof is made again over the larger footprint, while the live roof stays as it
#    was — its south wall is demolished, so the After outline is open and the roof is kept.
rr = st_go(ROOF_HOUSE + [cmd('arch.status', {"ids": ["w0"], "status": "demolish"}),
                         cmd('arch.wall.move', {"id": "w2", "distance": 1}), INSPECT_RR, INSPECT_AB],
           "north wall 1 m further in, south wall demolished")
if roof_sig(rr, -1) == roof_sig(roof_before):
    fail("the as-built roof follows the moved north wall")
if roof_sig(rr, -2) != roof_sig(roof_before):
    fail(f"the live roof stays, its south wall being demolished: {roof_sig(rr, -2)[:200]}")
print("ok: the as-built roof follows an existing wall that moves")

# 7. render takes stage: asBuilt renders the house of before the mark, After renders the new one.
CAM = {"kind": "full", "eye": [5.0, 4.0, 7.0], "target": [5.0, 4.0, 0.0], "fov": 50}
ab_png, after_png, pre_png = (os.path.join(TMP, n) for n in ('asbuilt.png', 'after.png', 'pre.png'))
rr = st_go(renamed + [cmd('render', {"path": ab_png, "size": [96, 72], "camera": CAM, "sun": False, "stage": "asBuilt"}),
                      cmd('render', {"path": after_png, "size": [96, 72], "camera": CAM, "sun": False})],
           "render asBuilt and After")
if len(renders(rr)) != 2:
    fail(f"two render replies: {json.dumps(rr)[-600:]}")
rr = st_go(ST_HOUSE + [cmd('render', {"path": pre_png, "size": [96, 72], "camera": CAM, "sun": False})],
           "render the house before any mark")
if len(renders(rr)) != 1:
    fail(f"one render reply for the pre-mark house: {json.dumps(rr)[-600:]}")
for path in (ab_png, after_png, pre_png):
    if not os.path.exists(path) or png(path)[:2] != (96, 72):
        fail(f"render wrote a 96 x 72 picture at {path}")
if open(ab_png, 'rb').read() == open(after_png, 'rb').read():
    fail("render asBuilt and render After draw different houses")
if open(ab_png, 'rb').read() != open(pre_png, 'rb').read():
    fail("render asBuilt of the remodelled house is the render of the house before the first mark")
print("ok: render takes stage")

# 8. Save and open: the same answers. A drawing without marks has no new field.
dxf = os.path.join(TMP, 'asbuilt.dxf')
rc, rr, so, se = run(renamed + [INSPECT_AB], save=dxf, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"saving the remodelled house: {' | '.join(errors(se)) or se[-400:]}")
if b'"as_built"' not in open(dxf, 'rb').read():
    fail("a marked drawing saves its as-built part")
# Compare the reopened house with the one captured before saving (section 1).
rc, rr, so, se = run([INSPECT_RR, INSPECT_AB, DIGEST_AB], file=dxf, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"opening the remodelled house: {' | '.join(errors(se)) or se[-400:]}")
if room_areas(rr, 0) != [21.84, 53.04] or room_sig(rr, 1) != pre_sig:
    fail(f"the reopened house gives the live and the as-built rooms: {room_areas(rr, 0)}, {room_sig(rr, 1)} != {pre_sig}")
if reply_with(rr, 'digest')['digest'] != pre_digest:
    fail("the reopened house gives the as-built digest of before the mark")
plain = os.path.join(TMP, 'plain.dxf')
rc, rr, so, se = run(ST_HOUSE, save=plain, expect_ok=False)
if rc != 0 or errors(se) or b'"as_built"' in open(plain, 'rb').read() or b'"statuses"' in open(plain, 'rb').read():
    fail("an unmarked drawing writes no as_built and no statuses field")
print("ok: save and open keep the as-built house; unmarked drawings gain no field")

# 9. First mark, second mark, all at once, undo over the first mark, last mark taken away.
rr = st_go(ST_HOUSE + [MARK_W4, MARK_W4, NEW_WALL, 'roomdetect {}', INSPECT_AB], "mark W twice, then remodel")
if room_areas(rr) != [29.64, 45.24]:
    fail(f"marking the same wall twice does not reset the as-built rooms: {room_areas(rr)}")
rr = st_go(ST_HOUSE + [cmd('arch.status', {"ids": "all", "status": "demolish"}), INSPECT_AB],
           "all marks at once")
if room_areas(rr) != [29.64, 45.24]:
    fail(f"all marks at once keep the rooms of before them: {room_areas(rr)}")
rr = st_go(ST_HOUSE + [MARK_W4, INSPECT_AB, 'undo {}', INSPECT_AB, 'redo {}', INSPECT_AB],
           "undo over the first mark")
if room_areas(rr, 0) != [29.64, 45.24] or room_areas(rr, 1) != [29.64, 45.24]:
    fail(f"undo and redo over the first mark: {room_areas(rr, 0)}, {room_areas(rr, 1)}")
if not inspected(rr, 1).get('note'):
    fail(f"after undoing the first mark, asBuilt is the drawing as it is, with a note: {inspected(rr, 1).get('note')!r}")
rr = st_go(ST_HOUSE + [MARK_W4, cmd('arch.status', {"ids": ["w4"], "status": "none"}), INSPECT_AB],
           "take the last mark away")
if room_areas(rr) != [29.64, 45.24] or not inspected(rr).get('note'):
    fail(f"taking the last mark away drops the as-built part and says so: {inspected(rr).get('note')!r}")
cleared = os.path.join(TMP, 'cleared.dxf')
rc, rr, so, se = run(ST_HOUSE + [MARK_W4, cmd('arch.status', {"ids": ["w4"], "status": "none"})], save=cleared, expect_ok=False)
if rc != 0 or errors(se) or b'"as_built"' in open(cleared, 'rb').read():
    fail("a drawing whose last mark is taken away writes no as_built field")
# An existing mark set to existing is still a mark: the as-built part stays.
rr = st_go(ST_HOUSE + [MARK_W4, cmd('arch.status', {"ids": ["w4"], "status": "existing"}), INSPECT_AB], "demolish back to existing")
if inspected(rr).get('note') or room_areas(rr) != [29.64, 45.24]:
    fail(f"a drawing still holding a mark keeps its as-built part: {inspected(rr).get('note')!r}")
print("ok: first mark, second mark, all at once, undo, last mark away")

# 10. Copy and paste do not take the as-built rooms with them.
base = st_go(setup + [MARK_W4, ST_INSPECT], "before copying a wall")
handle = by_id(objects_named(inspected(base), 'walls', 'walls'), 'w4', 'house H walls')['handle']
rr = st_go(setup + [MARK_W4, cmd('copy', {"handles": [handle], "delta": [20.0, 0.0]}), INSPECT_AB],
           "copy a demolished wall")
if room_sig(rr) != pre_sig:
    fail(f"copying a demolished wall leaves the as-built rooms: {room_sig(rr)}")
rr = st_go(setup + [MARK_W4, cmd('copyclip', {"handles": [handle]}), 'new {}', cmd('pasteclip', {"at": [20.0, 0.0]}),
                    ST_INSPECT, INSPECT_RR, INSPECT_AB], "paste a demolished wall into a new drawing")
if st_wall_status(rr, 0) != {'w0': 'demolish'}:
    fail(f"the pasted wall is demolished: {st_wall_status(rr, 0)}")
if objects_named(inspected(rr, 2), 'rooms', 'rooms') != objects_named(inspected(rr, 1), 'rooms', 'rooms'):
    fail("the pasted drawing has no rooms to keep: asBuilt is the drawing as it is")
print("ok: copy and paste leave the as-built part where it belongs")

# 11. The kept rooms are not counted anywhere else: the After digest and the above-grade area are those
#     of a house drawn with the new wall from the start.
control = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
           cmd('wall', {"points": [[3, 0], [3, 8]], "thickness": 0.2}), 'roomdetect {}']
# The renamed house's live rooms are carpet (west) and wood (east); the control takes the
# same finishes so the comparison is about the kept rooms, not about the finishes. The
# digests themselves are not compared: roomdetect hands out ids in detection order, and the
# marked house keeps the old rooms' ids, so floor owners differ by id alone.
control_inspect = st_go(control + [INSPECT_RR], "control, before finishes")
control = control + [cmd('material', {"rooms": [room_by_x(control_inspect, 2.0)['id']], "finish": "carpet"}),
                     cmd('material', {"rooms": [room_by_x(control_inspect, 8.0)['id']], "finish": "wood"})]
marked_scene = st_go(renamed + [DIGEST], "marked scene")
control_scene = st_go(control + [DIGEST], "control scene")
for key in ('meshes', 'triangles', 'parts'):
    if marked_scene[-1].get(key) != control_scene[-1].get(key):
        fail(f"the After scene of a remodelled house is the scene of a house drawn that way from the start ({key}): "
             f"{marked_scene[-1].get(key)} != {control_scene[-1].get(key)}")
if probe_hits(renamed, [[2, 4, 1], [3, 4, 1]], "marked probes")[1].get('part') != 'wall' \
        or probe_hits(control, [[2, 4, 1], [3, 4, 1]], "control probes")[1].get('part') != 'wall':
    fail("the new wall probes as a wall in both houses")
rr = st_go(renamed + [cmd('arch.inspect', {"levels": True})], "above-grade area, marked")
marked_grade = inspected(rr).get('aboveGradeArea')
rr = st_go(control + [cmd('arch.inspect', {"levels": True})], "above-grade area, control")
if marked_grade != inspected(rr).get('aboveGradeArea'):
    fail(f"the above-grade area reads the After rooms: {marked_grade} != {inspected(rr).get('aboveGradeArea')}")
if len(rooms_of(st_go(renamed + [INSPECT_RR], "live rooms count"))) != 2:
    fail("the live rooms are two, not the kept two as well")
print("ok: kept rooms count nowhere but asBuilt")

# 12. Hostile: unknown stage words, wrong kinds, and asBuilt with no marks.
def refused_stage(bad, words, what):
    rc, rr, so, se = run(ST_HOUSE + [bad], expect_ok=False)
    errs = errors(se)
    if len(errs) != 1 or any(w.lower() not in errs[0].lower() for w in words):
        fail(f"{what}: refused with one message naming {words}: {errs or se[-300:]}")
    return errs[0]

refused_stage(cmd('arch.inspect', {"rooms": True, "stage": "demolished"}), ['demolished'], "inspect stage demolished")
refused_stage(cmd('arch.inspect', {"rooms": True, "stage": 3}), ['stage'], "inspect stage 3")
refused_stage(cmd('arch.inspect', {"rooms": True, "stage": True}), ['stage'], "inspect stage true")
refused_stage(cmd('build3d', {"digest": True, "stage": "future"}), ['future'], "build3d stage future")
refused_stage(cmd('render', {"size": [32, 24], "stage": "future"}), ['future'], "render stage future")
rr = st_go(ST_HOUSE + [INSPECT_AB, DIGEST_AB, DIGEST], "asBuilt with no marks")
if room_areas(rr) != [29.64, 45.24] or not inspected(rr).get('note'):
    fail(f"asBuilt with no marks gives the drawing as it is, with a note: {inspected(rr).get('note')!r} {room_areas(rr)}")
if inspected(rr).get('stage') != 'asBuilt':
    fail(f"asBuilt with no marks still says which stage it answered: {inspected(rr).get('stage')!r}")
if reply_with(rr, 'digest', 0)['digest'] != reply_with(rr, 'digest', 1)['digest']:
    fail("build3d asBuilt with no marks is the build3d of the drawing as it is")
rr = st_go(ST_HOUSE + [cmd('arch.inspect', {"rooms": True, "stage": "after"}), INSPECT_RR], "stage after")
if room_sig(rr, 0) != room_sig(rr, 1) or inspected(rr, 0).get('note'):
    fail(f"stage after is the drawing as it stands, with no note: {room_sig(rr, 0)}")
print("ok: hostile stages are refused; asBuilt with no marks is the drawing as it is, with a note")

# 13. Move every wall by 100: the kept rooms and the live rooms go with them. The as-built
#     digest is the digest of the same house moved the same way without any mark.
handles = st_wall_handles(setup)
MOVE_ALL = cmd('move', {"handles": [handles[w] for w in ('w0', 'w1', 'w2', 'w3', 'w4')], "delta": [100, 0]})
rr = st_go(setup + [MARK_W4, MOVE_ALL, INSPECT_RR, INSPECT_AB], "mark W, move every wall by 100")
if room_areas(rr, -2) != [29.64, 45.24] or room_areas(rr, -1) != [29.64, 45.24]:
    fail(f"both states keep their areas after a move of every wall: live {room_areas(rr, -2)}, asBuilt {room_areas(rr, -1)}")
if round(max(p[0] for p in room_by_x(rr, 108.0, -1)['polygon']), 4) != 109.9 or \
        round(min(p[0] for p in room_by_x(rr, 102.0, -1)['polygon']), 4) != 100.1:
    fail(f"the as-built rooms stand at the moved walls, not at 5.9 and 9.9: {room_sig(rr, -1)}")
if sorted((s[1], s[2]) for s in room_sig(rr, -1)) != [('A', 'wood'), ('B', 'tile')]:
    fail(f"the moved as-built rooms keep names and finishes: {room_sig(rr, -1)}")
if sorted((round(p[0] - 100.0, 4), round(p[1], 4)) for s in room_sig(rr, -1) for p in json.loads(s[4])) != \
        sorted((round(p[0], 4), round(p[1], 4)) for s in pre_sig for p in json.loads(s[4])):
    fail(f"the as-built polygons are the pre-mark ones, shifted by 100: {room_sig(rr, -1)} != {pre_sig}")
control_moved = st_go(setup + [MOVE_ALL, DIGEST], "the same house moved, no mark")
if digest_of(setup + [MARK_W4, MOVE_ALL], "asBuilt digest after a move of every wall", DIGEST_AB) != \
        reply_with(control_moved, 'digest')['digest']:
    fail("build3d asBuilt after a move of every wall is the digest of the house moved the same way, unmarked")
print("ok: moving every wall takes the kept rooms with it")

# 14. Rotate every wall: the kept house turns with the live one.
ROTATE_ALL = cmd('rotate', {"handles": [handles[w] for w in ('w0', 'w1', 'w2', 'w3', 'w4')], "base": [5, 4], "angle": 30})
rr = st_go(setup + [MARK_W4, ROTATE_ALL, INSPECT_RR, INSPECT_AB], "mark W, rotate every wall by 30")
if room_areas(rr, -1) != [29.64, 45.24] or sorted((s[1], s[2]) for s in room_sig(rr, -1)) != [('A', 'wood'), ('B', 'tile')]:
    fail(f"the as-built rooms turn with the walls, names and finishes kept: {room_sig(rr, -1)}")
control_turned = st_go(setup + [ROTATE_ALL, DIGEST], "the same house turned, no mark")
if digest_of(setup + [MARK_W4, ROTATE_ALL], "asBuilt digest after a turn", DIGEST_AB) != \
        reply_with(control_turned, 'digest')['digest']:
    fail("build3d asBuilt after a turn is the digest of the house turned the same way, unmarked")
print("ok: turning every wall takes the kept rooms with it")

# 15. Mirror every wall with erase across the y axis: the kept house is the mirror image.
MIRROR_ALL = cmd('mirror', {"handles": [handles[w] for w in ('w0', 'w1', 'w2', 'w3', 'w4')], "p1": [0, 0], "p2": [0, 1], "erase": True})
rr = st_go(setup + [MARK_W4, MIRROR_ALL, INSPECT_RR, INSPECT_AB], "mark W, mirror every wall")
if room_by_x(rr, -2.0, -1).get('name') != 'A' or room_by_x(rr, -8.0, -1).get('name') != 'B':
    fail(f"mirrored, A is on the east side and B on the west: {room_sig(rr, -1)}")
control_mirrored = st_go(setup + [MIRROR_ALL, DIGEST], "the same house mirrored, no mark")
if digest_of(setup + [MARK_W4, MIRROR_ALL], "asBuilt digest after a mirror", DIGEST_AB) != \
        reply_with(control_mirrored, 'digest')['digest']:
    fail("build3d asBuilt after a mirror is the digest of the house mirrored the same way, unmarked")
print("ok: mirroring every wall takes the kept rooms with it")

# 16. A manual roof goes with a move of every wall too, not only an automatic one.
MANUAL_HOUSE = [cmd('wall', {"points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": True, "thickness": 0.2}),
                cmd('wall', {"points": [[3, 0], [3, 4]], "thickness": 0.2}),
                'roomdetect {}',
                cmd('roofplane', {"polygon": [[0, 0], [6, 0], [6, 4], [0, 4], [0, 0]], "baseEdge": [0, 0, 6, 0], "pitch": 6})]
manual_handles = st_wall_handles(MANUAL_HOUSE)
roof_handle = objects_named(inspected(st_go(MANUAL_HOUSE + [INSPECT_RR], "manual house")), 'roofs', 'roofs')[0]['handle']
MANUAL_MOVE = cmd('move', {"handles": [manual_handles[w] for w in ('w0', 'w1', 'w2', 'w3', 'w4')] + [roof_handle], "delta": [100, 0]})
rr = st_go(MANUAL_HOUSE + [cmd('arch.status', {"ids": ["w4"], "status": "demolish"}), MANUAL_MOVE, INSPECT_RR, INSPECT_AB],
           "manual roof, mark, move every wall by 100")
if not objects_named(inspected(rr, -2), 'roofs', 'roofs')[0].get('manual'):
    fail(f"the live roof is the manual one: {objects_named(inspected(rr, -2), 'roofs', 'roofs')}")
if roof_sig(rr, -1) != roof_sig(st_go(MANUAL_HOUSE + [MANUAL_MOVE, INSPECT_RR], "manual roof, moved, no mark")):
    fail("the as-built manual roof is the manual roof of the house moved the same way, unmarked")
if not all(p[0] > 50.0 for r in objects_named(inspected(rr, -1), 'roofs', 'roofs') for plane in r['planes'] for p in plane['ring']):
    fail(f"the as-built manual roof stands at the moved walls: {roof_sig(rr, -1)[:300]}")
print("ok: a manual roof goes with a move of every wall in asBuilt")

# 17. A copy of every wall takes no kept rooms along: asBuilt rooms are still the house of
#     before the mark. (The copied demolished wall itself is in the AsBuilt stage, as every
#     demolished wall is, so the digest is not the pre-mark one — the rooms are the point.)
rr = st_go(setup + [MARK_W4, cmd('copy', {"handles": [handles[w] for w in ('w0', 'w1', 'w2', 'w3', 'w4')], "delta": [100, 0]}),
                    INSPECT_AB], "mark W, copy every wall by 100")
if room_sig(rr, 0) != pre_sig:
    fail(f"a copy leaves the as-built rooms where they were: {room_sig(rr, 0)} != {pre_sig}")
print("ok: a copy takes no kept rooms along")

# 18. Moving some walls — one existing wall by its handle — stays right in both states.
rr = st_go(setup + [MARK_W4, cmd('move', {"handles": [handles['w1']], "delta": [-1, 0]}), INSPECT_RR, INSPECT_AB],
           "mark W, move only the east wall west by 1")
if round(room_by_x(rr, 8.0, -2)['interiorArea'], 4) != 21.84 or round(room_by_x(rr, 2.0, -2)['interiorArea'], 4) != 45.24:
    fail(f"the live rooms follow the one wall: {room_areas(rr, -2)}")
if round(room_by_x(rr, 8.0, -1)['interiorArea'], 4) != 21.84 or round(room_by_x(rr, 2.0, -1)['interiorArea'], 4) != 45.24:
    fail(f"the as-built rooms follow the one wall: {room_areas(rr, -1)}")
print("ok: moving one wall by its handle stays right in both states")

# 19. Scale keeps its size refusal for building parts, kept rooms included: nothing moves.
rc, rr, so, se = run(setup + [MARK_W4, cmd('scale', {"handles": [handles[w] for w in ('w0', 'w1', 'w2', 'w3', 'w4')], "base": [0, 0], "factor": 2.0}), INSPECT_AB], expect_ok=False)
if rc != 0 or len(errors(se)) != 1 or 'keep their size' not in errors(se)[0].lower():
    fail(f"scaling building parts is refused: {errors(se) or se[-300:]}")
if room_sig(rr) != pre_sig:
    fail(f"a refused scale leaves the as-built rooms: {room_sig(rr)}")
print("ok: a refused scale moves nothing in either state")

# 20. Paint is kept with the kept rooms and roofs. The floor of the east room is red before the
#     mark; after the remodel the same surface key names a different room, painted green live.
#     The as-built digest is still the red one.
PAINTED = setup + [cmd('paint.material', {"target": f"room/{east_id}/floor", "material": "#ff0000", "scope": "component"})]
pre_paint = st_go(PAINTED + [INSPECT_RR, DIGEST], "paint the east floor red, before the mark")
pre_paint_digest = reply_with(pre_paint, 'digest')['digest']
if pre_paint_digest == pre_digest:
    fail("painting the floor changes the digest (control: the paint took)")
live_rooms = st_go(PAINTED + [MARK_W4, NEW_WALL, 'roomdetect {}', INSPECT_RR], "remodel, new rooms")
live_east_id = room_by_x(live_rooms, 8.0)['id']
rr = st_go(PAINTED + [MARK_W4, NEW_WALL, 'roomdetect {}',
                      cmd('paint.material', {"target": f"room/{live_east_id}/floor", "material": "#00ff00", "scope": "component"}),
                      DIGEST_AB, DIGEST], "repaint the live east floor green")
if reply_with(rr, 'digest', 0)['digest'] != pre_paint_digest:
    fail(f"asBuilt keeps the red floor paint of before the mark: {reply_with(rr, 'digest', 0)['digest']} != {pre_paint_digest}")
if reply_with(rr, 'digest', 1)['digest'] == pre_paint_digest:
    fail("the live digest changed with the green paint (control)")
# The same for a roof: red before the mark, green on the rebuilt live roof.
PAINTED_ROOF = ROOF_HOUSE + [cmd('paint.material', {"target": "roof/r0", "material": "#ff0000", "scope": "component"})]
pre_roof = st_go(PAINTED_ROOF + [DIGEST], "paint the roof red, before the mark")
rr = st_go(PAINTED_ROOF + [cmd('arch.status', {"ids": ["w0"], "status": "demolish"}),
                           cmd('paint.material', {"target": "roof/r0", "material": "#00ff00", "scope": "component"}),
                           DIGEST_AB, DIGEST], "repaint the live roof green")
if reply_with(rr, 'digest', 0)['digest'] != reply_with(pre_roof, 'digest')['digest']:
    fail("asBuilt keeps the red roof paint of before the mark")
if reply_with(rr, 'digest', 1)['digest'] == reply_with(pre_roof, 'digest')['digest']:
    fail("the live roof digest changed with the green paint (control)")
print("ok: asBuilt keeps the paints of its rooms and roofs")
print("PASS 03")
