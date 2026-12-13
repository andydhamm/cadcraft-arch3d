# A camera dragged below ground stays level and shows the foundation; stem and slab look different there.
# needs: p29-camera-height-keeps-level, p29-driver-pictures
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
FND = [{'scroll': 'Tool Sets', 'to': 'Foundation'}, {'label': 'Foundation', 'in': 'Tool Sets'}]
s = house()[:-1] + FND + [{'label': 'Stem'}, ENTER, P(12, 9),
    {'scroll': 'Tool Sets', 'to': 'Camera'}, {'label': 'Camera', 'in': 'Tool Sets'}, {'label': 'Name'}, CMD, {'text': 'under'}, ENTER,
    P(12, 7), P(12, 12), ENTER, {'label': 'Camera', 'in': '3D View'}, {'label': 'under', 'in': '3D View'},
    {'drag': {'handle': 'height'}, 'by': [[0, -2.0]]}, ARCH(cameras=True)]
i_cam = len(s) - 1
s += [{'see': 'fd0'}, INSPECT, {'shot': 'stem.png'}]
i_see = len(s) - 3
s += FND + [{'label': 'Slab'}, ENTER, ARCH(foundations=True), {'shot': 'slab.png'}]
r, out = run_shots(s, 'foundation seen from below')
stem = shot_img(out, 'stem', 'phase-29-stem.png')
slab = shot_img(out, 'slab', 'phase-29-slab.png')
cam = row(ok(r, i_cam, 'arch.inspect cameras'), 'cameras', 'under')
near(cam.get('eyeHeight'), -0.4, 0.06, 'the eye height after dragging the height handle down 2 m')
tz = (cam.get('target') or [0, 0, None])[2] if len(cam.get('target') or []) > 2 else None
if tz is None or abs(num(tz, 'target height') - (-0.4)) > 0.06:
    fail('the camera dragged below ground tilts up: its eye is at ' + str(cam.get('eyeHeight')) + ' m and its target stayed at height ' + str(tz) + ' (must follow, to -0.4)')
rep = seen(r, i_see, 'see fd0 from below ground')
pic = pic_rect(r, i_see + 1)
if rep.get('visible') is not True:
    fail('the foundation is not visible from below ground')
if not (pic[1] + 0.12 * pic[3] <= rep['at'][1] <= pic[1] + 0.88 * pic[3]):
    fail('the foundation sits at the edge of the picture (y ' + str(rep['at'][1]) + ' in ' + json.dumps(pic) + ')')
px, bh = rep.get('pixel'), rep.get('behind')
if not (isinstance(px, list) and isinstance(bh, list) and len(px) == 3 and len(bh) == 3):
    fail('a 3D see must answer pixel and behind: ' + json.dumps(rep)[:300])
if not differs(px, bh, 8):
    fail('the foundation is not drawn at its see point: pixel ' + json.dumps(px) + ' equals what lies behind')
fd = ok(r, len(s) - 2, 'arch.inspect foundations').get('foundations') or []
if len(fd) != 1 or fd[0].get('type') != 'slab':
    fail('Foundation, Slab, Enter must leave one slab foundation: ' + json.dumps(fd)[:300])
n = diff_count(stem, slab, box(rep['at'], 40, pic))
if n < 100:
    fail('from below ground the stem wall and the slab look the same round the foundation (' + str(n) + ' pixels differ)')
print('PASS')
