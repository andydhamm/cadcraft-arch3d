#!/usr/bin/env python3
# A red wall: all inner wall faces of R painted #ffffff, then w3's face #d01010 (paint.material, target wall/w3/left,
# scope component). At [0.6, 3.8, 1.2] facing [0, -1, 0] the path tracer gives red over blue 1997/607 = 3.3 with white
# and 1360/311 = 4.4 with red (tried). Probes: the quotient grows by at least 15 %.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

WHITE = [cmd('paint.material', {"target": f"wall/w{i}/left", "scope": "component", "material": "#ffffff"}) for i in range(4)]
RED = cmd('paint.material', {"target": "wall/w3/left", "scope": "component", "material": "#d01010"})

def quotient(rows, method):
    r = ill_replies(rows, method)[-1]
    rgb = r.get('rgb')
    if not isinstance(rgb, list) or len(rgb) != 3 or num(rgb[2], 'blue') <= 0:
        fail(f"{method} reply gives rgb with blue > 0: {r}")
    return rgb[0] / rgb[2], r

def whole_light(r, what):
    rgb = r.get('rgb')
    if not isinstance(rgb, list) or len(rgb) != 3:
        fail(f"{what}: rgb is the whole light: {r}")
    if abs(rgb_luminance(rgb) - num(r.get('lux'), what + ' lux')) > 0.01 * num(r.get('lux'), what + ' lux'):
        fail(f"{what}: rgb's luminance equals lux: {rgb_luminance(rgb)} vs {r['lux']}")

rr = p41_go(R_SETUP + WHITE + [path([0.6, 3.8, 1.2], [0, -1, 0], seed=1), probes_q([0.6, 3.8, 1.2], [0, -1, 0], bounces=8)], "white walls")
qw, rw = quotient(rr, 'path')
qbw, pbw = quotient(rr, 'probes')
whole_light(pbw, "probes white")
if not (2.8 <= qw <= 3.8):
    fail(f"white walls: path red over blue is 3.3 (tried): {rw}")
if abs(qbw - qw) > 0.25 * qw:
    fail(f"white walls: probes red over blue {qbw:.3f} is within 25 % of path's {qw:.3f}")
rr = p41_go(R_SETUP + WHITE + [RED, path([0.6, 3.8, 1.2], [0, -1, 0], seed=1), probes_q([0.6, 3.8, 1.2], [0, -1, 0], bounces=8)], "w3 red")
qr, rr_ = quotient(rr, 'path')
qbr, pbr = quotient(rr, 'probes')
whole_light(pbr, "probes red")
if not (3.9 <= qr <= 5.0):
    fail(f"w3 red: path red over blue is 4.4 (tried): {rr_}")
if qbr < 1.15 * qbw:
    fail(f"probes: red over blue grows by at least 15 % with w3 red: {qbw:.3f} -> {qbr:.3f}")
print(f"ok: path quotient {qw:.3f} -> {qr:.3f}; probes {qbw:.3f} -> {qbr:.3f}")
print("PASS 06")
