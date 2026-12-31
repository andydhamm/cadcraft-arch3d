#!/usr/bin/env python3
# project.list has everything that planview.list, sheet.list, camera.list, layout.list, view {list}, arch.inspect (elevations, sections,
# levels) and the schedules know: each thing once, under the same name, in the same order. So it stays when something is added, renamed or
# deleted with the old commands, and after an undo. What is open is marked. (view.get answers where the plan looks now; which of the views
# that is, is the "active" mark.)
# A stub fails: a list made by hand, one that forgets framing drawings or lists them twice, one that is kept and goes stale.
# needs: p36-list
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36lib.inc')).read())

ASK = [PB_LIST] + PB_KNOW
N = len(ASK)
CHANGES = [
    ('a plan view, a camera, a schedule, a sheet and a section more',
     [pb_c('planview', name='Lights', open=False), pb_c('camera', name='Yard', kind='orbit', azimuth=90), pb_c('schedule', kind='window', at=[40, 0]),
      pb_c('section', **{'from': [2, -2], 'to': [2, 8], 'name': 'Cut B'}), pb_c('sheet', name='A3', view='Lights', scale=100),
      pb_c('layout.new', name='Details'), pb_c('level', above='Upper', name='Attic')]),
    ('renamed with the old commands',
     [pb_c('planview.edit', name='Furniture', rename='Beds'), pb_c('sheet.edit', name='A2', rename='E1'), pb_c('view.edit', id='v0', name='Street side'),
      pb_c('schedule.edit', id='sc0', name='All rooms'), pb_c('level.edit', level=1, name='First floor'), pb_c('layout.rename', **{'from': 'Layout1', 'to': 'Sketch'}),
      pb_c('sheet.edit', name='E1', order=0)]),
    ('an elevation that shows the frame is a framing drawing', [pb_c('view.edit', id='v1', framing=True)]),
    ('deleted with the old commands',
     [pb_c('planview.delete', name='Tiles'), pb_c('camera.delete', name='Garden'), pb_c('sheet.delete', name='A1'), pb_c('schedule.delete', id='sc1'),
      pb_c('view.delete', id='v2'), pb_c('view', option='delete', names=['Corner']), pb_c('layout.delete', name='Layout2'), pb_c('level.delete', level='Attic')]),
    ('one undo', [PB_UNDO])]

steps, at = list(ASK), [('the house', 0)]
for what, cmds in CHANGES:
    steps += cmds
    at.append((what, len(steps)))
    steps += ASK
# The set-up without project.list, so that a refusal there is seen as one.
pb_run(PB_HOUSE + [s for s in steps if s != PB_LIST], [], 'the old commands')
rr = pb_run(PB_HOUSE, steps, 'project.list')
seen = []
for what, i in at:
    pb_same(rr[i], rr[i + 1:i + N], what)
    seen.append(json.dumps(rr[i]['items'], sort_keys=True))
if len(set(seen[:5])) != 5:
    fail('every change shows in the list')
if any(not n for _, i in at for n in [len(rr[i]['items']) > 25]):
    fail('the house has more than 25 items')

# What is open, and what is shown now.
rows = {i['item']: i for i in rr[0]['items']}
opened = {k for k, i in rows.items() if i['open']}
active = {k for k, i in rows.items() if i['active']}
want_open = {'plan:' + n for n in rr[1]['open']} | {'level:0', 'camera:Garden'}
if opened != want_open or active != {'plan:' + rr[1]['active'], 'level:0', 'camera:Garden'}:
    fail(f'open {sorted(opened)} and active {sorted(active)}; the old places say {sorted(want_open)}, active {rr[1]["active"]}')
if rows['plan:Level 1 Framing Plan']['level'] != 0 or rows['sheet:A1']['note'] != '1 Plans' or rows['view:v0']['note'] != 'elevation':
    fail('the level of a plan view, the number and title of a sheet and the kind of a view: ' + str([rows[k] for k in ('sheet:A1', 'view:v0')]))
r = pb_run(PB_HOUSE + [pb_c('sheet.open', name='A2')], [PB_LIST], 'a sheet open')[0]
if {i['item'] for i in r['items'] if i['active']} != {'sheet:A2', 'camera:Garden'}:
    fail('with a sheet open the sheet is the active one, not the plan under it: ' + str([i['item'] for i in r['items'] if i['active']]))
print('PASS 01')
