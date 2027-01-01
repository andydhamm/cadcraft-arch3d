#!/usr/bin/env python3
# The same question asked twice, and with 1 or 8 threads, gives the same bits.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

cmds = R_SETUP + [probes_q([2.5, 2, 1], [0, 0, 1]), probes_q([2.5, 2, 1], [0, 0, 1]),
                  probes_q([2.5, 2, 1], [0, 0, 1], threads=1), probes_q([2.5, 2, 1], [0, 0, 1], threads=8)]
rr = p41_go(cmds, "probes twice, 1 and 8 threads")
rs = ill_replies(rr, 'probes')
if len(rs) != 4:
    fail(f"four probes replies: {rs}")
first = rs[0]
for r in rs[1:]:
    if r.get('lux') != first.get('lux') or r.get('rgb') != first.get('rgb'):
        fail(f"the same question gives the same bits: {first} vs {r}")
if num(rs[2].get('threads'), 'threads') != 1 or num(rs[3].get('threads'), 'threads') != 8:
    fail(f"the reply echoes the threads asked for: {rs[2]}, {rs[3]}")
print(f"ok: lux {first['lux']:.6f} identical for two asks, 1 and 8 threads")
print("PASS 07")
