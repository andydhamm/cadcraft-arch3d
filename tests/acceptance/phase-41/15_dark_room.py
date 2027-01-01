#!/usr/bin/env python3
# Room R closed (no window): the raster picture is black too, no channel above 3, where today
# the flat ambient and the unshadowed sun made it white. The switch off gives today's white
# back to the pixel.
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

tmp = tempfile.mkdtemp()
CAM = {'kind': 'full', 'eye': [2.5, 1, 1.5], 'target': [2.5, 3.9, 1.2], 'fov': 60}
BASE = {'style': 'shaded', 'final': 'raster', 'exposure': {'ev100': 9.9}}

def shot(name, **kw):
    p = os.path.join(tmp, name)
    d = dict(BASE); d.update(kw)
    return p, render_cmd(p, CAM, [320, 200], **d)

on, off = shot('on.png'), shot('off.png', bounceLight=False)
rr, rs = rendered(R_ROOM + [on[1], off[1]], 'closed room, switch on and off')
for r in rs:
    if r.get('ok') is not True or r.get('finalMode') != 'raster':
        fail(f'not a final raster: {json.dumps(r)[:400]}')
if digest(on[0]) == digest(off[0]):
    fail('the switch changes nothing in a closed room')
w, h, p = img(on[0])
mx = max(max(px) for px in p)
print(f'grid on: max channel {mx} (today: 255 everywhere)')
if mx > 3:
    fail(f'closed room with the grid on: a channel reads {mx}, want at most 3')
_, _, q = img(off[0])
if min(min(px) for px in q) < 200:
    fail('switch off does not give today\'s white closed room back')
print('ok: closed room black with the grid, white with the switch off')
print('PASS 15')
