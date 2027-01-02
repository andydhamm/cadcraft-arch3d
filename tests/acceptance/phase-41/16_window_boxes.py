#!/usr/bin/env python3
# Room R with the window: each of the four boxes is nearer to the path tracer than today's
# raster, compared in linear light (before the tone curve), and its luminance within 25 %.
import os, tempfile, math
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

tmp = tempfile.mkdtemp()
CAM = {'kind': 'full', 'eye': [2.5, 1, 1.5], 'target': [2.5, 3.9, 1.2], 'fov': 60}
BOXES = [(120, 70, 200, 120), (130, 170, 190, 195), (130, 3, 190, 20), (5, 80, 25, 120)]

def shot(name, **kw):
    p = os.path.join(tmp, name)
    return p, render_cmd(p, CAM, [320, 200], style='shaded', exposure={'ev100': 9.9}, **kw)

path = shot('path.png', final='path', spp=256, seed=1, denoise=False)
on = shot('on.png', final='raster')
off = shot('off.png', final='raster', bounceLight=False)
rr, rs = rendered(R_SETUP + [path[1], on[1], off[1]], 'Room R with the window, path and raster')
if [r.get('finalMode') for r in rs] != ['path', 'raster', 'raster']:
    fail(f'modes: {[r.get("finalMode") for r in rs]}')
ims = {name: img(p) for name, p in (('path', path[0]), ('on', on[0]), ('off', off[0]))}
lum = lambda c: 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
dist = lambda a, b: math.sqrt(sum((x - y) ** 2 for x, y in zip(a, b)))
for box in BOXES:
    want = box_mean(ims['path'], *box, linear=True)
    got = box_mean(ims['on'], *box, linear=True)
    old = box_mean(ims['off'], *box, linear=True)
    print(f'  {box}: path {want}  grid {got}  today {old}')
    if not dist(got, want) < dist(old, want):
        fail(f'{box}: the grid picture is not nearer the path tracer than today')
    if abs(lum(got) - lum(want)) > 0.25 * lum(want):
        fail(f'{box}: grid luminance {lum(got):.4f} is not within 25 % of path {lum(want):.4f}')
print('ok: every box nearer the path tracer than today, luminance within 25 %')
print('PASS 16')
