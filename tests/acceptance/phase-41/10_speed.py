#!/usr/bin/env python3
# Speed, recorded in the reply: Room R with 1 and with 8 threads. The numbers are the same (07).
# Machines differ, so no limit is put on seconds: the limit is on the ray count, Room R under
# 150 thousand rays. The modern house is timed by hand for RESULTS, not here.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

rr = p41_go(R_SETUP + [probes_q([2.5, 2, 1], [0, 0, 1], bounces=8, threads=1),
                       probes_q([2.5, 2, 1], [0, 0, 1], bounces=8, threads=8)],
            "Room R, 1 and 8 threads")
one, eight = ill_replies(rr, 'probes')
print(f"  1 thread: {one['seconds']:.3f} s, {one['rays']} rays; 8 threads: {eight['seconds']:.3f} s, {eight['rays']} rays")
if eight['lux'] != one['lux']:
    fail(f"1 and 8 threads give the same lux: {one} vs {eight}")
if num(one.get('rays'), 'rays') >= 150000:
    fail(f"Room R uses under 150 thousand rays: {one['rays']}")
print(f"ok: Room R probes in {one['seconds']:.3f} s (1 thread) and {eight['seconds']:.3f} s (8 threads), {one['rays']} rays")
print("PASS 10")
