#!/usr/bin/env python3
# `wall.length` sets a wall's length by moving its end, its start, or both by the same way; a wall at a corner takes its neighbour
# along, as dragging its end does. `stair.edit` with fit makes a stair rise to the floor above: 2.7 m between the floors, so 16
# risers of 0.16875 m after it was set to rise 2.0 m in 12.
# A stub fails: one that moves the wrong end, leaves the corner open, or keeps the stair's old rise.
# needs: p35-lengths
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35lib.inc')).read())

FREE = [eb_walls([[0, 0], [5, 0]])]
eb_setup(FREE + [EB_WALLS], 'a free wall')
for end, start, stop in (('end', [0, 0], [4, 0]), ('start', [1, 0], [5, 0]), ('both', [0.5, 0], [4.5, 0])):
    w = eb_by_id(eb_run(FREE + [eb_c('wall.length', id='w0', length=4.0, end=end), EB_WALLS], 'length by ' + end), 'walls')['w0']
    if any(abs(a - b) > 1e-6 for a, b in zip(w['start'] + w['end'], start + stop)):
        fail(f"4.0 m by {end}: the wall goes from {w['start']} to {w['end']}, not from {start} to {stop}")
w = eb_by_id(eb_run(EB_HOUSE + [eb_c('wall.length', id='w1', length=5.0, end='end'), EB_WALLS], 'a wall at a corner'), 'walls')
if any(abs(a - b) > 1e-6 for a, b in zip(w['w1']['end'] + w['w2']['start'], [6, 5, 6, 5])):
    fail(f"w1 ends at 6, 5 and w2 starts there: {w['w1']['end']} {w['w2']['start']}")
eb_refused(FREE, eb_c('wall.length', id='w0', length=0.0, end='end'), EB_WALLS, 'walls', ['length'], 'no length')
eb_refused(FREE + [eb_c('door', wall='w0', offset=4.0, width=0.8)], eb_c('wall.length', id='w0', length=3.0, end='end'), EB_WALLS, 'walls',
           ['o0'], 'a door that would stand past the end')

STAIR = EB_HOUSE + [eb_c('level', above='Level 1'), eb_c('stair', start=[1, 2], direction=0, width=1.0), eb_c('stair.edit', id='s0', totalRise=2.0)]
s = eb_setup(STAIR, 'a stair to the next floor')[-1]
if s.get('risers') != 12:
    print('SETUP REFUSED: the stair set to 2.0 m has 12 risers: ' + str(s)[:200])
    sys.exit(3)
s = eb_run(STAIR + [eb_c('stair.edit', id='s0', fit=True)], 'the best fit')[-1]
if s.get('risers') != 16 or abs(s.get('riserHeight', 0) - 0.16875) > 1e-6:
    fail(f"2.7 m from floor to floor: 16 risers of 0.16875, not {s.get('risers')} of {s.get('riserHeight')}")
eb_refused(STAIR, eb_c('stair.edit', id='s0', fit=True, risers=10), eb_c('arch.inspect', stairs=True), 'stairs', ['fit'], 'fit beside a number of risers')
print('PASS 05')
