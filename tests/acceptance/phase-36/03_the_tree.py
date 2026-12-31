#!/usr/bin/env python3
# The panel shows project.list as a tree. Double-click opens an item, F2 renames it in place (Enter takes the name, Escape leaves it, a
# refusal keeps the field open and says why), a right-click has the buttons the edit toolbar has for the same thing, the search filters.
# What the old commands and the old places add, rename or delete stands in the tree in the next picture, and the other way round.
# A stub fails: a tree of its own that has to be told of a change, a menu of its own, a rename that asks at the command line.
# needs: p36-list, p36-commands, p36-tree, p36-tree-rename, p36-rows, p36-tree-menu, p36-old-places
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36ui.inc')).read())

HOUSE = pb_house()
r, _, _ = ui_script(HOUSE + [INSPECT], timeout=850)
pb_ready(r, HOUSE + [INSPECT], len(HOUSE) + 1, 'the house')


def like_list(tree, listed, what):
    have = [{k: x[k] for k in ('item', 'group', 'name', 'note', 'open', 'active', 'pinned')} for x in tree['rows']]
    want = [{k: x[k] for k in ('item', 'group', 'name', 'note', 'open', 'active', 'pinned')} for x in listed['items']]
    if have != want:
        fail(f'{what}: the tree is not project.list: ' + str([(a, b) for a, b in zip(have, want) if a != b][:2]) + f' ({len(have)} and {len(want)})')


# The old commands change the drawing; the tree follows at once.
CHANGES = [R('planview', name='Lights', open=False), R('planview.edit', name='Beds', rename='Rooms'), R('camera', name='Yard', kind='orbit', azimuth=5),
           R('camera.delete', name='Garden'), R('sheet.edit', name='A1', rename='P1'), R('schedule', kind='door', at=[30, 0]), R('view.delete', id='v3'),
           R('sheet.open', name='A2'), R('layout.set', name='Model'), R('u'), R('level.show', level=1)]
s = HOUSE + [PB_OPEN, PB_LIST, INSPECT]
for c in CHANGES:
    s += [c, INSPECT, PB_LIST]
r, _, _ = ui_script(s, timeout=850)
n = len(HOUSE)
like_list(pb_tree(r, n + 2), ok(r, n + 1, 'project.list'), 'opened')
for k, c in enumerate(CHANGES):
    like_list(pb_tree(r, n + 4 + 3 * k), ok(r, n + 5 + 3 * k, 'project.list'), json.dumps(c))
t = pb_tree(r, n + 2)
if [g['group'] for g in t['groups']] != ['floors', 'plans', 'views', 'cameras', 'sheets', 'schedules', 'framing'] or any(g['closed'] for g in t['groups']):
    fail('the tree shows the groups that have something in them, open: ' + str([g['group'] for g in t['groups']]))
if not eb_inside(pb_row(t, 'level:1')['rect'], t['rect']) or t['drawn'] != sum(1 for x in t['rows'] if x['rect']):
    fail('the rows that are drawn lie in the panel')

# By mouse and keyboard.
say = pb_script('the tree')
r = say(HOUSE + [PB_OPEN, INSPECT])
t = pb_tree(r, -1)
r = say([dict(click=eb_mid(pb_row(t, 'plan:Beds')['rect']), double=True), INSPECT])
view = r[-1]['reply']['workspaceView']
if [x['name'] for x in view['planTabs'] if x['active']] != ['Beds'] or not pb_row(pb_tree(r, -1), 'plan:Beds')['active']:
    fail('a double-click on a plan view opens it, in the tab strip too: ' + str(view['planTabs']))
before = r[-1]['reply']['view']
r = say([dict(click=eb_mid(pb_row(pb_tree(r, -1), 'view:v0')['rect'])), INSPECT])
if pb_tree(r, -1)['focused'] != 'view:v0' or r[-1]['reply']['view'] != before:
    fail('one click marks an item and opens nothing: ' + str(pb_tree(r, -1)['focused']))
r = say([dict(key='F2'), INSPECT, dict(text='Street side'), INSPECT, ESC, INSPECT, dict(key='F2'), dict(text='Street side'), ENTER, INSPECT, R('arch.inspect', views=True)])
if (pb_tree(r, 1)['rename'] or {}).get('text') != 'South Elevation' or pb_tree(r, 3)['rename']['text'] != 'Street side':
    fail('F2 opens the name in place, all of it selected: ' + str(pb_tree(r, 1)['rename']) + str(pb_tree(r, 3)['rename']))
if pb_tree(r, 5)['rename'] or pb_row(pb_tree(r, 5), 'view:v0')['name'] != 'South Elevation':
    fail('Escape leaves the name')
if pb_row(pb_tree(r, 9), 'view:v0')['name'] != 'Street side' or [v['name'] for v in r[10]['reply']['views'] if v['id'] == 'v0'] != ['Street side']:
    fail('Enter takes the new name')
r = say([dict(click=eb_mid(pb_row(pb_tree(r, 9), 'plan:Tiles')['rect'])), dict(key='F2'), dict(text='Beds'), ENTER, INSPECT, ESC, INSPECT])
if not pb_tree(r, 4)['rename'] or 'Beds' not in str(pb_tree(r, 4)['rename']['why']) or pb_tree(r, 6)['rename']:
    fail('a name that is taken keeps the field open and says why: ' + str(pb_tree(r, 4)['rename']))
pb_row(pb_tree(r, 6), 'plan:Tiles')

# The search, in names and in what stands behind them; the arrows and Enter.
r = say([dict(label='Search the project'), dict(text='elev'), INSPECT, ESC, INSPECT])
got = [x['name'] for x in pb_tree(r, 2)['rows']]
if sorted(got) != ['East Elevation', 'North Elevation', 'Street side', 'West Elevation'] or len(pb_tree(r, 4)['rows']) < 20:
    fail('the search finds names and kinds, Escape takes it back: ' + str(got))
r = say([dict(click=eb_mid(pb_row(pb_tree(r, 4), 'plan:Beds')['rect'])), dict(key='ArrowDown'), ENTER, INSPECT])
if pb_tree(r, -1)['focused'] != 'plan:Tiles' or not pb_row(pb_tree(r, -1), 'plan:Tiles')['active']:
    fail('Down goes to the next item, Enter opens it: ' + str(pb_tree(r, -1)['focused']))

# A right-click: the buttons of the edit toolbar for a camera and for a view (its toolbar shows when the thing itself is selected).
r = say([R('camera.use', name='Front'), CLEAR, INSPECT])
bar = eb_bar(r, 2, 'view3d', 'the edit toolbar of the active camera')
r = say([dict(click=eb_mid(pb_row(pb_tree(r, 2), 'camera:Front')['rect']), button='secondary'), INSPECT, ESC, R('select', handles=['a0030001']), INSPECT])
menu = pb_tree(r, 1)['menu']
if not bar or not menu or menu['item'] != 'camera:Front' or [(b['id'], b['command']) for b in menu['buttons']] != [(b['id'], b['command']) for b in bar['buttons']]:
    fail(f'the menu of a camera has the buttons of its toolbar: {menu and [b["id"] for b in menu["buttons"]]}, {bar and [b["id"] for b in bar["buttons"]]}')
bar, tree = eb_bar(r, 4, 'canvas', 'the edit toolbar of a view'), pb_tree(r, 4)
r = say([CLEAR, dict(click=eb_mid(pb_row(tree, 'view:v1')['rect']), button='secondary'), INSPECT])
menu = pb_tree(r, 2)['menu']
ids = [b['id'] for b in menu['buttons']] if menu else []
if not bar or ids != [b['id'] for b in bar['buttons']] or not {'project.open', 'project.rename', 'project.pin', 'view.sheet'} <= set(ids):
    fail(f'the menu of a view has the buttons of its toolbar: {ids}, {bar and [b["id"] for b in bar["buttons"]]}')
if any(not b['enabled'] and not b['why'] for b in menu['buttons']):
    fail('a greyed button says why')
r = say([dict(click=eb_mid(next(b['rect'] for b in menu['buttons'] if b['id'] == 'project.pin'))), INSPECT, R('u'), INSPECT, STATE])
if not pb_row(pb_tree(r, 1), 'view:v1')['pinned'] or pb_tree(r, 1)['rows'][0]['item'] != 'view:v1' or pb_row(pb_tree(r, 3), 'view:v1')['pinned']:
    fail('Pin puts the item on top, one undo takes it back')
if not any(x.startswith('project.pin') for x in r[4]['reply']['history']):
    fail('a button of the menu writes its command to the history: ' + str(r[4]['reply']['history'][-4:]))
print('PASS 03')
