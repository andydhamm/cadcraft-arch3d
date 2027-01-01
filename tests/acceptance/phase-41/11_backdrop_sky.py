#!/usr/bin/env python3
# The sky with a backdrop: `backdrop {"kind": "sky"}` and an explicit sun direction (azimuth 180,
# elevation 45), so the light through the window is the baked sky environment, not the gradient.
# The same three rows as 03 (all light, sky only, the sun's part) at three points, bounces 8 for
# both methods, path spp 4096 seed 1: every row within 25 %.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

SUN = {"azimuth": 180, "elevation": 45}
POINTS = [[2.5, 2, 1], [1.5, 1.0, 1.0], [3.8, 1.2, 0.8]]
cmds = [cmd('backdrop', {"kind": "sky"})]
for p in POINTS:
    cmds += [path4096(p, [0, 0, 1], seed=1, sun=SUN),
             path4096(p, [0, 0, 1], seed=1, sun={**SUN, "intensity": 0}),
             probes_q(p, [0, 0, 1], bounces=8, sun=SUN),
             probes_q(p, [0, 0, 1], bounces=8, sun={**SUN, "intensity": 0})]
rr = p41_go(R_SETUP + cmds, "Room R with a sky backdrop")
paths = ill_replies(rr, 'path')
probs = ill_replies(rr, 'probes')
if len(paths) != 2 * len(POINTS) or len(probs) != 2 * len(POINTS):
    fail(f"two path and two probes replies per point: {len(paths)} path, {len(probs)} probes")
for i, p in enumerate(POINTS):
    pa, ps = paths[2 * i], paths[2 * i + 1]
    pb, q = probs[2 * i], probs[2 * i + 1]
    rows = [("all", pb['lux'], pa['lux']), ("sky", q['lux'], ps['lux']),
            ("sun", pb['lux'] - q['lux'], pa['lux'] - ps['lux'])]
    for name, g, w in rows:
        within(g, w, 0.25, f"{p} {name} row against path (backdrop sky)")
    print(f"  {p}: " + "; ".join(f"{name} path {w:.1f} probes {g:.1f}" for name, g, w in rows))
print("ok: probes within 25 % of the path tracer on all three rows with a sky backdrop")
print("PASS 11")
