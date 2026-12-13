#!/usr/bin/env python3
# C. Plate styles in one to four gangs, low-voltage outlets, combination plates: each with its plate, its plan symbol,
# its row in the electrical schedule, and paintable.
# needs: p30-doc-electrical-plates, p30-arch-device-plates, p30-arch3d-device-plates, p30-cmd-device-options, p30-render-io-devices, p30-paint-electrical, p30-schedules
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
fresh_user_dir()
D = [('outlet', {'kind': 'duplex', 'style': 'decorator', 'offset': 0.6}), ('outlet', {'kind': 'duplex', 'style': 'decorator', 'offset': 1.2}),
     ('switch', {'kind': 'single-pole', 'gangs': 2, 'offset': 1.8}), ('switch', {'kind': 'single-pole', 'style': 'decorator', 'offset': 2.3}),
     ('switch', {'kind': 'single-pole', 'offset': 2.6}), ('outlet', {'kind': 'data', 'offset': 3.0}),
     ('outlet', {'kind': 'combo', 'ports': ['data', 'coax', 'hdmi'], 'gangs': 2, 'offset': 3.5})]
E = [('outlet', {'kind': k, 'offset': 0.6 + 0.5 * n}) for n, k in enumerate(('phone', 'coax', 'hdmi', 'usb'))] + [('outlet', {'kind': 'gfci', 'gangs': 4, 'offset': 3.2}),
     ('outlet', {'kind': '240v', 'offset': 3.7}), ('switch', {'kind': 'three-way', 'gangs': 3, 'offset': 0.3}), ('switch', {'kind': 'dimmer', 'offset': 4.0})]
place = [cmd(c, dict(p, wall='w0', side='left')) for c, p in D] + [cmd(c, dict(p, wall='w1', side='left')) for c, p in E]
tmp = tempfile.mkdtemp()
rr, (j, binc) = export_glb(ROOM + place + [cmd('schedule', {'kind': 'electrical', 'at': [6, 4]}),
                                         cmd('paint.material', {'material': 'metal', 'target': 'electrical/el0', 'scope': 'component'}), INSPECT30], tmp)
el = rows_of(inspected(rr), 'electrical')
if len(el) != len(D) + len(E):
    fail('%d devices placed of %d' % (len(el), len(D) + len(E)))
spec = [dict(p, cmd=c) for c, p in D + E]
symbols = {}
for n, s in enumerate(spec):
    r = el.get('el%d' % n)
    if not r:
        fail('no device el%d' % n)
    what = 'el%d (%s)' % (n, s['kind'])
    if r.get('kind') != s['kind'] or r.get('style') != s.get('style', 'toggle') or r.get('gangs') != s.get('gangs', 1) or (r.get('ports') or []) != s.get('ports', []):
        fail(what + ': kind/style/gangs/ports ' + json.dumps({k: r.get(k) for k in ('kind', 'style', 'gangs', 'ports')}))
    g = s.get('gangs', 1)
    pl = r.get('plate') or [None, None]
    near(pl[0], 0.07 + 0.046 * (g - 1), 1e-9, what + ' plate width')
    near(pl[1], 0.115, 1e-9, what + ' plate height')
    layer = 'E-COMM' if s['kind'] in LOW + ('combo',) else 'E-LITE' if s['cmd'] == 'switch' else 'E-POWR'
    if r.get('layer') != layer:
        fail(what + ': layer ' + repr(r.get('layer')) + ', expected ' + layer)
    if not (isinstance(r.get('symbol'), str) and r['symbol']):
        fail(what + ': no plan symbol code')
    symbols.setdefault(s['kind'], r['symbol'])
    lo, hi = node_box(j, 'electrical-el%d' % n)
    along = (hi[0] - lo[0]) if n < len(D) else (hi[1] - lo[1])
    near(along, 0.07 + 0.046 * (g - 1), 1e-3, what + ' built plate width')
    near(hi[2] - lo[2], 0.115, 1e-3, what + ' built plate height')
if len(set(symbols.values())) != len(symbols):
    fail('each kind has its own plan symbol code: ' + json.dumps(symbols))
print('ok: %d devices, plates one to four gangs, symbols %s' % (len(el), json.dumps(symbols)))
if same_geometry(node_positions(j, binc, 'electrical-el3'), node_positions(j, binc, 'electrical-el4'), dx=0.3):
    fail('a decorator switch and a toggle switch build the same plate')
mat, p, prim0 = pbr(j, 'electrical-el0')
_, _, prim1 = pbr(j, 'electrical-el1')
if p.get('metallicFactor', 1.0) < 0.9 or prim0.get('material') == prim1.get('material'):
    fail('painting electrical/el0 with metal must change that plate alone: ' + json.dumps(p)[:200])
sched = sh = None
for r in rr:
    if isinstance(r, dict) and r.get('kind') == 'electrical' and isinstance(r.get('rows'), list):
        sh = r
if not sh:
    fail('schedule {kind: electrical} gave no rows: ' + json.dumps(rr)[-500:])
row = {m: x for x in sh['rows'] for m in x.get('members', [])}
if set(row) != set(el):
    fail('the electrical schedule lists ' + str(sorted(row)) + ', the drawing has ' + str(sorted(el)))
if row['el0'] is not row['el1'] or row['el0'].get('count') != 2:
    fail('the two decorator duplex outlets share one row with count 2: ' + json.dumps(row['el0']))
if row['el3'] is row['el4'] or row['el2'] is row['el4']:
    fail('a decorator switch, a toggle switch and a two-gang switch are three rows')
if not all(str(x.get('number', '')).startswith('E') for x in sh['rows']):
    fail('electrical schedule numbers are E01..: ' + str([x.get('number') for x in sh['rows']]))
if 'decorator' not in ' '.join(row['el0'].get('cells', [])).lower():
    fail('the row of a decorator outlet says so: ' + json.dumps(row['el0']))
rr = go(ROOM + place[:1] + [cmd('electrical.edit', {'id': 'el0', 'style': 'toggle', 'gangs': 3}), INSPECT30], 'electrical.edit')
r = rows_of(inspected(rr), 'electrical')['el0']
if r.get('style') != 'toggle' or r.get('gangs') != 3:
    fail('electrical.edit style and gangs: ' + json.dumps(r))
base = {'wall': 'w0', 'side': 'left', 'offset': 1.0}
for c, p in (('outlet', {'kind': 'duplex', 'gangs': 5}), ('outlet', {'kind': 'duplex', 'style': 'flat'}), ('outlet', {'kind': 'duplex', 'ports': ['data']}),
             ('outlet', {'kind': 'combo'}), ('outlet', {'kind': 'combo', 'ports': ['fax']}), ('switch', {'kind': 'dimmer', 'gangs': 0})):
    refused(ROOM, cmd(c, dict(p, **base)), 'a plate out of range')
print('PASS 04')
