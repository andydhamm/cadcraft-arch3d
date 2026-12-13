#!/usr/bin/env python3
# F. More plumbing fixtures and faucets; mechanical equipment as placeable objects with plan symbols and schedule entries.
# needs: p30-doc-fixture-kinds, p30-fixture-meshes-plumbing, p30-fixture-meshes-mechanical, p30-fixture-plan-symbols, p30-schedules
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
fresh_user_dir()
kinds = list(MECH) + list(PLUMB)
place = [cmd('fixture', {'kind': k, 'at': [1.5 + 2.0 * (n % 5), 1.5 + 2.5 * (n // 5)]}) for n, k in enumerate(kinds)]
extra = [cmd('fixture', {'kind': 'water-heater', 'at': [10.5, 10.5]}), cmd('fixture', {'kind': 'sink', 'at': [10.5, 8.0]})]
tmp = tempfile.mkdtemp()
rr, (j, binc) = export_glb(room_cmds(0, 0, 12, 12, 3.0) + place + extra + [cmd('schedule', {'kind': 'fixture', 'at': [14, 10]}), INSPECT30], tmp)
fx = rows_of(inspected(rr), 'fixtures')
if len(fx) != len(kinds) + 2:
    fail('%d fixtures placed of %d' % (len(fx), len(kinds) + 2))
sink_layer = fx['fx%d' % (len(kinds) + 1)].get('layer')
codes = {}
for n, k in enumerate(kinds):
    r, name = fx['fx%d' % n], 'fixture-fx%d' % n
    if r.get('kind') != k:
        fail('fx%d is %r, expected %s' % (n, r.get('kind'), k))
    lo, hi = node_box(j, name)
    if k in MECH:
        size, elev, code = MECH[k]
        for a, key in enumerate(('width', 'depth', 'height')):
            near(r.get(key), size[a], 1e-9, k + ' ' + key)
            near(hi[a] - lo[a], size[a], 2e-3, k + ' built ' + key)
        near(lo[2], elev, 2e-3, k + ' stands at elevation')
        if r.get('symbol') != code:
            fail(k + ': plan symbol ' + repr(r.get('symbol')) + ', expected ' + code)
        layer = 'E-POWR-PANL' if k == 'electrical-panel' else 'M-EQPM'
        if r.get('layer') != layer:
            fail(k + ': layer ' + repr(r.get('layer')) + ', expected ' + layer)
    else:
        if r.get('layer') != sink_layer:
            fail(k + ': a plumbing fixture is on the sink layer ' + repr(sink_layer) + ', not ' + repr(r.get('layer')))
        if not all(num(r.get(key), k + ' ' + key) > 0 for key in ('width', 'depth', 'height')):
            fail(k + ' has no size')
        if not (isinstance(r.get('symbol'), str) and r['symbol']):
            fail(k + ': no plan symbol code')
    codes[k] = r.get('symbol')
    if k not in ('sump-pump', 'electrical-panel') and len(node_positions(j, binc, name)) <= 24:
        fail(k + ' is built as a plain box')
if len(set(codes.values())) != len(codes):
    fail('each new kind has its own plan symbol code: ' + json.dumps(codes))
print('ok: %d new fixture kinds placed, sized, on their layers: %s' % (len(kinds), json.dumps(codes)))
# the tank is round and the tankless heater hangs on the wall
lo, hi = node_box(j, 'fixture-fx0')
c = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2]
lo2, hi2 = node_box(j, 'fixture-fx1')
c2 = [(lo2[0] + hi2[0]) / 2, (lo2[1] + hi2[1]) / 2]
pts = [[c[0], c[1], 0.75], [lo[0] + 0.02, lo[1] + 0.02, 0.75], [c2[0], c2[1], 1.5], [c2[0], c2[1], 0.5]]
rr2 = go(room_cmds(0, 0, 12, 12, 3.0) + place + [cmd('build3d', {'probe': pts})], 'probing the heaters')
hits = [part(h) for h in probes(rr2)['probe']]
if hits[0] != 'fixture' or hits[1] is not None or hits[2] != 'fixture' or hits[3] is not None:
    fail('probes [tank centre, tank box corner, tankless body, under it] found ' + str(hits) + ', expected [fixture, None, fixture, None]')
sh = None
for r in rr:
    if isinstance(r, dict) and r.get('kind') == 'fixture' and isinstance(r.get('rows'), list):
        sh = r
if not sh:
    fail('schedule {kind: fixture} gave no rows: ' + json.dumps(rr)[-400:])
row = {m: x for x in sh['rows'] for m in x.get('members', [])}
if set(row) != set(fx):
    fail('the fixture schedule lists ' + str(sorted(row)) + ', the drawing has ' + str(sorted(fx)))
wh = row['fx0']
if wh.get('count') != 2 or wh is not row['fx%d' % len(kinds)] or not str(wh.get('number', '')).startswith('F'):
    fail('the two water heaters share one row F.. with count 2: ' + json.dumps(wh))
items = lib_items(go(['library {}'], 'the library'))
for k in kinds:
    it = items.get('fixture:' + k)
    if not it or it.get('kind') != 'fixture' or it.get('category') != 'Appliances and plumbing fixtures':
        fail('no library item fixture:' + k)
    if k in MECH and it.get('folder') != 'Mechanical':
        fail('fixture:' + k + ' is filed under ' + repr(it.get('folder')) + ', not Mechanical')
rr = go(room_cmds(0, 0, 12, 12, 3.0) + [cmd('library.place', {'item': 'fixture:furnace', 'at': [3, 3]}), INSPECT30], 'placing a furnace from the library')
if [r.get('kind') for r in rows_of(inspected(rr), 'fixtures').values()] != ['furnace']:
    fail('library.place of fixture:furnace places a furnace')
print('PASS 07')
