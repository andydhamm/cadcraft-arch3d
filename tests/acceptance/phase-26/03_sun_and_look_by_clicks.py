# A saved sun angle and a render look with a light set and a backdrop, by clicks: Sun, a click on Save (it used to
# lie past the right edge of the command line), the name, Enter; Render Look with clicks on Sun, the saved angle,
# Lights, the light set, Backdrop and sky. Only the two names are typed.
# needs: p26-plan-ends-above-command-line
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p26lib.inc')).read())

steps = house()
base = len(steps)


def add(more):
    steps.extend(more)
    return len(steps) - 1


add([{'run': 'site', 'params': {'latitude': 51.05, 'longitude': -114.07, 'trueNorth': 0}}])
add(tool('Light Fixture') + [{'plan': [12, 9]}] + E + idle())
add(tool('Light Set') + [{'text': 'Evening'}, {'key': 'Enter'}, {'plan': [12, 9]}, {'key': 'Enter'}] + idle())
a0 = add(tool('Sun', True) + [KW('Save'), STATE])
a1 = add([{'text': 'dusk'}, {'key': 'Enter'}, {'key': 'Enter'}] + idle() + [{'run': 'arch.inspect', 'params': {'sunAngles': True}}])
b0 = add(tool('Render Look', True) + [KW('Sun'), KW('dusk'), KW('Lights'), KW('Evening'), KW('Backdrop'), KW('sky'), {'key': 'Enter'}] + idle()
         + [{'run': 'arch.inspect', 'params': {'look': True}}])
r, out, _ = ui_script(steps, timeout=850)
all_ok(r, steps, base, 'sun and look')

s = session(r, a0)
if s.get('running') != 'sun' or 'name' not in str(s.get('prompt')).lower():
    fail('a click on Save in the Sun prompt must ask for the name of the sun angle, the prompt is ' + repr(s.get('prompt')))
angles = [a.get('name') for a in ok(r, a1, 'arch.inspect').get('sunAngles') or []]
if 'dusk' not in angles:
    fail('Sun, Save, the name dusk, Enter must save a sun angle called dusk, arch.inspect lists ' + json.dumps(angles))
look = ok(r, b0, 'arch.inspect').get('look')
if not isinstance(look, dict):
    fail('arch.inspect {look} reports no look: ' + json.dumps(look)[:200])
if (look.get('sun') or {}).get('angle') != 'dusk':
    fail('Render Look, Sun, dusk must set the sun angle of the look, it is ' + json.dumps((look.get('sun') or {}).get('angle')))
if look.get('lightSet') != 'Evening':
    fail('Render Look, Lights, Evening must set the light set of the look, it is ' + json.dumps(look.get('lightSet')))
if look.get('backdrop') is None or 'sky' not in json.dumps(look.get('backdrop')).lower():
    fail('Render Look, Backdrop, sky must set a sky backdrop, it is ' + json.dumps(look.get('backdrop')))
print('ok: the sun angle dusk is saved; the look uses dusk, the light set Evening and a sky backdrop, by clicks')
print('PASS 03')
