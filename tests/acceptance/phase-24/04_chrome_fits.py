# Chrome at 1600 x 900 in Home Design with a drawing open: the 3D panel's controls take at most two rows and leave
# the picture at least 75 % of the panel's height; no two status bar items overlap and all lie inside the window.
# needs: p24-view3d-controls-rows, p24-statusbar-fit
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p24lib.inc')).read())

steps = start_plan() + [{"plan": [8, 5]}, {"plan": [16, 5]}] + idle() + [{"inspect": True}, {"shot": "chrome.png"}]
r, out, _ = ui_script(steps, render=True)
keep_artifact(os.path.join(out, 'chrome.png'), 'phase-24-chrome.png')
v = view(r, len(steps) - 2)
panel = rect(open_panels(v).get('view3d'), 'the 3D view')
v3 = v.get('view3d') or {}
rows, pic = v3.get('controlRows'), v3.get('pictureRect')
if not isinstance(rows, int) or rows < 1 or rows > 2:
    fail(f"the 3D panel's controls take one or two rows (view3d.controlRows), got {rows!r}")
if not is_rect(pic) or not inside(pic, panel):
    fail(f"view3d.pictureRect {pic} must be a rect inside the 3D panel {panel}")
if pic[3] < 0.75 * panel[3]:
    fail(f"the picture must keep at least 75 % of the 3D panel's height, it has {pic[3] / panel[3]:.0%} ({pic[3]:.0f} of {panel[3]:.0f} points)")
bar = v.get('statusBar')
if not isinstance(bar, list) or len(bar) < 6 or not all(isinstance(b, dict) and isinstance(b.get('id'), str) and is_rect(b.get('rect')) for b in bar):
    fail(f"workspaceView.statusBar must list every status bar item as {{id, rect}} (at least 6 at this size), got {json.dumps(bar)[:400]}")
ids = [b['id'] for b in bar]
if len(set(ids)) != len(ids):
    fail(f"status bar item ids must be unique, got {ids}")
if 'workspace' not in ids:
    fail(f"the workspace switcher is a status bar item with id \"workspace\", ids are {ids}")
win = [0, 0, 1600, 900]
for b in bar:
    if not inside(b['rect'], win):
        fail(f"status bar item {b['id']} at {b['rect']} is outside the 1600 x 900 window")
for i, a in enumerate(bar):
    for b in bar[i + 1:]:
        ra, rb = a['rect'], b['rect']
        if ra[0] < rb[0] + rb[2] - 0.5 and rb[0] < ra[0] + ra[2] - 0.5 and ra[1] < rb[1] + rb[3] - 0.5 and rb[1] < ra[1] + ra[3] - 0.5:
            fail(f"status bar items {a['id']} at {ra} and {b['id']} at {rb} overlap")
print(f"ok: {rows} control row(s), the picture keeps {pic[3] / panel[3]:.0%} of the 3D panel, {len(bar)} status bar items with no overlap")
print("PASS 04")
