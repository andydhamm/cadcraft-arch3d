#!/usr/bin/env python3
# The joists of the floors. A house of two storeys on a stem wall, an inside wall under the upper floor and stairs up to
# it: `framing {"enabled": true}` lays joists of a real size at the height of what is under them (a plate on the stem
# wall; the plates of the lower walls, which end at the joists), laps them over the inside wall and frames the hole of the
# stairs with double joists and headers. `room.framing` turns the joists of one room, `wall.framing {bearing}` says what
# carries them, `{balloon}` runs studs through the floor. A house without a foundation is framed and named; a slab has
# no joists; the pieces reach glTF and IFC; a drawing without framing exports what it did.
# A stub fails: joists between the inner faces of the walls, lower walls up to the floor over them, one rim round a
# stair, settings that are stored but change no piece.
# needs: framing-floors
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')).read())

RING = [[0, 0], [10, 0], [10, 8], [0, 8]]


def house(foundation="stem"):
    out = [
        cmd('wall', {"points": RING, "closed": True, "thickness": 0.2, "exterior": True, "height": 2.7}),          # w0 to w3
        cmd('wall', {"points": [[0, 4], [10, 4]], "thickness": 0.12, "exterior": False, "height": 2.7}),            # w4
        cmd('level', {"above": 0, "name": "Upper"}),
        cmd('wall', {"points": RING, "closed": True, "thickness": 0.2, "exterior": True, "height": 2.4, "level": "Upper"}),  # w5 to w8
        cmd('wall', {"points": [[6, 0], [6, 8]], "thickness": 0.12, "exterior": False, "height": 2.4, "level": "Upper"}),    # w9
        cmd('roomdetect', {"level": 0}), cmd('roomdetect', {"level": "Upper"}),
        cmd('stair', {"start": [1.0, 5.2], "direction": 0, "width": 1.0, "fromLevel": 0, "toLevel": "Upper"}),
    ]
    return out + ([cmd('foundation', {"type": foundation})] if foundation else [])


ON = cmd('framing', {"enabled": True})
LIST = cmd('arch.inspect', {"framing": True, "members": True, "rooms": True})


def framing_of(cmds, what):
    rc, rr, so, se = run(cmds, expect_ok=False)
    if rc != 0 or errors(se):
        fail(f"{what}: refused: {' | '.join(errors(se)[:3]) or se[-400:]}")
    r = reply_with(rr, 'framing', what=what)
    f = r['framing']
    f['rooms'] = r['rooms']
    if f.get('truncated'):
        fail(f"{what}: a small house's list of pieces is whole")
    return f


def of_level(f, level, role=None):
    ids = {r['id'] for r in f['rooms'] if r['level'] == level}
    return [m for m in f['memberList'] if m['id'].split('/')[0] in ids and '-' not in m['id'].split('/')[0] and (role is None or m['role'] == role)]


def near(a, b):
    return abs(a - b) < 1e-6


# 1. Sizes and heights: 2x10 in a floor 0.3 thick, on a plate on the stem wall and on the walls below.
f = framing_of(house() + [ON, LIST], "a framed house")
floors = {l['level']: l for l in f['floorFraming']}
if set(floors) != {0, 1} or any(l['joistSize'] != '2x10' or not near(l['joistSpacing'], 0.4064) for l in floors.values()):
    fail(f"two floors of 2x10, 16 in apart: {f['floorFraming']}")
if not (near(floors[0]['bottom'], -0.253) and near(floors[0]['top'], -0.018) and near(floors[1]['bottom'], 2.447)):
    fail(f"the joists lie under the boards of the floor, over a plate on the stem wall: {f['floorFraming']}")
if f['joistSize'] is not None or not near(f['deckThickness'], 0.018):
    fail(f"no size is asked for: each floor has the deepest that fits: {f['joistSize']} {f['deckThickness']}")
joists = {level: of_level(f, level, 'joist') for level in (0, 1)}
if len(joists[0]) < 15 or len(joists[1]) < 40 or any(m['size'] != '2x10' for m in joists[0] + joists[1]):
    fail(f"joists of a real size under both floors: {len(joists[0])} {len(joists[1])}")
if len([m for m in f['memberList'] if m['role'] == 'sillPlate']) != 4:
    fail("one plate on the stem wall under each outside wall")
if max(m['length'] for m in joists[1]) > 4.3 or min(m['length'] for m in joists[0]) < 7.5:
    fail("the upper joists are cut over the inside wall, the lower ones run from side to side")
print("ok: real sizes, on the foundation and on the walls below")

# 2. The lower walls end at the joists: their studs are shorter than those of a house with one storey.
one = framing_of(house()[:2] + [ON, LIST], "one storey")
studs = lambda g, w: [m['length'] for m in g['memberList'] if m['id'].startswith(f'{w}/stud@')]
if not (near(max(studs(f, 'w1')), 2.447 - 3 * 0.038) and near(max(studs(one, 'w1')), 2.7 - 3 * 0.038) and near(max(studs(f, 'w4')), max(studs(f, 'w1')))):
    fail(f"walls under a floor end at its joists, inside and outside: {max(studs(f, 'w1'))} {max(studs(one, 'w1'))} {max(studs(f, 'w4'))}")
if by_id(f['wallFraming'], 'w4', 'x') if any(w['id'] == 'w4' for w in f['wallFraming']) else None:
    fail("w4 has nothing of its own")
# It carries joists, so a door in it gets a header on edge; with bearing false it carries none.
door = cmd('door', {"wall": "w4", "offset": 5.0, "width": 0.9, "height": 2.05})
header = lambda g: [m['size'] for m in g['memberList'] if m['id'].startswith('w4/header@')]
if header(framing_of(house() + [door, ON, LIST], "a door in it")) != ['2x8'] * 2:
    fail("over a door in a wall that carries joists the header is two 2x8")
free = framing_of(house() + [door, ON, cmd('wall.framing', {"ids": ["w4"], "bearing": False}), LIST], "a wall that carries nothing")
if header(free) != ['2x4'] or max(m['length'] for m in of_level(free, 1, 'joist')) < 7.5:
    fail("said to carry nothing, joists run over it from side to side")
print("ok: walls end at the joists; an inside wall carries them where they would run free too far, or when it is said")

# 3. The hole of the stairs.
trimmers, headers = of_level(f, 1, 'trimmer'), of_level(f, 1, 'header')
if len(headers) != 4 or len({m['id'].split('@')[1].split(',')[0] for m in trimmers}) != 4:
    fail(f"double joists beside the stairs and double headers at their ends: {trimmers} {headers}")
if not of_level(f, 1, 'blocking'):
    fail("pieces between the joists over the wall that carries them")
print("ok: double joists and headers round the stairs")

# 4. One room of its own.
upper = [r['id'] for r in f['rooms'] if r['level'] == 1 and r.get('type') != 'openBelow']
right = next(r['id'] for r in f['rooms'] if r['id'] in upper and min(p[0] for p in r['polygon']) > 6)
own = {"joistDirection": 0, "joistSpacing": 0.3, "blocking": True}
g = framing_of(house() + [ON, cmd('room.framing', {"ids": [right], **own}), LIST], "one room turned")
row = by_id(g['roomFraming'], right, 'the rooms with framing of their own')
if (row['joistDirection'], row['joistSpacing'], row['blocking'], row['joistSize']) != (0, 0.3, True, '2x10'):
    fail(f"{right} reads back what it was given: {row}")
lengths = lambda g: [m['length'] for m in g['memberList'] if m['id'].startswith(f'{right}/joist@')]
if len(lengths(g)) < 20 or lengths(g) == lengths(f) or not any(m['id'].startswith(f'{right}/floor-blocking@') for m in g['memberList']):
    fail(f"its joists run the other way, closer, with pieces between them: {lengths(g)[:5]}")
left = [r for r in upper if r != right][0]
if [m for m in g['memberList'] if m['id'].startswith(f'{left}/joist@')] == [] or {l['level']: l['joistDirection'] for l in g['floorFraming']}[1] != 90:
    fail("the other rooms keep the way of the floor")
back = framing_of(house() + [ON, cmd('room.framing', {"ids": [right], **own}), cmd('room.framing', {"ids": "all", **{k: None for k in own}}), LIST], "null takes it back")
if back['memberList'] != f['memberList'] or back['roomFraming']:
    fail("null gives every room the house's framing again")
for bad_cmd, says in ((cmd('room.framing', {"blocking": True}), 'ids'), (cmd('room.framing', {"ids": [right], "joistSize": "2x7"}), 'joistSize'),
                      (cmd('room.framing', {"ids": ["r99"], "blocking": True}), 'r99'), (cmd('framing', dict(deckThickness=3)), 'deckThickness')):
    rc, rr, so, se = run(house() + [ON, bad_cmd], expect_ok=False)
    if not was_refused(rc, se) or says not in se:
        fail(f"{bad_cmd} is refused and the message says {says}: {se[-300:]}")
print("ok: room.framing turns one room and reads it back; null takes it back")

# 5. Studs through the floor; a floor on nothing; a slab.
b = framing_of(house() + [ON, cmd('wall.framing', {"ids": ["w0"], "balloon": True}), LIST], "studs through the floor")
if max(studs(b, 'w0')) < 4.5 or studs(b, 'w5') or len([m for m in b['memberList'] if m['role'] == 'ledger']) != 1:
    fail(f"one frame through both storeys, the joists on a ledger: {max(studs(b, 'w0'))}")
bare = framing_of(house(None) + [ON, LIST], "no foundation")
if not any('rests on nothing' in n['note'] for n in bare['notes']) or not of_level(bare, 0, 'joist') or [m for m in bare['memberList'] if m['role'] == 'sillPlate']:
    fail(f"a floor on nothing is framed and named: {bare['notes']}")
slab = framing_of(house("slab") + [ON, LIST], "a slab")
if of_level(slab, 0) or [l['level'] for l in slab['floorFraming']] != [1]:
    fail("a floor on a slab has no joists")
print("ok: studs through the floor, a floor on nothing, a slab")

# 6. glTF and IFC; nothing changes while the frame is off or not shown.
with tempfile.TemporaryDirectory() as tmp:
    at = lambda name: os.path.join(tmp, name)
    run(house() + [cmd('framing', {"show": "house"}), cmd('export', {"path": at('frame.glb')}), cmd('export', {"path": at('frame.ifc')})])
    names = node_names(glb(at('frame.glb'))[0])
    for want in ('joist', 'rim', 'trimmer', 'header', 'blocking', 'sillPlate'):
        if not any(n.startswith('floor-r') and n.endswith(f'-frame-{want}') for n in names):
            fail(f"{want} in the glTF: {[n for n in names if 'floor' in n][:20]}")
    if 'floor-r0-frame-joist' not in open(at('frame.ifc')).read():
        fail("the joists are members in the IFC file")
    run(house() + [cmd('export', {"path": at('plain.glb')})])
    run(house() + [ON, cmd('room.framing', {"ids": "all", "blocking": True}), cmd('export', {"path": at('hidden.glb')})])
    if open(at('plain.glb'), 'rb').read() != open(at('hidden.glb'), 'rb').read():
        fail("a frame that is on but not shown changes nothing in the finished house")
print("ok: the pieces are in glTF and IFC, and only when the frame shows")

# 7. It is a drawing aid.
said = json.dumps([f, free, g, b, bare, slab]).lower()
for word in ('safe', 'strong', 'calculated', 'engineered', 'passes'):
    if word in said:
        fail(f"a reply says {word!r}")
print("PASS")
