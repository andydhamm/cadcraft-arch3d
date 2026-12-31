#!/usr/bin/env python3
# Status in the window (phase 39, item A7). Select W in house H and Properties shows Status with
# Existing, To be demolished and New; choosing one runs arch.status once and is one undo step.
# Three objects with unlike values show *VARIES*, and one choice sets all three. An unmarked
# opening shows what it reads as from its wall, and No mark takes its own mark away again. The
# right-click menu offers the same three choices for a wall. A room has no Status row.
# A stub fails: no Status row, a choice that runs another command, three undo steps, or a room
# with a status.
# needs: p39-status, p35-ui-elements
import json, os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p39lib.inc')).read())
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-35', 'p35ui.inc')).read())

HOUSE = [R('home.new'), ESC, ESC,
         R('wall', points=[[0, 0], [10, 0], [10, 8], [0, 8]], closed=True, thickness=0.2),
         R('wall', points=[[6, 0], [6, 8]], thickness=0.2),
         R('roomdetect'),
         R('ui.dock', operation='open', panel='properties')]
ELEMENTS = {'control': 'ui.elements', 'params': {'in': 'Properties'}}
ASK = R('arch.inspect', walls=True, openings=True)
WALLS = ['a0000000', 'a0000001', 'a0000002', 'a0000003', 'a0000004']
W = WALLS[4]


def walls_at(r, i):
    return {w['id']: w.get('status') for w in ok(r, i, 'arch.inspect')['walls']}


def ready(r, steps, n, what):
    for i in range(n):
        if 'run' in steps[i] and r[i].get('ok') is not True:
            print('SETUP REFUSED: ' + what + ' ' + json.dumps(steps[i]) + ' ' + json.dumps(r[i])[:300])
            sys.exit(3)


# 1. One wall, before the first mark: the row reads Existing, and To be demolished marks only W.
STEPS = HOUSE + [R('select', handles=[W]), ELEMENTS,
                 {'label': 'Existing', 'in': 'Properties'}, {'label': 'To be demolished'}, ASK, R('u'), ASK]
r, _, _ = ui_script(STEPS, timeout=850)
ready(r, STEPS, len(HOUSE), 'house H')
seen = json.dumps(ok(r, len(HOUSE) + 1, 'ui.elements'))
if 'Status' not in seen or 'Existing' not in seen:
    fail('Properties of W shows a Status row reading Existing before the first mark: ' + seen[:400])
if walls_at(r, len(HOUSE) + 4) != {'w0': 'existing', 'w1': 'existing', 'w2': 'existing', 'w3': 'existing', 'w4': 'demolish'}:
    fail('choosing To be demolished marks W only: ' + str(walls_at(r, len(HOUSE) + 4)))
if any('status' in w for w in ok(r, len(HOUSE) + 6, 'arch.inspect')['walls']):
    fail('one undo takes the mark back')
print('ok: Properties marks W To be demolished, one undo step')

# 2. Three walls with unlike values show *VARIES*; one choice sets all three.
SETUP = HOUSE + [R('arch.status', ids=['w0'], status='existing'),
                 R('arch.status', ids=['w4'], status='demolish'),
                 R('wall', points=[[3, 0], [3, 8]], thickness=0.2)]
STEPS = SETUP + [R('arch.status', ids=['w5'], status='new'),
                 R('select', handles=[WALLS[0], W, 'a0000005']), ELEMENTS,
                 {'label': '*VARIES*', 'in': 'Properties'}, {'label': 'New'}, ASK, R('u'), ASK]
r, _, _ = ui_script(STEPS, timeout=850)
ready(r, STEPS, len(SETUP) + 1, 'three unlike walls')
seen = json.dumps(ok(r, len(SETUP) + 2, 'ui.elements'))
if '*VARIES*' not in seen:
    fail('three walls with unlike values show *VARIES* for Status: ' + seen[:400])
got = walls_at(r, len(SETUP) + 5)
if {got[k] for k in ('w0', 'w4', 'w5')} != {'new'}:
    fail('one choice sets all three walls New: ' + str(got))
back = walls_at(r, len(STEPS) - 1)
if (back['w0'], back['w4'], back['w5']) != ('existing', 'demolish', 'new'):
    fail('one undo restores the three unlike values: ' + str(back))
print('ok: *VARIES* for unlike values, one choice sets all three')

# 3. An opening shows what it reads as from its wall; No mark takes its own mark away.
SETUP = HOUSE + [R('arch.status', ids=['w4'], status='demolish'),
                 R('window', wall='w4', offset=2.0, width=1.0, height=1.2, sill=0.9),
                 R('arch.status', ids=['o0'], status='new')]
STEPS = SETUP + [R('select', handles=['a0008000']), ELEMENTS,
                 {'label': 'New', 'in': 'Properties'}, {'label': 'No mark'}, ASK,
                 R('arch.status', ids=['w4'], status='existing'), ASK]
r, _, _ = ui_script(STEPS, timeout=850)
ready(r, STEPS, len(SETUP), 'a window in the demolished wall')
seen = json.dumps(ok(r, len(SETUP) + 1, 'ui.elements'))
if 'Status' not in seen or 'New' not in seen:
    fail('the window shows its own mark New in Properties: ' + seen[:400])
if ok(r, len(SETUP) + 4, 'arch.inspect')['openings'][0].get('status') != 'demolish':
    fail('No mark: the window follows its demolished wall again')
if ok(r, len(SETUP) + 6, 'arch.inspect')['openings'][0].get('status') != 'existing':
    fail('the window still follows its wall after the wall is marked existing')
print('ok: an opening follows its wall, and No mark takes its own mark away')

# 4. The right-click menu offers the three choices for a wall, and they run arch.status.
STEPS = HOUSE + [{'plan': [6, 4]}, {'plan': [6, 4], 'button': 'secondary'},
                 {'label': 'Status', 'index': 0}, {'label': 'New'}, ASK]
r, _, _ = ui_script(STEPS, timeout=850)
ready(r, STEPS, len(HOUSE), 'house H for the menu')
if walls_at(r, len(HOUSE) + 4).get('w4') != 'new':
    fail('the menu Status choice New marks the wall: ' + str(walls_at(r, len(HOUSE) + 4)))
print('ok: the right-click menu marks a wall through Status')

# 5. A room has no Status row in Properties.
STEPS = HOUSE + [R('select', handles=['a0010000']), ELEMENTS]
r, _, _ = ui_script(STEPS, timeout=850)
ready(r, STEPS, len(HOUSE), 'house H for a room')
seen = json.dumps(ok(r, len(HOUSE) + 1, 'ui.elements'))
if 'Status' in seen:
    fail('a room shows no Status row: ' + seen[:400])
print('ok: a room has no Status row')
print('PASS 07')
