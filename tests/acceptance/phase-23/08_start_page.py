# The start page: with no file, Home Design shows it (New Home Plan, Open, Sample House). Sample House opens the
# showcase house with walls drawn in the plan and a 3D picture covering more than 20 % of its panel. New Home Plan in a
# metric profile gives a drawing in metres with one level and one open plan view; in an imperial profile, feet and
# inches. Drafting keeps its start behaviour (no Home Design start page).
# needs: p23-ui-script, p23-view3d-panel, p23-workspaces, p23-start-page, p23-live-sync
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p23lib.inc')).read())

res, out, _ = ui_script([{"inspect": True}, {"label": "Sample House"}, {"inspect": True}, {"run": "arch.inspect", "params": {"walls": True}},
                         {"shot": "sample.png"}], render=True)
if view(res, 0).get('startPage') is not True:
    fail("with no file on the command line Home Design must show its start page (workspaceView.startPage)")
ok(res, 1, 'click Sample House')
v = view(res, 2)
if v.get('startPage') is not False:
    fail("the start page must close when Sample House opens")
insp = ok(res, 3, 'arch.inspect')
nw = len(insp.get('walls') or []) if isinstance(insp, dict) else 0
if nw < 8:
    fail(f"Sample House must open the showcase house; the drawing has {nw} walls")
op = open_panels(v)
c, d = rect(op.get('canvas'), 'the plan'), rect(op.get('view3d'), 'the 3D view')
img = png(os.path.join(out, 'sample.png'))
keep_artifact(os.path.join(out, 'sample.png'), 'phase-23-sample-house.png')
f3, fp = foreground(img, d), foreground(img, c)
print(f"Sample House: {nw} walls; 3D picture covers {f3:.1%} of its panel, plan foreground {fp:.1%}")
if f3 <= 0.20:
    fail(f"the 3D picture of the sample house covers {f3:.1%} of its panel (more than 20 % wanted)")
if fp < 0.005:
    fail(f"the plan shows no walls ({fp:.2%} foreground)")
for system in ('metric', 'imperial'):
    r, _, _ = ui_script([{"label": "New Home Plan"}, {"inspect": True}, {"run": "home.new", "params": {}}, {"inspect": True}], measurement=system)
    ok(r, 0, 'click New Home Plan')
    v = view(r, 1)
    if v.get('startPage') is not False or len(v.get('levels') or []) != 1 or len(v.get('planViews') or []) != 1:
        fail(f"New Home Plan ({system}) gives one level and one open plan view: levels {v.get('levels')}, planViews {v.get('planViews')}, startPage {v.get('startPage')}")
    n = ok(r, 2, 'home.new')
    if n.get('units') != system or n.get('tool') != 'wall' or not n.get('level') or not n.get('planView'):
        fail(f"home.new in a {system} profile must reply units {system!r}, the level, the plan view and tool 'wall': {n}")
r2, _, _ = ui_script([{"run": "workspace", "params": {"name": "Drafting"}}, {"restart": True}, {"inspect": True}])
if view(r2, 2).get('startPage') is not False:
    fail("Drafting keeps its current start behaviour: the Home Design start page must not show there")
print("ok: start page, Sample House in plan and 3D, New Home Plan in metric and imperial, none of it in Drafting")
print("PASS 08")
