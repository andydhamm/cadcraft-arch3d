# Upgrade: a workspace file saved before this phase (fixtures/pre_phase_workspace.json: written by the pre-phase app
# after Layers was docked left of Properties and Properties floated at [120, 90, 340, 410]) loads without error. Its
# layout becomes the Drafting workspace's layout, and the app starts in Home Design once. After
# workspace {"name": "Drafting"} and a restart it starts in Drafting with that layout.
# needs: p23-ui-script, p23-view3d-panel, p23-workspaces
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p23lib.inc')).read())

old = json.load(open(fixture('pre_phase_workspace.json')))
res, out, profile = ui_script([{"inspect": True}, {"run": "workspace", "params": {"name": "Drafting"}}, {"inspect": True},
                               {"restart": True}, {"inspect": True}], profile=old)
v0 = view(res, 0)
if v0.get('name') != 'Home Design':
    fail(f"the first run after the upgrade starts in Home Design, it started in {v0.get('name')!r}")
if 'view3d' not in open_panels(v0):
    fail("Home Design after the upgrade shows the 3D view")
ok(res, 1, 'workspace Drafting')


def drafting(v, when):
    if v.get('name') != 'Drafting':
        fail(f"{when}: the workspace must be Drafting, it is {v.get('name')!r}")
    op = open_panels(v)
    p = op.get('properties')
    if not p or p.get('floating') is not True:
        fail(f"{when}: the saved layout floated Properties; in Drafting it is {p}")
    r = rect(p, 'floating Properties')
    if any(abs(a - b) > 2 for a, b in zip(r, [120, 90, 340, 410])):
        fail(f"{when}: Properties floated at [120, 90, 340, 410] in the saved layout, now at {r}")
    if 'layers' not in op:
        fail(f"{when}: the saved layout had Layers open; open panels are {sorted(map(str, op))}")
    if 'view3d' in op or 'library' in op:
        fail(f"{when}: the old layout had no 3D view or Library open; open panels are {sorted(map(str, op))}")
    if v.get('toolsetTab') != 'Drafting':
        fail(f"{when}: the old file's tool set tab was Drafting, it is {v.get('toolsetTab')!r}")


drafting(view(res, 2), 'after switching to Drafting')
ok(res, 3, 'restart')
drafting(view(res, 4), 'after the restart')
if not isinstance(profile, dict) or profile.get('version') is None:
    fail("the driver must return the workspace file as last written (result.json profile)")
print("ok: the old workspace file became the Drafting layout; Home Design once, Drafting after the switch and a restart")
print("PASS 02")
