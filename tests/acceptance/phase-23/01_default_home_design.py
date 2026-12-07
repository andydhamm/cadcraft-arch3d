# A first run opens in Home Design (Andy 2026-12-07): with no saved workspace file and no file on the command line the
# app reports workspace Home Design; the open panels are exactly Tool Sets (tab Architecture), the plan, the 3D view
# and one group holding Library and Properties; at 1600 x 900 the plan and the 3D view are each at least 30 % of the
# window width, tools left of the plan, plan left of 3D, Library/Properties right of 3D. The command line shows one line
# of history. An unknown workspace name is refused.
# needs: p23-ui-script, p23-view3d-panel, p23-workspaces, p23-arch-toolset
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p23lib.inc')).read())

res, out, _ = ui_script([{"inspect": True}, {"run": "workspace", "params": {}}, {"run": "workspace", "params": {"name": "Ribbon"}}])
rep = ok(res, 0, 'ui.inspect')
v = view(res, 0)
if v.get('name') != 'Home Design':
    fail(f"a first run must start in the Home Design workspace, ui.inspect workspaceView.name is {v.get('name')!r}")
if v.get('startPage') not in (True, False):
    fail('workspaceView.startPage must be a boolean')
if v.get('toolsetTab') != 'Architecture':
    fail(f"Home Design shows the Architecture tool set, toolsetTab is {v.get('toolsetTab')!r}")
w = ok(res, 1, 'workspace {}')
if w.get('workspace') != 'Home Design' or w.get('workspaces') != ['Home Design', 'Drafting']:
    fail(f"workspace {{}} must report Home Design and the two built-in workspaces in order, got {w}")
msg = refused(res, 2, 'workspace {"name": "Ribbon"}')
if 'Home Design' not in msg or 'Drafting' not in msg:
    fail(f"the refusal of an unknown workspace must name the two that exist: {msg!r}")
op = open_panels(v)
want = {'toolSets', 'canvas', 'view3d', 'library', 'properties'}
if set(op) != want:
    fail(f"Home Design's open panels must be exactly {sorted(want)}, they are {sorted(map(str, op))}")
if op['library'].get('group') != op['properties'].get('group'):
    fail("Library and Properties must be tabs of one group")
groups = [op[k].get('group') for k in ('toolSets', 'canvas', 'view3d', 'library')]
if len(set(groups)) != 4:
    fail(f"Tool Sets, the plan, the 3D view and the Library group must be four separate groups, groups are {groups}")
if any(op[k].get('floating') for k in want):
    fail("no panel floats in the default Home Design layout")
t, c, d = rect(op['toolSets'], 'Tool Sets'), rect(op['canvas'], 'the plan'), rect(op['view3d'], 'the 3D view')
side = op['library'].get('rect') or op['properties'].get('rect')
if side is None:
    fail("the Library/Properties group is not drawn")
win = rep.get('window')
if win != [1600.0, 900.0] and win != [1600, 900]:
    fail(f"the driver must run the window at 1600 x 900, ui.inspect says {win}")
for name, r in (('the plan', c), ('the 3D view', d)):
    if r[2] < 0.30 * 1600:
        fail(f"{name} is {r[2]:.0f} points wide, less than 30 % of the 1600 window")
    if r[3] < 0.5 * 900:
        fail(f"{name} is only {r[3]:.0f} points tall")
if not (t[0] + t[2] <= c[0] + 1 and c[0] + c[2] <= d[0] + 1 and d[0] + d[2] <= side[0] + 1):
    fail(f"left to right must be Tool Sets, plan, 3D view, Library/Properties: x ranges {t}, {c}, {d}, {side}")
ui = rep.get('ui') or {}
if ui.get('showCommandLine') is not True or ui.get('historyLines') != 1:
    fail(f"Home Design shows the command line with one line of history (showCommandLine {ui.get('showCommandLine')}, historyLines {ui.get('historyLines')})")
print(f"ok: Home Design by default; plan {c[2]:.0f} pt, 3D {d[2]:.0f} pt of 1600; Library and Properties share a group")
print("PASS 01")
