#!/usr/bin/env python3
# Speed, recorded in the reply: Room R with 1 and with 8 threads. The numbers are the same (07), and 8 threads are
# not slower than 1 by more than half. The modern house is timed by hand for RESULTS, not here.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

rr = p41_go(R_SETUP + [probes_q([2.5, 2, 1], [0, 0, 1], threads=1), probes_q([2.5, 2, 1], [0, 0, 1], threads=8)],
            "Room R, 1 and 8 threads")
one, eight = ill_replies(rr, 'probes')
print(f"  1 thread: {one['seconds']:.3f} s, {one['rays']} rays; 8 threads: {eight['seconds']:.3f} s")
if eight['lux'] != one['lux']:
    fail(f"1 and 8 threads give the same lux: {one} vs {eight}")
if num(eight.get('seconds'), 'seconds') > 1.5 * max(num(one.get('seconds'), 'seconds'), 1e-9):
    fail(f"8 threads are not slower than 1 by more than half: {one['seconds']} vs {eight['seconds']}")
print(f"ok: Room R probes in {one['seconds']:.3f} s (1 thread) and {eight['seconds']:.3f} s (8 threads)")
print("PASS 10")
