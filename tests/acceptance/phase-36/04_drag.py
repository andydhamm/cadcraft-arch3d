#!/usr/bin/env python3
# Dragging a row onto another of its group puts it before that one, in the drawing (planview.list has the new order), in one undo step.
# Dragged onto an open sheet a view is placed there, its middle under the pointer. A drop where it cannot go changes nothing and says why.
# A stub fails: an order only the tree knows, a drop that places at the corner or beside the pointer, a drag that also opens the item.
# needs: p36-order, p36-place, p36-tree, p36-tree-drag
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36ui.inc')).read())

HOUSE = pb_house()
say = pb_script('dragging')
r = say(HOUSE + [INSPECT])
pb_ready(r, HOUSE + [INSPECT], len(HOUSE) + 1, 'the house')
r = say([PB_OPEN, INSPECT, R('planview.list')])
t = pb_tree(r, 1)
plans = [p['name'] for p in r[2]['reply']['planViews'] if p['kind'] != 'framing']
if [x['name'] for x in t['rows'] if x['group'] == 'plans'] != plans:
    fail('the plan views stand in the tree in their order')


def drag(tree, a, to, **more):
    return dict(drag=eb_mid(pb_row(tree, a)['rect']), to=[to], screen=True, **more)


over = pb_row(t, 'plan:Floor Plan')['rect']
target = [over[0] + over[2] / 2, over[1] + over[3] * 0.25]
r = say([drag(t, 'plan:Tiles', target, hold=True), INSPECT, dict(release=True), R('planview.list'), INSPECT, R('u'), R('planview.list')])
held = pb_tree(r, 1)['drag']
if held != {'item': 'plan:Tiles', 'to': 'before plan:Floor Plan'}:
    fail('while it is dragged the tree says where it would go: ' + str(held))
want = [p for p in plans if p != 'Tiles']
want.insert(want.index('Floor Plan'), 'Tiles')
got = [p['name'] for p in r[3]['reply']['planViews'] if p['kind'] != 'framing']
if got != want or [x['name'] for x in pb_tree(r, 4)['rows'] if x['group'] == 'plans'] != want or pb_tree(r, 4)['drag']:
    fail(f'the order after the drag: {got}, wanted {want}')
if [p['name'] for p in r[6]['reply']['planViews'] if p['kind'] != 'framing'] != plans or r[4]['reply']['workspaceView']['planTabs'] != r[1]['reply']['workspaceView']['planTabs']:
    fail('one undo takes the order back, and a drag opens nothing')

# Where it cannot go: into another group, and a floor.
r = say([INSPECT])
t = pb_tree(r, 0)
r = say([PB_LIST, STATE, drag(t, 'plan:Tiles', eb_mid(pb_row(t, 'camera:Front')['rect'])), drag(t, 'level:0', [target[0], pb_row(t, 'level:1')['rect'][1] + 3]), PB_LIST, STATE])
if r[0]['reply'] != r[4]['reply'] or not any('height' in x for x in eb_new_lines(r[1]['reply'], r[5]['reply'])):
    fail('a plan view does not go to the cameras, and floors stay in the order of their height, which is said: ' + str(eb_new_lines(r[1]['reply'], r[5]['reply'])))

# Onto the open sheet, in the 2D pane; then with the model tab open, where there is no sheet.
r = say([R('sheet.open', name='A2'), R('zoom', mode='extents'), INSPECT])
t, rep = pb_tree(r, 2), r[2]['reply']
if rep['layout']['sheet'] != 'A2' or not rep['canvasRect']:
    print('SETUP REFUSED: the sheet A2 is open in the plan pane: ' + str(rep['layout']))
    sys.exit(3)
c = rep['canvasRect']
drop = [c[0] + c[2] * 0.55, c[1] + c[3] * 0.5]
r = say([drag(t, 'view:v1', drop, hold=True), INSPECT, dict(release=True), INSPECT, R('arch.inspect', sheets=True), drag(t, 'level:0', drop), R('arch.inspect', sheets=True)])
if (pb_tree(r, 1)['drag'] or {}).get('to') != 'sheet':
    fail('over the open sheet the drag says that it is placed there: ' + str(pb_tree(r, 1)['drag']))
sheet = next(x for x in r[4]['reply']['sheets'] if x['name'] == 'A2')
if [v['source']['name'] for v in sheet['views']] != ['v0', 'v1'] or r[3]['reply']['layout']['views'] != ['v0', 'v1']:
    fail('the elevation is on the sheet: ' + str([v['source'] for v in sheet['views']]))
# The paper is in the drawing's paper unit: its width in millimetres and in units give the factor.
k = c[3] / rep['view']['height']
units = [(drop[0] - c[0] - c[2] / 2) / k + rep['view']['center'][0], (c[1] + c[3] / 2 - drop[1]) / k + rep['view']['center'][1]]
at = sheet['views'][1]['at']
if min(max(abs(at[0] - units[0] * f), abs(at[1] - units[1] * f)) for f in (1, 25.4, 1000)) > 3:
    fail(f'its middle lies under the pointer: {at} mm on the paper, dropped at {units}')
if next(x for x in r[6]['reply']['sheets'] if x['name'] == 'A2') != sheet:
    fail('a floor is no drawing: dropped on the sheet it changes nothing')
r = say([R('u'), R('layout.set', name='Model'), INSPECT])
t = pb_tree(r, 2)
r = say([R('arch.inspect', sheets=True), STATE, drag(t, 'view:v2', drop), R('arch.inspect', sheets=True), STATE])
if [len(x['views']) for x in r[0]['reply']['sheets']] != [1, 1] or r[3]['reply']['sheets'] != r[0]['reply']['sheets']:
    fail('one undo for a drop; in the model tab nothing is placed: ' + str([len(x['views']) for x in r[3]['reply']['sheets']]))
if not any('sheet' in x for x in eb_new_lines(r[1]['reply'], r[4]['reply'])):
    fail('and it is said that a sheet must be open')
print('PASS 04')
