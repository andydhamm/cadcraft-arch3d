# The active saved camera shows in the plan with eye, target and height handles; dragging the height handle sets the
# eye height, below ground too; eye and target drag in the plan; preview, Escape and undo as for every drag.
# needs: p28-driver-drag, p28-ui-arch-drag, p28-drag-kind-camera
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p28lib.inc')).read())

CAMS = ARCH(cameras=True)
s = Script()
s.add(house())
s.add([{'run': 'camera', 'params': {'name': 'c1', 'kind': 'full', 'eye': [10, 9], 'eyeHeight': 1.6, 'target': [14, 11, 1.0]}},
       {'run': 'camera.use', 'params': {'name': 'c1'}}] + idle())
s.add(INSPECT, 'handles')
s.add(CAMS, 'start')
s.add({'drag': {'handle': 'height'}, 'by': [[0, -1.0], [0, -2.5]], 'hold': True})
s.add(INSPECT, 'mid')
s.add(CAMS, 'midmodel')
s.add(RELEASE)
s.add(CAMS, 'low')
s.add(UNDO)
s.add(CAMS, 'undone')
s.add([{'drag': {'handle': 'height'}, 'by': [[0, -2.0]], 'hold': True}, ESC, RELEASE])
s.add(CAMS, 'escaped')
s.add({'drag': {'handle': 'eye'}, 'by': [[1.0, 0]]})
s.add(CAMS, 'eye')
s.add({'drag': {'handle': 'target'}, 'by': [[0, 1.0]]})
s.add(CAMS, 'target')
s.run('dragging a camera')


def cam(mark):
    return row(s.get(mark), 'cameras', 'c1')


v = s.get('handles')
canvas = v.get('canvasRect')
if not is_rect(canvas):
    fail('ui.inspect must report canvasRect as [x, y, w, h]: ' + json.dumps(canvas))
parts = {h.get('part'): h for h in (v.get('handles') or []) if h.get('id') == 'c1'}
for part in ('eye', 'target', 'height'):
    if part not in parts or not is_rect(parts[part].get('rect')) or not within(parts[part]['rect'], canvas):
        fail('the active camera must show a ' + part + ' handle inside the plan: ' + json.dumps(v.get('handles'))[:500])
near(parts['eye'].get('at'), [10.0, 9.0], 1e-6, 'the eye handle stands at the eye')
near(parts['target'].get('at'), [14.0, 11.0], 1e-6, 'the target handle stands at the target')
c0 = cam('start')
near(c0.get('eyeHeight'), 1.6, 1e-9, 'the camera starts 1.6 m up')
d = dragging(s.get('mid'), 'c1', 'camera', 'height', 'camera mid-drag')
near(d['preview'].get('eyeHeight'), -0.9, 0.051, 'the height handle dragged 2.5 m down from 1.6')
near(cam('midmodel').get('eyeHeight'), 1.6, 1e-9, 'the model must not change before the release')
low = cam('low')
near(low.get('eyeHeight'), d['preview']['eyeHeight'], 1e-6, 'the camera drops at the previewed height')
if num(low.get('eyeHeight'), 'eyeHeight') >= 0:
    fail('the eye height must be below ground, got ' + str(low.get('eyeHeight')))
near(list(low.get('eye'))[:2], [10.0, 9.0], 1e-9, 'a height drag must not move the eye in plan')
near(cam('undone').get('eyeHeight'), 1.6, 1e-9, 'one undo must restore the eye height')
near(cam('escaped').get('eyeHeight'), 1.6, 1e-9, 'Escape mid-drag must leave the camera alone')
e = cam('eye')
near(list(e.get('eye'))[:2], [11.0, 9.0], 0.06, 'the eye dragged 1 m east')
near(list(e.get('target'))[:2], [14.0, 11.0], 1e-9, 'the target must stay when the eye is dragged')
t = cam('target')
near(list(t.get('target'))[:2], [14.0, 12.0], 0.06, 'the target dragged 1 m north')
near(list(t.get('eye'))[:2], list(e.get('eye'))[:2], 1e-9, 'the eye must stay when the target is dragged')
print('PASS')
