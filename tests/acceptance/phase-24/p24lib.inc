# Phase-24 check helpers (first-plan fixes and the scripted user guide). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p24lib.inc')).read())
# Builds on the phase-23 library (the UI script driver, ui_script(), ok(), view(), open_panels(), rect(), png()).
#
# Driver steps added with this phase (crates/ui-egui/tests/support/ui_runner.rs):
#   {"plan": [x, y]}                 click the plan at a drawing point (placed with ui.inspect's canvasRect and view)
#   {"label": "..", "index": n}      with several widgets of that label, click the n-th (0 first)
#   {"text": ".."}                   type text into whatever has the keyboard
#
# What the fix segments add, by name, and the checks read:
#   arch.inspect {"walls": true}: every wall row gains "roof": "hip" | "gable" (the wall's stored roof directive).
#   command wall.gable {"wall": "<wall id>", "gable": true | false} -> {"wall": "..", "roof": "hip" | "gable", "roofsRebuilt": n}
#     sets the directive; an automatic roof that exists is rebuilt with it. Its label everywhere is "Gable End":
#     the wall's context menu (secondary click on a selected wall) has an entry with the accessible label "Gable End".
#   roofauto {} (no "walls") uses each wall's stored directive.
#   ui.inspect "workspaceView"."view3d" gains:
#     "autoFit": bool            true until the user moves the camera or a saved camera is used; while true the panel
#                                refits the whole model after every edit
#     "pictureRect": [x, y, w, h] | null   the part of the 3D panel that shows the picture (window points), below its controls
#     "modelRect":  [x, y, w, h] | null    the model's projected bounding box in window points; null with an empty scene
#     "controlRows": n           how many rows the 3D panel's controls take this frame
#   ui.inspect "workspaceView" gains "statusBar": [{"id": "..", "rect": [x, y, w, h]}], one entry per item drawn in
#     the status bar this frame (coordinates read-out, each toggle, the scale list, the workspace switcher, ...).
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-23', 'p23lib.inc')).read())

SQUARE = [(8, 5), (16, 5), (16, 13), (8, 13)]


def start_plan():
    """The steps that open a new home plan with the Wall tool active."""
    return [{"run": "home.new", "params": {}}]


def click_square(close=True):
    pts = SQUARE + ([SQUARE[0]] if close else [])
    return [{"plan": [x, y]} for x, y in pts]


def idle():
    return [{"key": "Escape"}, {"key": "Escape"}]


def walls_of(results, i):
    rep = ok(results, i, 'arch.inspect')
    walls = rep.get('walls') if isinstance(rep, dict) else None
    if not isinstance(walls, list):
        fail(f"arch.inspect (step {i}) lists no walls: {json.dumps(rep)[:300]}")
    return rep, walls


def length(w):
    (x0, y0), (x1, y1) = w['start'], w['end']
    return ((x1 - x0) ** 2 + (y1 - y0) ** 2) ** 0.5


def inside(inner, outer, margin=0.0):
    mx, my = outer[2] * margin, outer[3] * margin
    return (inner[0] >= outer[0] + mx and inner[1] >= outer[1] + my and inner[0] + inner[2] <= outer[0] + outer[2] - mx
            and inner[1] + inner[3] <= outer[1] + outer[3] - my)


def is_rect(r):
    return isinstance(r, list) and len(r) == 4 and all(isinstance(v, (int, float)) for v in r) and r[2] > 0 and r[3] > 0
