#!/usr/bin/env python3
# H. Copy to User Catalog and Edit Library Item change each kind's real settings; a local folder of .glb models can be
# filed into any category.
# needs: p30-library-copy-edit, p30-builtin-devices, p30-hardware-items, p30-cabinet-hardware, p30-builtin-materials, p30-library-local-filing, p30-doc-fixture-kinds, p30-cmd-device-options
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
fresh_user_dir()
items = lib_items(go(['library {}'], 'the library'))
tile = sorted(i['id'] for i in items.values() if i.get('kind') == 'material' and (i.get('material') or {}).get('class') == 'tile' and i.get('catalog') == 'builtin')
if not tile:
    fail('no built-in tile material')
src = ['device:duplex', 'device:combo', 'hardware:pull-bar-128', 'fixture:water-heater', tile[0]]
for s in src:
    if s not in items:
        fail('no library item ' + s)
u = made(go([cmd('library.copy', {'item': s}) for s in src], 'Copy to User Catalog'))
if len(u) != len(src):
    fail('five copies expected: ' + str(u))
u_dev, u_combo, u_pull, u_wh, u_tile = u
rr = go([cmd('library.edit', {'item': u_dev, 'device': {'style': 'decorator', 'gangs': 2}}),
         cmd('library.edit', {'item': u_combo, 'device': {'ports': ['data', 'coax', 'hdmi'], 'gangs': 2}}),
         cmd('library.edit', {'item': u_pull, 'hardware': {'finish': 'black', 'size': [0.2, 0.012, 0.035]}}),
         cmd('library.edit', {'item': u_wh, 'size': [0.6, 0.6, 1.8]}),
         cmd('library.edit', {'item': u_tile, 'material': {'colour': '#336699'}}), 'library {}'], 'Edit Library Item')
it = lib_items(rr)
for i, of in ((u_dev, 'device'), (u_combo, 'device'), (u_pull, 'hardware'), (u_wh, 'fixture'), (u_tile, 'material')):
    if it[i].get('catalog') != 'user' or it[i].get('of') != of:
        fail(i + ': a user copy says what it copies (of: ' + of + '): ' + json.dumps({k: it[i].get(k) for k in ('catalog', 'of', 'kind')}))
if (it[u_dev].get('device') or {}).get('style') != 'decorator' or (it[u_dev].get('device') or {}).get('gangs') != 2:
    fail('edited device: ' + json.dumps(it[u_dev].get('device')))
if (it[u_combo].get('device') or {}).get('ports') != ['data', 'coax', 'hdmi']:
    fail('edited ports: ' + json.dumps(it[u_combo].get('device')))
if (it[u_pull].get('hardware') or {}).get('finish') != 'black':
    fail('edited hardware: ' + json.dumps(it[u_pull].get('hardware')))
if (it[u_tile].get('material') or {}).get('colour') != '#336699' or (it[u_tile].get('material') or {}).get('class') != 'tile':
    fail('edited material: ' + json.dumps(it[u_tile].get('material')))
if (items[tile[0]].get('material') or {}).get('colour') == '#336699' or it[tile[0]].get('material') != items[tile[0]].get('material'):
    fail('editing the copy must leave the stock tile as it was')
tmp = tempfile.mkdtemp()
# The cabinet has one door ('fronts': 'doors'), so its pull node holds one pull: a base cabinet's default drawer over a
# door has a pull on each front, all in the one node 'cabinet-cb0-pull' (phase 14) (operator 12-16).
rr, (j, binc) = export_glb(ROOM + [cmd('library.place', {'item': u_dev, 'at': [1.0, 0.1]}), cmd('library.place', {'item': u_combo, 'at': [2.0, 0.1]}),
                                   cmd('library.place', {'item': u_wh, 'at': [3.0, 3.0]}),
                                   cmd('cabinet', {'kind': 'base', 'wall': 'w2', 'offset': 2.0, 'width': 0.6, 'fronts': 'doors', 'pull': u_pull}),
                                   cmd('paint.material', {'material': u_tile, 'target': 'room/r0/floor', 'scope': 'component'}), INSPECT30], tmp)
insp = inspected(rr)
el = sorted(rows_of(insp, 'electrical').values(), key=lambda r: r.get('id'))
if len(el) != 2 or (el[0].get('kind'), el[0].get('style'), el[0].get('gangs')) != ('duplex', 'decorator', 2) or el[0].get('wall') != 'w0':
    fail('placing the edited outlet near the south wall puts a two-gang decorator duplex on it: ' + json.dumps(el)[:400])
if el[1].get('kind') != 'combo' or el[1].get('ports') != ['data', 'coax', 'hdmi']:
    fail('placing the edited combination plate keeps its ports: ' + json.dumps(el[1])[:300])
fx = list(rows_of(insp, 'fixtures').values())
if len(fx) != 1 or fx[0].get('kind') != 'water-heater':
    fail('placing the copied water heater: ' + json.dumps(fx)[:300])
near(fx[0].get('height'), 1.8, 1e-9, 'the edited water heater height')
if surfaces_of(insp).get('room/r0/floor', {}).get('material') != 'item:' + u_tile:
    fail('painting with the edited tile')
mat, p, _ = pbr(j, 'cabinet-cb0-pull')
lo, hi = node_box(j, 'cabinet-cb0-pull')
near(max(hi[k] - lo[k] for k in range(3)), 0.2, 0.005, 'the edited pull is 0.2 m long')
f = p.get('baseColorFactor') or [1, 1, 1, 1]
if max(f[:3]) > 0.15:
    fail('the edited pull is black: ' + json.dumps(f))
print('ok: copies of a device, a combination plate, a pull, a fixture and a material edit their real settings')
# a local folder filed into any category
roots = [tempfile.mkdtemp(prefix='cc-local-') for _ in range(4)]
shutil.copy(os.path.join(SAMPLE_DIR, 'light-wall.glb'), os.path.join(roots[0], 'plate-one.glb'))
shutil.copy(os.path.join(SAMPLE_DIR, 'pull-bar.glb'), os.path.join(roots[1], 'my-pull.glb'))
shutil.copy(os.path.join(SAMPLE_DIR, 'range-hood.glb'), os.path.join(roots[2], 'my-unit.glb'))
for sub, name in (('a', 'armchair.glb'), ('b', 'armchair-again.glb')):
    os.makedirs(os.path.join(roots[3], 'Furniture', sub))
    shutil.copy(os.path.join(SAMPLE_DIR, 'armchair.glb'), os.path.join(roots[3], 'Furniture', sub, name))
local = [cmd('library.local', {'path': roots[0], 'licence': 'CC0-1.0', 'category': 'Lighting and electrical', 'folder': 'Low voltage', 'symbolType': 'device', 'placement': 'wall'}),
         cmd('library.local', {'path': roots[1], 'licence': 'CC0-1.0', 'category': 'Cabinet parts', 'folder': 'Pulls', 'symbolType': 'pull'}),
         cmd('library.local', {'path': roots[2], 'licence': 'CC-BY-4.0', 'category': 'Appliances and plumbing fixtures', 'folder': 'Mechanical', 'symbolType': 'mechanical'}),
         cmd('library.local', {'path': roots[3], 'licence': 'research only', 'dedupe': True, 'noRedistribution': True})]
rr = go(ROOM + local + ['library {}', cmd('cabinet', {'kind': 'base', 'wall': 'w2', 'offset': 2.0, 'width': 0.6, 'pull': 'local:my-pull'}),
                        cmd('library.place', {'item': 'local:my-unit', 'at': [2.0, 2.0]}), INSPECT30], 'local folders')
it = lib_items(rr)
for i, cat, folder, st in (('local:plate-one', 'Lighting and electrical', 'Low voltage', 'device'), ('local:my-pull', 'Cabinet parts', 'Pulls', 'pull'),
                           ('local:my-unit', 'Appliances and plumbing fixtures', 'Mechanical', 'mechanical')):
    r = it.get(i)
    if not r or (r.get('category'), r.get('folder'), r.get('symbolType')) != (cat, folder, st):
        fail(i + ' must be filed under ' + cat + ' / ' + folder + ' as ' + st + ': ' + json.dumps(r)[:300])
if it['local:plate-one'].get('placement') != 'wall':
    fail('local:plate-one placement: ' + repr(it['local:plate-one'].get('placement')))
chairs = [r for i, r in it.items() if i.startswith('local:Furniture/')]
if len(chairs) != 1 or chairs[0].get('category') != 'Furniture' or chairs[0].get('redistributable') is not False:
    fail('two identical files with dedupe give one Furniture item that is not redistributable: ' + json.dumps(chairs)[:400])
last = [r for r in rr if isinstance(r, dict) and r.get('catalog') == 'local' and isinstance(r.get('skipped'), list)][-1]
if last.get('items') != 1 or len(last['skipped']) != 1 or 'duplicate' not in str(last['skipped'][0].get('reason', '')).lower():
    fail('the deduped folder reports one item and one duplicate skipped: ' + json.dumps(last)[:300])
insp = inspected(rr)
if rows_of(insp, 'cabinets')['cb0'].get('pull') != 'local:my-pull':
    fail('a local model filed as a pull is a cabinet pull')
f = furnishings_of(insp)
if len(f) != 1 or f[0].get('layer') != 'M-EQPM':
    fail('a local model filed as mechanical places on M-EQPM: ' + json.dumps(f)[:300])
print('PASS 08')
