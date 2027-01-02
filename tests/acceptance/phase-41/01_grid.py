#!/usr/bin/env python3
# The probe grid: Room R (4.8 x 3.8 x 2.4 inside) is divided into cells no larger than 0.8 m, one probe in the
# middle of each: 6 x 5 x 3 = 90 probes. No room has more than 512: a 200 m room's cells grow until it fits.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

rr = p41_go(R_SETUP + [probes_q([2.5, 2, 1], [0, 0, 1])], "Room R probes")
r = ill_replies(rr, 'probes')[-1]
if num(r.get('probes'), 'probes') != 90:
    fail(f"Room R has 6 x 5 x 3 = 90 probes: {r}")
if num(r.get('rooms'), 'rooms') != 1:
    fail(f"Room R is one room: {r}")

long = [cmd('wall', {"points": [[0, 0], [200, 0], [200, 4], [0, 4]], "closed": True, "thickness": 0.2, "height": 2.4}),
        cmd('roofauto', {"style": "flat"}), cmd('roomdetect', {}),
        cmd('window', {"wall": "w0", "offset": 100, "width": 1.5, "height": 1.2, "sill": 0.9}),
        probes_q([100, 2, 1], [0, 0, 1])]
rr = p41_go(long, "a room 200 m long")
r = ill_replies(rr, 'probes')[-1]
n = num(r.get('probes'), 'probes')
if not (1 <= n <= 512):
    fail(f"a 200 m room has at most 512 probes, and at least one: {r}")
if not math.isfinite(num(r.get('lux'), 'lux')):
    fail(f"a 200 m room still gives a finite lux: {r}")
print(f"ok: Room R 90 probes, 200 m room {n} probes, lux {r['lux']:.1f}")
print("PASS 01")
