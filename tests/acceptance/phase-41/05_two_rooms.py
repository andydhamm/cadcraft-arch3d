#!/usr/bin/env python3
# Two rooms: walls [0,0] [10,0] [10,4] [0,4] closed, roofauto flat, inner wall [5,0] to [5,4], roomdetect, the same
# window. At [7.5, 2, 1] the path tracer gives 0. With a door in the inner wall w4 at offset 2, 0.9 wide, 2.1 high,
# operation none (an empty opening) it gives 51 lux, and 1207 at [2.5, 2, 1] (tried). Probes: 0, and with the opening
# within 40 % of the mean of path's seeds 1, 2, 3 at spp 8192. The door light is noisy in the
# path tracer itself (41..123 lux over seeds 0..3, tried), so one seed is no yardstick.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

TWO = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 4], [0, 4]], "closed": True, "thickness": 0.2, "height": 2.4}),
       cmd('roofauto', {"style": "flat"}),
       cmd('wall', {"points": [[5, 0], [5, 4]], "thickness": 0.2, "height": 2.4}),
       cmd('roomdetect', {})]
DOOR = cmd('door', {"wall": "w4", "offset": 2, "width": 0.9, "height": 2.1, "sill": 0, "operation": "none"})

rr = p41_go(TWO + [R_WINDOW, path([7.5, 2, 1], [0, 0, 1], seed=1), probes_q([7.5, 2, 1], [0, 0, 1])], "two rooms, no door")
pr, pb = ill_replies(rr, 'path')[-1], ill_replies(rr, 'probes')[-1]
if num(pr.get('lux'), 'path lux') != 0.0:
    fail(f"no door, path gives 0 lux at [7.5, 2, 1]: {pr}")
if num(pb.get('lux'), 'probes lux') > 1.0:
    fail(f"no door, probes give 0 lux at [7.5, 2, 1]: {pb}")

rr = p41_go(TWO + [R_WINDOW, DOOR]
            + [ill([7.5, 2, 1], [0, 0, 1], method='path', spp=8192, bounces=8, seed=s) for s in (1, 2, 3)]
            + [path4096([2.5, 2, 1], [0, 0, 1], seed=1),
               # The door light diffuses through the opening one pass at a time; 16 passes to
               # converge where the path tracer's bounces=8 is roulette-converged.
               probes_q([7.5, 2, 1], [0, 0, 1], bounces=16), probes_q([2.5, 2, 1], [0, 0, 1], bounces=8)],
            "two rooms, door opening")
paths = ill_replies(rr, 'path')
pb_far, pb_near = ill_replies(rr, 'probes')
far_mean = sum(num(r.get('lux'), 'far path lux') for r in paths[:3]) / 3
near = paths[3]
if not (25 <= far_mean <= 110):
    fail(f"with the opening, path at [7.5, 2, 1] is 51 lux (tried), noisy over seeds: {paths[:3]}")
if not (1000 <= num(near.get('lux'), 'near path lux') <= 1450):
    fail(f"with the opening, path at [2.5, 2, 1] is 1207 lux (tried): {near}")
# The far room is compared with the mean of path's seeds 1, 2, 3 at spp 8192, not one seed: the
# path tracer's own seed noise there (41..123 lux over seeds 0..3, tried) makes one seed a
# worse yardstick. The criterion is within 40 %.
within(pb_far['lux'], far_mean, 0.40, "probes at [7.5, 2, 1] with the opening against the mean of path")
within(pb_near['lux'], near['lux'], 0.25, "probes at [2.5, 2, 1] with the opening against path")
print(f"ok: no door 0/0; with opening far path mean {far_mean:.1f} probes {pb_far['lux']:.1f}, near path {near['lux']:.1f} probes {pb_near['lux']:.1f}")
print("PASS 05")
