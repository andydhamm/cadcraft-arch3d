#!/usr/bin/env python3
# A section through the house shows every layer of a wall it cuts: six upright strips, each as wide as its layer to 1e-6 m
# and as high as the wall, with the layer's material and number. A wall of an old type stays one ring. Across a window the
# strips have a gap, and a cut at 45 degrees makes them wider by the square root of two.
# A stub fails: one ring for the wall, strips of equal width, strips through the glass.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

VIEWS = cmd('arch.inspect', {"views": True})


def strips(rr, wall, what):
    v = reply_with(rr, 'views', what=what)['views'][0]
    out = []
    for r in v['rings']:
        if r.get('kind') == 'wall' and r.get('id') == wall:
            us, vs = [p[0] for p in r['points']], [p[1] for p in r['points']]
            out.append((r.get('layer'), r.get('material'), min(us), max(us), min(vs), max(vs)))
    return sorted(out, key=lambda s: s[2])


CUT = cmd('section', {"from": [1.5, -1], "to": [1.5, 5], "look": [1, 0], "at": [0, -40]})
rr = wt_go(WT_HOUSE + [cmd('wall', {"points": [[0, 3], [3, 3]], "thickness": 0.12, "exterior": False, "height": 2.4}), CUT, VIEWS], "a section")
got = strips(rr, 'w0', "the south wall")
if len(got) != 6 or sorted(s[0] or 0 for s in got) != [1, 2, 3, 4, 5, 6]:
    fail(f"six strips, numbered from outside: {got}")
by = {s[0]: s for s in got}
for k, l in enumerate(WT_VENEER, 1):
    near(by[k][3] - by[k][2], l['thickness'], WT_TOL, f"layer {k} in the section")
    near(by[k][5] - by[k][4], 2.4, 1e-3, f"the height of layer {k}")
    if by[k][1] != l['material']:
        fail(f"layer {k} is {l['material']}: {by[k]}")
near(abs((by[1][2] + by[1][3]) / 2 - (by[6][2] + by[6][3]) / 2), 0.318 - 0.045 - 0.0065, WT_TOL, "from the middle of the brick to that of the drywall")
if len([s for s in strips(rr, 'w4', "the old wall")]) != 1:
    fail("a wall of an old type is one ring")
print("ok: six strips in the section")

win = cmd('window', {"wall": "w0", "offset": 1.5, "width": 1.0, "height": 1.2, "sill": 0.9})
rr = wt_go(WT_HOUSE + [win, CUT, VIEWS], "a section through a window")
rings = strips(rr, 'w0', "under and over a window")
if len(rings) != 12 or any(s[4] < 1.5 < s[5] for s in rings):
    fail(f"six strips under the window and six over it: {rings}")
rr = wt_go(WT_HOUSE + [cmd('section', {"from": [2, -1], "to": [4, 1], "look": [-1, 1], "at": [0, -40]}), VIEWS], "a slanting section")
got = {s[0]: s for s in strips(rr, 'w0', "a slanting section")}
for k, l in enumerate(WT_VENEER, 1):
    near(got[k][3] - got[k][2], l['thickness'] * math.sqrt(2), WT_TOL, f"layer {k} cut at 45 degrees")
print("PASS 02")
