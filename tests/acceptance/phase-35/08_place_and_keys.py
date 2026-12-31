#!/usr/bin/env python3
# The bar takes no room without a selection and never moves the drawing: the plan has the same place and size with and without it.
# With a selection it lies at the bottom of its pane, wholly inside, clear of the command line, and a click on it does not reach the
# drawing. It can be switched off and on. F6 goes to it, the arrows move in it, Escape goes back with the selection kept. All this in the
# native window, in the web build's, in a window of 1024 x 700 and in one of 800 x 450 points (1600 x 900 at 200 %).
# A stub fails: a bar that pushes the drawing up, covers the command line or keeps the keyboard.
# needs: p35-bar, p35-bar-keys
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35ui.inc')).read())

HOUSE = eb_house()
N = len(HOUSE)
STEPS = HOUSE + [CLEAR, INSPECT, R('select', handles=['a0000000']), INSPECT, {'key': 'F6'}, INSPECT, {'key': 'ArrowRight'}, INSPECT,
                 {'key': 'ArrowLeft'}, INSPECT, ESC, INSPECT, R('ui.toggle.editbar', on=False), INSPECT, R('ui.toggle.editbar', on=True), INSPECT, STATE]
for size, host in (([1600, 900], 'native'), ([1600, 900], 'web'), ([1024, 700], 'native'), ([800, 450], 'native')):
    what = f'{size[0]} x {size[1]} {host}'
    r, _, _ = ui_script(STEPS, timeout=850, size=size, host=host)
    for i in range(N + 4):
        if 'run' in STEPS[i] and r[i].get('ok') is not True:
            print('SETUP REFUSED: ' + what + json.dumps(STEPS[i]) + json.dumps(r[i])[:300])
            sys.exit(3)
    none, some = ok(r, N + 1, what), ok(r, N + 3, what)
    if not none['canvasRect'] or some['workspaceView']['selection']['plan'] != ['w0']:
        print('SETUP REFUSED: ' + what + ': the plan shows and the wall is selected')
        sys.exit(3)
    if eb_bar(r, N + 1, 'canvas', what) or none['editBar']:
        fail(what + ': nothing is selected and there is a bar')
    b = eb_bar(r, N + 3, 'canvas', what)
    if not b or b['kind'] != 'wall' or b['ids'] != ['w0']:
        fail(what + ': the wall is selected, its bar is in the plan: ' + str(b)[:200])
    if none['canvasRect'] != some['canvasRect'] or none['view'] != some['view']:
        fail(what + ': the bar must not move the drawing')
    if not eb_inside(b['rect'], some['canvasRect']):
        fail(f"{what}: the bar {b['rect']} lies inside the plan {some['canvasRect']}")
    line = ok(r, len(STEPS) - 1, what)['rect']
    floor = some['canvasRect'][1] + some['canvasRect'][3]
    if line and line[1] < floor:
        floor = line[1]
    if line and eb_meet(b['rect'], line):
        fail(f"{what}: the bar {b['rect']} covers the command line {line}")
    if floor - (b['rect'][1] + b['rect'][3]) > 12:
        fail(f"{what}: the bar {b['rect']} lies at the bottom, over the command line if that is in the plan ({floor})")
    shown = [x for x in b['buttons'] if x['rect']]
    if not shown or any(not eb_inside(x['rect'], b['rect']) for x in shown):
        fail(what + ': every button that shows lies in the bar')
    if any(eb_meet(x['rect'], y['rect']) for k, x in enumerate(shown) for y in shown[:k]):
        fail(what + ': no button covers another')
    on = [x['id'] for x in b['buttons'] if x['enabled']]
    got = [(eb_bar(r, N + k, 'canvas', what) or {}).get('focused') for k in (3, 5, 7, 9, 11)]
    if got != [None, on[0], on[1], on[0], None]:
        fail(f'{what}: F6, right, left, Escape: {got}, the first two are {on[:2]}')
    if ok(r, N + 11, what)['workspaceView']['selection']['plan'] != ['w0']:
        fail(what + ': the first Escape only leaves the bar, the wall stays selected')
    if ok(r, N + 13, what)['editBar'] or not ok(r, N + 15, what)['editBar']:
        fail(what + ': ui.toggle.editbar switches it off and on')

# A click on the edge of the bar, beside the buttons, is the bar's.
s = HOUSE + [CLEAR, P(*EB_AT['wall'][0]), INSPECT]
r, _, _ = ui_script(s, timeout=850)
b = eb_bar(r, len(s) - 1)
s = s[:-1] + [{'click': [b['rect'][0] + 1.5, b['rect'][1] + 1.5]}, INSPECT]
r, _, _ = ui_script(s, timeout=850)
if ok(r, len(s) - 1, 'inspect')['workspaceView']['selection']['plan'] != ['w0']:
    fail('a click on the edge of the bar went through to the drawing')
print('PASS 08')
