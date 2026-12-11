# A wall drags parallel to itself and the walls joined to its ends stretch to follow; an end point drags on its own.
# needs: p28-driver-drag, p28-ui-arch-drag, p28-drag-kind-wall
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p28lib.inc')).read())

WALLS_Q = ARCH(walls=True)
s = Script()
s.add(house())
s.add([{'run': 'wall', 'params': {'points': [[12, 5], [12, 13]], 'thickness': 0.1}}] + idle())
s.add(WALLS_Q, 'start')
s.add({'drag': [12, 9], 'to': [[12.5, 9.2], [13.02, 9.4]], 'hold': True})
s.add(INSPECT, 'mid')
s.add(WALLS_Q, 'midmodel')
s.add(RELEASE)
s.add(WALLS_Q, 'moved')
s.add(UNDO)
s.add(WALLS_Q, 'undone')
s.add({'drag': [16, 9], 'to': [[15.5, 9], [15.0, 9]]})
s.add(WALLS_Q, 'east')
s.add(UNDO)
s.add(WALLS_Q, 'eastundone')
s.add([{'plan': [12, 9]}])
s.add(INSPECT, 'handles')
s.add({'drag': {'handle': 'end'}, 'to': [[12.0, 11.0]]})
s.add(WALLS_Q, 'end')
s.run('dragging walls')


def walls(mark):
    ws = s.get(mark).get('walls') or []
    if len(ws) != 5:
        fail('five walls expected at ' + mark + ', got ' + str(len(ws)))
    return {w.get('id'): [list(w['start'])[:2], list(w['end'])[:2]] for w in ws}


def same(a, b, what, skip=()):
    for k in a:
        if k not in skip:
            near(a[k][0] + a[k][1], b[k][0] + b[k][1], 1e-9, what + ' (' + str(k) + ')')


w0 = walls('start')
part = [k for k in w0 if abs(w0[k][0][0] - 12) < 1e-6 and abs(w0[k][1][0] - 12) < 1e-6]
if len(part) != 1:
    fail('the partition at x = 12 was not found: ' + json.dumps(w0))
P = part[0]
d = dragging(s.get('mid'), P, 'wall', 'body', 'partition mid-drag')
near([d['preview']['start'][0], d['preview']['end'][0]], [13.0, 13.0], 1e-6, 'the preview moves the wall 1.0 m across (0.05 m steps), not along')
same(w0, walls('midmodel'), 'the model must not change before the release')
m = walls('moved')
near([m[P][0][0], m[P][1][0]], [13.0, 13.0], 1e-6, 'the partition after the drop')
near(sorted([m[P][0][1], m[P][1][1]]), [5.0, 13.0], 1e-6, 'a parallel move keeps the partition between the south and north walls')
same(w0, m, 'the exterior walls must not move with the partition', skip=(P,))
same(w0, walls('undone'), 'one undo must restore every wall')
e = walls('east')
moved = 0
for k in w0:
    for i in (0, 1):
        was, now = w0[k][i], e[k][i]
        if abs(was[0] - 16) < 1e-6:
            near(now, [15.0, was[1]], 1e-6, 'an end that was on the east wall line follows it to x = 15 (' + str(k) + ')')
            moved += 1
        else:
            near(now, was, 1e-6, 'an end not on the east wall must stay (' + str(k) + ')')
if moved != 4:
    fail('the east wall and its two neighbours have four end points at x = 16, found ' + str(moved))
same(w0, walls('eastundone'), 'one undo must restore the east wall and both neighbours')
hs = [h.get('part') for h in (s.get('handles').get('handles') or []) if h.get('id') == P]
if 'start' not in hs or 'end' not in hs:
    fail('the selected wall must report start and end handles, got ' + json.dumps(s.get('handles').get('handles'))[:400])
z = walls('end')
near(z[P][1], [12.0, 11.0], 1e-6, 'the dragged end point')
near(z[P][0], w0[P][0], 1e-9, 'the other end point must stay')
same(w0, z, 'no other wall moves with an end point', skip=(P,))
print('PASS')
