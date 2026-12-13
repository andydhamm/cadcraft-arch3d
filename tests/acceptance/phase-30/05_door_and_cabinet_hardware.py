#!/usr/bin/env python3
# D. Door hardware sets drawn on the leaf and listed in the door schedule; cabinet pulls, knobs, hinges and latches with a finish.
# needs: p30-doc-hardware, p30-arch-door-hardware, p30-arch3d-door-hardware, p30-cmd-door-hardware, p30-hardware-items, p30-cabinet-hardware, p30-place-door-hardware, p30-schedules
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
fresh_user_dir()
HW = {'handle': 'lever', 'function': 'privacy', 'deadbolt': True, 'hinges': 3, 'finish': 'brass'}
doors = [cmd('door', {'wall': 'w0', 'offset': 2.0, 'width': 0.9, 'hardware': HW}), cmd('door', {'wall': 'w1', 'offset': 2.0, 'width': 0.9}),
         cmd('door', {'wall': 'w2', 'offset': 2.0, 'width': 0.9, 'hardware': 'hardware:door-entry-handleset'})]
rr = go(ROOM + doors + [cmd('schedule', {'kind': 'door', 'columns': ['number', 'count', 'width', 'height', 'hardware'], 'at': [6, 4]}), INSPECT30], 'doors with hardware')
op = rows_of(inspected(rr), 'openings')
h0, h1, h2 = (op.get(k) or {}).get('hardware') for k in ('o0', 'o1', 'o2')) if False else [(op.get(k) or {}).get('hardware') for k in ('o0', 'o1', 'o2')]
if not isinstance(h0, dict) or any(h0.get(k) != v for k, v in HW.items()):
    fail('o0 hardware: ' + json.dumps(h0))
if h1 is not None:
    fail('a door made without hardware has none: ' + json.dumps(h1))
if not isinstance(h2, dict) or h2.get('handle') != 'handleset' or h2.get('function') != 'entry' or h2.get('deadbolt') is not True:
    fail('o2 takes the entry handleset item: ' + json.dumps(h2))
ha, db, hg = h0.get('handleAt'), h0.get('deadboltAt'), h0.get('hingesAt')
if not (isinstance(ha, list) and isinstance(db, list) and isinstance(hg, list) and len(hg) == 3):
    fail('o0 must report handleAt, deadboltAt and three hingesAt: ' + json.dumps(h0))
near(ha[2], 0.914, 1e-3, 'handle height above the floor')
near(db[2], 1.067, 1e-3, 'deadbolt height above the floor')
zs = [p[2] for p in hg]
if zs != sorted(zs) or zs[0] <= 0.05 or zs[-1] >= 2.1 or len(set(zs)) != 3:
    fail('the hinges are spread up the leaf: ' + str(zs))
span = abs(ha[0] - hg[0][0])
if not 0.78 <= span <= 0.90:
    fail('the handle is 0.06 m from the latch edge and the hinges on the other edge of the 0.9 m leaf; they are %.3f m apart along the wall' % span)
pts = [ha, db] + hg
rr2 = go(ROOM + doors + [cmd('build3d', {'probe': pts})], 'probing the hardware')
for p, hit in zip(pts, probes(rr2)['probe']):
    if part(hit) != 'hardware':
        fail('a probe at ' + json.dumps(p) + ' must find door hardware, found ' + json.dumps(hit))
rr2 = go(ROOM + [cmd('door', {'wall': 'w0', 'offset': 2.0, 'width': 0.9}), cmd('build3d', {'probe': pts})], 'probing a bare door')
if any(part(hit) == 'hardware' for hit in probes(rr2)['probe']):
    fail('a door without hardware builds none')
sh = None
for r in rr:
    if isinstance(r, dict) and r.get('kind') == 'door' and isinstance(r.get('rows'), list):
        sh = r
if not sh:
    fail('no door schedule reply: ' + json.dumps(rr)[-400:])
row = {m: x for x in sh['rows'] for m in x.get('members', [])}
cells = ' '.join(row['o0'].get('cells', [])).lower()
if not all(w in cells for w in ('lever', 'privacy', 'brass')):
    fail('the door schedule lists o0 hardware (lever, privacy, brass): ' + json.dumps(row['o0']))
if len({row[k].get('number') for k in ('o0', 'o1', 'o2')}) != 3:
    fail('three equal doors with different hardware are three schedule numbers: ' + json.dumps(sh['rows'])[:400])
print('ok: door hardware reported, built and scheduled')
rr = go(ROOM + doors + [cmd('opening.edit', {'id': 'o1', 'hardware': {'handle': 'knob', 'function': 'passage'}}), cmd('opening.edit', {'id': 'o0', 'hardware': None}),
                        cmd('opening.edit', {'id': 'o2', 'hardware': None}), cmd('library.place', {'item': 'hardware:door-passage-lever', 'at': [2.0, 4.0]}), INSPECT30], 'editing hardware')
op = rows_of(inspected(rr), 'openings')
h = op['o1'].get('hardware') or {}
if h.get('handle') != 'knob' or h.get('hinges') != 3 or h.get('finish') != 'satin-nickel' or h.get('deadbolt') is not False:
    fail('opening.edit hardware with defaults (3 hinges, satin nickel, no deadbolt): ' + json.dumps(h))
if op['o0'].get('hardware') is not None:
    fail('hardware: null removes it')
sw = [r for r in rr if isinstance(r, dict) and isinstance(r.get('swapped'), dict)]
if not sw or sw[-1]['swapped'].get('opening') != 'o2' or sw[-1]['swapped'].get('part') != 'hardware' or (op['o2'].get('hardware') or {}).get('handle') != 'lever':
    fail('a door hardware item placed over the north door goes onto it: ' + json.dumps(sw)[:300] + ' ' + json.dumps(op['o2'].get('hardware')))
for bad in ({'style': 'sliding', 'hardware': HW}, {'hardware': dict(HW, hinges=9)}, {'hardware': dict(HW, function='bank')}, {'hardware': 'hardware:nope'}):
    refused(ROOM, cmd('door', dict({'wall': 'w0', 'offset': 2.0, 'width': 0.9}, **bad)), 'door hardware out of range')
# cabinet hardware
items = lib_items(go(['library {}'], 'the library'))
hw = [i for i in items.values() if i.get('kind') == 'hardware']
folders = {}
for i in hw:
    if not isinstance(i.get('hardware'), dict) or not i['hardware'].get('finish'):
        fail(i['id'] + ': a hardware item carries its finish: ' + json.dumps(i)[:300])
    folders.setdefault(i.get('folder'), []).append(i['id'])
if len(folders.get('Pulls', [])) + len(folders.get('Knobs', [])) < 5 or len(folders.get('Hinges', [])) < 2 or len(folders.get('Latches', [])) < 2 or len(folders.get('Door hardware', [])) < 6:
    fail('hardware in the library: ' + json.dumps({k: len(v) for k, v in folders.items()}))
tmp = tempfile.mkdtemp()
cab = cmd('cabinet', {'kind': 'base', 'wall': 'w3', 'offset': 2.0, 'width': 0.9, 'fronts': 'doors', 'pull': 'hardware:pull-bar-128',
                      'hinge': 'hardware:hinge-butt', 'latch': 'hardware:latch-magnetic', 'hardwareFinish': 'brass'})
rr, (j, binc) = export_glb(ROOM + [cab, 'build3d {}', INSPECT30], tmp)
c = rows_of(inspected(rr), 'cabinets')['cb0']
n = c.get('doors')
if not isinstance(n, int) or n < 1:
    fail('the cabinet has doors: ' + json.dumps(c)[:300])
if (c.get('hinge'), c.get('latch'), c.get('hardwareFinish'), c.get('pull')) != ('hardware:hinge-butt', 'hardware:latch-magnetic', 'brass', 'hardware:pull-bar-128'):
    fail('the cabinet row names its hardware: ' + json.dumps({k: c.get(k) for k in ('pull', 'hinge', 'latch', 'hardwareFinish')}))
if c.get('hinges') != 2 * n or c.get('latches') != n:
    fail('%d doors take %d hinges and %d latches; the row says %r and %r' % (n, 2 * n, n, c.get('hinges'), c.get('latches')))
parts = reply_with(rr, 'parts', what='build3d').get('parts') or {}
if parts.get('hinge') != 2 * n or parts.get('latch') != n:
    fail('build3d parts: hinge %r, latch %r, expected %d and %d' % (parts.get('hinge'), parts.get('latch'), 2 * n, n))
mat, p, _ = pbr(j, 'cabinet-cb0-pull')
f = p.get('baseColorFactor') or [1, 1, 1, 1]
if p.get('metallicFactor', 1.0) < 0.9 or f[0] < f[2] + 0.15:
    fail('a brass pull is metallic and yellow: ' + json.dumps(p)[:200])
rr = go(ROOM + [cab, cmd('paint.object', {'item': 'hardware:knob-round', 'target': 'cabinet/cb0/pull', 'scope': 'object'}), INSPECT30], 'paint.object with a knob')
if rows_of(inspected(rr), 'cabinets')['cb0'].get('pull') != 'hardware:knob-round':
    fail('paint.object swaps the pull for the knob')
print('PASS 05')
