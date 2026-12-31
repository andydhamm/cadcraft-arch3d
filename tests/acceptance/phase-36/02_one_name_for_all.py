#!/usr/bin/env python3
# project.open, project.rename, project.delete, project.order, project.pin and project.place take any item of project.list by its name there
# and do what the kind's own command does, in one undo step. What refers to a renamed thing follows (the sheet that shows it, the open tabs,
# the pin). Pins and order are saved with the drawing. A refusal says why and changes nothing.
# A stub fails: a command for one kind only, a rename that leaves a sheet with a camera that is gone, an order that only the browser knows.
# needs: p36-list, p36-commands, p36-order, p36-place
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36lib.inc')).read())

P = pb_c
SHEETS = P('arch.inspect', sheets=True)
VIEW = P('view.get')


def active(listed):
    return {i['item'] for i in listed['items'] if i['active']}


# --- open -------------------------------------------------------------------------------------------------------------------------------
box = next(v['bounds'] for v in pb_run(PB_HOUSE, [P('arch.inspect', views=True)], 'the section')[0]['views'] if v['id'] == 'v4')
rr = pb_run(PB_HOUSE, [P('project.open', item='plan:Furniture'), PB_LIST, P('project.open', item='level:1'), PB_LIST, P('project.open', item='camera:Front'),
                       P('project.open', item='sheet:A2'), PB_LIST, P('project.open', item='layout:Layout1'), PB_LIST,
                       P('project.open', item='view:v4'), PB_LIST, VIEW, P('project.open', item='saved:Corner'), VIEW, P('sheet.open', name='A1'),
                       P('project.open', item='schedule:sc0'), PB_LIST, VIEW], 'project.open')
if 'plan:Furniture' not in active(rr[1]) or 'level:1' not in active(rr[3]) or 'level:0' in active(rr[3]):
    fail(f'a plan view and a floor open: {active(rr[1])}, then {active(rr[3])}')
if active(rr[6]) != {'sheet:A2', 'camera:Front'} or active(rr[8]) != {'layout:Layout1', 'camera:Front'}:
    fail(f'a sheet and a layout open: {active(rr[6])}, then {active(rr[8])}')
if {k.split(':')[0] for k in active(rr[10])} & {'sheet', 'layout'} or not [k for k in active(rr[10]) if k.startswith('plan:')]:
    fail('a section is drawn in the plan: opening it leaves the sheet: ' + str(active(rr[10])))
mid, got, wide = [(box[0] + box[2]) / 2, (box[1] + box[3]) / 2], rr[11], rr[11]['viewportPx'][0] / rr[11]['viewportPx'][1]
if max(abs(a - b) for a, b in zip(got['center'], mid)) > 1e-6 or not box[3] - box[1] < got['height'] < 20 or got['height'] * wide < box[2] - box[0]:
    fail(f'opening a section shows all of it, in the middle: {got}, the section is {box}')
if abs(rr[13]['center'][0] - 210) > 1e-6 or abs(rr[13]['center'][1] - 148.5) > 1e-6:
    fail('opening a saved view: ' + str(rr[13]))
if {k.split(':')[0] for k in active(rr[16])} & {'sheet', 'layout'} or not 18 < rr[17]['center'][0] < 40:
    fail(f'a schedule at 20, 0 is shown in the plan: {rr[17]}')

# --- rename -----------------------------------------------------------------------------------------------------------------------------
NEW = {'plan:Furniture': 'Beds', 'camera:Front': 'Street', 'sheet:A1': 'P1', 'layout:Layout1': 'Sketch', 'view:v0': 'Street side',
       'schedule:sc0': 'All rooms', 'level:1': 'First floor'}
cmds = [P('camera.use', name='Front')]
for item, name in NEW.items():
    cmds.append(P('project.rename', item=item, name=name))
rr = pb_run(PB_HOUSE, cmds + [PB_LIST, SHEETS] + PB_KNOW + [PB_UNDO] * len(NEW) + [PB_LIST], 'project.rename')
n = len(cmds)
names = {i['item']: i['name'] for i in rr[n]['items']}
for (item, name), reply in zip(NEW.items(), rr[1:n]):
    kind = item.split(':')[0]
    now = item if kind in ('view', 'schedule', 'level') else f'{kind}:{name}'
    if reply.get('item') != now or names.get(now) != name or (now != item and item in names):
        fail(f'{item} renamed {name}: the reply {reply}, the list {names.get(now)}')
pb_same(rr[n], rr[n + 2:n + 2 + len(PB_KNOW)], 'after renaming')
sheet = next(s for s in rr[n + 1]['sheets'] if s['name'] == 'P1')
if sorted(v['source']['name'] for v in sheet['views']) != ['Beds', 'Street'] or 'camera:Street' not in active(rr[n]):
    fail('the sheet and the active camera follow the new names: ' + json.dumps(sheet['views'])[:300])
if {i['item']: i['name'] for i in rr[-1]['items']}.get('camera:Front') != 'Front' or any(v in str(rr[-1]) for v in NEW.values()):
    fail('one undo for each rename')
for item, name, words in (('plan:Furniture', 'Tiles', ['Tiles']), ('camera:Front', 'Garden', ['Garden']), ('sheet:A1', 'A2', ['A2']), ('camera:Front', ' ', ['name']),
                          ('plan:Nope', 'X', ['Nope']), ('door:o0', 'X', ['`item`']), ('Furniture', 'X', ['`item`']), ('saved:Corner', 'X', ['saved view'])):
    pb_refused(PB_HOUSE, P('project.rename', item=item, name=name), words, f'{item} renamed {name!r}')

# --- order ------------------------------------------------------------------------------------------------------------------------------
MOVES = [('plan:Tiles', 'plan:Floor Plan'), ('camera:Garden', 'camera:Front'), ('sheet:A2', 'sheet:A1'), ('layout:Layout2', 'layout:Layout1'),
         ('schedule:sc1', 'schedule:sc0'), ('view:v4', 'view:v1'), ('plan:Roof Framing Plan', 'plan:Framing Plan'), ('view:v0', None)]
rr = pb_run(PB_HOUSE, [PB_LIST] + [P('project.order', item=a, before=b) for a, b in MOVES] + [PB_LIST] + PB_KNOW + [PB_UNDO] * len(MOVES) + [PB_LIST], 'project.order')
n = len(MOVES) + 1
pb_same(rr[n], rr[n + 1:n + 1 + len(PB_KNOW)], 'the old places have the new order')
g = {k: [x[0] for x in v] for k, v in pb_groups(rr[n]).items()}
if g['plans'][:3] != ['plan:Working', 'plan:Tiles', 'plan:Floor Plan'] or g['views'] != ['view:v4', 'view:v1', 'view:v2', 'view:v3', 'view:v0'] \
        or g['cameras'] != ['camera:Garden', 'camera:Front'] or g['schedules'] != ['schedule:sc1', 'schedule:sc0'] \
        or g['sheets'] != ['sheet:A2', 'sheet:A1', 'layout:Layout2', 'layout:Layout1'] or g['framing'][:2] != ['plan:Roof Framing Plan', 'plan:Framing Plan']:
    fail('the new order: ' + json.dumps(g))
if rr[-1]['items'] != rr[0]['items']:
    fail('one undo for each move')
for a, b, words in (('level:0', 'level:1', ['height']), ('plan:Tiles', 'camera:Front', ['camera:Front']), ('layout:Layout1', 'sheet:A1', ['sheet:A1']),
                    ('plan:Tiles', 'plan:Nope', ['Nope'])):
    pb_refused(PB_HOUSE, P('project.order', item=a, before=b), words, f'{a} before {b}')

# --- pin, and saved with the drawing ----------------------------------------------------------------------------------------------------
PIN = [P('project.pin', item='view:v4'), P('project.pin', item='plan:Tiles'), P('project.pin', item='sheet:A2'),
       P('project.order', item='sheet:A2', before='view:v4'), P('project.pin', item='view:v4'),
       P('planview.edit', name='Tiles', rename='Rugs'), P('project.order', item='camera:Garden', before='camera:Front')]
WANT = ['sheet:A2', 'view:v4', 'plan:Rugs']
rr = pb_run(PB_HOUSE, PIN + [PB_LIST] + PB_KNOW + [P('project.pin', item='view:v4', on=False), P('sheet.delete', name='A2'), PB_LIST, PB_UNDO, PB_LIST], 'project.pin')
n = len(PIN)
pb_same(rr[n], rr[n + 1:n + 1 + len(PB_KNOW)], 'pinned, twice the same, renamed', WANT)
for k, want in ((-3, ['plan:Rugs']), (-1, ['sheet:A2', 'plan:Rugs'])):
    if [x[0] for x in pb_groups(rr[k])['pinned']] != want:
        fail(f"unpinned, a pinned sheet deleted, then undone: {pb_groups(rr[k])['pinned']}, wanted {want}")
pb_refused(PB_HOUSE, P('project.pin', item='level:0'), ['floors'], 'a floor pinned')
path = os.path.join(tempfile.mkdtemp(), 'pins.dxf')
rc, _, so, se = run(PB_HOUSE + PIN, save=path)
rc, back, so, se = run([PB_LIST], file=path)
if errors(se) or back[0]['items'] != [dict(i, open=b['open'], active=b['active']) for i, b in zip(rr[n]['items'], back[0]['items'])]:
    fail('pins and order are read back from the file: ' + str([i['item'] for i in back[0]['items']][:6]))

# --- place on a sheet -------------------------------------------------------------------------------------------------------------------
rr = pb_run(PB_HOUSE + [P('sheet.open', name='A2')],
            [P('project.place', item='view:v1', at=[500, 300]), P('project.place', item='plan:Tiles', at=[3, 4]), P('project.place', item='camera:Garden', at=[200, 200]),
             P('project.place', item='schedule:sc1', sheet='A1', scale=20), SHEETS, PB_UNDO, PB_UNDO, PB_UNDO, PB_UNDO, SHEETS], 'project.place')
a1, a2 = (next(s for s in rr[4]['sheets'] if s['name'] == n) for n in ('A1', 'A2'))
if [v['source']['name'] for v in a2['views']] != ['v0', 'v1', 'Tiles', 'Garden'] or a1['views'][-1]['source']['name'] != 'sc1' or a1['views'][-1]['scale'] != 20:
    fail('placed on the open sheet, or on the one named: ' + json.dumps([a1['views'][-1], a2['views']])[:600])
v1, tiles = a2['views'][1], a2['views'][2]
if v1['scale'] != 50 or max(abs(v1['at'][0] - 500), abs(v1['at'][1] - 300)) > 1e-6 or rr[0].get('sheet') != 'A2' or rr[0].get('number') != 2:
    fail(f'an elevation comes in its own scale, 1:50, with its middle at the place given: {v1}, the reply {rr[0]}')
if any(tiles['at'][k] - tiles['size'][k] / 2 < -1e-6 for k in (0, 1)):
    fail(f'near the edge it is moved inwards until it lies on the paper: {tiles}')
if [len(s['views']) for s in rr[-1]['sheets']] != [2, 1]:
    fail('one undo for each thing placed')
pb_refused(PB_HOUSE, P('project.place', item='view:v1'), ['sheet'], 'no sheet is open and none is named')
for item, words in (('level:0', ['floor']), ('sheet:A1', ['sheet']), ('view:v77', ['v77'])):
    pb_refused(PB_HOUSE, P('project.place', item=item, sheet='A2'), words, f'{item} on a sheet')

# --- delete -----------------------------------------------------------------------------------------------------------------------------
GO = ['plan:Tiles', 'camera:Garden', 'sheet:A1', 'layout:Layout1', 'view:v2', 'schedule:sc0', 'level:1', 'saved:Corner']
rr = pb_run(PB_HOUSE, [PB_LIST] + [P('project.delete', item=i) for i in GO] + [PB_LIST] + PB_KNOW + [PB_UNDO] * (len(GO) - 1) + [PB_LIST], 'project.delete')
n = len(GO) + 1
pb_same(rr[n], rr[n + 1:n + 1 + len(PB_KNOW)], 'after deleting')
if set(GO) & {i['item'] for i in rr[n]['items']} or set(GO) - {i['item'] for i in rr[-1]['items']} != {'plan:Tiles'}:
    fail('all eight are gone, and each undo brings one back, the last one first')
pb_refused(PB_HOUSE, P('project.delete', item='plan:Nope'), ['Nope'], 'an item that is not there')
print('PASS 02')
