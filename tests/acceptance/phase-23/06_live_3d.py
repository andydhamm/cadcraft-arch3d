# Plan and 3D show the same model at once: from New Home Plan (wall tool active) two clicks in the plan make one wall;
# with no further command the 3D panel's scene revision equals the drawing's and its picture differs from the empty
# scene's. A click on that wall in the 3D panel selects the same wall in the plan.
# Two runs of the same script: the first finds where the wall shows in the 3D panel, the second clicks there.
# needs: p23-ui-script, p23-view3d-panel, p23-workspaces, p23-start-page, p23-live-sync
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p23lib.inc')).read())

PROBE = [{"run": "home.new", "params": {}}, {"inspect": True}]
r0, _, _ = ui_script(PROBE)
ok(r0, 0, 'home.new')
v = view(r0, 1)
op = open_panels(v)
c, d = rect(op.get('canvas'), 'the plan'), rect(op.get('view3d'), 'the 3D view')
a = [c[0] + 0.30 * c[2], c[1] + 0.5 * c[3]]
b = [c[0] + 0.70 * c[2], c[1] + 0.5 * c[3]]
BASE = [{"run": "home.new", "params": {}}, {"inspect": True}, {"shot": "empty.png"},
        {"click": a}, {"click": b}, {"inspect": True}, {"shot": "wall.png"}, {"run": "arch.inspect", "params": {"walls": True}}]
r1, out1, _ = ui_script(BASE, render=True)
new = ok(r1, 0, 'home.new')
if new.get('tool') != 'wall':
    fail(f"New Home Plan leaves the wall tool active (home.new reply tool), got {new}")
v0, v1 = view(r1, 1), view(r1, 5)
insp = ok(r1, 7, 'arch.inspect')
walls = insp.get('walls') if isinstance(insp, dict) else None
if not isinstance(walls, list) or len(walls) != 1:
    fail(f"two clicks with the wall tool must make exactly one wall, arch.inspect lists {len(walls) if isinstance(walls, list) else walls}")
s3 = v1.get('view3d') or {}
if s3.get('revision') is None or s3.get('revision') != s3.get('docRevision'):
    fail(f"the 3D panel must show the drawing's current revision with no command: {s3}")
if (v0.get('view3d') or {}).get('docRevision') == s3.get('docRevision'):
    fail("the drawing's arch revision did not change when the wall was drawn")
e, w = png(os.path.join(out1, 'empty.png')), png(os.path.join(out1, 'wall.png'))
keep_artifact(os.path.join(out1, 'wall.png'), 'phase-23-live-3d.png')
pe, pw = region_px(e, d), region_px(w, d)
changed = [(x, y) for (x, y, p), (_, _, q) in zip(pe, pw) if differs(p, q)]
print(f"3D panel {d}: {len(changed) / len(pe):.2%} of sampled pixels changed when the wall was drawn")
if len(changed) / len(pe) < 0.005:
    fail("the 3D panel's picture did not change when the wall was drawn (under 0.5 % of its pixels)")
cx, cy = sum(x for x, _ in changed) / len(changed), sum(y for _, y in changed) / len(changed)
hit = min(changed, key=lambda q: (q[0] - cx) ** 2 + (q[1] - cy) ** 2)
r2, _, _ = ui_script(BASE + [{"key": "Escape"}, {"key": "Escape"}, {"click": [hit[0] + 0.5, hit[1] + 0.5]}, {"inspect": True}], render=True)
sel = view(r2, len(BASE) + 3).get('selection') or {}
if not (isinstance(sel.get('plan'), list) and len(sel['plan']) == 1 and sel.get('view3d') == sel['plan']):
    fail(f"a click on the wall in the 3D panel at {hit} must select that one wall in the plan and in 3D, selection is {sel}")
wid = walls[0].get('id') if isinstance(walls[0], dict) else None
if wid is not None and str(sel['plan'][0]) != str(wid):
    fail(f"the selected id {sel['plan'][0]!r} is not the wall's id {wid!r}")
print("ok: the 3D panel followed the wall with no command, and a click on it in 3D selected it in the plan")
print("PASS 06")
