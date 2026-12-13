# The desktop app, first run with no file, opens Home Design on its start page.
# needs: p29-desktop-start
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
steps = [INSPECT, {'label': 'New Home Plan'}, INSPECT]
r, out, _ = ui_script(steps, timeout=600, launch='desktop')
v = view(r, 0)
if v.get('name') != 'Home Design':
    fail('the desktop app does not start in Home Design, it starts in ' + json.dumps(v.get('name')))
if v.get('startPage') is not True:
    fail('the desktop app does not show the start page on first run (a drawing is already open)')
all_ok(r, steps, 0, 'New Home Plan from the desktop start page')
if view(r, 2).get('startPage') is not False:
    fail('New Home Plan must leave the start page')
print('PASS')
