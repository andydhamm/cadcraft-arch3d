# A furnishing drags to a new place, its rotate handle turns it about its centre in 15 degree steps, and dropped
# against a wall it turns its back to the wall. Preview mid-drag, model unchanged until the release, one undo.
# needs: p28-driver-drag, p28-ui-arch-drag, p28-drag-kind-objects
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p28lib.inc')).read())

FURN = ARCH(furnishings=True)
s = Script()
s.add(house())
s.add([{'run': 'library.place', 'params': {'item': 'chair-dining-2', 'at': [12, 9]}}] + idle())
s.add(FURN, 'start')
s.add({'drag': [12, 9], 'to': [[12.5, 9.5], [13.02, 10.01]], 'hold': True})
s.add(INSPECT, 'mid')
s.add(FURN, 'midmodel')
s.add(RELEASE)
s.add(FURN, 'moved')
s.add(UNDO)
s.add(FURN, 'undone')
s.add({'drag': [12, 9], 'to': [[13.02, 10.01]]})
s.add(INSPECT, 'handles')
s.add({'drag': {'handle': 'rotate'}, 'to': [[14.02, 11.01]]})
s.add(FURN, 'turn1')
s.add({'drag': {'handle': 'rotate'}, 'to': [[12.02, 11.01]]})
s.add(FURN, 'turn2')
s.add(UNDO)
s.add(FURN, 'turnundone')
s.add({'drag': {'handle': 'rotate'}, 'to': [[12.02, 11.01]]})
s.add({'drag': [13.02, 10.01], 'to': [[13.0, 11.5], [13.0, 12.7]]})
s.add(INSPECT, 'backed')
s.add(FURN, 'wall')
s.run('dragging a chair')


def chair(mark):
    rows = s.get(mark).get('furnishings') or []
    if len(rows) != 1:
        fail('one furnishing expected at ' + mark + ': ' + json.dumps(rows)[:300])
    return rows[0]


c0 = chair('start')
fid = c0.get('id')
near(c0.get('at'), [12.0, 9.0], 1e-6, 'the chair starts at (12, 9)')
r0 = num(c0.get('rotation'), 'rotation')
d = dragging(s.get('mid'), fid, 'furnishing', 'body', 'chair mid-drag')
near(d['preview'].get('at'), [13.02, 10.01], 0.06, 'the preview follows the pointer')
near(chair('midmodel').get('at'), [12.0, 9.0], 1e-9, 'the model must not change before the release')
m = chair('moved')
near(m.get('at'), d['preview']['at'], 1e-6, 'the chair drops where the preview was')
near(m.get('rotation'), r0, 1e-9, 'a move must not turn the chair')
near(chair('undone').get('at'), [12.0, 9.0], 1e-9, 'one undo must restore the chair')
hs = [h for h in (s.get('handles').get('handles') or []) if h.get('id') == fid and h.get('part') == 'rotate']
if len(hs) != 1 or not is_rect(hs[0].get('rect')):
    fail('the selected chair must report one rotate handle with a rect: ' + json.dumps(s.get('handles').get('handles'))[:400])
t1, t2 = chair('turn1'), chair('turn2')
near(t1.get('at'), m.get('at'), 1e-6, 'turning must not move the chair')
a1, a2 = num(t1.get('rotation'), 'rotation'), num(t2.get('rotation'), 'rotation')
for a in (a1, a2):
    if abs(a / 15.0 - round(a / 15.0)) > 1e-6:
        fail('a turned chair must sit on a multiple of 15 degrees, got ' + str(a))
turn = (a2 - a1) % 360.0
if min(abs(turn - 90.0), abs(turn - 270.0)) > 1e-6:
    fail('the handle dragged from 45 to 135 degrees about the centre must turn the chair a quarter turn, got ' + str(a1) + ' then ' + str(a2))
near(chair('turnundone').get('rotation'), a1, 1e-9, 'one undo must restore the rotation')
w = chair('wall')
ld = last(s.get('backed'), fid, True, 'the drop against the north wall')
if ld.get('snap') != 'wall':
    fail('a drop against a wall must report snap wall, got ' + json.dumps(ld))
y = num(w.get('at')[1], 'y')
if not (12.0 < y < 12.9):
    fail('the chair dropped against the north wall (inner face y 12.9) must stand inside the room against it, y is ' + str(y))
wr = num(w.get('rotation'), 'rotation')
if abs(wr / 90.0 - round(wr / 90.0)) > 1e-6:
    fail('against the east-west wall the chair must be square to it (it was at ' + str(a2) + '), rotation is ' + str(wr))
print('PASS')
