#!/usr/bin/env python3
# The reply of render says whether the probe grids lit it: done when a shaded still was drawn
# with bounce light on, off when it was not (a style that takes no grids, or the path tracer). A quick picture,
# and one where the path tracer cannot run, is the shaded one and has them.
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

tmp = tempfile.mkdtemp()
CAM = {'kind': 'full', 'eye': [2.5, 1, 1.5], 'target': [2.5, 3.9, 1.2], 'fov': 60}

def shot(name, **kw):
    p = os.path.join(tmp, name)
    return render_cmd(p, CAM, [160, 120], style=kw.pop('style', 'shaded'), **kw)

on = shot('on.png', final='raster')
off = shot('off.png', final='raster', bounceLight=False)
tech = shot('tech.png', final='raster', style='technical')
quick = shot('quick.png')
path = shot('path.png', final=True)
rr, rs = rendered(R_SETUP + [on, off, tech, quick, path], 'bounceLight in the render reply')
if len(rs) != 5:
    fail(f'five render replies, got {len(rs)}: {json.dumps(rr)[:600]}')
for what, reply, want in [('shaded raster', rs[0], 'done'), ('bounce light off', rs[1], 'off'), ('technical', rs[2], 'off'), ('quick', rs[3], 'done'),
                          ('path', rs[4], 'off' if rs[4].get('finalMode') == 'path' else 'done')]:
    if reply.get('bounceLight') != want:
        fail(f'{what}: bounceLight is {reply.get("bounceLight")!r}, want {want!r}: {json.dumps(reply)[:300]}')

# Looked into from above, without its roof, a room is lit by the open sky and not by its grid: the exposure is metered on
# what is drawn. In the evening it was metered on the lamp's bounced light, which was not in the picture: that was black.
OV = dict(kind='overview', level=0, cutaway=True)
EVENING = [cmd('lightfixture', {'room': 'r0', 'rows': 1, 'cols': 1}), cmd('sunangle', {'name': 'late', 'azimuth': 310, 'elevation': -1}),
           cmd('look', {'sun': {'angle': 'late'}, 'sky': True}), cmd('camera', {'name': 'over', **OV})]
above = [cmd('render', {'path': os.path.join(tmp, f'over{k}.png'), 'camera': 'over', 'size': [160, 120], 'final': f, 'bounceLight': b})
         for k, (f, b) in enumerate([('raster', True), ('raster', False), (False, True), (False, False)])]
rr, rs = rendered(R_SETUP + EVENING + above, 'an overview in the evening')
ev = [round(r['ev100'], 6) for r in rs]
if len(ev) != 4 or ev[0] != ev[1] or ev[2] != ev[3]:
    fail(f'the overview has the exposure of what it shows, with bounce light and without: {ev}')
print('PASS 22')
