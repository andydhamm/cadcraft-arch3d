#!/usr/bin/env python3
# A bar made by mouse in Customize Toolbars: named, commands put on it by double-click and by dragging, put in order, one taken off. It shows
# in the window and its buttons start their tools. Saved to a file, everything reset, read back: the same buttons in the same order.
# Any registered command can go on it, also one that no bar of the program has.
# A stub fails: a window that only lists, a bar whose buttons do nothing, a file that forgets the order or which bar shows.
# needs: p36-bars-core, p36-bars-command, p36-bars-draw, p36-bars-dialog, p36-bars-file
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36ui.inc')).read())

START = [R('home.new'), ESC, ESC]
say = pb_script('Customize Toolbars')
r = say(START + [INSPECT])
pb_ready(r, START + [INSPECT], 4, 'a new house')
r = say([INSPECT, R('ui.dialog.toolbars'), INSPECT])
first = pb_bar(r, 0, 'toolbar', 'before')
d = pb_dialog(r, 2, 'opened')
if first['bar'] != 'Tool Bar' or first['program'] is not True or first['changed'] or (d['place'], d['bar']) != ('toolbar', 'Tool Bar'):
    fail(f"the program's own bar shows and is the one to change first: {first['bar']}, {d['place']}, {d['bar']}")
if len(d['buttons']) != len(first['buttons']) or len(d['commands']) < 500:
    fail(f"the window has the bar's {len(first['buttons'])} buttons and every command: {len(d['buttons'])}, {len(d['commands'])}")
need = {'search', 'name', 'place', 'bar', 'new', 'copy', 'rename', 'delete', 'reset', 'resetAll', 'remove', 'save', 'read'}
if not need <= {k for k, v in d['controls'].items() if v}:
    fail('controls of the window that are not there: ' + str(sorted(need - {k for k, v in d['controls'].items() if v})))
r = say([dict(click=eb_mid(d['controls']['name'])), dict(text='My Tools'), dict(click=eb_mid(d['controls']['new'])), INSPECT])
bar, d = pb_bar(r, 3, 'toolbar', 'a new bar'), pb_dialog(r, 3, 'a new bar')
if bar['bar'] != 'My Tools' or bar['buttons'] or bar['program'] or bar['bars'] != ['Tool Bar', 'My Tools'] or d['bar'] != 'My Tools':
    fail('a new bar has its name, no buttons yet, and shows: ' + str(bar)[:300])


def find(text, command):
    """Search for `text` (a click into the field selects what stands in it) and give the place of `command` in the list."""
    d = pb_dialog(say([dict(click=eb_mid(d0['controls']['search'])), dict(text=text), INSPECT]), 2, 'searching ' + text)
    hit = [c for c in d['commands'] if c['command'] == command]
    if d['search'] != text or len(hit) != 1 or not hit[0]['rect'] or len(d['commands']) > 200:
        fail(f"the search {text!r} finds {command}: {[c['command'] for c in d['commands']][:8]}")
    return eb_mid(hit[0]['rect'])


def on_bar(steps, want, what):
    r = say(steps + [INSPECT])
    d, bar = pb_dialog(r, -1, what), pb_bar(r, -1, 'toolbar', what)
    if pb_commands(bar) != want or [b['command'] for b in d['buttons']] != want:
        fail(f'{what}: the bar has {pb_commands(bar)}, the window {[b["command"] for b in d["buttons"]]}, wanted {want}')
    return d


d0 = d
d0 = on_bar([dict(click=find('Split Wall', 'wall.split'), double=True)], ['wall.split'], 'a double-click puts a command at the end')
d0 = on_bar([dict(drag=find('roof.edit', 'roof.edit'), to=[eb_mid(d0['buttons'][0]['rect'])], screen=True)], ['roof.edit', 'wall.split'],
            'a command dragged onto a button goes before it')
d0 = on_bar([dict(click=find('ui.toggle.statusbar', 'ui.toggle.statusbar'), double=True)], ['roof.edit', 'wall.split', 'ui.toggle.statusbar'], 'a command of the window')
d0 = on_bar([dict(click=find('Wainscot', 'room.wainscot'), double=True)], ['roof.edit', 'wall.split', 'ui.toggle.statusbar', 'room.wainscot'], 'a fourth')
d0 = on_bar([dict(drag=eb_mid(d0['buttons'][3]['rect']), to=[eb_mid(d0['buttons'][0]['rect'])], screen=True)],
            ['room.wainscot', 'roof.edit', 'wall.split', 'ui.toggle.statusbar'], 'a button dragged onto the first one')
d0 = on_bar([dict(click=eb_mid(d0['buttons'][1]['rect'])), dict(click=eb_mid(d0['controls']['remove']))], ['room.wainscot', 'wall.split', 'ui.toggle.statusbar'], 'one taken off')

# In the window: the buttons are drawn in the row of the Tool Bar, in order, and start their tools.
MINE = ['room.wainscot', 'wall.split', 'ui.toggle.statusbar']
r = say([ESC, INSPECT])
bar = pb_bar(r, 1, 'toolbar', 'the window closed')
rects = [b['rect'] for b in bar['buttons']]
if r[1]['reply']['toolbarDialog'] or not all(is_rect(x) and eb_inside(x, first['rect']) for x in rects) or [x[0] for x in rects] != sorted(x[0] for x in rects):
    fail('Escape closes the window, and the bar stands where the Tool Bar was: ' + str(rects))
if any(not b['known'] or not b['name'] or b['name'] == b['command'] for b in bar['buttons']):
    fail('every button has a name to read: ' + str([(b['command'], b['name']) for b in bar['buttons']]))
r = say([dict(click=eb_mid(rects[1])), STATE, ESC, ESC, dict(click=eb_mid(rects[2])), INSPECT, dict(click=eb_mid(rects[2])), INSPECT])
if r[1]['reply']['running'] != 'wall.split':
    fail('Split Wall on the own bar starts the tool: ' + str(r[1]['reply']['running']))
if r[5]['reply']['ui']['showStatusBar'] or not r[7]['reply']['ui']['showStatusBar']:
    fail('a command of the window on the bar runs')

# Saved, reset, read back.
path = os.path.join(tempfile.mkdtemp(), 'my-tools.json')
r = say([R('ui.toolbars', operation='save', path=path), R('ui.dialog.toolbars'), INSPECT])
ok(r, 0, 'the bars saved to a file')
text = open(path, encoding='utf-8').read()
if [text.find(f'"{c}"') for c in MINE] != sorted(text.find(f'"{c}"') for c in MINE) or '"My Tools"' not in text or len(text.splitlines()) < 6:
    fail('the file is text a person can read, a line for each thing: ' + text[:300])
r = say([dict(click=eb_mid(pb_dialog(r, 2, 'again')['controls']['resetAll'])), INSPECT, ESC])
bar = pb_bar(r, 1, 'toolbar', 'reset')
if bar['buttons'] != first['buttons'] and [dict(b, rect=None) for b in bar['buttons']] != [dict(b, rect=None) for b in first['buttons']] or bar['bars'] != ['Tool Bar']:
    fail('Reset All puts back what the program came with: ' + str(bar['bars']) + str(pb_commands(bar)[:4]))
r = say([R('ui.toolbars', operation='read', path=path), INSPECT, R('ui.toolbars', operation='save', path=path + '2')])
bar = pb_bar(r, 1, 'toolbar', 'read back')
if bar['bar'] != 'My Tools' or pb_commands(bar) != MINE or [b['rect'] for b in bar['buttons']] != rects:
    fail(f"read back: {bar['bar']} with {pb_commands(bar)}, wanted {MINE}, in the same places")
if open(path + '2', encoding='utf-8').read() != text:
    fail('saved again it is the same file')
print('PASS 07')
