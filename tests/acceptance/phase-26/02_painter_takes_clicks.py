# The Material Painter by clicks alone: the tool, the Library's Materials category, the Oak tile, a click just
# outside the south wall (its outer face takes the oak, its inner face does not), a click in the middle of the
# room (the floor takes the oak), Enter. Read back from arch.inspect {surfaces}.
# needs: p26-plan-ends-above-command-line, p26-painter-click-targets, p26-painter-library-and-3d
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p26lib.inc')).read())

SURF = {'run': 'arch.inspect', 'params': {'surfaces': True}}
steps = house()
base = len(steps)


def add(more):
    steps.extend(more)
    return len(steps) - 1


s0 = add([SURF])
t0 = add(tool('Material Painter', True) + [STATE])
# At 1600 x 900 the Oak tile lies below the Library's visible list (a click there lands on nothing), so the list is
# scrolled first. Measured: the Library panel is [1272, 162, 320, 704]; 6 to 30 lines down show Oak.
LIBRARY_LIST = [1432, 584]
t1 = add([{'label': 'Library', 'index': 0}, {'label': 'Materials'}, {'scroll': LIBRARY_LIST, 'lines': -16}, {'label': 'Oak'}, STATE])
s1 = add([{'plan': [12, 4.8]}, SURF])
s2 = add([{'plan': [12, 9]}, SURF])
t2 = add([{'key': 'Enter'}, STATE])
s3 = add(idle() + [SURF])
r, out, _ = ui_script(steps, timeout=850)
all_ok(r, steps, base, 'the Material Painter')


def oak(i):
    rows = ok(r, i, 'arch.inspect').get('surfaces')
    if not isinstance(rows, list) or not rows:
        fail('arch.inspect {surfaces} (step ' + str(i) + ') lists no surfaces')
    return sorted(str(x.get('surface')) for x in rows if 'material-oak' in str(x.get('material')))


if oak(s0):
    fail('before painting no surface may carry the oak: ' + json.dumps(oak(s0)))
s = session(r, t0)
if s.get('running') != 'paint.material':
    fail('a click on Material Painter must start it, running is ' + repr(s.get('running')))
s = session(r, t1)
if s.get('running') != 'paint.material' or 'oak' not in str(s.get('prompt')).lower():
    fail('a click on the Oak tile of the Library must give the running painter its material (the prompt names it): running '
         + repr(s.get('running')) + ', prompt ' + repr(s.get('prompt')))
if oak(s1) != ['wall/w0/right']:
    fail('a click 0.1 m outside the south wall must paint its outer face and nothing else (wall/w0/right), the oak is on ' + json.dumps(oak(s1)))
if oak(s2) != ['room/r0/floor', 'wall/w0/right']:
    fail('a click in the middle of the room must paint the room floor as well (room/r0/floor), the oak is on ' + json.dumps(oak(s2)))
if session(r, t2).get('running') is not None:
    fail('Enter must end the painter, running is ' + repr(session(r, t2).get('running')))
if oak(s3) != ['room/r0/floor', 'wall/w0/right']:
    fail('after Enter the paint must stay: ' + json.dumps(oak(s3)))
print('ok: oak from the Library on the outer face of the south wall and on the room floor, by clicks alone')
print('PASS 02')
