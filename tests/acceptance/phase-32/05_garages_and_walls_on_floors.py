#!/usr/bin/env python3
# What a framed floor does under a garage and under inside walls. The floor of a garage is cement, concrete or gravel: a
# house with a garage in line with it has no joist, rim, plate or blocking there, whether the room is of type garage or a
# garage door opens into it, and room.framing refuses it. The floor beside it ends with a rim on a stem wall of its own that
# only the framed house shows; a storey over the garage has its joists. Wood is refused on its floor, cement and gravel are
# taken. An inside wall that runs along the joists stands on two of them side by side, one across them on none.
# A stub fails: joists that stop at the garage's inner faces only, a frame without a stem wall under the joists, a refusal
# without the reason, a second joist that is only a label.
# needs: framing-floors
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')).read())

RING = [[0, 0], [12, 0], [12, 7], [0, 7]]
FLOOR = ('joist', 'rim', 'blocking', 'sillPlate', 'header', 'trimmer', 'ledger')


def house(kind=None, storey=False):
    out = [cmd('wall', {"points": RING, "closed": True, "thickness": 0.2, "exterior": True, "height": 2.7}),       # w0 to w3
           cmd('wall', {"points": [[7, 0], [7, 7]], "thickness": 0.12, "exterior": False, "height": 2.7}),          # w4
           cmd('door', {"wall": "w4", "offset": 5.0, "width": 0.9, "height": 2.05}),                                # o0
           cmd('roomdetect', {})]
    out += [cmd('garagedoor', {"wall": "w0", "offset": 9.5, "width": 2.6, "height": 2.0})] if kind == 'door' else []
    out += [cmd('room.edit', {"id": GARAGE, "type": kind})] if kind and kind != 'door' else []
    out += [cmd('level', {"above": 0, "name": "Upper"}), cmd('wall', {"points": RING, "closed": True, "thickness": 0.2, "exterior": True, "height": 2.4, "level": "Upper"}),
            cmd('roomdetect', {"level": "Upper"})] if storey else []
    return out + [cmd('foundation', {"kind": "stem", "level": 0})]


ON = cmd('framing', {"enabled": True})
LIST = cmd('arch.inspect', {"framing": True, "members": True, "rooms": True})
GARAGE = 'r0'
rc, rr, so, se = run(house() + [LIST])
GARAGE = next(r['id'] for r in reply_with(rr, 'rooms')['rooms'] if min(p[0] for p in r['polygon']) > 6)


def framing_of(cmds, what):
    rc, rr, so, se = run(cmds, expect_ok=False)
    if rc != 0 or errors(se):
        fail(f"{what}: refused: {' | '.join(errors(se)[:3]) or se[-400:]}")
    return reply_with(rr, 'framing', what=what)['framing']


def floor(f, level_rooms=None):
    """The pieces of floors, with where their middles are in plan."""
    out = []
    for m in f['memberList']:
        host, at = m['id'].split('/')
        if m['role'] in FLOOR and host[0] in 'rl':
            x, y = at.split('@')[1].split('#')[0].split(',')
            out.append((m['role'], float(x), float(y), m['length'], host))
    return out


# 1. No wood in the garage, by its type and by its door.
plain = floor(framing_of(house() + [ON, LIST], "no garage"))
if not [p for p in plain if p[1] > 8 and p[0] == 'joist']:
    fail("without a garage joists lie under the whole house")
for kind in ('garage', 'door'):
    f = framing_of(house(kind) + [ON, LIST], f"a garage by its {kind}")
    pieces = floor(f)
    wood = [p for p in pieces if p[1] > 7.06]
    if wood:
        fail(f"{kind}: no wood lies in the floor of a garage: {wood[:4]}")
    rims = [p for p in pieces if p[0] == 'rim']
    if not any(6.9 < p[1] < 7.05 and p[3] > 6.9 for p in rims) or not any(p[0] == 'sillPlate' and 6.85 < p[1] < 7.05 for p in pieces):
        fail(f"{kind}: the floor ends at the wall beside the garage with a rim on a plate: {rims}")
    if any(n['id'] == GARAGE and 'counts as a garage' in n['note'] for n in f['notes']) != (kind == 'door'):
        fail(f"{kind}: a garage known by its door alone is named: {f['notes']}")
if [p for p in floor(framing_of(house('utility') + [cmd('garagedoor', {"wall": "w0", "offset": 9.5, "width": 2.6, "height": 2.0}), ON, LIST], "a utility room")) if p[1] > 8] == []:
    fail("a room that was given another type on purpose has its joists")
over = framing_of(house('garage', True) + [ON, LIST], "a storey over the garage")
if len([p for p in floor(over) if p[1] > 8 and p[0] == 'joist']) < 5:
    fail("the storey over a garage has joists there")
print("ok: no wood in a garage, a whole floor beside it and over it")

# 2. Refused with the reason, and the floor's finishes.
for kind, says in (('garage', 'is a garage'), ('door', 'garage door opens into it')):
    rc, rr, so, se = run(house(kind) + [ON, cmd('room.framing', {"ids": [GARAGE], "joistDirection": 0})], expect_ok=False)
    if not was_refused(rc, se) or says not in se or 'never wood' not in se:
        fail(f"room.framing refuses a garage and says why: {se[-300:]}")
for bad in (cmd('material', {"rooms": [GARAGE], "finish": "wood"}), cmd('paint.material', {"material": "material:wood-oak", "target": f"room/{GARAGE}/floor", "scope": "component"})):
    rc, rr, so, se = run(house('garage') + [bad], expect_ok=False)
    if not was_refused(rc, se) or 'never wood' not in se:
        fail(f"wood is refused on the floor of a garage: {se[-300:]}")
for floor_of in ('concrete', 'cement', 'gravel'):
    run(house('garage') + [cmd('paint.material', {"material": floor_of, "target": f"room/{GARAGE}/floor", "scope": "component"})])
print("ok: joists and wood are refused, cement, concrete and gravel are taken")
WOOD = cmd('material', {"rooms": "all", "finish": "wood"})
for door in ([cmd('garagedoor', {"wall": "w0", "offset": 9.5, "width": 2.6, "height": 2.0})], [cmd('room.edit', {"id": GARAGE, "type": "garage"})]):
    rr = run(house('utility') + [cmd('room.edit', {"id": GARAGE, "type": "other"}), WOOD] + door + [cmd('arch.inspect', {"surfaces": True})])[1]
    floors = {f['surface']: f['material'] for f in reply_with(rr, 'surfaces')['surfaces'] if f['surface'].endswith('/floor')}
    if rr[-2].get('woodRemoved') != [GARAGE] or 'wood' in floors[f"room/{GARAGE}/floor"] or sum('wood' in m for m in floors.values()) != len(floors) - 1:
        fail(f"a room that becomes a garage loses its wood, and the reply names it: {rr[-2]} {floors}")
print("ok: a room that becomes a garage loses the wood on its floor")

# 3. The stem wall under the wall between the two shows with the frame and never without it.
with tempfile.TemporaryDirectory() as tmp:
    def stems(name, more):
        path = os.path.join(tmp, name)
        run(house('garage') + more + [cmd('export', {"path": path})])
        doc, _ = glb(path)
        return open(path, 'rb').read(), sorted(node_names(doc))
    bare, _ = stems('bare.glb', [])
    hidden, _ = stems('hidden.glb', [ON])
    shown, names = stems('shown.glb', [cmd('framing', {"show": "house"})])
    if hidden != bare:
        fail("a frame that is on but not shown changes nothing in the finished house")
    if any(n.startswith(f'floor-{GARAGE}-frame') for n in names) or not any(GARAGE in n for n in names if n.startswith(('floor', 'slab'))):
        fail(f"the garage keeps its concrete where the frame shows: {[n for n in names if GARAGE in n]}")
at = [[6.97, 3.0, -0.6]]
finished, framed = (ty_part(ty_probe(at, house('garage') + more, "the wall beside the garage")[0]) for more in ([], [cmd('framing', {"show": "house"})]))
if finished == 'foundation' or framed != 'foundation':
    fail(f"a stem wall stands under the joists beside the garage in the framed house alone: {finished} {framed}")
print("ok: the concrete of a framed house")

# 4. Walls along the joists.
UP = [[0, 0], [10, 0], [10, 6], [0, 6]]


def storeys(*walls):
    return [cmd('wall', {"points": UP, "closed": True, "thickness": 0.2, "exterior": True, "height": 2.7}), cmd('level', {"above": 0, "name": "Upper"}),
            cmd('wall', {"points": UP, "closed": True, "thickness": 0.2, "exterior": True, "height": 2.4, "level": "Upper"})] + \
           [cmd('wall', {"points": [a, b], "thickness": 0.12, "exterior": False, "height": 2.4, "level": "Upper"}) for a, b in walls] + \
           [cmd('roomdetect', {"level": "Upper"}), cmd('foundation', {"kind": "stem", "level": 0}), ON]


def joists(cmds, what):
    return sorted((p[1], p[2]) for p in floor(framing_of(cmds + [LIST], what)) if p[0] == 'joist' and p[3] > 3 and p[4] not in ('level0',))


none = joists(storeys(), "no wall")
for x in (3.0, 4.6, 7.33):
    got = joists(storeys(([x, 0], [x, 6])), "a wall along the joists")
    near = [p[0] for p in got if abs(p[0] - x) < 0.08]
    if len(near) != 2 or abs(near[1] - near[0] - 0.038) > 2e-3:
        fail(f"two joists side by side under a wall at {x}: {near}")
    if not {round(p[0], 2) for p in none} <= {round(p[0], 2) for p in got}:
        fail("the other joists keep their places")
if joists(storeys(([0, 3], [10, 3])), "a wall across") != none or joists(storeys(([3, 0.1], [3, 0.5])), "a short wall") != none:
    fail("a wall across the joists and a very short one change nothing")
plan = reply_with(run(storeys(([3, 0], [3, 6])) + [cmd('framing.plan', {"level": "Upper"}), cmd('arch.inspect', {"plan": True})])[1], 'plan')['plan']
sizes = [l['text'] for l in plan['labels'] if l['kind'] == 'frameSize']
if sizes.count('(2) 2x10') != 1 or not any(t.endswith('2x10 @ 406') for t in sizes):
    fail(f"the plan says that they are double, and the distance of the others: {sizes}")
print("ok: a double joist under a wall that runs along them")
print("PASS")
