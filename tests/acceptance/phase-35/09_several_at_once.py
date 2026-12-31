#!/usr/bin/env python3
# Three doors are selected, 0.7, 0.8 and 0.8 m wide, all 2.1 high. Properties shows the common height, and *VARIES* for the width; a
# height typed there goes to all three and the widths stay as they were; one undo. The bar offers what works on all of them, and In
# under Swing sets all three in one step. With a wall among them only what every object has is offered.
# A stub fails: Properties of the first door, a field that writes *VARIES* back, three undo steps.
# needs: p35-several, p35-bar, p35-rows-openings
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35ui.inc')).read())

SETUP = [R('home.new'), ESC, ESC, R('wall', points=[[0, 0], [9, 0], [9, 6], [0, 6]], closed=True, thickness=0.2, exterior=True, height=2.7)]
SETUP += [R('door', wall='w0', offset=2.0 + 2 * k, width=w, swing='out') for k, w in enumerate((0.7, 0.8, 0.8))]
SETUP += [R('ui.dock', operation='open', panel='properties')]
DOORS = ['a0008000', 'a0008001', 'a0008002']
ELEMENTS = {'control': 'ui.elements', 'params': {'in': 'Properties'}}
ASK = R('arch.inspect', openings=True)
STEPS = SETUP + [ASK, R('select', handles=DOORS), INSPECT, ELEMENTS,
                 {'label': 'Height', 'in': 'Properties'}, {'key': 'End'}] + [{'key': 'Backspace'}] * 12 + [{'text': '2.0'}, ENTER, ASK, R('u'), ASK]
r, _, _ = ui_script(STEPS, timeout=850)
n = len(SETUP)
for i in range(n + 2):
    if 'run' in STEPS[i] and r[i].get('ok') is not True:
        print('SETUP REFUSED: ' + json.dumps(STEPS[i]) + json.dumps(r[i])[:300])
        sys.exit(3)
if ok(r, n + 2, 'inspect')['workspaceView']['selection']['plan'] != ['o0', 'o1', 'o2']:
    print('SETUP REFUSED: the three doors are selected')
    sys.exit(3)
seen = json.dumps(ok(r, n + 3, 'ui.elements'))
if '*VARIES*' not in seen:
    fail('Properties of three doors of two widths must show *VARIES* for the width')
if '2.1' not in seen:
    fail('Properties shows the height the three doors share')


def doors(i):
    return {o['id']: o for o in ok(r, i, 'arch.inspect')['openings']}


ok(r, n + 4, 'a click on the Height field')
was, now, back = doors(n), doors(len(STEPS) - 3), doors(len(STEPS) - 1)
if [now[k]['height'] for k in ('o0', 'o1', 'o2')] != [2.0] * 3 or [now[k]['width'] for k in ('o0', 'o1', 'o2')] != [0.7, 0.8, 0.8]:
    fail('the height goes to all three, the widths stay: ' + str({k: (o['width'], o['height']) for k, o in now.items()}))
if back != was:
    fail('one undo takes the height back from all three')

b = eb_bar(r, n + 2, 'canvas', 'three doors')
ids = {x['id']: x for x in (b or {}).get('buttons', [])}
if 'door.swing' not in ids or not ids['door.swing']['enabled'] or ids.get('door.join', {}).get('enabled'):
    fail('three doors: Swing works on all, Join wants two: ' + str(sorted(ids)))
STEPS = SETUP + [R('select', handles=DOORS), INSPECT, {'click': eb_mid(ids['door.swing']['rect'])}, ENTER, ASK, R('u'), ASK,
                 R('select', handles=DOORS + ['a0000000']), INSPECT]
r, _, _ = ui_script(STEPS, timeout=850)
if [o['swing'] for o in doors(n + 4).values()] != ['in'] * 3 or [o['swing'] for o in doors(n + 6).values()] != ['out'] * 3:
    fail('Swing, In: all three open inwards, and out again after one undo')
b = eb_bar(r, len(STEPS) - 1, 'canvas', 'doors and a wall')
ids = [x['id'] for x in (b or {}).get('buttons', [])]
if 'all.delete' not in ids or any(not i.startswith('all.') for i in ids):
    fail('three doors and a wall: only what every object has: ' + str(ids))
print('PASS 09')
