# Two faces of the house that meet at a corner are shaded differently; window glass does not look like wall.
# needs: p29-default-sun-angle, p29-raster-opening-materials
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
s = house()[:-1] + [{'label': 'Window', 'in': 'Tool Sets'}, P(10, 5), P(10, 5), ESC, ESC,
                    {'see': 'wall/w0/right'}, {'see': 'wall/w3/right'}, {'see': 'o0'}, {'shot': 'form.png'}]
r, out = run_shots(s, 'the default 3D view of a house with one window')
img = shot_img(out, 'form', 'phase-29-form.png')
n = len(s)
south, west, glass = [median_rgb(img, *seen(r, i, 'see ' + s[i]['see'])['at']) for i in (n - 4, n - 3, n - 2)]
d = max(abs(p - q) for p, q in zip(south, west))
if d < 12:
    fail('the south and west faces of the house are shaded alike: ' + str(list(south)) + ' and ' + str(list(west)) + ' (' + str(d) + ' levels apart, need 12)')
d = max(abs(p - q) for p, q in zip(south, glass))
if d < 40:
    fail('the window does not read as a window: glass ' + str(list(glass)) + ' against wall ' + str(list(south)) + ' (' + str(d) + ' levels apart, need 40)')
print('PASS')
