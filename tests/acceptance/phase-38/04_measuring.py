#!/usr/bin/env python3
# What the main layer is for. The automatic dimensions round a house measure to its faces, to its studs or to the middle of
# its walls, as the type says, and change when the type does. The studs of a six-layer wall lie from 0.032 m outside its line
# to 0.108 m inside it: the stem of the foundation starts under their outer side and not under the brick, its footing
# reaches 0.2 m past it, and the sill, the rim and the joists of the floor stand on the stem. An inside wall that ends on the
# house changes none of it. A house of an everyday type keeps its foundation under its face.
# A stub fails: everything measured to the outer face, or a setting that changes the number and not the drawing.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

PART = cmd('wall', {"points": [[3, 0], [3, 4]], "type": "Partition", "exterior": False, "height": 2.4})
SEE = cmd('arch.inspect', {"autoDims": True, "dimensions": True, "wallTypes": True})


def overall(rows, nth):
    r = [r for r in rows if isinstance(r, dict) and 'wallTypes' in r][nth]
    return {d['side']: sum(d['values']) for d in r['autoDims'] if d['row'] == 'overall'}


setup = WT_HOUSE + [PART, cmd('dimauto', {"level": 0}), SEE]
for to in ('mainLayer', 'center', 'surface'):
    setup += [cmd('walltype.edit', {"name": "Brick veneer", "dimensionTo": to}), SEE]
rr = wt_go(setup, "dimensions round the house")
for nth, past, what in ((0, 0.159, "the faces"), (1, 0.032, "the studs"), (2, 0.0, "the middle"), (3, 0.159, "the faces again")):
    got = overall(rr, nth)
    for side, length in (('south', 6), ('north', 6), ('east', 4), ('west', 4)):
        near(got[side], length + 2 * past, WT_TOL, f"to {what}, {side}")
# Also when another type is on the outside of the same corner, and for a house drawn the other way round.
rr = wt_go(WT_TYPES + [cmd('wall', {"points": WT_RING[::-1], "closed": True, "type": "Brick veneer", "exterior": True, "height": 2.4}),
                       cmd('walltype.edit', {"name": "Brick veneer", "dimensionTo": "mainLayer"}), cmd('dimauto', {"level": 0}), SEE], "drawn clockwise")
near(overall(rr, 0)['south'], 6.064, WT_TOL, "to the studs of a house drawn clockwise")
print("ok: dimensions to the faces, to the studs or to the middle")

STEM = [cmd('roomdetect', {}), cmd('foundation', {"kind": "stem"})]
ys = (-0.10, -0.036, -0.028, 0.164, 0.172)
got = ty_probe([[2, y, -0.5] for y in ys], WT_HOUSE + [PART] + STEM, "the stem")
if [g and g['part'] for g in got] != [None, None, 'foundation', 'foundation', None]:
    fail(f"the stem starts under the outer side of the studs, at -0.032: {list(zip(ys, got))}")
ys = (-0.236, -0.228, 0.364, 0.372)
got = ty_probe([[2, y, -1.1] for y in ys], WT_HOUSE + [PART] + STEM, "the footing")
if [g and g['part'] for g in got] != [None, 'footing', 'footing', None]:
    fail(f"the footing reaches 0.2 m past the stem: {list(zip(ys, got))}")
old = [cmd('wall', {"points": WT_RING, "closed": True, "thickness": 0.318, "exterior": True, "height": 2.4})]
got = ty_probe([[2, y, -0.5] for y in (-0.163, -0.155)], old + STEM, "an everyday wall")
if [g and g['part'] for g in got] != [None, 'foundation']:
    fail(f"the foundation of an everyday wall is under its face, as before: {got}")
print("ok: the foundation stands under the studs")

FRAME = [cmd('framing', {"enabled": True}), cmd('arch.inspect', {"framing": True, "members": True})]
rr = wt_go(WT_HOUSE + [PART] + STEM + FRAME, "a floor on the stem")
f = reply_with(rr, 'framing')['framing']
at = {}
for m in f['memberList']:
    host, rest = m['id'].split('/')
    at.setdefault((host[0], m['role']), []).append((m, rest.split('@')[1].split('#')[0]))
south = [m for m, where in at[('r', 'rim')] if abs(float(where.split(',')[1]) + 0.013) < 1e-3]
if not south:
    fail(f"the rim of the floor, 0.038 m thick, has its outer side over that of the studs, at -0.032: {at[('r', 'rim')]}")
if any('past the concrete' in n['note'] for n in f['notes']):
    fail(f"the studs stand on the stem and not past it: {f['notes']}")
print("PASS 04")
