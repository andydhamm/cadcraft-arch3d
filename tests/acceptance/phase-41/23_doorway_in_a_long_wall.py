#!/usr/bin/env python3
# An open doorway joins two rooms wherever it is in the wall between them. It was looked for at five places of the
# wall: with one 3 m along a wall of 12 m the room behind had no light at all, and the room before it half as much
# again as it should, because the way through was taken for a way out. Against the path tracer.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

# A south room 12 m long with two windows; behind it three rooms with none.
def house(at):
    wall = lambda *points, closed=False: cmd('wall', {'points': list(points), 'closed': closed, 'thickness': 0.2, 'height': 2.4})
    window = lambda offset: cmd('window', {'wall': 'w0', 'offset': offset, 'width': 1.8, 'height': 1.2, 'sill': 0.9})
    return [wall([0, 0], [12, 0], [12, 8], [0, 8], closed=True), wall([0, 4], [12, 4]), wall([4, 4], [4, 8]), wall([8, 4], [8, 8]),
            cmd('roomdetect', {}), window(3), window(9), cmd('casedopening', {'wall': 'w4', 'offset': at, 'width': 0.9, 'height': 2.1})]

UP = [0, 0, 1]
for at, behind, dark in ((3.0, [1.9, 6.5, 0.8], [10, 6, 0.8]), (10.9, [10, 6, 0.8], [1.9, 6.5, 0.8])):
    places = [[1.9, 2, 0.8], [9, 2, 0.8], behind, dark]
    rr = p41_go(house(at) + [c for p in places for c in (path4096(p, UP, seed=1), probes_q(p, UP))], f'a doorway at {at}')
    for p, pr, pb in zip(places, ill_replies(rr, 'path'), ill_replies(rr, 'probes')):
        print(f"  doorway at {at}, {p}: path {pr['lux']:.0f}, probes {pb['lux']:.0f}")
        if p == dark:
            if pb['lux'] > 0.5:
                fail(f'light in a room nothing leads into: {pb}')
        else:
            within(pb['lux'], pr['lux'], 0.35, f'doorway at {at}, {p}')
print('PASS 23')
