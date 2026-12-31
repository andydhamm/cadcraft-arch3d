#!/usr/bin/env python3
# Room R against the path tracer. Path, spp 1024, bounces 8, sky true, sun on: 1333, 1328 and 1330 lux with seeds 1,
# 2 and 3 at [2.5, 2, 1] facing up (tried). Method probes is within 25 % of the path tracer there, and at four more
# points from a fixed list, each 0.5 m and more away from the walls (all six are tried and reported).
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

rr = p41_go(R_SETUP + [path([2.5, 2, 1], [0, 0, 1], seed=s) for s in (1, 2, 3)], "Room R path seeds")
seeds = ill_replies(rr, 'path')
for s, r in zip((1, 2, 3), seeds):
    if num(r.get('seed'), 'seed') != s:
        fail(f"the path replies echo their seeds: {seeds}")
    if not (1200 <= num(r.get('lux'), 'lux') <= 1460):
        fail(f"seed {s}: path lux is 1333, 1328, 1330 (tried): {r}")
print(f"path seeds 1,2,3: {[round(r['lux'], 1) for r in seeds]}")

# The fixed list of comparison points, all >= 0.5 m from every wall (inner faces x .1..4.9, y .1..3.9).
POINTS = [[1.5, 1.0, 1.0], [3.5, 3.0, 1.0], [1.2, 2.0, 1.5], [3.8, 1.2, 0.8], [2.0, 3.2, 1.6], [1.0, 1.0, 0.7]]
cmds = R_SETUP + [path([2.5, 2, 1], [0, 0, 1], seed=1), probes_q([2.5, 2, 1], [0, 0, 1])]
for p in POINTS:
    cmds += [path(p, [0, 0, 1], seed=1), probes_q(p, [0, 0, 1])]
rr = p41_go(cmds, "Room R path and probes")
paths = ill_replies(rr, 'path')
probs = ill_replies(rr, 'probes')
if len(paths) != len(probs) or len(paths) != 1 + len(POINTS):
    fail(f"one path and one probes reply per point: {len(paths)} path, {len(probs)} probes")
within(probs[0]['lux'], paths[0]['lux'], 0.25, "probes at [2.5, 2, 1] against path")
good = 0
for p, pr, pb in zip([[2.5, 2, 1]] + POINTS, paths, probs):
    ok = abs(pb['lux'] - pr['lux']) <= 0.25 * pr['lux']
    good += ok
    print(f"  {p}: path {pr['lux']:.1f}, probes {pb['lux']:.1f} ({'within 25%' if ok else 'OUTSIDE 25%'})")
if good < 5:  # the centre point plus four more from the fixed list
    fail(f"probes within 25 % of path at the centre and four more points: {good} of {len(paths)}")
print("ok: probes within 25 % of the path tracer at the centre and four more points")
print("PASS 03")
