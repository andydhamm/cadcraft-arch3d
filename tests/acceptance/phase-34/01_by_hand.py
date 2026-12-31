#!/usr/bin/env python3
# A house of 10 x 7 m, gable roof 6/12, walls 2.7 high with the ceiling at 2.4: sixteen trusses 0.6096 m apart where the rafters stood,
# each of the span, heel and peak worked out by hand; the plates of both eave walls at the ceiling, the gable walls as before; no
# rafters, no ridge, no ties, no ceiling joists and no ledgers; what carries the roof past the gables stays.
# A stub fails: trusses beside the rafters, plates left up under the slope, a heel measured from the drawn wall top.
# needs: p34-truss-lay, p34-truss-command
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p34lib.inc')).read())

rafters = fr_last(tr_house(), "with rafters")
f = fr_last(tr_house() + [tr_on()], "with trusses")
t = tr_list(f, "10 x 7 m")
# The studs of a wall 0.2 thick stand 0.013 behind its inner face and are 0.140 deep, 0.047 in from the outer face.
SPAN = 7.0 + 0.2 - 2 * 0.047
# Rafters are 2x8 (0.184), their underside on the drawn roof's, which starts at the wall's outer face at 2.7 and rises 0.5.
UP = 0.184 * math.hypot(1, 0.5)
HEEL = 2.7 + 0.5 * 0.047 + UP - 2.4
PEAK = 2.7 + 0.5 * 3.6 + UP
if len(t) != 16:
    fail(f"sixteen trusses fit between the gable walls, 0.6096 m apart: {len(t)}")
for one in t:
    near(one['span'], SPAN, 0.002, one['id'] + " span")
    near(one['pitch'], 6.0, 0.01, one['id'] + " pitch")
    near(one['heel'], HEEL, 0.002, one['id'] + " heel")
    near(one['peak'], PEAK, 0.002, one['id'] + " peak")
    near(one['foot'], 2.4, 0.001, one['id'] + " foot of the bottom chord")
    if one['kind'] != 'fink' or one['roof'] != 'r0':
        fail(f"a span of {SPAN:.1f} m gets a fink truss: {one['kind']} on {one['roof']}")
at = sorted(one['at'][0] for one in t)
was = sorted({round(float(m['id'].split('@')[1].split(',')[0]), 3) for m in rafters['memberList'] if '/rafter@' in m['id']})
for a, b in zip(at, was):
    near(a, b, 0.003, "a truss stands where its rafters stood")
for a, b in zip(at, at[1:]):
    near(b - a, TR_STEP, 0.002, "the distance between two trusses")
roles = {m['role'] for m in f['memberList'] if m['id'].startswith('r0/') and not m['id'].startswith(('r0/joist', 'r0/rim'))}
gone = [m['id'] for m in f['memberList'] if any(k in m['id'] for k in ('/rafter@', '/ridge@', '/tie@', '/ceiling-joist@', '/ceiling-ledger@'))]
if gone:
    fail(f"trusses stand in place of rafters, ridge, ties and ceiling joists: {gone[:5]}")
if not {'lookout', 'flyRafter', 'subFascia'} <= roles:
    fail(f"what carries the roof past the gables and closes the eaves stays: {sorted(roles)}")
studs = lambda g, w: sorted(round(m['length'], 3) for m in g['memberList'] if m['id'].startswith(w + '/stud'))
if any(abs(x - (2.4 - 3 * 0.038)) > 0.002 for x in studs(f, 'w0') + studs(f, 'w2')):
    fail(f"the eave walls end at the ceiling with three plates: studs of 2.286 m: {sorted(set(studs(f, 'w0')))}")
if studs(f, 'w1') != studs(rafters, 'w1') or studs(f, 'w3') != studs(rafters, 'w3'):
    fail("the gable walls keep their studs up to the slope")
print("PASS 01")
