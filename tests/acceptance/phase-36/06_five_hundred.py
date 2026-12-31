#!/usr/bin/env python3
# A drawing with 500 items: 64 plan views, 64 sections, 64 cameras, 64 schedules, 240 sheets and layouts. The panel opens in under 50 ms and
# no frame of scrolling through it takes longer (measured in the program, without the first of each run). Only the rows in sight are drawn.
# A stub fails: a tree that draws or measures every row, one that asks for all pictures, one that shows the first hundred only.
# needs: p36-list, p36-tree
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36ui.inc')).read())


def quiet(name, /, **params):
    return {'run': name, 'params': params, 'quiet': True}


s = [R('home.new'), ESC, ESC, R('wall', points=[[4, 2], [12, 2], [12, 8], [4, 8]], closed=True, thickness=0.2, exterior=True), R('roomdetect')]
s += [quiet('planview', name=f'Plan {i:03}', open=False) for i in range(54)]
s += [quiet('camera', name=f'Camera {i:03}', kind='orbit', azimuth=i) for i in range(64)]
s += [quiet('schedule', kind='room', name=f'Table {i:03}', at=[30, -10 * i]) for i in range(64)]
s += [quiet('section', **{'from': [5 + 0.1 * i, 0], 'to': [5 + 0.1 * i, 10], 'name': f'Cut {i:03}', 'at': [60, -15 * i]}) for i in range(64)]
s += [quiet('sheet', name=f'Sheet {i:03}', view='Floor Plan', scale=100) for i in range(241)]
s += [R('layout.set', name='Model'), INSPECT]
N = len(s)
CLOSE = R('ui.dock', operation='close', panel='project')
runs = []
for k in range(5):
    s += [CLOSE, PB_OPEN, INSPECT]
    runs.append(len(s) - 1)
r, _, _ = ui_script(s, timeout=850)
pb_ready(r, s, N, '500 items')
opens = []
for i in runs:
    t = pb_tree(r, i, '500 items')
    opens.append(t['openMs'])
t = pb_tree(r, runs[-1])
if len(t['rows']) < 490 or not 5 <= t['drawn'] <= 80 or sum(1 for x in t['rows'] if x['rect']) != t['drawn']:
    fail(f"the tree holds {len(t['rows'])} items and draws {t['drawn']} of them")
if not 0 < sorted(opens)[2] < 50:
    fail(f'the panel opens in under 50 ms: {[round(x, 1) for x in opens]}')
mid = eb_mid(t['rect'])
step = [dict(scroll=mid, lines=-12), INSPECT]
s += step * 60
base = len(s) - 120
r, _, _ = ui_script(s, timeout=850)
seen, worst = set(), 0
for k in range(60):
    t = pb_tree(r, base + 2 * k + 1, 'scrolling')
    drawn = [x['item'] for x in t['rows'] if x['rect']]
    if not 1 <= len(drawn) <= 80:
        fail(f'after {k} turns of the wheel {len(drawn)} rows are drawn')
    seen |= set(drawn)
    worst = t['worstMs']
if 'sheet:Sheet 240' not in {x['item'] for x in t['rows']} or len(seen) < 300:
    fail(f'the wheel goes through the tree: {len(seen)} items came by')
if not 0 < worst < 50:
    fail(f'no frame of the tree takes 50 ms while it scrolls: the longest took {worst:.1f}')
print('PASS 06')
