#!/usr/bin/env python3
# Hostile: 129 rooms, a room clipped away by a cutaway, a camera inside a wall. The picture
# still comes, nothing panics.
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

tmp = tempfile.mkdtemp()
# 129 separate 2 x 2 rooms in a row.
many = []
for k in range(129):
    x = k * 3.0
    many.append(cmd('wall', {'points': [[x, 0], [x + 2, 0], [x + 2, 2], [x, 2]],
                             'closed': True, 'thickness': 0.2, 'height': 2.4}))
many += [cmd('roofauto', {'style': 'flat'}), cmd('roomdetect', {})]
out = os.path.join(tmp, 'many.png')
rc, rr, so, se = run(many + [render_cmd(out, {'kind': 'full', 'eye': [1, 1, 1.5], 'target': [1, 2, 0.8], 'fov': 60},
                                          [32, 24], style='shaded', final='raster', exposure={'ev100': 9.9})],
                     expect_ok=False)
if rc != 0 or errors(se):
    fail(f'129 rooms: {errors(se)[:4] or se[-600:]}')
if not os.path.exists(out):
    fail('129 rooms: no picture')

# A cutaway that clips the whole room away.
out = os.path.join(tmp, 'cut.png')
rc, rr, so, se = run(R_SETUP + [render_cmd(out, {'kind': 'full', 'eye': [2.5, 1, 1.5], 'target': [2.5, 3.9, 1.2], 'fov': 60},
                                           [64, 48], style='shaded', final='raster', exposure={'ev100': 9.9},
                                           clip={'min': [0, 0, 5], 'max': [5, 4, 6]})], expect_ok=False)
if rc != 0 or errors(se):
    fail(f'clipped away: {errors(se)[:4] or se[-600:]}')
if not os.path.exists(out):
    fail('clipped away: no picture')

# A camera inside a wall.
out = os.path.join(tmp, 'wall.png')
rc, rr, so, se = run(R_SETUP + [render_cmd(out, {'kind': 'full', 'eye': [2.5, 0.05, 1.5], 'target': [2.5, 3.9, 1.2], 'fov': 60},
                                          [64, 48], style='shaded', final='raster', exposure={'ev100': 9.9})],
                     expect_ok=False)
if rc != 0 or errors(se):
    fail(f'camera in a wall: {errors(se)[:4] or se[-600:]}')
if not os.path.exists(out):
    fail('camera in a wall: no picture')
print('ok: 129 rooms, a clipped-away room and a camera in a wall all draw')
print('PASS 20')
