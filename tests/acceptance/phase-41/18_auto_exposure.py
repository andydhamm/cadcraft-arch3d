#!/usr/bin/env python3
# With exposure auto the meter reads the same light as the shader: the ev100 of the raster
# reply for Room R lies within half a stop of the path tracer's (today they were 14.7 and 9.9).
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

tmp = tempfile.mkdtemp()
CAM = {'kind': 'full', 'eye': [2.5, 0.4, 1.5], 'target': [2.5, 3.9, 1.2], 'fov': 60}
raster = os.path.join(tmp, 'raster.png')
path = os.path.join(tmp, 'path.png')
rr, rs = rendered(R_SETUP + [
    render_cmd(raster, CAM, [320, 200], style='shaded', final='raster', exposure='auto'),
    render_cmd(path, CAM, [320, 200], style='shaded', final='path', exposure='auto', spp=128, seed=1, denoise=False),
], 'Room R, auto exposure, raster and path')
if [r.get('finalMode') for r in rs] != ['raster', 'path']:
    fail(f'modes: {[r.get("finalMode") for r in rs]}')
ev_r, ev_p = num(rs[0].get('ev100'), 'raster ev100'), num(rs[1].get('ev100'), 'path ev100')
print(f'ev100: raster {ev_r}, path {ev_p}')
if abs(ev_r - ev_p) > 0.5:
    fail(f'auto exposure: raster ev100 {ev_r} is more than half a stop from path {ev_p}')
print('ok: the meter reads the same light as the shader')
print('PASS 18')
