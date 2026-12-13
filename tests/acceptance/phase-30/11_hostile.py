#!/usr/bin/env python3
# Carry-forward: hostile input to every new surface is refused with an error, never a panic, and leaves nothing behind.
# needs: p30-cmd-material-new, p30-cmd-device-options, p30-cmd-door-hardware, p30-doc-fixture-kinds, p30-schedules, p30-library-copy-edit, p30-library-local-filing, p30-catalog-packages, p30-cabinet-hardware
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
fresh_user_dir()
W = {'wall': 'w0', 'side': 'left', 'offset': 1.0}
bads = [cmd('outlet', dict(W, kind='duplex', gangs=0)), cmd('outlet', dict(W, kind='duplex', gangs=99)), cmd('outlet', dict(W, kind='duplex', gangs=1.5)),
        cmd('outlet', dict(W, kind='duplex', style=5)), cmd('outlet', dict(W, kind='combo', ports=['data'] * 1000)), cmd('outlet', dict(W, kind='combo', ports='data')),
        cmd('outlet', dict(W, kind='fax')), cmd('switch', dict(W, kind='data')),
        cmd('material.new', {'name': 'a', 'roughness': -1}), cmd('material.new', {'name': 'a', 'metalness': 'shiny'}), cmd('material.new', {'name': 'a', 'size': [1e9, 1]}),
        cmd('material.new', {'name': 'a', 'colour': 'red'}), cmd('material.new', {'name': 'a', 'texture': '/nonexistent/x.png'}), cmd('material.new', {'name': 'a' * 5000}),
        cmd('material.new', {'name': 'a', 'pattern': {'shape': 'square', 'layout': 'grid', 'tile': [1e-9, 1], 'colours': ['#ffffff']}}),
        cmd('material.new', {'name': 'a', 'pattern': {'shape': 'star', 'layout': 'grid', 'tile': [0.3, 0.3], 'colours': ['#ffffff']}}),
        cmd('material.new', {'name': 'a', 'pattern': {'shape': 'square', 'layout': 'grid', 'tile': [0.3, 0.3], 'colours': ['#ffffff'] * 50}}),
        cmd('material.new', {'name': 'a', 'pattern': {'shape': 'square', 'layout': 'grid', 'tile': [0.3, 0.3], 'colours': ['#ffffff'], 'grout': {'width': 3, 'colour': '#000000'}}}),
        cmd('door', {'wall': 'w0', 'offset': 2.0, 'hardware': {'handle': 'lever', 'function': 'passage', 'hinges': -1}}),
        cmd('door', {'wall': 'w0', 'offset': 2.0, 'hardware': {'handle': 7}}), cmd('door', {'wall': 'w0', 'offset': 2.0, 'hardware': []}),
        cmd('door', {'wall': 'w0', 'offset': 2.0, 'hardware': {'handle': 'lever', 'function': 'passage', 'finish': 'plaid'}}),
        cmd('fixture', {'kind': 'reactor', 'at': [2, 2]}), cmd('schedule', {'kind': 'wiring'}), cmd('schedule', {'kind': 'electrical', 'columns': ['amps']}),
        cmd('cabinet', {'kind': 'base', 'wall': 'w0', 'offset': 2.0, 'hinge': 'hardware:nope'}), cmd('cabinet', {'kind': 'base', 'wall': 'w0', 'offset': 2.0, 'hardwareFinish': 'plaid'}),
        cmd('library.edit', {'item': 'user:nope', 'material': {'roughness': 0.5}}), cmd('library.edit', {'item': 'device:duplex', 'device': {'gangs': 2}}),
        cmd('library.local', {'path': '/nonexistent-folder-30', 'licence': 'CC0-1.0'}), cmd('library.local', {'path': '/tmp', 'licence': 'CC0-1.0', 'category': 'User catalog'}),
        cmd('library.local', {'path': '/tmp', 'licence': ''}), cmd('library.install', {'from': '/nonexistent-folder-30'}),
        cmd('paint.material', {'material': 'metal', 'target': 'electrical/el99', 'scope': 'component'}),
        cmd('library.icon', {'item': 'device:nope'}), cmd('library.place', {'item': 'device:duplex', 'at': [2.0, 2.0]})]
rc, rr, so, se = run(ROOM + bads + [INSPECT30, 'library {}'], expect_ok=False)
errs = errors(se)
if len(errs) != len(bads):
    told = ' '.join(errs)
    fail('%d of %d hostile commands were refused; stderr: %s' % (len(errs), len(bads), se[-1500:]))
insp = inspected(rr)
for key in ('electrical', 'fixtures', 'openings', 'cabinets', 'materials'):
    v = insp.get(key)
    if not isinstance(v, list) or v:
        fail('a refused command left something behind: ' + key + ' = ' + json.dumps(v)[:300])
left = [i for i in lib_items(rr).values() if i.get('catalog') in ('user', 'local')]
if left:
    fail('a refused command left library items behind: ' + str([i.get('id') for i in left]))
print('ok: %d hostile commands refused, nothing left behind' % len(bads))
print('PASS 11')
