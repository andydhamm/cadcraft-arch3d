# A painted wall face seen from inside is lit, not black (guide section 15).
# needs: p29-paint-texture-once, p29-guide-sections-g
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
steps = section_steps('15-materials-and-finishes', 'wall-inside-painted')
r, out = run_shots(steps, 'section 15 to its painted inside wall')
img = shot_img(out, 'wall-inside-painted', 'phase-29-inside.png')
idx = [i for i, s in enumerate(steps) if s.get('see') == 'wall/w3/left']
if not idx:
    fail('section 15 must see wall/w3/left before the picture wall-inside-painted')
rep = seen(r, idx[-1], 'see wall/w3/left')
if rep.get('visible') is not True:
    fail('wall/w3/left is not visible')
c = median_rgb(img, rep['at'][0], rep['at'][1])
if max(c) <= 40:
    fail('the painted inside face at ' + json.dumps(rep['at']) + ' is near black: ' + str(list(c)))
print('PASS')
