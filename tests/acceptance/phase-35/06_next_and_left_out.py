#!/usr/bin/env python3
# `arch.next` selects the next object at a place, the smallest first and round again: on the middle of a door that is the door, the
# wall, then the room beside it. It takes no undo step. What COPY and MIRROR leave out they name, with the reason: a railing of a
# stair, an automatic roof whose walls do not go with it. Walls, doors, rooms and cabinets are copied and mirrored.
# A stub fails: a cycle that stops at the wall, or a copy that does nothing and says nothing.
# needs: p35-next, p35-left-out
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35lib.inc')).read())

SETUP = EB_HOUSE + [eb_c('door', wall='w0', offset=2.0, width=0.8), eb_c('cabinet', kind='base', wall='w2', offset=3.0, width=0.6),
                    eb_c('stair', start=[10, 0], direction=0, width=1.0, totalRise=2.7), eb_c('roofauto', style='gable', pitch=6)]
rr = eb_setup(SETUP + [eb_c('arch.inspect', openings=True, walls=True, rooms=True, cabinets=True, railings=True, roofs=True)], 'the house')
HANDLE = {(k, o['id']): o['handle'] for k in ('openings', 'walls', 'rooms', 'cabinets', 'railings', 'roofs') for o in eb_list(rr, k)}

NEXT = eb_c('arch.next', at=[2.0, 0.0], reach=0.2)
rr = eb_run(EB_HOUSE + [SETUP[2]] + [NEXT] * 4 + [EB_UNDO, EB_OPENINGS], 'the next object here')
seen = [(r['kind'], r['id']) for r in rr if isinstance(r, dict) and 'of' in r and 'kind' in r]
if seen != [('opening', 'o0'), ('wall', 'w0'), ('room', 'r0'), ('opening', 'o0')]:
    fail('door, wall, room and the door again: ' + str(seen))
if eb_list(rr):
    fail('choosing the next object is no undo step: the undo takes the door back')

MOVES = (('copy', dict(delta=[20, 0])), ('mirror', dict(p1=[20, 0], p2=[20, 4])))
for name, how in MOVES:
    for key, i in (('walls', 'w0'), ('rooms', 'r0'), ('cabinets', 'cb0')):
        rep = eb_run(SETUP + [eb_c(name, handles=[HANDLE[(key, i)]], **how)], f'{name} {i}')[-1]
        if len(rep.get('handles') or []) != 1:
            fail(f'{name} {i}: one new object: {rep}')
    for key, i, word in (('railings', 'ra0', 's0'), ('roofs', 'r0', 'walls')):
        rep = eb_run(SETUP + [eb_c(name, handles=[HANDLE[(key, i)]], **how)], f'{name} {i}')[-1]
        out = rep.get('leftOut')
        if rep.get('handles') or not isinstance(out, list) or [o.get('id') for o in out] != [i] or word not in str(out[0].get('why')):
            fail(f'{name} {i} makes nothing and says why, naming {word!r}: {rep}')
print('PASS 06')
