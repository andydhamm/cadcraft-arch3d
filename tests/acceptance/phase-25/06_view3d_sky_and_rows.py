# The 3D panel as the phase 24 pictures should have shown it: sky above and ground below (read from the picture),
# and at most two rows of controls counted from the widgets' own rects, none of them an electrical device button.
# needs: p25-view3d-sky-and-ground, p25-view3d-panel-rows
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p25lib.inc')).read())

steps = house() + [{"inspect": True}, {"shot": "view3d.png"}]
r, out, _ = ui_script(steps, render=True)
keep_artifact(os.path.join(out, 'view3d.png'), 'phase-25-view3d.png')
v = view(r, len(steps) - 2)
v3 = v.get('view3d') or {}
pic, controls = v3.get('pictureRect'), v3.get('controls')
if not is_rect(pic):
    fail(f"view3d.pictureRect must be a rect, got {pic}")
if not isinstance(controls, list) or not controls or not all(isinstance(c, dict) and isinstance(c.get('label'), str) and is_rect(c.get('rect')) for c in controls):
    fail(f"workspaceView.view3d.controls must list every widget above the picture as {{label, rect}}, got {json.dumps(controls)[:300]}")
rows = sorted({round(c['rect'][1] / 6) for c in controls})
if len(rows) > 2:
    fail(f"the 3D panel's controls must fit two rows at the default width; their rects sit on {len(rows)} rows: "
         + "; ".join(sorted({c['label'] for c in controls})[:14]))
electrical = [c['label'] for c in controls if any(w in c['label'] for w in ('Outlet', 'Switch', 'Connection'))]
if electrical:
    fail(f"electrical device buttons belong to the tool set, not to the 3D panel: {electrical}")
if any(c['rect'][1] + c['rect'][3] > pic[1] + 0.5 for c in controls):
    fail("a control overlaps the picture")
img = png(os.path.join(out, 'view3d.png'))
x, y, w, h = pic
top = region_px(img, [x + 4, y + 4, w - 8, h * 0.10])
bottom = region_px(img, [x + 4, y + h * 0.90, w - 8, h * 0.10 - 4])


def mean(px):
    n = max(len(px), 1)
    return [sum(c[k] for _, _, c in px) / n for k in range(3)]


mt, mb = mean(top), mean(bottom)
if sum(abs(a - b) for a, b in zip(mt, mb)) < 40:
    fail(f"with Sky on, the top of the 3D picture (sky) and its bottom (ground) must differ visibly; their mean colours are {[round(c) for c in mt]} and {[round(c) for c in mb]}")
if not (mt[2] > mt[0] + 8):
    fail(f"the sky at the top of the picture must be bluish (blue above red), its mean colour is {[round(c) for c in mt]}")
print(f"ok: {len(rows)} control row(s) with {len(controls)} widgets, sky {[round(c) for c in mt]} over ground {[round(c) for c in mb]}")
print("PASS 06")
