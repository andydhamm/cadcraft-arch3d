#!/usr/bin/env python3
# The reply has the seconds spent and the counts of rays, probes and rooms.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

rr = p41_go(R_SETUP + [probes_q([2.5, 2, 1], [0, 0, 1])], "Room R probes reply")
r = ill_replies(rr, 'probes')[-1]
for key in ('seconds', 'rays', 'probes', 'rooms', 'threads', 'inRoom', 'lux', 'rgb'):
    if key not in r:
        fail(f"the probes reply has {key}: {r}")
if not (num(r.get('seconds'), 'seconds') >= 0.0 and num(r.get('rays'), 'rays') > 0
        and num(r.get('probes'), 'probes') == 90 and num(r.get('rooms'), 'rooms') == 1):
    fail(f"seconds >= 0, rays > 0, 90 probes, 1 room: {r}")
if r.get('inRoom') is not True or num(r.get('lux'), 'lux') <= 0:
    fail(f"in the room and lit: {r}")
print(f"ok: seconds {r['seconds']:.3f}, rays {r['rays']}, probes {r['probes']}, rooms {r['rooms']}, lux {r['lux']:.1f}")
print("PASS 08")
