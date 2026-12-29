#!/usr/bin/env python3
# A pony wall by its type: `below: {type, height}` puts another type under the wall's own up to a height. A wall of studs
# (0.115 m) on a base of concrete and brick (0.290 m) to 0.9 m: the solid is 0.290 m thick below the line and 0.115 m
# above it, a probe says which layer of which part it hit, a section shows both parts with their own layers, and the plan,
# cut above the base, shows the layers of the studs with the outline of the base. The base's height or either of the two
# types changes and the walls follow in one step; taking it off makes a plain wall again. `wall.split` leaves such a wall alone.
# A stub fails: one thickness from floor to top, the layers of one part in both, a base that forgets its type.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

BASE = [{"material": "brick", "thickness": 0.090, "function": "finish"}, {"material": "concrete", "thickness": 0.200, "function": "structure"}]
TYPES = [cmd('walltype', {"name": "Base", "layers": BASE}),
         cmd('walltype', {"name": "On a base", "layers": WT_PARTITION, "below": {"type": "Base", "height": 0.9}})]
HOUSE = TYPES + [cmd('wall', {"points": WT_RING, "closed": True, "type": "On a base", "exterior": True, "height": 2.4})]


def hits(points, setup, what):
    return ty_probe(points, setup, what)


# 1. The solid and its layers: w0 runs along y = 0, outside is below it.
rr = wt_go(HOUSE + [WT_LOOK], "a wall on a base")
near(wt_wall(rr, 'w0')['thickness'], 0.290, WT_TOL, "the wall is as thick as its thicker part")
pts = [[3, y, z] for z in (0.45, 1.8) for y in (-0.14, -0.10, 0.0, 0.05, 0.10, 0.14)]
got = hits(pts, HOUSE, "probes of both parts")
want = [('Base', 1), ('Base', 1), ('Base', 2), ('Base', 2), ('Base', 2), ('Base', 2), None, None, ('On a base', 2), ('On a base', 3), None, None]
for p, g, w in zip(pts, got, want):
    have = None if g is None else (g.get('type'), g.get('layer'))
    if have != w:
        fail(f"at {p}: {w}, got {g}")
print("ok: 0.290 m below 0.9 m and 0.115 m above, each with its own layers")

# 2. In plan and in section.
low, high = wt_layers(rr, 'w0', 'below'), wt_layers(rr, 'w0', 'above')
if low['type'] != 'Base' or high['type'] != 'On a base' or len(low['layers']) != 2 or len(high['layers']) != 3:
    fail(f"each part has the layers of its type: {low} {high}")
near(low['layers'][0]['netArea'], (6.29 + 6.11) / 2 * 0.9, 1e-6, "the brick of the base, between two corners, 0.9 m high")
CUT = cmd('section', {"from": [1.5, -1], "to": [1.5, 1], "look": [1, 0], "at": [0, -40]})
v = reply_with(wt_go(HOUSE + [CUT, cmd('arch.inspect', {"views": True})], "a section"), 'views')['views'][0]
rings = [r for r in v['rings'] if r.get('id') == 'w0']
tops = sorted((round(max(p[1] for p in r['points']), 3), r['layer']) for r in rings)
if tops != [(0.9, 1), (0.9, 2), (2.4, 1), (2.4, 2), (2.4, 3)]:
    fail(f"two strips to 0.9 m and three over them: {tops}")
print("ok: both parts in section and in plan")

# 3. It follows.
rr = wt_go(HOUSE + [cmd('walltype.edit', {"name": "Base", "layers": [dict(BASE[0]), dict(BASE[1], thickness=0.25)]}), WT_LOOK,
                    cmd('walltype.edit', {"name": "On a base", "below": {"type": "Base", "height": 1.2}}), WT_LOOK,
                    cmd('walltype.edit', {"name": "On a base", "below": None}), WT_LOOK, 'undo {}', WT_LOOK], "the base changes")
near(wt_wall(rr, 'w1', 0)['thickness'], 0.340, WT_TOL, "a thicker base makes the walls on it thicker")
if [wt_wall(rr, 'w1', n)['split'] and wt_wall(rr, 'w1', n)['split']['height'] for n in range(4)] != [0.9, 1.2, None, 1.2]:
    fail(f"the height of the base follows, goes and comes back: {[wt_wall(rr, 'w1', n)['split'] for n in range(4)]}")
near(wt_wall(rr, 'w1', 2)['thickness'], 0.115, WT_TOL, "without its base")
print("ok: the walls follow the base")

# 4. Refused.
def edit(**kw):
    return cmd('walltype.edit', dict({"name": "On a base"}, **kw))


wt_refused(HOUSE, edit(below={"type": "On a base", "height": 0.9}), ["On a base", "itself"], "a type that names itself below")
wt_refused(HOUSE, cmd('walltype.edit', {"name": "Base", "below": {"type": "On a base", "height": 0.5}}), ["Base", "On a base"], "two types under each other")
wt_refused(HOUSE, edit(below={"type": "Nothing", "height": 0.9}), ["Nothing"], "an unknown type below")
wt_refused(HOUSE, edit(below={"type": "Base", "height": 0}), ["height"], "no height")
wt_refused(HOUSE, edit(below={"type": "Base", "height": 2.4}), ["w0"], "a base as high as the wall")
wt_refused(HOUSE, edit(below={"type": "Base"}), ["height"], "a base without a height")
wt_refused(HOUSE + [cmd('walltype', {"name": "Thin", "layers": [{"material": "concrete", "thickness": 0.1, "function": "structure"}]})],
           edit(below={"type": "Thin", "height": 0.9}), ["Thin", "0.115"], "a base thinner than what stands on it")
wt_refused(HOUSE, cmd('wall.split', {"id": "w0", "height": None}), ["On a base"], "taking a base off one wall")
wt_refused(HOUSE, cmd('walltype.delete', {"name": "Base"}), ["Base", "On a base"], "deleting a type that is under another")
print("PASS 06")
