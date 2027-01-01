#!/usr/bin/env python3
# Hostile: a point outside every room (says so, gives the direct light), a room without a ceiling, a room 200 m long,
# no room at all. (A mesh with numbers that are not finite is refused by the solver's own unit test, cargo.)
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p41lib.inc')).read())

# Outside every room: inRoom false, and the lux is the direct method's at the same point.
rr = p41_go(R_SETUP + [probes_q([20, 20, 1], [0, 0, 1]), cmd('illuminance', {"at": [20, 20, 1], "normal": [0, 0, 1],
             "method": "direct", "sky": True, "sun": {"on": True}})], "a point outside every room")
pb = ill_replies(rr, 'probes')[-1]
if pb.get('inRoom') is not False:
    fail(f"a point outside every room says so: {pb}")
direct = [r for r in rr if isinstance(r, dict) and r.get('direct') is True][-1]
if num(pb.get('lux'), 'probes lux') != num(direct.get('lux'), 'direct lux'):
    fail(f"outside a room, probes give the direct light: {pb} vs {direct}")

# A room without a ceiling: walls and roomdetect only. No panic, a finite answer.
rr = p41_go([R_WALLS, cmd('roomdetect', {}), probes_q([2.5, 2, 1], [0, 0, 1])], "a room without a ceiling")
pb = ill_replies(rr, 'probes')[-1]
num(pb.get('lux'), 'lux')
print(f"  no ceiling: inRoom={pb.get('inRoom')}, lux={pb.get('lux')}")

# No room at all: inRoom false, and the lux is the direct method's (the sun on open ground).
rr = p41_go([probes_q([1, 1, 1], [0, 0, 1]), cmd('illuminance', {"at": [1, 1, 1], "normal": [0, 0, 1],
             "method": "direct", "sky": True, "sun": {"on": True}})], "no room at all")
pb = ill_replies(rr, 'probes')[-1]
direct = [r for r in rr if isinstance(r, dict) and r.get('direct') is True][-1]
if pb.get('inRoom') is not False or num(pb.get('lux'), 'probes lux') != num(direct.get('lux'), 'direct lux'):
    fail(f"no room: inRoom false and the direct light: {pb} vs {direct}")

# Huge finite coordinates never panic and stay finite.
rr = p41_go(R_SETUP + [probes_q([1e300, 1e300, 1e300], [0, 0, 1])], "huge coordinates")
num(ill_replies(rr, 'probes')[-1].get('lux'), 'lux')
print("ok: outside a room says so and gives direct; no ceiling, no room, huge points all answer")
print("PASS 09")
