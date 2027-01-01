#!/usr/bin/env python3
# C6 hostile: night with all lamps on; a house without rooms; a room no wall closes. None of
# them may panic or draw a half picture. With no room there is no grid, so the switch changes
# nothing to the pixel. The switch turned on and off while the grids are still on their way is
# a Rust test (settle_tests::the_switch_toggled_while_the_grids_are_on_their_way): a CLI render
# solves its grids at once, so it cannot catch the switch mid-solve.
import json, os, subprocess, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

tmp = tempfile.mkdtemp()

def run_files(files, cmds, what, timeout=1200):
    env = dict(os.environ)
    env.setdefault('CADCRAFT_RENDER_ADAPTER', 'fallback')
    env['CADCRAFT_LIBRARY_USER_DIR'] = tempfile.mkdtemp()
    for k in ("DISPLAY", "WAYLAND_DISPLAY"):
        env.pop(k, None)
    args = cli_args('run', release=True) + ['--metric']
    for f in files:
        args += ['--cmd-file', f]
    for c in cmds:
        args += ['--cmd', c]
    p = subprocess.run(args, capture_output=True, text=True, timeout=timeout, env=env)
    if 'panicked' in p.stderr or 'panicked' in p.stdout:
        fail(f"{what}: panic: {(p.stderr + p.stdout)[-800:]}")
    if p.returncode != 0:
        fail(f"{what}: cadcraft-cli run exited {p.returncode}: {p.stderr[-900:]}")
    return parse_rows(p.stdout)

def shot(name, camera, size, **kw):
    p = os.path.join(tmp, name)
    return p, render_cmd(p, camera, size, style=kw.pop('style', 'shaded'), **kw)

# Night, every lamp on: the sun is down, the lamps are the light.
CAM = {'kind': 'full', 'eye': [5.75, 0.55, 1.5], 'target': [2.75, 4.4, 1.16], 'fov': 62}
night = ["sunangle " + json.dumps({"name": "Night", "azimuth": 270, "elevation": -2})]
on = shot('night-on.png', CAM, [320, 200], final='raster', bounceLight=True, sun={"angle": "Night"},
          exposure={"ev100": 8.0}, toneMap="none")
off = shot('night-off.png', CAM, [320, 200], final='raster', bounceLight=False, sun={"angle": "Night"},
           exposure={"ev100": 8.0}, toneMap="none")
rows = run_files([os.path.join(ROOT, 'docs/arch3d/samples/kitchen/kitchen.json')], night + [on[1], off[1]], 'night')
renders = [r for r in rows if isinstance(r, dict) and 'bounceLight' in r]
if [r.get('bounceLight') for r in renders] != ['done', 'off']:
    fail(f"night: bounceLight {[r.get('bounceLight') for r in renders]}, want ['done', 'off']")
a, b = img(on[0]), img(off[0])
if sum(1 for x, y in zip(a[2], b[2]) if x != y) < 100:
    fail("night: the lamps' bounced light changed almost nothing")
if max(max(p) for p in a[2]) - min(min(p) for p in a[2]) < 20:
    fail("night: the picture with the switch on is uniform")
print("ok: night with all lamps on draws with and without bounced light")

# No rooms at all: four walls and a flat roof, and roomdetect never runs.
ROOMLESS = [cmd('wall', {"points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": True, "thickness": 0.2, "height": 2.7}),
            cmd('roofauto', {"style": "flat"})]
OV = {'kind': 'full', 'eye': [3, -6, 2], 'target': [3, 2, 1], 'fov': 55}
on = shot('roomless-on.png', OV, [160, 120], final='raster', bounceLight=True, exposure={"ev100": 12.0}, toneMap="none")
off = shot('roomless-off.png', OV, [160, 120], final='raster', bounceLight=False, exposure={"ev100": 12.0}, toneMap="none")
rr, _rs = rendered(ROOMLESS + [on[1], off[1]], 'a house without rooms')
if digest(on[0]) != digest(off[0]):
    fail("a house without rooms: the switch changed the picture")
print("ok: a house without rooms is drawn the same with the switch on and off")

# A room no wall closes: three walls only, roomdetect finds nothing to keep.
OPEN = [cmd('wall', {"points": [[0, 0], [6, 0], [6, 4]], "thickness": 0.2, "height": 2.7}),
        cmd('roomdetect', {})]
on = shot('open-on.png', OV, [160, 120], final='raster', bounceLight=True, exposure={"ev100": 12.0}, toneMap="none")
off = shot('open-off.png', OV, [160, 120], final='raster', bounceLight=False, exposure={"ev100": 12.0}, toneMap="none")
rr, _rs = rendered(OPEN + [on[1], off[1]], 'a room no wall closes')
if digest(on[0]) != digest(off[0]):
    fail("an unclosed room: the switch changed the picture")
print("ok: a room no wall closes is drawn the same with the switch on and off")
print("PASS 27")
