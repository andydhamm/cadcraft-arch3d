#!/usr/bin/env python3
# A. Every built-in item's icon is drawn from the item: none is the placeholder sphere; doors, windows, plants, lights,
# cabinets, fixtures, front styles, face appliances, devices, hardware and groups are drawn from their own mesh.
# needs: p30-icon-core, p30-icon-casework, p30-icon-lights-groups, p30-icon-devices-hardware, p30-builtin-materials, p30-builtin-devices, p30-hardware-items, p30-doc-fixture-kinds
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
fresh_user_dir()
rr = go(ROOM + [cmd('library.place', {'item': 'chair-dining-wood', 'at': [1.0, 1.0]}), cmd('cabinet', {'kind': 'base', 'wall': 'w0', 'offset': 2.5}),
                cmd('library.add', {'objects': ['f0', 'cb0'], 'name': 'Chair and cabinet'}), 'library {}'], 'the library')
items = lib_items(rr)
MESH = ('door', 'window', 'plant', 'lightFixture', 'cabinet', 'fixture', 'frontStyle', 'faceAppliance', 'molding', 'device', 'hardware')
builtin = [i for i in items.values() if i.get('catalog') == 'builtin']
groups = [i for i in items.values() if i.get('catalog') == 'user']
if not groups:
    fail('library.add made no user item')
for k in MESH:
    if not any(i.get('kind') == k for i in builtin):
        fail('the library has no built-in item of kind ' + k)
want = builtin + groups
rc, rr, so, se = run([cmd('library.icon', {'item': i['id'], 'cache': False}) for i in want])
icons = [r for r in rr if isinstance(r, dict) and 'png' in r]
if len(icons) != len(want):
    fail('%d icons for %d items: %s' % (len(icons), len(want), ' | '.join(errors(se))[:600]))
tmp = tempfile.mkdtemp()
by_kind = {}
for k, it in enumerate(want):
    data, r = icon_png(icons, k)
    p = os.path.join(tmp, 'i%d.png' % k)
    open(p, 'wb').write(data)
    img = png(p)
    if (img[0], img[1]) != (128, 128):
        fail(it['id'] + ': the icon is %d x %d' % (img[0], img[1]))
    iou = disc_iou(img)
    if iou > 0.9:
        artifact(p, 'phase-30-placeholder-icon.png')
        fail(it['id'] + ': the icon is the placeholder sphere (its outline matches the bare disc, overlap %.2f)' % iou)
    n, colours = opaque_colours(img)
    # A backdrop's icon is its picture (drawn 'image'): the built-in Colour backdrop is one colour by nature, so only
    # the opaque-pixel count applies to backdrops (operator 12-16: backdrop:colour is a solid 128 x 128 swatch).
    if n < 300 or (colours < 2 and it.get('kind') != 'backdrop'):
        fail(it['id'] + ': the icon is nearly empty (%d opaque pixels, %d colours)' % (n, colours))
    kind = 'group' if it in groups else it.get('kind')
    want_drawn = 'mesh' if (kind in MESH or kind == 'group') else 'material' if kind in ('material', 'finish') else 'image' if kind == 'backdrop' else None
    if want_drawn and r.get('drawn') != want_drawn:
        fail(it['id'] + ' (kind ' + str(kind) + '): drawn ' + repr(r.get('drawn')) + ', expected ' + want_drawn)
    by_kind.setdefault(kind, []).append(hashlib.sha256(data).hexdigest())
for kind, hs in sorted(by_kind.items(), key=lambda kv: str(kv[0])):
    if len(hs) >= 2 and len(set(hs)) < 2:
        fail('every icon of kind ' + str(kind) + ' is the same picture')
    if kind in ('fixture', 'device', 'hardware', 'material') and len(set(hs)) < 0.6 * len(hs):
        fail('kind ' + str(kind) + ': only %d different icons for %d items' % (len(set(hs)), len(hs)))
print('ok: %d built-in icons and a group, none the placeholder (%s)' % (len(want), ', '.join('%s %d' % (str(k), len(v)) for k, v in sorted(by_kind.items(), key=lambda kv: str(kv[0])))))
# the preview turns: the same item from another side, larger, is another picture of the same mesh
door = sorted(i['id'] for i in builtin if i.get('kind') == 'door')[0]
rr = go([cmd('library.icon', {'item': door, 'cache': False, 'size': 256, 'yaw': -30}), cmd('library.icon', {'item': door, 'cache': False, 'size': 256, 'yaw': 60}),
         cmd('library.icon', {'item': door, 'cache': False, 'size': 256, 'yaw': 60})], 'the preview')
a, b, c = icon_png(rr, 0)[0], icon_png(rr, 1)[0], icon_png(rr, 2)[0]
if a == b or b != c:
    fail('the preview of ' + door + ' must change with yaw and be the same twice')
print('PASS 01')
