#!/usr/bin/env python3
# A type in use changes, and everything that goes by its walls follows in one undo step: the walls, the room between them,
# the dimensions round the house. The face the type names stays where it is: outside, inside or the middle. The corners stay
# shut and a partition still ends on the wall. One undo brings all of it back, redo does it again, and it is all there after
# saving and opening. A wall drawn in line with one of another type can't shift by itself: it grows to both sides, and the
# reply names it. A wall of such a type takes no thickness of its own.
# A stub fails: a thickness that only new walls get, a face that walks, a step for each wall.
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

THICK = [dict(l, thickness=0.190) if l['function'] == 'structure' else l for l in WT_VENEER]               # 0.05 m more
PART = cmd('wall', {"points": [[3, 0], [3, 4]], "type": "Partition", "exterior": False, "height": 2.4})


def box(rows, nth=-1):
    """The outer and the inner corners (x0, y0, x1, y1) of the house."""
    pts = [p for w in ('w0', 'w1', 'w2', 'w3') for p in wt_wall(rows, w, nth)['polygon']]
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    inner = [p for p in pts if 0 < p[0] < 6 and 0 < p[1] < 4]
    ix, iy = [p[0] for p in inner], [p[1] for p in inner]
    return (min(xs), min(ys), max(xs), max(ys)), (min(ix), min(iy), max(ix), max(iy))


def look(**kw):
    return cmd('arch.inspect', dict({"walls": True, "levels": True, "rooms": True, "poche": True, "autoDims": True, "dimensions": True, "wallTypes": True, "wallLayers": True}, **kw))


def rounded(v):
    if isinstance(v, float):
        return round(v, 9) + 0.0
    if isinstance(v, list):
        return [rounded(x) for x in v]
    return {k: rounded(x) for k, x in v.items()} if isinstance(v, dict) else v


def same(got, want, what):
    for g, w in zip(got, want):
        near(g, w, WT_TOL, what)


H = WT_SUM / 2
for ref, out, into in (('outside', 0.0, 0.05), ('inside', 0.05, 0.0), ('center', 0.025, 0.025)):
    setup = WT_HOUSE + [PART, cmd('walltype.edit', {"name": "Brick veneer", "reference": ref}), cmd('roomdetect', {}), cmd('dimauto', {"level": 0}), look()]
    rr = wt_go(setup + [cmd('walltype.edit', {"name": "Brick veneer", "layers": THICK}), look(), 'undo {}', look(), 'redo {}', look()], f"a thicker type, {ref} stays")
    o0, i0 = box(rr, 0)
    same(o0, (-H, -H, 6 + H, 4 + H), "before: outside")
    o1, i1 = box(rr, 1)
    same(o1, (-H - out, -H - out, 6 + H + out, 4 + H + out), f"{ref} stays: the outer faces")
    same(i1, (H + into, H + into, 6 - H - into, 4 - H - into), f"{ref} stays: the inner faces")
    for w in ('w0', 'w1', 'w2', 'w3'):
        near(wt_wall(rr, w, 1)['thickness'], WT_SUM + 0.05, WT_TOL, f"{w} follows")
    rooms = sorted(r['interiorArea'] for r in inspected(rr, 1)['rooms'])
    half = 0.0575
    near(rooms[0], (3 - half - H - into) * (4 - 2 * H - 2 * into), 1e-6, "the rooms follow")
    seen = [r for r in rr if isinstance(r, dict) and 'wallLayers' in r][1]
    south = [r for r in seen['autoDims'] if r['side'] == 'south' and r['row'] == 'overall'][0]
    d = {x['handle']: x for x in seen['dimensions']}
    near(d[south['handles'][0]]['measurement'], 6 + 2 * H + 2 * out, 1e-6, "the dimension along the south side follows")
    stem = wt_layers(rr, 'w4', nth=1)
    wt_same_lines(wt_boundary(stem, 0)['lines'], [[[3.0575, H + into], [3.0575, 4 - H - into]]], "the partition still ends on the wall")
    if box(rr, 2) != box(rr, 0) or box(rr, 3) != box(rr, 1):
        fail(f"{ref}: one undo takes the whole change back, and redo does it again")
    looks = [{k: rounded(r[k]) for k in ('walls', 'rooms', 'wallTypes', 'wallLayers', 'dimensions')} for r in rr if isinstance(r, dict) and 'wallLayers' in r]
    if looks[2] != looks[0] or looks[3] != looks[1]:
        fail(f"{ref}: undo and redo bring back the same walls, rooms, types and dimensions")
print("ok: outside, inside or the middle stays, and all that goes by the walls follows in one step")

# Saved and opened again.
tmp = os.path.join(tempfile.mkdtemp(), 'types.dxf')
made = WT_HOUSE + [PART, cmd('walltype.edit', {"name": "Brick veneer", "reference": "outside", "mainLayer": 4, "dimensionTo": "mainLayer", "studSize": "2x6", "studSpacing": 0.6096}), WT_LOOK]
rr = wt_go(made, "saving", save=tmp)
back = wt_go([WT_LOOK, cmd('walltype.edit', {"name": "Brick veneer", "layers": THICK}), WT_LOOK], "opening", file=tmp)
if reply_with(rr, 'wallTypes')['wallTypes'] != reply_with(back, 'wallTypes', 0)['wallTypes']:
    fail("the types are the same after saving and opening")
near(wt_wall(back, 'w2')['thickness'], WT_SUM + 0.05, WT_TOL, "an opened drawing's walls follow their type")
print("ok: saved and opened, a type still rules its walls")

# In line with a wall of another type.
rr = wt_go(WT_TYPES + [cmd('walltype.edit', {"name": "Brick veneer", "reference": "outside"}),
                       cmd('wall', {"points": [[0, 0], [4, 0]], "type": "Brick veneer", "exterior": True}),
                       cmd('wall', {"points": [[4, 0], [8, 0]], "type": "Partition", "exterior": False}),
                       cmd('walltype.edit', {"name": "Brick veneer", "layers": THICK}), WT_LOOK], "two types in one line")
reply = reply_with(rr, 'grownBothWays')
if reply['grownBothWays'] != ['w0'] or [w['id'] for w in reply['walls']] != ['w0']:
    fail(f"the reply names the wall that grew to both sides: {reply}")
w0 = wt_wall(rr, 'w0')
if w0['start'][1] != 0 or w0['end'] != [4, 0]:
    fail(f"its line stays, so the two still meet: {w0}")
print("ok: a wall in line with another type keeps its line and is named")

# No thickness of its own.
wt_refused(WT_HOUSE, cmd('wall.edit', {"id": "w0", "thickness": 0.4}), ["w0", "Brick veneer", "0.318"], "a thickness of its own")
wt_refused(WT_HOUSE, cmd('wall', {"points": [[0, 9], [3, 9]], "type": "Brick veneer", "thickness": 0.4}), ["Brick veneer", "0.318"], "a new wall with another thickness")
rr = wt_go(WT_HOUSE + [cmd('wall.edit', {"id": "w0", "type": "interior", "exterior": True}), cmd('wall.edit', {"id": "w0", "thickness": 0.4}), WT_LOOK], "an everyday type")
near(wt_wall(rr, 'w0')['thickness'], 0.4, WT_TOL, "a wall of an everyday type has its own thickness as before")
print("PASS 03")
