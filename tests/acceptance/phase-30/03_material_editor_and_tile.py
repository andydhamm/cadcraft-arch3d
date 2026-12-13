#!/usr/bin/env python3
# B. A material made in the editor paints a wall and survives saving and reopening the drawing (with no catalog);
# a texture image with a real-world size; tile from parameters.
# needs: p30-cmd-material-new, p30-library-copy-edit, p30-cmd-paint-materials, p30-arch3d-material-spec, p30-arch3d-tile-pattern, p30-io-material-roundtrip
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
home = fresh_user_dir()
tmp = tempfile.mkdtemp()
stripes = os.path.join(tmp, 'stripes.png')
write_png(stripes, 8, 8, lambda x, y: (255, 0, 0) if x < 4 else (0, 0, 255))
rr = go([cmd('material.new', {'name': 'Sea glass', 'class': 'glass', 'colour': '#3fa7a0', 'roughness': 0.1, 'transparency': 0.6}),
         cmd('material.new', {'name': 'Stripes', 'class': 'siding', 'texture': stripes, 'size': [0.5, 0.25]}),
         cmd('material.new', {'name': 'Checker', 'class': 'tile', 'pattern': {'shape': 'square', 'layout': 'grid', 'tile': [0.3, 0.3],
                                                                           'colours': ['#f0f0f0', '#202020'], 'grout': {'width': 0.006, 'colour': '#c02020'}}}),
         cmd('material.new', {'name': 'Bond', 'class': 'tile', 'pattern': {'shape': 'rectangle', 'layout': 'brick', 'tile': [0.2, 0.1], 'colours': ['#a05030']}}),
         'library {}'], 'material.new')
new = [r for r in rr if isinstance(r, dict) and isinstance(r.get('item'), str) and isinstance(r.get('material'), dict)]
if len(new) != 4 or not all(r['item'].startswith('user:') for r in new):
    fail('material.new must answer {item: user:.., material: {..}} four times: ' + json.dumps(rr)[:500])
glass, stripe, checker, bond = [r['item'] for r in new]
near(new[0]['material'].get('transparency'), 0.6, 1e-9, 'Sea glass transparency')
for k in range(2):
    near(new[1]['material']['size'][k], [0.5, 0.25][k], 1e-9, 'Stripes size')
    near(new[2]['material']['size'][k], 0.6, 1e-9, 'Checker repeat (two colours of 0.3 m tiles in a grid)')
    near(new[3]['material']['size'][k], 0.2, 1e-9, 'Bond repeat (one 0.2 x 0.1 tile, two courses)')
items = lib_items(rr)
for i in (glass, stripe, checker, bond):
    it = items.get(i)
    if not it or it.get('catalog') != 'user' or not isinstance(it.get('material'), dict):
        fail(i + ' is not a user-catalog material: ' + json.dumps(it)[:300])
print('ok: four materials made: ' + ', '.join([glass, stripe, checker, bond]))

dxf = os.path.join(tmp, 'painted.dxf')
cmds = ROOM + [cmd('paint.material', {'material': glass, 'target': 'wall/w0/left', 'scope': 'component'}),
               cmd('paint.material', {'material': stripe, 'target': 'wall/w1/left', 'scope': 'component'}),
               cmd('paint.material', {'material': checker, 'target': 'room/r0/floor', 'scope': 'component'}), INSPECT30]


def judge(rr, j, binc, when):
    insp = inspected(rr)
    surf = surfaces_of(insp)
    for t, i in (('wall/w0/left', glass), ('wall/w1/left', stripe), ('room/r0/floor', checker)):
        if (surf.get(t) or {}).get('material') != 'item:' + i:
            fail(when + ': ' + t + ' has ' + repr((surf.get(t) or {}).get('material')) + ', expected item:' + i)
    specs = {m.get('id'): m for m in objects_named(insp, 'materials', 'materials')}
    for i in (glass, stripe, checker):
        if i not in specs:
            fail(when + ': the drawing does not hold the material ' + i + ': ' + str(sorted(specs)))
    near(specs[glass].get('transparency'), 0.6, 1e-9, when + ': Sea glass transparency in the drawing')
    if not specs[stripe].get('texture'):
        fail(when + ': Stripes lost its texture')
    mat, p, _ = pbr(j, 'wall-w0-left')
    f = p.get('baseColorFactor') or [1, 1, 1, 1]
    if mat.get('alphaMode') != 'BLEND':
        fail(when + ': the Sea glass face is not blended')
    near(f[3], 0.4, 0.02, when + ': Sea glass alpha (1 - transparency)')
    near(p.get('roughnessFactor', 1.0), 0.1, 0.01, when + ': Sea glass roughness')
    for k, v in enumerate(hexrgb('#3fa7a0')):
        near(f[k], srgb_lin(v), 0.03, when + ': Sea glass base colour channel %d' % k)
    mat, p, _ = pbr(j, 'wall-w1-left')
    if 'baseColorTexture' not in p:
        fail(when + ': the Stripes face has no texture')
    d = tempfile.mkdtemp()
    fr = image_fractions(j, binc, d, {'red': lambda r, g, b: r > 150 and g < 90 and b < 90, 'blue': lambda r, g, b: b > 150 and r < 90 and g < 90,
                                      'light': lambda r, g, b: min(r, g, b) > 200, 'dark': lambda r, g, b: max(r, g, b) < 70})
    if not any(v['red'] > 0.2 and v['blue'] > 0.2 for v in fr.values()):
        fail(when + ': no GLB image is the red and blue Stripes texture: ' + json.dumps(fr)[:500])
    if not any(0.015 <= v['red'] <= 0.08 and 0.40 <= v['light'] <= 0.50 and 0.40 <= v['dark'] <= 0.50 for v in fr.values()):
        fail(when + ': no GLB image is the Checker tile (about 4 % red grout, the rest half light, half dark): ' + json.dumps(fr)[:600])


out = os.path.join(tmp, 'a.glb')
rr = go(cmds + [cmd('export', {'path': out})], 'painting with the new materials', save=dxf)
judge(rr, *glb(out), when='as painted')
print('ok: the wall, the second wall and the floor carry the new materials')
# reopen with an empty user catalog: the drawing alone holds them
fresh_user_dir()
out2 = os.path.join(tmp, 'b.glb')
rr = go([INSPECT30, cmd('export', {'path': out2})], 'the reopened drawing', file=dxf)
judge(rr, *glb(out2), when='reopened without the user catalog')
print('ok: the materials survive saving and reopening, with no catalog')
# editing a user material
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = home
rr = go([cmd('library.edit', {'item': glass, 'material': {'roughness': 0.5, 'colour': '#336699'}}), cmd('library.item', {'id': glass})], 'library.edit material')
rec = records(rr)[-1]
near(rec['material'].get('roughness'), 0.5, 1e-9, 'edited roughness')
if rec['material'].get('colour') != '#336699':
    fail('edited colour: ' + repr(rec['material'].get('colour')))
near(rec['material'].get('transparency'), 0.6, 1e-9, 'transparency kept by the edit')
for bad in ({'name': 'x', 'roughness': 1.5}, {'name': 'x', 'transparency': 0.99}, {'name': 'x', 'size': [0, 1]},
            {'name': 'x', 'pattern': {'shape': 'square', 'layout': 'grid', 'tile': [0.3, 0.3], 'colours': []}}, {'name': ''}):
    refused([], cmd('material.new', bad), 'a material out of range')
print('PASS 03')
