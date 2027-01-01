#!/usr/bin/env python3
# A black room: all six faces #000000, sun intensity 0. Only the sky through the window lights it,
# so this finds the glass factor and the raster. Path, spp 4096, bounces 8, seed 1: 140.6 at
# [2.5, 2, 1], 290.5 at [1.5, 1, 1], 186.9 at [3.8, 1.2, 0.8] (tried). Probes within 10 % at each.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

BLACK = [cmd('paint.material', {"target": f"wall/w{i}/left", "scope": "component", "material": "#000000"}) for i in range(4)]
BLACK += [cmd('paint.material', {"target": "room/r0/floor", "scope": "component", "material": "#000000"}),
          cmd('paint.material', {"target": "room/r0/ceiling", "scope": "component", "material": "#000000"})]
POINTS = [[2.5, 2, 1], [1.5, 1, 1], [3.8, 1.2, 0.8]]
cmds = []
for p in POINTS:
    cmds += [path4096(p, [0, 0, 1], seed=1, sun={"on": True, "intensity": 0}),
             probes_q(p, [0, 0, 1], bounces=8, sun={"on": True, "intensity": 0})]
rr = p41_go(R_SETUP + BLACK + cmds, "a black room")
paths = ill_replies(rr, 'path')
probs = ill_replies(rr, 'probes')
for p, pr, pb in zip(POINTS, paths, probs):
    within(pb['lux'], pr['lux'], 0.10, f"black room probes at {p} against path")
    print(f"  {p}: path {pr['lux']:.1f}, probes {pb['lux']:.1f}")
print("ok: black room within 10 % at three points (only sky through the window)")
print("PASS 13")
