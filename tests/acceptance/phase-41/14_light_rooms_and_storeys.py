#!/usr/bin/env python3
# The passes go on until the light has settled: a room painted #f0f0f0 sends most of it back, and four passes gave
# 3415 lux where the path tracer gives about 6100. And a room with another storey over it has a grid: the floor of
# the storey above was taken for its own, above its ceiling, and it had none.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

LIGHT = [cmd('paint.material', {"target": t, "scope": "component", "material": "#f0f0f0"})
         for t in [f"wall/w{i}/left" for i in range(4)] + ["room/r0/floor", "room/r0/ceiling"]]
POINTS = [[2.5, 2, 1], [1.5, 1, 1], [3.5, 3, 1]]
rr = p41_go(R_SETUP + LIGHT + [c for p in POINTS for c in (path4096(p, [0, 0, 1], seed=1), probes_q(p, [0, 0, 1]))], "a light room")
for p, pr, pb in zip(POINTS, ill_replies(rr, 'path'), ill_replies(rr, 'probes')):
    print(f"  light room {p}: path {pr['lux']:.0f}, probes {pb['lux']:.0f}")
    within(pb['lux'], pr['lux'], 0.25, f"light room probes at {p} against path")
print("ok: a light room within 25 %")

house = json.load(open(os.path.join(ROOT, 'docs/arch3d/samples/modern/house.json')))
POINTS = [[4, 4, 1], [10, 4, 1]]
# The house without its catalog and its furniture: storeys, walls, rooms, doors, windows, roofs.
SHELL = ('level', 'wall', 'room', 'window', 'door', 'opening', 'roof')
house = [c for c in house if c['cmd'].startswith(SHELL) and 'arch3d-samples:' not in json.dumps(c)]
rr = p41_go([cmd(c['cmd'], c['params']) for c in house] + [c for p in POINTS for c in (path4096(p, [0, 0, 1], seed=1), probes_q(p, [0, 0, 1]))], "the modern house")
for p, pr, pb in zip(POINTS, ill_replies(rr, 'path'), ill_replies(rr, 'probes')):
    print(f"  ground floor {p}: path {pr['lux']:.0f}, probes {pb['lux']:.0f}, {pb['probes']} probes in {pb['rooms']} rooms, {pb['rays']} rays, {pb['seconds']:.2f} s")
    if pb['inRoom'] is not True or pb['direct'] is not False:
        fail(f"the ground floor has no grid: {pb}")
    within(pb['lux'], pr['lux'], 0.40, f"ground floor probes at {p} against path")
print("ok: a room under another storey has a grid")
print("PASS 14")
