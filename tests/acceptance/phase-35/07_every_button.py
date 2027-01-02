#!/usr/bin/env python3
# Each kind of object is selected with the mouse, in the plan and in 3D, and the bar of that pane offers what the table has for it.
# Then every button of every kind is pressed (with the mouse; those behind "More buttons" with the keyboard; Enter takes the first
# choice or the number shown) and the command it names stands in the command history. No button is dead: an enabled one runs, a greyed
# one says why.
# A stub fails: a bar for doors only, a button without a command, one that does its work without the registered command.
# needs: p35-bar, p35-bar-keys, p35-rows-openings, p35-rows-walls, p35-rows-rooms, p35-rows-roofs
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35ui.inc')).read())

EVERY = {'all.settings': 'ui.dock', 'all.copy': 'copy', 'all.move': 'move', 'all.delete': 'erase.selection', 'all.next': 'arch.next'}
WANT = {
    'wall': {'wall.gable': 'wall.gable', 'wall.split': 'wall.split', 'wall.type': 'wall.edit', 'wall.follow': 'wall.edit',
             'wall.length.end': 'wall.length', 'wall.length.start': 'wall.length', 'all.like': 'arch.like'},
    'door': {'door.swing': 'opening.edit', 'door.hinge': 'opening.edit', 'opening.wall': 'opening.center', 'opening.room': 'opening.center',
             'opening.like': 'arch.like', 'all.like': 'arch.like', 'door.join': 'opening.join', 'door.unjoin': 'opening.unjoin'},
    'window': {'opening.wall': 'opening.center', 'opening.room': 'opening.center', 'opening.like': 'arch.like', 'all.like': 'arch.like'},
    'stair': {'stair.turn': 'stair.edit', 'stair.railing': 'stair.edit', 'stair.fit': 'stair.edit'},
    'room': {'room.moldings': 'room.moldings', 'room.wainscot': 'room.wainscot', 'room.tray': 'tray', 'room.lights': 'lightset',
             'room.label': 'room.label'},
    'cabinet': {'cabinet.fill': 'cabinet.fill', 'cabinet.corner': 'cabinet.edit', 'cabinet.counter': 'cabinet.edit', 'cabinet.face': 'cabinet.edit',
                'all.like': 'arch.like'},
    'roof': {'roof.pitch': 'roof.edit', 'roof.overhang': 'roof.edit', 'roof.slope': 'roofplane.edit', 'roof.dormer': 'dormer',
             'roof.skylight': 'skylight'},
}
HOUSE = eb_house()
ROOFED = HOUSE + [R('roofauto', style='gable', pitch=6)]


def pick(kind, pane):
    at, see = EB_AT[kind]
    return P(*at) if pane == 'canvas' else {'see': see, 'click': True}


def set_up(r, steps, n):
    for i in range(n):
        if 'run' in steps[i] and r[i].get('ok') is not True:
            print('SETUP REFUSED: ' + json.dumps(steps[i]) + json.dumps(r[i])[:300])
            sys.exit(3)


WAYS = [(k, pane) for k in WANT for n, pane in enumerate(('canvas', 'view3d')) if EB_AT[k][n]]
bars = {}
for house, ways in ((HOUSE, [w for w in WAYS if w[0] != 'roof']), (ROOFED, [w for w in WAYS if w[0] == 'roof'])):
    steps, at = list(house), {}
    for w in ways:
        steps += [CLEAR, pick(*w), INSPECT]
        at[w] = len(steps) - 1
    r, _, _ = ui_script(steps, timeout=850)
    set_up(r, steps, len(house))
    for w, i in at.items():
        got = r[i]['reply']['session']['selection']
        if r[i - 1].get('ok') is not True or len(got) != 1 or got[0].upper()[-5:-3] != EB_RANGE[w[0]]:
            print(f'SETUP REFUSED: the mouse does not select the {w[0]} in {w[1]}: {got} ' + json.dumps(r[i - 1])[:300])
            sys.exit(3)
    for w, i in at.items():
        b = eb_bar(r, i, w[1], f'{w[0]} selected in {w[1]}')
        if not b or b['kind'] != w[0]:
            fail(f'{w[0]} selected in {w[1]}: no bar for it in that pane: ' + str(b)[:200])
        have = {x['id']: x for x in b['buttons']}
        for id_, command in {**EVERY, **WANT[w[0]]}.items():
            if id_ not in have or have[id_].get('command') != command:
                fail(f'{w[0]} in {w[1]}: a button {id_} that runs {command}: ' + str(sorted(have)))
        for x in b['buttons']:
            if not x.get('name') or not x.get('tip') or not x.get('command'):
                fail(f"{w[0]}: a button without a name, a tooltip or a command: {x}")
            if not x['enabled'] and not x.get('why'):
                fail(f"{w[0]}: {x['id']} is greyed and does not say why")
        bars[w] = b['buttons']

for kind in WANT:
    pane = 'canvas' if (kind, 'canvas') in bars else 'view3d'
    buttons = bars[(kind, pane)]
    steps = list(ROOFED if kind == 'roof' else HOUSE)
    ask = []
    for n, x in enumerate(buttons):
        if not x['enabled']:
            continue
        steps += [CLEAR, pick(kind, pane), R('undo', mode='mark'), STATE]
        first = len(steps) - 1
        if x['rect']:
            steps.append({'click': eb_mid(x['rect'])})
        else:
            # The arrows go over the enabled buttons, in the order of the list.
            steps += [{'key': 'F6'}] + [{'key': 'ArrowRight'}] * sum(1 for y in buttons[:n] if y['enabled']) + [ENTER]
        if x['opens']:
            steps.append(ENTER)
        if x['id'] == 'roof.slope':
            steps.append(ENTER)     # the slope chosen asks for its pitch: Enter takes the one shown
        steps.append(STATE)
        ask.append((x, first, len(steps) - 1))
        steps += [ESC, ESC, R('undo', mode='back', confirm=True)]
    r, _, _ = ui_script(steps, timeout=850)
    for x, a, b in ask:
        new = eb_new_lines(ok(r, a, 'cmdline.state'), ok(r, b, 'cmdline.state'))
        if not any(line == x['command'] or line.startswith(x['command'] + ' ') for line in new):
            fail(f"{kind}: {x['id']} was pressed and {x['command']} does not stand in the history: {new}")
print('PASS 07')
