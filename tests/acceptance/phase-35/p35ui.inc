# Phase-35 check helpers for the window. A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35ui.inc')).read())
# It loads phase 29's library (ui_script, ok, all_ok, P, SECTIONS, GUIDE_TEST). Names defined here start with eb_ / EB_.
#
# New in ui.inspect (phase 35): "editBar", a list with one row for each pane that shows the bar (empty: no bar):
#   {"pane": "canvas" | "view3d", "kind": "door", "ids": ["o0"], "rect": [x, y, w, h], "focused": "<button id>" | null,
#    "ask": {"button": "<button id>", "text": "1.0"} | null,
#    "buttons": [{"id": "door.swing", "name": "Swing", "tip": "...", "command": "opening.edit", "shortcut": null,
#                 "enabled": true, "why": null, "checked": null, "opens": null | "choices" | "number",
#                 "choices": ["In", "Out"], "rect": [x, y, w, h] | null}]}      rect null: the button is behind "More buttons"
# A press writes "<command> <its parameters>" (a tool: "<command>") to the command history (cmdline.state, "history").
import os
__p35u_file, __file__ = __file__, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-29', 'p29lib.inc')
exec(open(__file__).read())
__file__ = __p35u_file

INSPECT = {'inspect': True}
STATE = {'control': 'cmdline.state', 'params': {}}
ESC = {'key': 'Escape'}


def R(name, /, **params):
    return {'run': name, 'params': params}


def eb_house():
    """8 x 6 m from 4, 2 (clear of the origin, whose axes take clicks): door o0 and window o1 in w0, the room r0; outside it the cabinet
    cb0 and the stair s0."""
    return [R('home.new'), ESC, ESC,
            R('wall', points=[[4, 2], [12, 2], [12, 8], [4, 8]], closed=True, thickness=0.2, exterior=True, height=2.7),
            R('door', wall='w0', offset=2.0, width=0.9), R('window', wall='w0', offset=5.0, width=1.2),
            R('roomdetect'), R('cabinet', kind='base', at=[15, 7], width=0.9),
            R('stair', start=[14, 3], direction=0, width=1.0, totalRise=2.7),
            R('view.set', center=[10, 5], height=20)]


def eb_bar(r, i, pane='canvas', what='the bar'):
    rep = ok(r, i, what)
    rows = rep.get('editBar') if isinstance(rep, dict) else None
    if not isinstance(rows, list):
        fail(what + ': ui.inspect has no editBar list')
    for b in rows:
        if b.get('pane') == pane:
            return b
    return None


def eb_inside(a, b, tol=1.0):
    return a[0] >= b[0] - tol and a[1] >= b[1] - tol and a[0] + a[2] <= b[0] + b[2] + tol and a[1] + a[3] <= b[1] + b[3] + tol


def eb_meet(a, b, tol=1.0):
    return min(a[0] + a[2], b[0] + b[2]) - max(a[0], b[0]) > tol and min(a[1] + a[3], b[1] + b[3]) - max(a[1], b[1]) > tol


def eb_mid(rect):
    return [rect[0] + rect[2] / 2, rect[1] + rect[3] / 2]


# Where a click in the plan takes each, and what `see` calls it in 3D (None: not picked in that pane).
EB_AT = {'wall': ([7.4, 2], 'w0'), 'door': ([6, 2], 'o0'), 'window': ([9, 2], 'o1'), 'cabinet': ([15, 7], 'cb0'), 'stair': ([15, 3.1], 's0'),
         'room': (None, 'r0'), 'roof': (None, 'roof/r0')}
# The handle's fifth and fourth last digits say the kind: a0008000 is o0, a0010000 r0 (the room), a0018000 r0 (the roof).
EB_RANGE = {'wall': '00', 'door': '08', 'window': '08', 'cabinet': '50', 'stair': '20', 'room': '10', 'roof': '18'}
CLEAR = R('select', clear=True)


def eb_new_lines(before, after):
    """The lines the command history got between two cmdline.state replies."""
    a, b = before.get('history') or [], after.get('history') or []
    for k in range(min(len(a), len(b)), -1, -1):
        if k == 0 or a[-k:] == b[:k]:
            return b[k:]
