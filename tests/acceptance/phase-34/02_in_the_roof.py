#!/usr/bin/env python3
# Where the pieces lie, read from the exported meshes and not from the replies: nothing under the ceiling, nothing over the top of the
# drawn rafters, both ends of every bottom chord on the plates; the top of the top chords is the rafters' own.
# A stub fails: a web that pokes through a chord into the room or the roof, a chord that ends short of the plate.
# needs: p34-truss-lay, p34-truss-command
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p34lib.inc')).read())

for name, args, eave, slope in [("walls 2.7", {}, 2.7, 0.5), ("walls 2.4", {"height": 2.4}, 2.4, 0.5), ("walls 2.4, 3/12", {"height": 2.4, "pitch": 3}, 2.4, 0.25)]:
    old, new = tr_points(tr_house(**args), name), tr_points(tr_house(**args) + [tr_on()], name)
    up = 0.184 * math.hypot(1, slope)
    parts = {r: new.get(f'roof-r0-frame-{r}') for r in TR_ROLES}
    if not parts['topChord'] or not parts['bottomChord'] or not parts['web']:
        fail(f"{name}: the frame has no meshes of the trusses: {sorted(k for k in new if 'roof' in k)}")
    for r, pts in parts.items():
        for x, y, z in pts or []:
            roof = eave + slope * (min(y, 7 - y) + 0.1) + up
            if z > roof + 0.002:
                fail(f"{name}: a {r} is {z - roof:.3f} m over the roof at {x:.2f}, {y:.2f}")
            if r != 'topChord' and z < 2.4 - 0.002:
                fail(f"{name}: a {r} hangs {2.4 - z:.3f} m into the room at {x:.2f}, {y:.2f}")
            if r != 'topChord' and not -0.055 <= y <= 7.055:
                fail(f"{name}: a {r} runs past the plates at {y:.3f}")
    ys = [p[1] for p in parts['bottomChord']]
    near(min(ys), -0.053, 0.002, f"{name}: the bottom chords start at the outer face of the south plate")
    near(max(ys), 7.053, 0.002, f"{name}: and end at that of the north one")
    plates = [z for x, y, z in new['wall-w0-frame-plate']]
    near(max(plates), 2.4, 0.002, f"{name}: the plates lie at the ceiling")
    top = lambda pts: max(z for x, y, z in pts)
    near(top(parts['topChord']), eave + slope * 3.6 + up, 0.003, f"{name}: the top chords meet at the peak")
    low = lambda pts: min(z for x, y, z in pts)
    near(low(parts['topChord']), low(old['roof-r0-frame-rafter']), 0.003, f"{name}: the tails are the rafters'")
print("PASS 02")
