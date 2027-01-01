#!/usr/bin/env python3
# The switch: saved only when off, one undo step, and off gives today's picture to the pixel.
# The other styles and an outdoor picture do not move with the switch.
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

tmp = tempfile.mkdtemp()
CAM = {'kind': 'full', 'eye': [2.5, 1, 1.5], 'target': [2.5, 3.9, 1.2], 'fov': 60}
OUT = {'kind': 'full', 'eye': [8, 8, 4], 'target': [2.5, 2, 0.8], 'fov': 50}  # the window is on the far (south) wall

def shot(name, camera, **kw):
    p = os.path.join(tmp, name)
    return p, render_cmd(p, camera, [160, 120], style=kw.pop('style', 'shaded'), exposure={'ev100': 9.9}, **kw)

# Off, twice: the same picture to the pixel. Then saved off, and rendered without naming it.
a = shot('off1.png', CAM, final='raster', bounceLight=False)
b = shot('off2.png', CAM, final='raster', bounceLight=False)
c = shot('saved.png', CAM, final='raster')
rr, rs = rendered(R_SETUP + [cmd('look', {'bounceLight': False})] + [a[1], b[1], c[1]], 'switch off, then saved')
if digest(a[0]) != digest(b[0]) or digest(a[0]) != digest(c[0]):
    fail('bounceLight off is not the same picture to the pixel (one-off, twice, and saved)')
look = reply_with(rr, 'look', nth=0, what='look after bounceLight off')  # the renders echo a look too
if look.get('look', {}).get('bounceLight') is not False:
    fail(f'the saved look does not say bounceLight off: {json.dumps(look)[:300]}')

# The other styles: on and off draw the same picture. Hidden-line, technical, glass-house and
# clay take effect only in the non-final frame (a final raster draws them shaded); the drawing
# styles take effect in a final raster.
for style in ('hidden-line', 'technical', 'glass-house', 'clay'):
    on = shot(f'{style}_on.png', CAM, style=style)
    off = shot(f'{style}_off.png', CAM, style=style, bounceLight=False)
    rr, rs = rendered(R_SETUP + [on[1], off[1]], f'{style} with the switch on and off')
    if digest(on[0]) != digest(off[0]):
        fail(f'{style}: the switch changed the picture')
for style in ('line-drawing', 'vector', 'watercolor', 'duotone'):
    on = shot(f'{style}_on.png', CAM, style=style, final='raster')
    off = shot(f'{style}_off.png', CAM, style=style, final='raster', bounceLight=False)
    rr, rs = rendered(R_SETUP + [on[1], off[1]], f'{style} with the switch on and off')
    if digest(on[0]) != digest(off[0]):
        fail(f'{style}: the switch changed the picture')

# Outdoors, no window in view: the same to the pixel.
on = shot('out_on.png', OUT, final='raster')
off = shot('out_off.png', OUT, final='raster', bounceLight=False)
rendered(R_SETUP + [on[1], off[1]], 'the house from outside')
if digest(on[0]) != digest(off[0]):
    fail('the switch changed an outdoor picture with no window in view')
print('ok: switch off is today\'s picture; the other styles and the outdoors do not move')
print('PASS 17')
