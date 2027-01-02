#!/usr/bin/env python3
# C6: the time of a frame and of the grids, measured inside the commands (render "seconds",
# illuminance method "probes"). Each house: one warm session of a warm-up frame and then 100
# frames with the switch on and with it off; the report is the median frame and the slowest
# batch of ten, and the quotient on/off. The quotient belongs to the software renderer on this
# machine (the device line says which adapter); it is reported, not failed, above 1.2 - the
# owner measures on the reference card. The grids are reported with rooms, probes and rays and
# the check fails only above 60 s on this software machine.
import json, os, statistics, subprocess, sys, tempfile, time
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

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

# --- The grids, once per house -------------------------------------------------------------
DAY = {"name": "Day", "lights": {f"lf{i}": {"on": False} for i in range(8)}}
grids = [
    (['docs/arch3d/samples/kitchen/kitchen.json'],
     ["lightset " + json.dumps(DAY),
      "illuminance " + json.dumps({"at": [3.2, 2.7, 1.0], "normal": [0, 0, 1], "method": "probes",
                                   "sun": {"angle": "Picture"}, "lightSet": "Day"})],
     "kitchen"),
    (['docs/arch3d/samples/craftsman/house.json', 'docs/arch3d/samples/craftsman/day.json'],
     ["illuminance " + json.dumps({"at": [5.75, 4.25, 1.0], "normal": [0, 0, 1], "method": "probes",
                                   "sun": {"angle": "Picture"}})],
     "craftsman"),
]
threads = None
for files, cmds, name in grids:
    rows = run_files([os.path.join(ROOT, f) for f in files], cmds, f"grids, {name}")
    got = [r for r in rows if isinstance(r, dict) and r.get('method') == 'probes']
    if len(got) != 1 or got[0].get('inRoom') is not True:
        fail(f"{name}: one probes reply inside a room: {json.dumps(rows)[-400:]}")
    g = got[0]
    threads = g.get('threads')
    print(f"grids {name}: {g['seconds']:.2f} s, {g['rooms']} room(s), {g['probes']} probes, {g['rays']} rays, {g['threads']} threads")
    if g['seconds'] > 60:
        fail(f"{name}: the grids take {g['seconds']:.1f} s, over 60 s on the software machine")

# --- Frames, warm start: 1 warm-up + 100 frames, ten batches of ten -------------------------
HOUSES = [
    ('kitchen', ['docs/arch3d/samples/kitchen/kitchen.json'], ["lightset " + json.dumps(DAY)],
     {"kind": "full", "eye": [5.75, 0.55, 1.5], "target": [2.75, 4.4, 1.16], "fov": 62}),
    ('craftsman', ['docs/arch3d/samples/craftsman/house.json', 'docs/arch3d/samples/craftsman/day.json'], [],
     {"kind": "full", "eye": [5.75, 2.0, 1.6], "target": [5.75, 7.0, 1.2], "fov": 55}),
]
load1, load5, _load15 = os.getloadavg()
print(f"machine: {os.cpu_count()} CPUs, load average {load1:.2f} (1 min) / {load5:.2f} (5 min); "
      f"grid solve used {threads} threads; adapter is the render reply's device line below")
for name, files, extra, cam in HOUSES:
    times = {}
    for bounce in (True, False):
        out = os.path.join(tempfile.mkdtemp(), "frame.png")
        cmds = list(extra) + [
            "render " + json.dumps({"path": out, "size": [160, 120], "camera": cam, "final": "raster",
                                    "style": "shaded", "bounceLight": bounce, "exposure": {"ev100": 13.0},
                                    "toneMap": "none"})
            for _ in range(101)]
        rows = run_files([os.path.join(ROOT, f) for f in files], cmds, f"frames, {name}, bounce {bounce}")
        renders = [r for r in rows if isinstance(r, dict) and 'bounceLight' in r]
        if len(renders) != 101:
            fail(f"{name} bounce {bounce}: 101 render replies, got {len(renders)}")
        want = 'done' if bounce else 'off'
        if any(r.get('bounceLight') != want or not isinstance(r.get('seconds'), (int, float)) for r in renders):
            fail(f"{name} bounce {bounce}: a reply lacks bounceLight {want!r} or seconds: {json.dumps(renders[0])[:300]}")
        timed = [r['seconds'] for r in renders[1:]]  # the warm-up frame (grids included) is not timed
        batches = [statistics.mean(timed[i:i + 10]) for i in range(0, 100, 10)]
        times[bounce] = statistics.median(timed)
        print(f"frames {name} bounce {'on ' if bounce else 'off'}: warm-up {renders[0]['seconds']:.2f} s, "
              f"median {times[bounce] * 1000:.0f} ms, slowest batch of ten {max(batches) * 1000:.0f} ms/frame, "
              f"{renders[0].get('device')}")
    print(f"frames {name}: quotient on/off = {times[True] / times[False]:.3f} (software renderer; reported, not failed)")
print("ok: grids under 60 s; frame medians and quotients reported on the software renderer")
print("PASS 26")
