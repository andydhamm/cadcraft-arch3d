#!/usr/bin/env python3
# A black room: all six faces #000000, sun intensity 0. Only the sky through the window lights it, so this finds the
# glass factor and the raster. At the places of the probes themselves the light is the path tracer's within 12 %
# (its own noise at 16384 samples is some 5 %), on the left of the window as on its right: a raster in straight
# rows lost a whole column to the post on one side only, and read 110 and 147 where both are 130. Between the
# probes, 0.8 m apart, a straight line stands for light that falls with the square of the distance, so next
# to the window the grid reads up to a quarter less. That is the grid's own limit.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

BLACK = [cmd('paint.material', {"target": f"wall/w{i}/left", "scope": "component", "material": "#000000"}) for i in range(4)]
BLACK += [cmd('paint.material', {"target": "room/r0/floor", "scope": "component", "material": "#000000"}),
          cmd('paint.material', {"target": "room/r0/ceiling", "scope": "component", "material": "#000000"})]
CENTRES = [[1.3, 1.24, 1.2], [3.7, 1.24, 1.2], [2.1, 0.48, 1.2], [2.9, 0.48, 1.2], [2.1, 1.24, 1.2]]
BETWEEN = [[2.5, 2, 1], [1.5, 1, 1], [3.8, 1.2, 0.8]]
SKY = {"on": True, "intensity": 0}
cmds = []
for p in CENTRES + BETWEEN:
    cmds += [ill(p, [0, 0, 1], method='path', spp=16384, bounces=1, seed=1, sun=SKY), probes_q(p, [0, 0, 1], sun=SKY)]
rr = p41_go(R_SETUP + BLACK + cmds, "a black room")
paths = ill_replies(rr, 'path')
probs = ill_replies(rr, 'probes')
for n, (p, pr, pb) in enumerate(zip(CENTRES + BETWEEN, paths, probs)):
    print(f"  {p}: path {pr['lux']:.1f}, probes {pb['lux']:.1f}")
    within(pb['lux'], pr['lux'], 0.12 if n < len(CENTRES) else 0.25, f"black room probes at {p} against path")
print("ok: black room within 12 % at the probes and 25 % between them (only sky through the window)")
print("PASS 13")
