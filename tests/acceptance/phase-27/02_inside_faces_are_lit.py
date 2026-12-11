# A face seen from inside is lit: a square room seen through a saved camera inside it, and from above in the Floor
# overview (cutaway), in Shaded and in Shaded Edges. At the view3d.see point of every interior wall face the 3D view
# shows (and of the ceiling, when seen from below) the rendered pixel is not near black. Today a saved camera switches
# the 3D panel to a moonlit night with no ambient light, and every face turned from the one light renders (0, 0, 0).
# needs: p27-lit-from-inside
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p27lib.inc')).read())

INSIDE = ['wall/w0/left', 'wall/w1/left', 'wall/w2/left', 'wall/w3/left', 'room/r0/ceiling']
ABOVE = ['wall/w0/left', 'wall/w1/left', 'wall/w2/left', 'wall/w3/left']
CAM_INSIDE = {'save': 'inside', 'kind': 'full', 'eye': [9, 6, 1.6], 'target': [15, 12, 1.8], 'fov': 75}
CAM_ABOVE = {'save': 'Floor overview', 'kind': 'overview', 'level': 0, 'lowerLevels': True, 'cutaway': True}


def sees(targets):
    return [{'control': 'view3d.see', 'params': {'target': t}} for t in targets]


views = [('inside-shaded', [{'run': 'camera', 'params': CAM_INSIDE}, {'label': 'Shaded', 'in': '3D View'}], INSIDE),
         ('inside-edges', [{'label': 'Shaded Edges', 'in': '3D View'}], INSIDE),
         ('above-shaded', [{'run': 'camera', 'params': CAM_ABOVE}, {'label': 'Shaded', 'in': '3D View'}], ABOVE),
         ('above-edges', [{'label': 'Shaded Edges', 'in': '3D View'}], ABOVE)]
steps, marks = house(), []
for name, before, targets in views:
    steps += before
    first = len(steps)
    steps += sees(targets) + [{'shot': name + '.png'}]
    marks.append((name, first, targets))
r, out, _ = ui_script(steps, timeout=850, render=True)
all_ok(r, steps, 0, 'the room seen from inside')


def median_px(img, x, y, half=3):
    w, h, nch, rows = img
    px = []
    for yy in range(max(0, y - half), min(h, y + half + 1)):
        for xx in range(max(0, x - half), min(w, x + half + 1)):
            px.append(tuple(rows[yy][xx * nch:xx * nch + 3]))
    px.sort(key=sum)
    return px[len(px) // 2]


dark, seen_walls = [], 0
for name, first, targets in marks:
    path = os.path.join(out, name + '.png')
    if not os.path.isfile(path):
        fail('the shot ' + name + '.png was not written')
    keep_artifact(path, 'phase-27-' + name + '.png')
    img = png(path)
    walls_here = 0
    for k, target in enumerate(targets):
        rep = ok(r, first + k, 'view3d.see ' + target)
        if rep.get('visible') is not True:
            continue
        x, y = rep['at']
        c = median_px(img, int(x), int(y))
        if target.startswith('wall/'):
            walls_here += 1
        if max(c) <= 40:
            dark.append(name + ': ' + target + ' at ' + json.dumps([round(x), round(y)]) + ' is ' + json.dumps(list(c)))
    if walls_here < 2:
        fail(name + ': at least two interior wall faces must be visible to view3d.see, ' + str(walls_here) + ' are')
    seen_walls += walls_here
if dark:
    fail(str(len(dark)) + ' face(s) seen from inside render near black: ' + '; '.join(dark[:8]))
print('ok: ' + str(seen_walls) + ' interior wall faces in 4 pictures (a camera inside, the floor overview; Shaded and Shaded Edges) are lit')
print('PASS 02')
