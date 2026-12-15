# A grille added to a window shows in 3D; Reset camera after the Floor overview returns to the camera before it.
# needs: p29-raster-opening-materials, p29-camera-reset-leaves-overview
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())


def cam(name, eye, target):
    return [{'run': 'camera', 'params': {'save': name, 'kind': 'full', 'eye': eye, 'eyeHeight': 1.6, 'target': target}},
            {'label': 'Camera', 'in': '3D View'}, {'label': name, 'in': '3D View'}]


s = house()[:-1] + [{'label': 'Window', 'in': 'Tool Sets'}, P(12, 5), P(12, 5), ESC, ESC] + cam('near', [12, 0], [12, 5, 1.5]) + [
    {'label': 'Edit Opening'}, P(12, 5), {'label': 'Width'}, CMD, {'text': '1.8'}, ENTER, ESC, ESC, {'see': 'o0'}, INSPECT, {'shot': 'plain.png'},
    {'label': 'Edit Opening'}, P(12, 5), CMD, KW('Grille'), {'text': '2'}, ENTER, {'text': '2'}, ENTER, ESC, ESC, ARCH(openings=True), {'see': 'o0'}, {'shot': 'grille.png'}]
r, out = run_shots(s, 'window edit')
n = len(s)
o = row(ok(r, n - 3, 'arch.inspect openings'), 'openings', 'o0')
if abs(num(o.get('width'), 'width') - 1.8) > 1e-6 or (o.get('grille') or {}).get('across') != 2:
    fail('Edit Opening must leave width 1.8 and a 2 by 2 grille: ' + json.dumps(o)[:300])
i_see = s.index({'see': 'o0'})
at = seen(r, i_see, 'see o0')['at']
plain, grille = shot_img(out, 'plain', 'phase-29-window-plain.png'), shot_img(out, 'grille', 'phase-29-window-grille.png')
d = diff_count(plain, grille, box(at, 60, pic_rect(r, i_see + 1)), 12)
if d < 60:
    fail('the window got a 2 by 2 grille and the 3D view shows it as before (' + str(d) + ' pixels differ round the window)')
s = house()[:-1] + cam('front', [12, -6], [12, 9, 1.5]) + [{'see': 'wall/w0/right'}, {'shot': 'front.png'}, {'label': 'Floor overview'}, INSPECT, {'shot': 'over.png'},
                    {'label': 'Camera', 'in': '3D View'}, {'label': 'Reset camera'}, ARCH(cameras=True), {'shot': 'reset.png'}]
r, out = run_shots(s, 'reset camera')
n = len(s)
seen(r, s.index({'see': 'wall/w0/right'}), 'the front camera must show the south wall')   # n - 8 was the shot after it
over, reset = shot_img(out, 'over'), shot_img(out, 'reset', 'phase-29-camera-reset.png')
pic = pic_rect(r, n - 6)
d = diff_count(over, reset, pic, 12, 2)
if d < 0.02 * (pic[2] * pic[3] / 4.0):
    fail('Reset camera after Floor overview changed nothing in the 3D view (' + str(d) + ' sampled pixels differ)')
active = ok(r, n - 2, 'arch.inspect cameras').get('activeCamera')
if active != 'front':
    fail('Reset camera after an unmoved Floor overview must return to the camera used before it (front); the active camera is ' + json.dumps(active))
print('PASS')
