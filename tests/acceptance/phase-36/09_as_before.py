#!/usr/bin/env python3
# For someone who changed nothing both workspaces look as they did before this phase. p36before.inc holds what the program drew then: the
# panels with their places, and every button, tab and field of the Tool Bar, the three Tool Sets tabs, the strips and the status bar with its
# name, role and place, in Home Design and in Drafting, in windows of 1600 x 900 and 1024 x 700, native and web, also with settings of before.
# It was written by this file: python3 09_as_before.py <file>.
# A stub fails: the project browser open by default, a button more, bars drawn by new code a point further left, a tab renamed.
# needs: p36-ground, p36-bars-draw, p36-tree
import os
HERE_36 = os.path.dirname(os.path.abspath(__file__))
exec(open(os.path.join(HERE_36, 'p36ui.inc')).read())

ELEMENTS = {'control': 'ui.elements', 'params': {}}


def look(size, host, **more):
    steps, names = [R('home.new'), ESC, ESC, R('wall', points=[[4, 2], [12, 2], [12, 8], [4, 8]], closed=True, thickness=0.2, exterior=True)], []
    n = len(steps)
    for workspace in ('Home Design', 'Drafting'):
        steps.append(R('workspace', name=workspace))
        for tab in ('Architecture', 'Drafting', 'Modeling'):
            steps += [dict(control='ui.set', params=dict(toolsetTab=tab)), INSPECT, ELEMENTS]
            names.append(f'{workspace}, {tab}')
    r, _, prof = ui_script(steps, timeout=850, size=size, host=host, **more)
    pb_ready(r, steps, len(steps), 'the two workspaces')
    out, i = {}, n
    for k, name in enumerate(names):
        i += 1 if k % 3 == 0 else 0
        rep, elements = r[i + 1]['reply'], r[i + 2]['reply']
        i += 3
        v = rep['workspaceView']
        out[name] = {
            'panels': {p['id']: [p['floating'], p['rect'] and [round(x) for x in p['rect']]] for p in v['panels'] if p['open']},
            'canvas': [round(x) for x in rep['canvasRect'] or []], 'menuBar': [round(x) for x in rep['menuBar'] or []],
            'planTabs': [t['name'] for t in v['planTabs']], 'startPage': v['startPage'],
            'elements': [[e['panel'] or '', e['role'], e['label'] or '', [round(x) for x in e['rect']]] for e in elements
                         if e['rect'] and e['role'] in ('button', 'tab', 'comboBox', 'checkBox', 'textInput') and (e['panel'] in ('Tool Sets', 'status bar', 'menu', 'plan tabs') or not e['panel'] and e['rect'][1] < 114)]}
    return out, prof


def all_looks(old_profile):
    got = {}
    for size, host in (([1600, 900], 'native'), ([1600, 900], 'web'), ([1024, 700], 'native')):
        got[f'{size[0]} x {size[1]} {host}'], prof = look(size, host)
        if host == 'native' and size[0] == 1600:
            got['profile'] = prof
    got['settings of before'], _ = look([1600, 900], 'native', profile=old_profile or got['profile'])
    return got


def every(looks):
    return [x for window, names in looks.items() if window != 'profile' for x in names.values()]


if len(sys.argv) > 1:
    looks = all_looks(None)
    table = sorted({json.dumps(e) for x in every(looks) for e in x['elements']})
    for x in every(looks):
        x['elements'] = [table.index(json.dumps(e)) for e in x['elements']]
    json.dump({'table': [json.loads(e) for e in table], 'looks': looks}, open(sys.argv[1], 'w'), separators=(',', ':'), sort_keys=True)
    sys.exit(0)
kept = json.load(open(os.path.join(HERE_36, 'p36before.inc')))
before = kept['looks']
for x in every(before):
    x['elements'] = [kept['table'][i] for i in x['elements']]
now = all_looks(before['profile'])
for window, looks in before.items():
    if window == 'profile':
        continue
    for name, was in looks.items():
        what = f'{window}, {name}'
        new = now[window][name]
        for key in ('panels', 'canvas', 'menuBar', 'planTabs', 'startPage'):
            if new[key] != was[key]:
                fail(f'{what}: {key} was {was[key]}, now {new[key]}')
        for panel in sorted({e[0] for e in was['elements']} | {e[0] for e in new['elements']}):
            a, b = [e for e in was['elements'] if e[0] == panel], [e for e in new['elements'] if e[0] == panel]
            if a != b:
                odd = [e for e in a if e not in b][:3], [e for e in b if e not in a][:3]
                fail(f'{what}: {panel or "Tool Bar and strips"}: gone or moved {odd[0]}, new {odd[1]}')
# With nothing changed the settings file says nothing about bars, and the panel is closed: Window > Project Browser opens it.
if 'toolbars' in now['profile']['workspace'] or 'project' in json.dumps(now['profile']['workspace']['docking']):
    fail('who changed nothing has nothing new in the settings')
r, _, _ = ui_script([R('home.new'), ESC, ESC, INSPECT, {'control': 'ui.menu.list', 'params': {}}, {'control': 'ui.menu.invoke', 'params': {'command': 'ui.panel.project'}}, INSPECT], timeout=850)
if ok(r, 3, 'inspect').get('projectBrowser', 0) is not None:
    fail('ui.inspect has "projectBrowser": null while the panel is closed')
if '"ui.panel.project"' not in json.dumps(r[4]) or '"ui.dialog.toolbars"' not in json.dumps(r[4]):
    fail('the menus have Project Browser and Customize Toolbars')
pb_tree(r, 6, 'opened from the menu')
print('PASS 09')
