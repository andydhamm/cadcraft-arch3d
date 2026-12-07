# The 3D view is a panel like any other: it floats, re-docks as a tab beside the plan and survives a workspace file
# reload; ui.show3d keeps its params ({"on": bool}) and reply and now opens or closes the panel, and with it closed the
# plan takes the full centre. It works the same in Drafting (closed by default there, opened by ui.show3d).
# needs: p23-ui-script, p23-view3d-panel, p23-workspaces
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p23lib.inc')).read())

S = [{"inspect": True},                                                                                   # 0
     {"run": "ui.dock", "params": {"operation": "float", "panel": "view3d", "rect": [200, 120, 520, 400]}},   # 1
     {"inspect": True},                                                                                   # 2
     {"run": "ui.dock", "params": {"operation": "move", "panel": "view3d", "target": "canvas", "zone": "center"}},  # 3
     {"inspect": True},                                                                                   # 4
     {"restart": True},                                                                                   # 5
     {"inspect": True},                                                                                   # 6
     {"run": "ui.show3d", "params": {"on": False}},                                                       # 7
     {"inspect": True},                                                                                   # 8
     {"run": "ui.show3d", "params": {"on": True}},                                                        # 9
     {"inspect": True},                                                                                   # 10
     {"run": "workspace", "params": {"name": "Drafting"}},                                                # 11
     {"run": "ui.show3d", "params": {"on": True}},                                                        # 12
     {"inspect": True}]                                                                                   # 13
res, out, _ = ui_script(S)
for i in (1, 3, 5, 7, 9, 11, 12):
    ok(res, i, f"step {S[i]}")
o0 = open_panels(view(res, 0))
c0, d0 = rect(o0.get('canvas'), 'the plan'), rect(o0.get('view3d'), 'the 3D view')
f = open_panels(view(res, 2)).get('view3d')
if not f or f.get('floating') is not True or any(abs(p - q) > 2 for p, q in zip(rect(f, 'floating 3D view'), [200, 120, 520, 400])):
    fail(f"the 3D view must float at [200, 120, 520, 400], it is {f}")
for i, when in ((4, 're-docked'), (6, 'after a workspace file reload')):
    o = open_panels(view(res, i))
    if 'view3d' not in o or o['view3d'].get('floating') or o['view3d'].get('group') != o['canvas'].get('group'):
        fail(f"{when}: the 3D view must be a tab of the plan's group, panels: {o.get('view3d')} / {o.get('canvas')}")
o = open_panels(view(res, 8))
if 'view3d' in o:
    fail('ui.show3d {"on": false} must close the 3D panel')
c = rect(o.get('canvas'), 'the plan')
if c[2] < c0[2] + d0[2] - 8:
    fail(f"with the 3D view closed the plan takes the full centre: {c[2]:.0f} pt wide, plan + 3D were {c0[2] + d0[2]:.0f}")
ui = (ok(res, 8, 'ui.inspect').get('ui') or {})
if ui.get('showThreeD') is not False:
    fail("ui.inspect ui.showThreeD must still say whether the 3D view is shown (false after closing it)")
if 'view3d' not in open_panels(view(res, 10)):
    fail('ui.show3d {"on": true} must open the 3D panel again')
v = view(res, 13)
if v.get('name') != 'Drafting' or 'view3d' not in open_panels(v) or 'canvas' not in open_panels(v):
    fail("in Drafting ui.show3d opens the 3D view as a panel beside the drawing, which stays open")
print("ok: the 3D view floats, tabs beside the plan, survives a reload and opens and closes with ui.show3d in both workspaces")
print("PASS 07")
