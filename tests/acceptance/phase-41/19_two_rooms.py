#!/usr/bin/env python3
# Two rooms with a 0.1 m wall between them: the window room lights up, the closed room stays
# black, on the floor along the wall as well. Nothing leaks through the wall.
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

tmp = tempfile.mkdtemp()
# West room x 0..4 (window in its south wall), east room x 4.1..8.1 (closed), partition x 4.
setup = [
    cmd('wall', {'points': [[0, 0], [8.1, 0], [8.1, 4], [0, 4]], 'closed': True, 'thickness': 0.2, 'height': 2.4}),
    cmd('wall', {'points': [[4, 0], [4, 4]], 'thickness': 0.1, 'height': 2.4}),
    cmd('roofauto', {'style': 'flat'}),
    cmd('roomdetect', {}),
    cmd('window', {'wall': 'w0', 'offset': 2.0, 'width': 1.5, 'height': 1.2, 'sill': 0.9}),
]
# From inside the closed (east) room, looking west at the partition and the floor along it.
cam = {'kind': 'full', 'eye': [6.5, 2, 1.5], 'target': [4.0, 2, 0.3], 'fov': 60}
out = os.path.join(tmp, 'closed.png')
# 640 x 400: at 320 x 200 the final render downsamples 2 x 2 and a subpixel through the
# 5 cm floor-slab seam at the partition shows as one dim pixel (clay shows it too, all light
# off: a geometry seam, not light through the wall).
rr, rs = rendered(setup + [render_cmd(out, cam, [640, 400], style='shaded', final='raster', exposure={'ev100': 9.9})],
                  'the closed room, looking at the shared wall')
w, h, p = img(out)
mx = max(max(px) for px in p)
print(f'closed room: max channel {mx}')
if mx > 3:
    fail(f'the closed room reads {mx} (light through the 0.1 m wall)')
print('ok: no light through the wall, floor along it included')
print('PASS 19')
