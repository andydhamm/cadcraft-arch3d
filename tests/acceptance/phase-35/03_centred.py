#!/usr/bin/env python3
# A door centred in a wall 4.0 m long stands at 2.0 m. Centred in the room it stands in the middle of the wall's stretch inside
# that room: in the 6 x 4 m house with a 0.1 m partition at x = 4 the west room reaches from 0.1 to 3.95 along the south wall, so
# 2.025, and the east room from 4.05 to 5.9, so 4.975. One undo step.
# A stub fails: one that takes the middle of the wall for the room, or the room's middle lines for its faces.
# needs: p35-center
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35lib.inc')).read())

SETUP = [EB_HOUSE[0], eb_c('wall', points=[[4, 0], [4, 4]], thickness=0.1), EB_ROOMS,
         eb_c('door', wall='w1', offset=1.2, width=0.8), eb_c('door', wall='w0', offset=1.2, width=0.8), eb_c('door', wall='w0', offset=5.2, width=0.8)]
before = eb_by_id(eb_setup(SETUP + [EB_OPENINGS], 'a partition and three doors'))


def at(rr, i, want, what, nth=-1):
    got = eb_by_id(rr, nth=nth)[i]['offset']
    if abs(got - want) > 1e-6:
        fail(f'{what}: {i} stands at {got}, not at {want}')


rr = eb_run(SETUP + [eb_c('opening.center', id='o0', on='wall'), EB_OPENINGS, EB_UNDO, EB_OPENINGS], 'centred in the wall')
at(rr, 'o0', 2.0, 'the middle of a wall 4.0 m long', nth=-2)
if eb_by_id(rr) != before:
    fail('one undo must put the door back')
rr = eb_run(SETUP + [eb_c('opening.center', ids=['o1', 'o2'], on='room'), EB_OPENINGS], 'centred in the room')
at(rr, 'o1', 2.025, 'the middle of the west room')
at(rr, 'o2', 4.975, 'the middle of the east room')
eb_refused(SETUP, eb_c('opening.center', ids=['o1', 'o2'], on='wall'), EB_OPENINGS, 'openings', ['o2'], 'two doors in one place')
eb_refused(SETUP, eb_c('opening.center', id='o0', on='roof'), EB_OPENINGS, 'openings', ['on'], 'a word that is no place')
eb_refused([eb_walls([[0, 0], [5, 0]]), eb_c('door', wall='w0', offset=1.0, width=0.8)], eb_c('opening.center', id='o0', on='room'),
           EB_OPENINGS, 'openings', ['room'], 'a wall with no room beside it')
print('PASS 03')
