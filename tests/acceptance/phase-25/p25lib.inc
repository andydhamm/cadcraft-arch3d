# Phase-25 check helpers (every tool works with the mouse). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p25lib.inc')).read())
# Builds on the phase-24 library (start_plan, idle, ui_script, ok, view, is_rect, inside, png, region_px, ...).
#
# THE CONTRACT every Architecture tool follows from this phase on (the checks drive exactly this):
#   1. Clicking the tool in the tool set never ends in "invalid parameters". Either the command now runs
#      (the control method cmdline.state reports running = its command id and a prompt that says what to do), or the command has
#      nothing to ask, ran at once with its defaults and logged what it made.
#   2. A running tool takes its points as clicks in the plan ({"plan": [x, y]} steps), in the order its prompt asks.
#   3. Every option has a default. After the tool's required clicks, ONE Enter finishes it with the defaults
#      (a tool that places one object per click, such as Outlet, ends its run on Enter). A tool with no required
#      click finishes on Enter straight after the tool click.
#   4. A keyword in a prompt (cmdline.state keywords) is a clickable widget in the command line whose accessible label is
#      the keyword, so {"label": "Base"} answers "[Base/Wall/Tall]".
#   5. Escape cancels and leaves nothing behind.
# New ui.inspect field read by check 06:
#   workspaceView.view3d.controls: [{"label": "..", "rect": [x, y, w, h]}], one entry per widget drawn in the 3D
#   panel above its picture this frame (style buttons, camera buttons, check boxes, More).
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-24', 'p24lib.inc')).read())

WALLS = {"points": [[8, 5], [16, 5], [16, 13], [8, 13]], "closed": True, "thickness": 0.2, "exterior": True}
UP = {"scroll": [128, 400], "lines": 60}
DOWN = {"scroll": [128, 600], "lines": -30}


def house():
    """A new home plan with an 8 m square house (walls w0 south, w1 east, w2 north, w3 west) and its room, tool idle."""
    return [{"run": "home.new", "params": {}}, {"key": "Escape"}, {"key": "Escape"}, {"run": "wall", "params": WALLS},
            {"run": "roomdetect", "params": {}}]


MID = ("Light Fixture", "Outlet", "Switch", "Light Set", "Connection", "Auto Outlets")
LOWER = ("Site Location", "Terrain", "Plant", "Contours", "Cut and Fill", "Auto Exterior Dimensions", "Schedule", "Drive Dimension",
         "New Plan View", "Elevation", "Section", "Camera", "Sheet", "Render Look", "Sun")


def tool(label, lower=False):
    """Bring the tool's group into view (the tool set scrolls) and click the tool. Measured at 1600 x 900: the upper
    groups show at the top, Electrical and Lighting needs a small scroll, the groups from Site and Terrain a long one.
    "Window" is also the name of a menu, so the tool is the second widget of that label; every other tool is the first."""
    scroll = [UP, DOWN] if (lower or label in LOWER) else [UP, {"scroll": [128, 600], "lines": -8}] if label in MID else [UP]
    return scroll + [{"label": label, "index": 1 if label == "Window" else 0}]


STATE = {"control": "cmdline.state", "params": {}}


def session(results, i):
    """The command line's state from a STATE step: prompt, running, keywords, history (the last 20 lines)."""
    s = ok(results, i, 'cmdline.state')
    if not isinstance(s, dict) or not isinstance(s.get('history'), list):
        fail(f"cmdline.state (step {i}) must report running, prompt, keywords and a history list: {json.dumps(s)[:300]}")
    return s


def count(results, i, key):
    rep = ok(results, i, 'arch.inspect')
    v = rep.get(key) if isinstance(rep, dict) else None
    if key == 'terrain' and (v is None or isinstance(v, dict)):
        return 0 if v is None else 1      # one terrain per drawing: an object, or null
    if not isinstance(v, list):
        fail(f"arch.inspect (step {i}) has no list {key!r}: {json.dumps(rep)[:300]}")
    return len(v)


def clicks_job(name, before, job, key, params, want=1):
    """Steps for one job done by clicks: optional setup commands, the clicks, then arch.inspect; returns (steps, check)."""
    steps = house() + before + job + [{"key": "Escape"}, {"key": "Escape"}, {"run": "arch.inspect", "params": params}]

    def check(results, base):
        for j, s in enumerate(steps):
            if 'label' in s or 'plan' in s:
                r = results[base + j]
                if not isinstance(r, dict) or r.get('ok') is not True:
                    fail(f"{name}: the step {json.dumps(s)} failed: {json.dumps(r)[:300]}")
        n = count(results, base + len(steps) - 1, key)
        if n < want:
            fail(f"{name}: done by clicks alone, arch.inspect {json.dumps(params)} must list at least {want} under {key!r}, it lists {n}")
        return n
    return steps, check


def run_jobs(jobs):
    steps, marks = [], []
    for name, before, job, key, params, *rest in jobs:
        st, chk = clicks_job(name, before, job, key, params, *(rest or [1]))
        marks.append((name, len(steps), chk))
        steps += st
    r, out, _ = ui_script(steps, timeout=850)
    return [(name, chk(r, base)) for name, base, chk in marks]
