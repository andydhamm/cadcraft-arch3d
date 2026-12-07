# Each workspace keeps its own layout: closing the Library in Home Design, switching to Drafting (where Layers is then
# opened) and back leaves the Library closed in Home Design and Layers closed there; Drafting still has Layers open and
# no 3D view. Reset Layout (ui.dock.reset) restores only the active workspace's default. All of it survives a restart.
# needs: p23-ui-script, p23-view3d-panel, p23-workspaces
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p23lib.inc')).read())

S = [{"run": "ui.dock", "params": {"operation": "close", "panel": "library"}},      # 0
     {"run": "workspace", "params": {"name": "Drafting"}},                          # 1
     {"run": "ui.dock", "params": {"operation": "open", "panel": "layers"}},        # 2
     {"inspect": True},                                                             # 3
     {"run": "workspace", "params": {"name": "Home Design"}},                       # 4
     {"inspect": True},                                                             # 5
     {"restart": True},                                                             # 6
     {"inspect": True},                                                             # 7
     {"run": "ui.dock.reset", "params": {}},                                        # 8
     {"inspect": True},                                                             # 9
     {"run": "workspace", "params": {"name": "Drafting"}},                          # 10
     {"inspect": True}]                                                             # 11
res, out, _ = ui_script(S)
for i in (0, 1, 2, 4, 6, 8, 10):
    ok(res, i, f"step {S[i]}")
d = open_panels(view(res, 3))
if 'layers' not in d or 'view3d' in d:
    fail(f"Drafting after opening Layers: open panels {sorted(map(str, d))}")
for i, when in ((5, 'back in Home Design'), (7, 'after a restart')):
    v = view(res, i)
    h = open_panels(v)
    if v.get('name') != 'Home Design':
        fail(f"{when}: workspace is {v.get('name')!r}")
    if 'library' in h:
        fail(f"{when}: the Library was closed in Home Design and must stay closed")
    if 'layers' in h:
        fail(f"{when}: Layers was opened in Drafting only; Home Design shows it")
    if not {'toolSets', 'canvas', 'view3d', 'properties'} <= set(h):
        fail(f"{when}: Home Design lost panels: {sorted(map(str, h))}")
h = open_panels(view(res, 9))
if set(h) != {'toolSets', 'canvas', 'view3d', 'library', 'properties'}:
    fail(f"Reset Layout in Home Design restores its default panels, got {sorted(map(str, h))}")
d = open_panels(view(res, 11))
if 'layers' not in d:
    fail("Reset Layout in Home Design must not reset Drafting: Layers is no longer open there")
print("ok: the two workspaces keep separate layouts across switches, a restart and Reset Layout")
print("PASS 04")
