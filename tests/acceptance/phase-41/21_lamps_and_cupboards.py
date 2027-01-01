#!/usr/bin/env python3
# Two things a plain room does not show. Lamps set in a ceiling that lies level with the slab above light the rooms of
# the modern house (the grid had 0.3 lux where there are 40,000). And a probe that stands inside a closed cupboard does
# not darken the front of it: places by the kitchen's cupboards, its refrigerator and its island had half their light.
# Both against the path tracer.
import os
from concurrent.futures import ThreadPoolExecutor
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

def sample(*names):
    """The commands of sample files, without cameras and what they take from a catalog that is not here."""
    rows = [c for n in names for c in json.load(open(os.path.join(ROOT, 'docs', 'arch3d', 'samples', n + '.json')))]
    return [cmd(c['cmd'], c['params']) for c in rows if c['cmd'] not in ('camera', 'furnishing.edit') and 'arch3d-samples' not in json.dumps(c)]

def both(house, places, **k):
    asked = [cmd('illuminance', {"at": at, "normal": n, "method": m, **k, **({"spp": 4096, "bounces": 8} if m == 'path' else {})})
             for at, n in places for m in ('path', 'probes')]
    rows = p41_go(house + asked, 'sample house', timeout=900)
    return list(zip(ill_replies(rows, 'path'), ill_replies(rows, 'probes')))

UP, DOWN, EAST, SOUTH, NORTH = [0, 0, 1], [0, 0, -1], [1, 0, 0], [0, -1, 0], [0, 1, 0]
LAMPS = [([3, 3, 1.2], UP), ([3, 3, 1.2], EAST), ([3, 5, 1.0], SOUTH), ([8, 4, 2.0], DOWN)]
BY_CUPBOARDS = [([0.36, 4.6, 1.5], SOUTH), ([1.0, 4.6, 1.2], SOUTH), ([1.7, 4.5, 2.3], DOWN), ([5.9, 4.5, 1.5], SOUTH),
                ([5.0, 4.9, 1.3], SOUTH), ([3.2, 3.4, 0.3], NORTH)]
with ThreadPoolExecutor(2) as pool:
    lamps = pool.submit(both, [c for c in sample('modern/house', 'modern/day') if not c.startswith('backdrop ')], LAMPS, sun={"on": False}, sky=False)
    kitchen = pool.submit(both, sample('kitchen/kitchen'), BY_CUPBOARDS, sun={"on": True}, sky=True)
for what, places, share, got in (('lamps', LAMPS, 0.20, lamps.result()), ('cupboards', BY_CUPBOARDS, 0.30, kitchen.result())):
    for (at, n), (a, b) in zip(places, got):
        print(f"  {what} {at} facing {n}: path {a['lux']:.0f}, grid {b['lux']:.0f}")
        within(b['lux'], a['lux'], share, f'{what} at {at} facing {n}')
print('PASS 21')
