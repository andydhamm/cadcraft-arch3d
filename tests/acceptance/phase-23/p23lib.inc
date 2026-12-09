# Phase-23 check helpers (Home Design workspace). A fixture, not a check (the gate runs only *.sh and *.py):
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p23lib.inc')).read())
# Stands alone (no earlier check library).
#
# The checks drive the real interface (CadApp in an egui_kittest harness) through ONE generic driver test that the
# segment p23-ui-script adds: crates/ui-egui/tests/ui_script.rs, test `script_runs`. The check writes the script; the
# driver only replays it and records what the app answered, so every assertion is made here.
#   env CADCRAFT_UI_SCRIPT = path of the script (JSON), CADCRAFT_UI_OUT = an existing directory
#   script: {"size": [1600, 900],            window size in points; pixels per point is 1.0
#            "render": false,                true: draw with wgpu (software adapter when there is no GPU) so "shot" works
#            "host": "native" | "web",       web: the app is constructed the way apps/cadcraft-web constructs it
#            "profile": null | {..},         the saved workspace file's JSON ({"version":1,"workspace":{..}}); null = first run
#            "measurement": "metric" | "imperial",   the existing measurement setting for new drawings (default metric)
#            "launch": "none" | "sample",    none: no file on the command line; sample: as --sample
#            "steps": [..]}
#   steps, each run in order and followed by three frames:
#     {"run": "<command id>", "params": {..}}   CadApp::run             -> {"ok": true, "reply": ..} | {"ok": false, "error": ".."}
#     {"control": "<method>", "params": {..}}   a control-interface method (ui.set, ui.inspect, ..), as --control serves it
#     {"inspect": true}                         the ui.inspect reply    -> {"ok": true, "reply": {..}}
#     {"click": [x, y]}                         primary click at a window point ("button": "secondary" for the other)
#     {"key": "Escape"}                         press and release a key (egui key name)
#     {"label": "New Home Plan"}                click the one widget with this accessible label (error when none or several)
#       "index": n                              (phase 24) with several widgets of that label, click the n-th (0 first)
#     {"plan": [x, y]}                          (phase 24) click the plan at a drawing point, placed with ui.inspect's canvasRect and view
#     {"text": "2.4"}                           (phase 24) type text into whatever has the keyboard
#     {"scroll": [x, y], "lines": -30}          (phase 24) turn the wheel over a window point; negative lines move down a list
#     {"shot": "name.png"}                      the window as an 8-bit RGBA PNG in CADCRAFT_UI_OUT (needs render)
#     {"restart": true}                         write the workspace file as the native app does on exit, drop the app,
#                                               start again from that file (same host, launch "none")
#   output: CADCRAFT_UI_OUT/result.json = {"steps": [one result per step], "profile": the workspace file as last written}
#
# New in ui.inspect (phase 23), key "workspaceView":
#   {"name": "Home Design" | "Drafting", "toolsetTab": "Architecture" | "Drafting" | "Modeling", "startPage": bool,
#    "panels": [{"id": "toolSets" | "canvas" | "view3d" | "library" | "properties" | ..., "open": bool,
#                "floating": bool, "group": n (panels tabbed together share it), "rect": [x, y, w, h] | null}],
#               rect = the area the dock gives the panel this frame (null when closed or behind another tab). With no
#               drawing open in Home Design the start page is drawn inside the plan panel's area and the 3D panel shows
#               an empty scene, so the plan and the 3D view keep their places and rects.
#    "view3d": {"revision": n | null, "docRevision": n | null},      the scene the 3D panel shows / the drawing's arch revision
#    "levels": ["..."], "planViews": ["..."],
#    "selection": {"plan": ["<arch id>", ..], "view3d": ["<arch id>", ..]}}
# New commands: workspace {"name"?} -> {"workspace": "..", "workspaces": ["Home Design", "Drafting"]};
#   workspace.catalog {} -> {"toolSet": {"tab": "Architecture", "groups": [{"name": "..", "tools": [{"command": "..", "label": ".."}]}]},
#                            "menu": {"name": "Architecture", "items": [{"command": "..", "label": ".."} | {"name": "..", "items": [..]}]},
#                            "architectureCommands": ["<id of every command registered under the Architecture menu>"]};
#   home.new {} -> {"units": "metric" | "imperial", "level": "..", "planView": "..", "tool": "wall"}; home.sample {} -> {"walls": n}.
import json, os, struct, subprocess, sys, tempfile, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
SIZE = [1600, 900]


def fail(msg):
    print("FAIL: " + msg)
    sys.exit(1)


def keep_artifact(path, name=None):
    d = os.environ.get('CHECK_ARTIFACTS_DIR')
    if d and os.path.isfile(path):
        import shutil
        shutil.copy(path, os.path.join(d, name or os.path.basename(path)))


def fixture(name):
    p = os.path.join(HERE, 'fixtures', name)
    if not os.path.isfile(p):
        fail(f"the committed fixture tests/acceptance/phase-23/fixtures/{name} is missing (the operator commits it; an engineer never writes it)")
    return p


def ui_script(steps, timeout=800, **top):
    """Run one script through the driver; returns (results, out_dir, final profile)."""
    out = tempfile.mkdtemp()
    script = {"size": SIZE, "render": False, "host": "native", "profile": None, "measurement": "metric", "launch": "none", "steps": steps}
    script.update(top)
    sp = os.path.join(out, 'script.json')
    json.dump(script, open(sp, 'w'))
    try:
        p = subprocess.run(['cargo', 'test', '-q', '-p', 'cadcraft-ui-egui', '--test', 'ui_script', '--', 'script_runs', '--exact',
                            '--nocapture', '--test-threads=1'], capture_output=True, text=True, timeout=timeout,
                           env={**os.environ, 'CADCRAFT_UI_SCRIPT': sp, 'CADCRAFT_UI_OUT': out})
    except subprocess.TimeoutExpired:
        fail(f"the UI script driver did not finish in {timeout} s")
    if p.returncode != 0 or '1 passed' not in p.stdout:
        fail("the UI script driver (cargo test -p cadcraft-ui-egui --test ui_script script_runs) did not run and pass:\n" + (p.stdout + p.stderr)[-1500:])
    try:
        res = json.load(open(os.path.join(out, 'result.json')))
        results = res['steps']
    except (OSError, ValueError, KeyError) as e:
        fail(f"the driver must write result.json with a steps list: {e}")
    if not isinstance(results, list) or len(results) != len(steps):
        fail(f"result.json has {len(results) if isinstance(results, list) else 'no'} step results for {len(steps)} steps")
    return results, out, res.get('profile')


def ok(results, i, what):
    r = results[i]
    if not isinstance(r, dict) or r.get('ok') is not True:
        fail(f"{what} (step {i}) failed: {json.dumps(r)[:600]}")
    return r.get('reply')


def refused(results, i, what):
    r = results[i]
    if not isinstance(r, dict) or r.get('ok') is not False or not str(r.get('error', '')).strip():
        fail(f"{what} (step {i}) must be refused with a message, got {json.dumps(r)[:300]}")
    return str(r['error'])


def view(results, i, what='ui.inspect'):
    rep = ok(results, i, what)
    v = rep.get('workspaceView') if isinstance(rep, dict) else None
    if not isinstance(v, dict) or not isinstance(v.get('panels'), list):
        fail(f"{what} (step {i}) has no workspaceView with a panels list: {json.dumps(rep)[:300]}")
    return v


def open_panels(v):
    out = {}
    for p in v['panels']:
        if p.get('open') is True:
            r = p.get('rect')
            if not (isinstance(r, list) and len(r) == 4 and all(isinstance(x, (int, float)) for x in r) and r[2] > 0 and r[3] > 0):
                # a panel behind another tab of its group may have no rect; it still needs a group
                p = {**p, 'rect': None}
            out[p.get('id')] = p
    return out


def rect(p, what):
    r = p.get('rect') if p else None
    if r is None:
        fail(f"{what} is not drawn (no rect)")
    return r


def png(path):
    b = open(path, 'rb').read()
    if b[:8] != b'\x89PNG\r\n\x1a\n':
        fail(f"{path} is not a PNG")
    pos, data, w = 8, b'', None
    while pos < len(b):
        n, kind = struct.unpack('>I4s', b[pos:pos + 8])
        body = b[pos + 8:pos + 8 + n]
        if kind == b'IHDR':
            w, h, depth, ctype = struct.unpack('>IIBB', body[:10])
            if depth != 8 or ctype not in (2, 6):
                fail(f"{path}: want 8-bit RGB or RGBA")
            nch = 3 if ctype == 2 else 4
        elif kind == b'IDAT':
            data += body
        pos += 12 + n
    raw, stride, rows, prev = zlib.decompress(data), w * nch, [], bytearray(w * nch)
    for y in range(h):
        f = raw[y * (stride + 1)]
        cur = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = cur[i - nch] if i >= nch else 0
            up = prev[i]
            c = prev[i - nch] if i >= nch else 0
            if f == 1:
                cur[i] = (cur[i] + a) & 255
            elif f == 2:
                cur[i] = (cur[i] + up) & 255
            elif f == 3:
                cur[i] = (cur[i] + ((a + up) >> 1)) & 255
            elif f == 4:
                pa, pb, pc = abs(up - c), abs(a - c), abs(a + up - 2 * c)
                cur[i] = (cur[i] + (a if pa <= pb and pa <= pc else up if pb <= pc else c)) & 255
        rows.append(cur)
        prev = cur
    return w, h, nch, rows


def region_px(image, r, step=2):
    w, h, nch, rows = image
    x0, y0, x1, y1 = int(r[0]) + 2, int(r[1]) + 2, int(r[0] + r[2]) - 2, int(r[1] + r[3]) - 2
    if not (0 <= x0 < x1 <= w and 0 <= y0 < y1 <= h):
        fail(f"rect {r} is not inside the {w}x{h} image")
    return [(x, y, tuple(rows[y][x * nch:x * nch + 3])) for y in range(y0, y1, step) for x in range(x0, x1, step)]


def differs(a, b, tol=24):
    return max(abs(p - q) for p, q in zip(a, b)) > tol


def foreground(image, r):
    """Fraction of the region that is not its most common colour."""
    px = [c for _, _, c in region_px(image, r)]
    bg = max(set(px), key=px.count)
    return sum(1 for c in px if differs(c, bg)) / len(px)
