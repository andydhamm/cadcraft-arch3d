#!/usr/bin/env python3
# C5: the lit pipeline under the downlevel WebGL2 limits (the device every render here
# asks for, CADCRAFT_RENDER_ADAPTER=fallback). Room R by day, in the evening with a
# lamp, and with auto exposure: the probe texture is used (bounceLight "done", the
# picture differs from the one without bounced light), and the device line says the
# limits are downlevel_webgl2. The refusal, the oversize cap and the threaded and
# unthreaded solves are Rust tests: no command can refuse one texture alone.
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

tmp = tempfile.mkdtemp()
CAM = {'kind': 'full', 'eye': [2.5, 1, 1.5], 'target': [2.5, 3.9, 1.2], 'fov': 60}

def shot(name, **kw):
    p = os.path.join(tmp, name)
    return p, render_cmd(p, CAM, [160, 120], style=kw.pop('style', 'shaded'), **kw)

day_on, day_off = shot('day-on.png'), shot('day-off.png', bounceLight=False)
auto_on, auto_off = shot('auto-on.png', exposure='auto'), shot('auto-off.png', exposure='auto', bounceLight=False)
rr, rs = rendered(R_SETUP + [day_on[1], day_off[1], auto_on[1], auto_off[1]], 'Room R by day and with auto exposure')
if len(rs) != 4:
    fail(f"four render replies, got {len(rs)}: {json.dumps(rr)[:600]}")
for reply, want in [(rs[0], 'done'), (rs[1], 'off'), (rs[2], 'done'), (rs[3], 'off')]:
    if reply.get('bounceLight') != want:
        fail(f"bounceLight is {reply.get('bounceLight')!r}, want {want!r}: {json.dumps(reply)[:300]}")
    if 'limits=downlevel_webgl2' not in reply.get('device', ''):
        fail(f"the device is not on the downlevel WebGL2 limits: {reply.get('device')!r}")
for on, off in [(day_on, day_off), (auto_on, auto_off)]:
    a, b = img(on[0]), img(off[0])
    diffs = sum(1 for x, y in zip(a[2], b[2]) if x != y)
    if diffs < 100:
        fail(f"the probe texture changed {diffs} pixels of {len(a[2])}: the grids are not in the picture")

# Evening: the sun is down and a lamp lights the room; the grids still go up.
EVENING = [cmd('lightfixture', {'room': 'r0', 'rows': 1, 'cols': 1}), cmd('sunangle', {'name': 'late', 'azimuth': 310, 'elevation': -1}),
           cmd('look', {'sun': {'angle': 'late'}, 'sky': True})]
ev_on, ev_off = shot('ev-on.png'), shot('ev-off.png', bounceLight=False)
rr, rs = rendered(R_SETUP + EVENING + [ev_on[1], ev_off[1]], 'Room R in the evening with a lamp')
if len(rs) != 2 or [r.get('bounceLight') for r in rs] != ['done', 'off']:
    fail(f"evening: bounceLight { [r.get('bounceLight') for r in rs] }, want ['done', 'off']")
a, b = img(ev_on[0]), img(ev_off[0])
diffs = sum(1 for x, y in zip(a[2], b[2]) if x != y)
if diffs < 100:
    fail(f"the evening probe texture changed {diffs} pixels: the lamp's bounced light is not in the picture")
print(f"day diffs {sum(1 for x, y in zip(img(day_on[0])[2], img(day_off[0])[2]) if x != y)}, "
      f"auto diffs {sum(1 for x, y in zip(img(auto_on[0])[2], img(auto_off[0])[2]) if x != y)}, evening diffs {diffs}")
print("PASS 23")
