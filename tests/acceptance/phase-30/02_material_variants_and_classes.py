#!/usr/bin/env python3
# B. Each finish class has several materials; glass, stone and metal are materials the painter's words reach.
# needs: p30-builtin-materials, p30-cmd-paint-materials, p30-arch3d-material-spec, p30-io-material-roundtrip, p30-icon-core
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
fresh_user_dir()
items = lib_items(go(['library {}'], 'the library'))
fin = sorted(i['name'].lower() for i in items.values() if i.get('kind') == 'finish')
if fin != ['brick', 'carpet', 'concrete', 'drywall', 'plaster', 'shingles', 'siding', 'tile', 'wood']:
    fail('the nine finish items must stay as they are: ' + str(fin))
mats = [i for i in items.values() if i.get('kind') == 'material']
by = {}
for m in mats:
    s = m.get('material')
    if not isinstance(s, dict):
        fail(m['id'] + ': a material item must carry its settings under material: ' + json.dumps(m)[:300])
    col = s.get('colour')
    if not (isinstance(col, str) and len(col) == 7 and col[0] == '#'):
        fail(m['id'] + ': colour ' + repr(col))
    sz = s.get('size')
    if not (isinstance(sz, list) and len(sz) == 2 and all(num(v, 'size') > 0 for v in sz)):
        fail(m['id'] + ': size ' + repr(sz))
    for k, hi in (('roughness', 1.0), ('metalness', 1.0), ('transparency', 0.95)):
        v = num(s.get(k), m['id'] + ' ' + k)
        if not 0.0 <= v <= hi:
            fail(m['id'] + ': ' + k + ' ' + str(v))
    by.setdefault(s.get('class'), []).append(m)
for c, n in (('tile', 3), ('carpet', 3), ('siding', 3), ('wood', 3), ('laminate', 2), ('concrete', 3), ('stone', 3), ('glass', 2), ('metal', 2)):
    if len(by.get(c, [])) < n:
        fail('class %s has %d materials, expected at least %d: %s' % (c, len(by.get(c, [])), n, sorted(m['id'] for m in by.get(c, []))))
for m in by['glass']:
    if m['material']['transparency'] < 0.3:
        fail(m['id'] + ': a glass must be transparent')
for m in by['metal']:
    if m['material']['metalness'] < 0.9:
        fail(m['id'] + ': a metal must be metallic')
for c in ('tile', 'carpet', 'stone', 'wood', 'concrete'):
    for m in by[c]:
        if m['material']['metalness'] > 0.1:
            fail(m['id'] + ': not a metal')
print('ok: classes ' + ', '.join('%s %d' % (c, len(v)) for c, v in sorted(by.items(), key=lambda kv: str(kv[0]))))
# icons: every material of a class shows itself (all different)
for c in ('tile', 'carpet', 'siding', 'wood', 'stone', 'glass', 'metal'):
    ids = sorted(m['id'] for m in by[c])
    rr = go([cmd('library.icon', {'item': i, 'cache': False}) for i in ids], 'icons of ' + c)
    hs = {hashlib.sha256(icon_png(rr, k)[0]).hexdigest() for k in range(len(ids))}
    if len(hs) != len(ids):
        fail('class %s: %d different icons for %d materials' % (c, len(hs), len(ids)))
# the painter's words
tmp = tempfile.mkdtemp()
paints = [cmd('paint.material', {'material': w, 'target': t, 'scope': 'component'}) for w, t in (('glass', 'wall/w0/left'), ('stone', 'wall/w1/left'), ('metal', 'wall/w2/left'))]
rr, (j, binc) = export_glb(ROOM + paints + [INSPECT30], tmp)
surf = surfaces_of(inspected(rr))
for w, t in (('glass', 'wall/w0/left'), ('stone', 'wall/w1/left'), ('metal', 'wall/w2/left')):
    got = (surf.get(t) or {}).get('material')
    if not (isinstance(got, str) and got.startswith('item:material:' + w + '-')):
        fail('painting with the word ' + w + ' must use a built-in ' + w + ' material; ' + t + ' has ' + repr(got))
mat, p, _ = pbr(j, 'wall-w0-left')
alpha = (p.get('baseColorFactor') or [1, 1, 1, 1])[3]
if mat.get('alphaMode') != 'BLEND' or alpha > 0.7:
    fail('the glass face must be transparent in the GLB: alphaMode %r, alpha %r' % (mat.get('alphaMode'), alpha))
mat, p, _ = pbr(j, 'wall-w1-left')
if 'baseColorTexture' not in p or p.get('metallicFactor', 1.0) > 0.1:
    fail('the stone face must be textured and not metallic: ' + json.dumps(p)[:300])
mat, p, _ = pbr(j, 'wall-w2-left')
if p.get('metallicFactor', 1.0) < 0.9:
    fail('the metal face must be metallic: ' + json.dumps(p)[:300])
words = ['brick', 'siding', 'wood', 'stone', 'glass', 'metal', 'plaster', 'drywall', 'tile', 'carpet', 'concrete']
# Plaster fits only ceilings and carpet only floors (phase 13's finish rules, finish_fits in crates/arch/src/paint.rs), so
# each word is painted on a surface it fits (operator 12-16: the painter refuses plaster and carpet on a wall by design).
fits = {'plaster': 'room/r0/ceiling', 'carpet': 'room/r0/floor'}
go(ROOM + [cmd('paint.material', {'material': w, 'target': fits.get(w, 'wall/w3/left'), 'scope': 'component'}) for w in words], 'every word the Material Painter offers')
print('PASS 02')
