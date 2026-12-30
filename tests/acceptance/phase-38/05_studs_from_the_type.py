#!/usr/bin/env python3
# The type gives its walls their studs: 2x4 studs 24 in apart in one type and the house's own 2x6 at 16 in in another, both
# in one house. They stand in the main layer, wherever it lies in the wall. A wall's own setting goes before its type's,
# and taking it back gives the type's again; what a type doesn't say is the house's. A type changes and the studs follow
# in the same step. A drawing without framing has none.
# A stub fails: studs of the house in every wall, studs in the middle of the wall or in its insulation.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

LIST = cmd('arch.inspect', {"framing": True, "members": True, "wallTypes": True})
ON = cmd('framing', {"enabled": True})
LIGHT = [dict(l, thickness=0.089) if l['function'] == 'structure' else l for l in WT_VENEER]
TYPES = WT_TYPES + [cmd('walltype', {"name": "Light", "layers": LIGHT, "studSize": "2x4", "studSpacing": 0.6096})]
HOUSE = TYPES + [cmd('wall', {"points": [[0, 0], [6, 0]], "type": "Light", "exterior": True, "height": 2.4}),
                 cmd('wall', {"points": [[6, 0], [6, 4], [0, 4], [0, 0]], "type": "Brick veneer", "exterior": True, "height": 2.4})]


def studs(rows, wall, nth=-1):
    r = [r for r in rows if isinstance(r, dict) and 'wallTypes' in r][nth]
    return sorted((float(m['id'].split('@')[1].split('#')[0]), m['size']) for m in r['framing']['memberList'] if m['id'].startswith(wall + '/') and m['role'] == 'stud')


def gap(rows, wall, nth=-1):
    at = [s[0] for s in studs(rows, wall, nth)]
    gaps = sorted(round(b - a, 3) for a, b in zip(at, at[1:]))
    return gaps[len(gaps) // 2]


def sizes(rows, wall, nth=-1):
    return {s[1] for s in studs(rows, wall, nth)}


own = cmd('wall.framing', {"ids": ["w0"], "studSize": "38x64", "studSpacing": 0.3048})
back = cmd('wall.framing', {"ids": ["w0"], "studSize": None, "studSpacing": None})
rr = wt_go(HOUSE + [ON, LIST, own, LIST, back, LIST, cmd('walltype.edit', {"name": "Light", "studSpacing": 0.4064}), LIST, 'undo {}', LIST,
                    cmd('walltype.edit', {"name": "Light", "studSize": None, "studSpacing": None}), LIST], "studs by the type")
for nth, size, step, what in ((0, '2x4', 0.61, "the type's"), (1, '38x64', 0.305, "the wall's own go first"), (2, '2x4', 0.61, "the type's again"),
                              (3, '2x4', 0.406, "the type has changed"), (4, '2x4', 0.61, "undone"), (5, '2x4', 0.406, "the house's, as deep as fits")):
    if sizes(rr, 'w0', nth) != {size} or abs(gap(rr, 'w0', nth) - step) > 0.002:
        fail(f"{what}: {size} every {step}: {sizes(rr, 'w0', nth)} {gap(rr, 'w0', nth)}")
if sizes(rr, 'w1', 0) != {'2x6'} or abs(gap(rr, 'w1', 0) - 0.406) > 0.002:
    fail(f"a type that says nothing has the house's studs: {sizes(rr, 'w1', 0)} {gap(rr, 'w1', 0)}")
print("ok: the wall's own, then its type's, then the house's")

# In the main layer. w1 is 0.318 m thick, its studs lie from 0.032 m outside its line (x = 6) to 0.108 m inside it.
stud = studs(rr, 'w1', 0)[2][0]
show = [ON, cmd('framing', {"show": "house"})]
xs = (6.05, 6.036, 6.028, 5.90, 5.888, 5.86)
got = ty_probe([[x, stud, 1.2] for x in xs], HOUSE + show, "beside and in a stud")
if [bool(g) for g in got] != [False, False, True, True, False, False]:
    fail(f"the studs stand in the main layer, from 6.032 to 5.892: {list(zip(xs, got))}")
rr = wt_go(HOUSE + [cmd('arch.inspect', {"framing": True, "members": True})], "without framing")
if (reply_with(rr, 'framing')['framing'] or {}).get('memberList'):
    fail("a type with studs frames no house that has no frame")
print("PASS 05")
