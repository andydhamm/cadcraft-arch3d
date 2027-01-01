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
