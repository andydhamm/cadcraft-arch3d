#!/usr/bin/env python3
# A4: furnished rooms to drop in: five kitchens, five baths, three bedrooms, three living rooms, three offices. Each, in a room
# of its least size with its door, for every turn: all pieces are there, no two overlap by more than 1 cm, none leaves the room,
# none is in the door's swing or in front of the window, and all stand on the floor, hang on a wall or lie on another piece.
# In a room 0.3 m too narrow what is left out is named with the reason, and with too little for the main piece nothing is
# placed. With the door on the other side the mirrored one is chosen. One undo takes all away. `replace` takes the old
# furniture away. A room that isn't a rectangle uses the largest one in it and says so.
# The places are worked out here from the sizes in the drawing, not taken from the reply.
# A stub fails: a list at fixed places, one turn only, pieces put into the model without their commands, a silent omission.
# needs: a4-rooms
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p45lib.inc')).read())
LOOK = cmd('arch.inspect', {"cabinets": True, "fixtures": True, "furnishings": True, "countertops": True, "rooms": True, "openings": True})
SETS = objects_named(st_ok([cmd('room.furnish.list', {})], "the list")[0], 'sets', 'sets')
T = 0.2


def ring(w, d):
    return [[-T / 2, -T / 2], [w + T / 2, -T / 2], [w + T / 2, d + T / 2], [-T / 2, d + T / 2]]


def house(w, d, door=None, turn=0, mirrored=False, window=None, points=None):
    """A room w by d inside, with a door of a set where the set wants it, all turned with the set."""
    W, D = (w, d) if turn % 180 == 0 else (d, w)
    out = [cmd('wall', {"points": points or ring(W, D), "closed": True, "thickness": T, "exterior": True, "height": 2.7}), cmd('roomdetect', {})]
    for kind, spec, more in (('door', door, {}), ('window', window, {"height": 1.2, "sill": 1.0})):
        if spec:
            length = w if spec['wall'] in ('back', 'front') else d
            s = {'start': spec['at'] + spec['width'] / 2, 'center': length / 2 + spec['at'], 'end': length - spec['at'] - spec['width'] / 2}[spec['from']]
            x, y = {'back': (s, 0), 'front': (s, d), 'left': (0, s), 'right': (w, s)}[spec['wall']]
            x = w - x if mirrored else x
            x, y = {0: (x, y), 90: (d - y, x), 180: (w - x, d - y), 270: (y, w - x)}[turn]
            # w0 along y = 0, w1 along x = W, w2 along y = D, w3 along x = 0, counter-clockwise from centre line to centre line.
            wall, off = ('w0', x) if y < 1e-9 else ('w1', y) if x > W - 1e-9 else ('w2', W - x) if y > D - 1e-9 else ('w3', D - y)
            out.append(cmd(kind, {"wall": wall, "offset": off + T / 2, "width": spec['width'], **more}))
    return out


def corners(x, y, across, deep, facing):
    """An outline from the middle of its back, its width and depth and the way it faces (degrees)."""
    a = math.radians(facing)
    f, r = (math.cos(a), math.sin(a)), (math.sin(a), -math.cos(a))
    return [(x + r[0] * s * across / 2 + f[0] * t, y + r[1] * s * across / 2 + f[1] * t) for s, t in ((-1, 0), (1, 0), (1, deep), (-1, deep))]


def solids(rr):
    """Every piece in the drawing: (label, outline, from height, to height)."""
    out = []
    for c in objects_named(rr, 'cabinets', 'cabinets'):
        top = c['elevation'] + c['height'] + (0.038 if c['kind'] == 'base' and c['counter'] else 0)
        out.append((c['id'], corners(*c['at'], c['width'], c['depth'], c['rotation'] + 90), c['elevation'], top))
    for f in objects_named(rr, 'fixtures', 'fixtures'):
        out.append((f['id'], corners(*f['at'], f['width'], f['depth'], f['rotation'] + 90), f['elevation'], f['elevation'] + f['height']))
    for f in objects_named(rr, 'furnishings', 'furnishings'):
        a = math.radians(f['rotation'] - 90)
        w, d, h = f['size']
        out.append((f['id'], corners(f['at'][0] - math.cos(a) * d / 2, f['at'][1] - math.sin(a) * d / 2, w, d, f['rotation'] - 90), f['elevation'], f['elevation'] + h))
    for c in objects_named(rr, 'countertops', 'countertops'):
        if not c['auto']:
            out.append((c['id'], [tuple(p) for p in c['polygon']], c['top'] - c['thickness'], c['top']))
    return out


def deep(a, b):
    """How deep two convex outlines are in each other."""
    least = 1e9
    for r in (a, b):
        for (x0, y0), (x1, y1) in zip(r, r[1:] + r[:1]):
            n = math.hypot(x1 - x0, y1 - y0)
            ax = ((y1 - y0) / n, (x0 - x1) / n)
            pa, pb = [[p[0] * ax[0] + p[1] * ax[1] for p in q] for q in (a, b)]
            least = min(least, min(max(pa), max(pb)) - max(min(pa), min(pb)))
    return least


def judge(rr, what):
    """No overlap, all in the room, doors and windows free, nothing in the air."""
    all_ = solids(rr)
    room = objects_named(rr, 'rooms', 'rooms')[0]['polygon']
    x0, x1, y0, y1 = min(p[0] for p in room), max(p[0] for p in room), min(p[1] for p in room), max(p[1] for p in room)
    for i, (n, o, lo, hi) in enumerate(all_):
        if any(x < x0 - 0.01 or x > x1 + 0.01 or y < y0 - 0.01 or y > y1 + 0.01 for x, y in o):
            fail(f"{what}: {n} is not in the room: {o}")
        for m, q, lo2, hi2 in all_[i + 1:]:
            if min(hi, hi2) - max(lo, lo2) > 0.01 and deep(o, q) > 0.01:
                fail(f"{what}: {n} and {m} overlap by {deep(o, q):.3f} m")
        if lo > 0.01:
            wall = sum(1 for x, y in o if min(x - x0, x1 - x, y - y0, y1 - y) < 0.03) >= 2
            held = any(abs(hi2 - lo) < 0.05 and deep(o, q) > 0.05 for m, q, lo2, hi2 in all_ if m != n)
            if not wall and not held:
                fail(f"{what}: {n} hangs in the air at {lo}")
    walls = {'w0': ((x0, y0), (1, 0), (0, 1)), 'w1': ((x1, y0), (0, 1), (-1, 0)), 'w2': ((x1, y1), (-1, 0), (0, -1)), 'w3': ((x0, y1), (0, -1), (1, 0))}
    for op in objects_named(rr, 'openings', 'openings'):
        (cx, cy), (dx, dy), (nx, ny) = walls[op['wall']]
        s, half = op['offset'] - T / 2, op['width'] / 2
        door = op['id'].startswith('o') and op.get('kind') != 'window'
        reach = op['width'] if door else 0.3
        zone = [(cx + dx * a + nx * b, cy + dy * a + ny * b) for a, b in ((s - half, 0), (s + half, 0), (s + half, reach), (s - half, reach))]
        lo2, hi2 = (0, op['height']) if door else (op['sill'] + 0.05, op['sill'] + op['height'])
        for n, o, lo, hi in all_:
            if min(hi, hi2) - max(lo, lo2) > 0.01 and deep(o, zone) > 0.01:
                fail(f"{what}: {n} is in the way of the {'door' if door else 'window'} {op['id']}")
    return all_


# 1. The list: how many of each.
kinds = [sum(1 for s in SETS if s['type'] == k) for k in ('kitchen', 'bath', 'bedroom', 'living', 'office')]
if kinds != [5, 5, 3, 3, 3]:
    fail(f"five kitchens, five baths and three each of the others: {kinds}")

# 2. Each in a room of its least size, turned four ways and mirrored.
for x in SETS:
    w, d = x['size']
    for turn in (0, 90, 180, 270):
        for mirrored in (False, True):
            what = f"{x['id']}, turned {turn}{', mirrored' if mirrored else ''}"
            rr = st_ok(house(w, d, x['door'], turn, mirrored) + [cmd('room.furnish', {"room": "r0", "set": x['id']}), LOOK], what)
            got = rr[-2]
            if got['leftOut'] or [p['name'] for p in got['placed']] != x['pieces'] and sorted(p['name'] for p in got['placed']) != sorted(x['pieces']):
                fail(f"{what}: everything fits in a room of the least size: {got['leftOut']}")
            if len(judge(rr[-1], what)) != len(x['pieces']):
                fail(f"{what}: {len(x['pieces'])} pieces expected in the drawing")
print(f"ok: {len(SETS)} furnished rooms, each in a room of its least size, every way round")

# 3. A window where it can be in the way, and 0.3 m too little.
missing = 0
for x in SETS:
    w, d = x['size']
    windowed = house(w + 0.6, d + 0.4, x['door'], window={"wall": "back", "from": "center", "at": 0, "width": 0.9})
    judge(st_ok(windowed + [cmd('room.furnish', {"room": "r0", "set": x['id']}), LOOK], f"{x['id']} with a window")[-1], f"{x['id']} with a window")
    for a, b in ((0.3, 0), (0, 0.3)):
        what = f"{x['id']} in {w - a:.1f} by {d - b:.1f}"
        fits = (w - a if x['door']['wall'] in ('back', 'front') else d - b) - 0.26
        rc, rr, so, se = run(house(w - a, d - b, dict(x['door'], width=min(x['door']['width'], fits))) + [cmd('room.furnish', {"room": "r0", "set": x['id']}), LOOK], expect_ok=False)
        errs = errors(se)
        if errs:
            if 'does not fit' not in errs[0] or solids(rr[-1]):
                fail(f"{what}: with no place for the main piece nothing is placed, and the reason is said: {errs} {solids(rr[-1])}")
            continue
        got = rr[-2]
        judge(rr[-1], what)
        if sorted([p['name'] for p in got['placed']] + [p['name'] for p in got['leftOut']]) != sorted(x['pieces']):
            fail(f"{what}: each piece is placed or named as left out: {got}")
        if any(len(p['why']) < 8 for p in got['leftOut']):
            fail(f"{what}: a reason for each: {got['leftOut']}")
        missing += len(got['leftOut'])
if missing < 10:
    fail(f"the check needs rooms in which something is left out: {missing}")
print(f"ok: windows stay free, and in rooms too small {missing} pieces were left out with a reason")

# 4. The main piece does not fit: nothing. The door on the other side: mirrored.
st_refused(house(1.4, 1.4), cmd('room.furnish', {"room": "r0", "set": "bedroom-double"}), "a room too small for the bed", say=['bed', 'does not fit'], look=LOOK)
b = next(x for x in SETS if x['id'] == 'bath-shower')
for turn in (0, 90, 180, 270):
    for side in (False, True):
        got = st_ok(house(*b['size'], b['door'], turn, side) + [cmd('room.furnish', {"room": "r0", "set": "bath-shower"})], "the door's side")[-1]
        if (got['turn'], got['mirrored'], got['leftOut']) != (turn, side, []):
            fail(f"with the door on the other side the mirrored one is chosen: {turn} {side} expected, {got}")
got = st_ok(house(4, 4) + [cmd('room.furnish', {"room": "r0", "set": "bath-shower", "turn": 90, "mirrored": True}), LOOK], "the way round asked for")
if (got[-2]['turn'], got[-2]['mirrored']) != (90, True) or min(p[0] for p in solids(got[-1])[0][1]) < 2.9:
    fail(f"turned by 90 its back wall is the plan's right one: {got[-2]}")
print("ok: nothing without the main piece, mirrored for a door on the other side")

# 5. One undo step; real cabinets and fixtures; replace; full rooms.
K = next(x for x in SETS if x['id'] == 'kitchen-l')
base = house(*K['size'], K['door'])
PUT = cmd('room.furnish', {"room": "r0", "set": "kitchen-l"})
rr = st_ok(base + [LOOK, PUT, LOOK, 'undo', LOOK, 'redo', LOOK], "one undo step")
if rr[-1] != rr[-5] and solids(rr[-1]) != solids(rr[-5]) or solids(rr[-3]):
    fail("one undo takes the whole kitchen away, redo brings it back")
full = rr[-1]
if len(full['cabinets']) < 6 or not {'sink', 'range', 'refrigerator', 'dishwasher'} <= {f['kind'] for f in full['fixtures']} or not any(c['sinkBase'] for c in full['cabinets']):
    fail(f"a kitchen has real cabinets and fixtures: {[c['kind'] for c in full['cabinets']]}, {[f['kind'] for f in full['fixtures']]}")
error = st_refused(base + [PUT], PUT, "a room full of furniture", say=['replace'], look=LOOK)
rr = st_ok(base + [PUT, cmd('room.furnish', {"room": "r0", "set": "office-wall", "replace": True}), LOOK], "replaced")
if rr[-1]['cabinets'] or rr[-1]['fixtures'] or [c for c in rr[-1]['countertops'] if not c['auto']] or len(rr[-1]['furnishings']) != 4 or len(rr[-2]['removed']) < 10:
    fail(f"replace takes the old away: {rr[-2]['removed']}, {len(rr[-1]['furnishings'])}")
judge(rr[-1], "replaced")
print("ok: one undo step, real cabinets and fixtures, a full room says so, replace empties it")

# 6. Rooms that aren't rectangles.
L = [[-0.1, -0.1], [5.1, -0.1], [5.1, 3.9], [2.1, 3.9], [2.1, 6.1], [-0.1, 6.1]]
rr = st_ok(house(0, 0, points=L) + [cmd('room.furnish', {"room": "r0", "set": "bedroom-double"}), LOOK], "an L")
if not rr[-2]['part'] or abs(rr[-2]['size'][0] * rr[-2]['size'][1] - 5.0 * 3.8) > 0.1 or rr[-2]['leftOut']:
    fail(f"an L-shaped room uses its largest rectangle and says so: {rr[-2]}")
judge(rr[-1], "an L")
circle = [[3.2 * math.cos(math.radians(a)), 3.2 * math.sin(math.radians(a))] for a in range(0, 360, 15)]
rc, rr, so, se = run(house(0, 0, points=circle) + [cmd('room.furnish', {"room": "r0", "set": "living-reading"}), LOOK], expect_ok=False)
if errors(se) or not rr[-2]['part']:
    fail(f"a round room uses a rectangle in it and says so: {errors(se)} {rr[-2] if rr else ''}")
print("ok: rooms that are no rectangles use the largest one in them")

# 7. Refusals.
st_refused(base, cmd('room.furnish', {"room": "r7", "set": "kitchen-l"}), "a room that is gone", say=['r7'], look=LOOK)
st_refused(base, cmd('room.furnish', {"room": "r0", "set": "castle"}), "an unknown set", say=['castle', 'kitchen-l'], look=LOOK)
for bad in ({"set": "kitchen-l"}, {"room": "r0"}, {"room": 7, "set": "kitchen-l"}, {"room": "r0", "set": "kitchen-l", "turn": 45},
            {"room": "r0", "set": "kitchen-l", "mirrored": "yes"}, {"room": "r0", "set": ["kitchen-l"]}, {"room": "r0", "set": "kitchen-l", "replace": 1}):
    st_refused(base, cmd('room.furnish', bad), f"{bad}", look=LOOK)
print("PASS")
