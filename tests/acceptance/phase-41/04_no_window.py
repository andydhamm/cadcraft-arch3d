#!/usr/bin/env python3
# The same room without the window gives 0 lux with both methods (path: tried). Probes must not invent light:
# with no exit there is no sky, and no sun or lamp reaches any hit through the closed room.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

rr = p41_go(R_ROOM + [path([2.5, 2, 1], [0, 0, 1], seed=1), probes_q([2.5, 2, 1], [0, 0, 1])], "Room R without a window")
pr = ill_replies(rr, 'path')[-1]
pb = ill_replies(rr, 'probes')[-1]
if num(pr.get('lux'), 'path lux') != 0.0:
    fail(f"no window, path gives 0 lux: {pr}")
if num(pb.get('lux'), 'probes lux') > 1.0:
    fail(f"no window, probes give 0 lux (<= 1): {pb}")
if pb.get('inRoom') is not True:
    fail(f"the point is in the room, with no window: {pb}")
print(f"ok: no window: path {pr['lux']}, probes {pb['lux']:.3f}")
print("PASS 04")
