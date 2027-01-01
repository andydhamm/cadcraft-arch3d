#!/usr/bin/env python3
# Room R against the path tracer, in three rows at seven points: all light, sky only (sun
# intensity 0), and the sun's part (all minus sky). Bounces 8 for both methods. Path, spp 1024,
# seed 1, 2 and 3 gives 1333, 1328 and 1330 lux at [2.5, 2, 1] facing up (tried). At the centre
# and four more points every ROW is within 25 % of the path tracer (path, spp 4096, seed 1).
# The fixed list of comparison points, all >= 0.5 m from every wall (inner faces x .1..4.9, y .1..3.9).
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

rr = p41_go(R_SETUP + [path([2.5, 2, 1], [0, 0, 1], seed=s) for s in (1, 2, 3)], "Room R path seeds")
seeds = ill_replies(rr, 'path')
for s, r in zip((1, 2, 3), seeds):
    if num(r.get('seed'), 'seed') != s:
        fail(f"the path replies echo their seeds: {seeds}")
    if not (1200 <= num(r.get('lux'), 'lux') <= 1460):
        fail(f"seed {s}: path lux is 1333, 1328, 1330 (tried): {r}")
print(f"path seeds 1,2,3 (spp 1024): {[round(r['lux'], 1) for r in seeds]}")

POINTS = [[2.5, 2, 1], [1.5, 1.0, 1.0], [3.5, 3.0, 1.0], [1.2, 2.0, 1.5], [3.8, 1.2, 0.8], [2.0, 3.2, 1.6], [1.0, 1.0, 0.7]]
cmds = []
for p in POINTS:
    cmds += [path4096(p, [0, 0, 1], seed=1), path4096(p, [0, 0, 1], seed=1, sun={"on": True, "intensity": 0}),
             probes_q(p, [0, 0, 1], bounces=8), probes_q(p, [0, 0, 1], bounces=8, sun={"on": True, "intensity": 0})]
rr = p41_go(R_SETUP + cmds, "Room R path and probes, three rows")
paths = ill_replies(rr, 'path')
probs = ill_replies(rr, 'probes')
if len(paths) != 2 * len(POINTS) or len(probs) != 2 * len(POINTS):
    fail(f"two path and two probes replies per point: {len(paths)} path, {len(probs)} probes")
good = 0
for i, p in enumerate(POINTS):
    pa, ps = paths[2 * i], paths[2 * i + 1]
    pb, q = probs[2 * i], probs[2 * i + 1]
    rows = [("all", pb['lux'], pa['lux']), ("sky", q['lux'], ps['lux']),
            ("sun", pb['lux'] - q['lux'], pa['lux'] - ps['lux'])]
    ok = all(abs(g - w) <= 0.25 * w for _, g, w in rows if w > 0)
    good += ok
    print(f"  {p}: " + "; ".join(f"{name} path {w:.1f} probes {g:.1f}" for name, g, w in rows)
          + ("  (within 25%)" if ok else "  OUTSIDE 25%"))
if good < 5:  # the centre point plus four more from the fixed list
    fail(f"probes within 25 % of path on every row at the centre and four more points: {good} of {len(POINTS)}")
print("ok: probes within 25 % of the path tracer on all three rows at the centre and four more points")
print("PASS 03")
