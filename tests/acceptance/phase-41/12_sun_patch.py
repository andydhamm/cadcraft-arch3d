#!/usr/bin/env python3
# In the patch of sun on the floor, 5 cm over it: probes within 10 % of the path tracer, and
# rgb's luminance equals lux. The patch is found with path, bounces 0: about 49700 lux of direct
# sun at [2.6, 1.2, 0.05]; the question is asked at [2.6, 1.2, 0.1], 5 cm over the floor.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

AT = [2.6, 1.2, 0.1]
rr = p41_go(R_SETUP + [ill(AT, [0, 0, 1], method='path', spp=256, bounces=0, seed=1),
                       path4096(AT, [0, 0, 1], seed=1),
                       probes_q(AT, [0, 0, 1], bounces=8)], "the sun patch")
direct = ill_replies(rr, 'path')[0]
pr, pb = ill_replies(rr, 'path')[1], ill_replies(rr, 'probes')[-1]
if not (40000 <= num(direct.get('lux'), 'direct sun lux') <= 60000):
    fail(f"the sun patch gives about 49700 lux with path, bounces 0: {direct}")
within(pb['lux'], pr['lux'], 0.10, "probes in the sun patch against path")
rgb = pb.get('rgb')
if not isinstance(rgb, list) or len(rgb) != 3:
    fail(f"probes in the sun patch give rgb: {pb}")
if abs(rgb_luminance(rgb) - num(pb.get('lux'), 'probes lux')) > 0.01 * num(pb.get('lux'), 'probes lux'):
    fail(f"rgb's luminance equals lux: rgb {rgb} luminance {rgb_luminance(rgb)} vs lux {pb['lux']}")
print(f"ok: direct sun {direct['lux']:.1f}, path {pr['lux']:.1f}, probes {pb['lux']:.1f}, rgb luminance {rgb_luminance(rgb):.1f}")
print("PASS 12")
