#!/usr/bin/env python3
# `arch.like` makes objects like another one of their kind: a door takes size, type and hardware and keeps its wall, place,
# hinge side and swing; with what: style it keeps its size too. Walls and cabinets likewise. One undo step. A window cannot be
# made like a door.
# A stub fails: a copy that moves the door, one that copies the size alone, or one step for each object.
# needs: p35-like
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35lib.inc')).read())

LEVER = dict(handle='lever', function='privacy')
SETUP = EB_HOUSE + [
    eb_c('door', wall='w0', offset=1.2, width=1.0, height=2.2, leaf='panelled', hinge='right', swing='out', hardware=LEVER),
    eb_c('door', wall='w0', offset=4.0, width=0.8, hinge='left', swing='in'),
    eb_c('door', wall='w2', offset=3.0, width=0.7, hinge='left', swing='in'),
    eb_c('window', wall='w1', offset=2.0, width=1.2),
    eb_c('wall', points=[[0, 10], [5, 10]], thickness=0.3, height=2.2), eb_c('wall', points=[[0, 12], [5, 12]], thickness=0.1, height=2.7)]
before = eb_by_id(eb_setup(SETUP + [EB_OPENINGS], 'doors, a window and two walls'))
a = before['o0']
PLACE, SIZE, STYLE = ('wall', 'offset', 'hinge', 'swing'), ('width', 'height'), ('leaf', 'operation', 'leaves', 'hardware')


def kept(v):
    """A door's hardware without the places of its parts, which go with the door."""
    return {k: x for k, x in v.items() if k not in ('handleAt', 'hingesAt', 'deadboltAt')} if isinstance(v, dict) else v


def same(row, other, keys, what):
    for k in keys:
        if kept(row[k]) != kept(other[k]):
            fail(f'{what}: {k} is {row[k]!r}, not {other[k]!r}')


rr = eb_run(SETUP + [eb_c('arch.like', **{'from': 'o0', 'ids': ['o1', 'o2']}), EB_OPENINGS, EB_UNDO, EB_OPENINGS], 'two doors like a third')
now = eb_by_id(rr, nth=-2)
for i in ('o1', 'o2'):
    same(now[i], a, SIZE + STYLE, i + ' like o0')
    same(now[i], before[i], PLACE, i + ' stays in its place')
if now['o0'] != a or now['o3'] != before['o3']:
    fail('the door it was taken from and the window stay as they were')
if eb_by_id(rr) != before:
    fail('one undo must bring both doors back')

rr = eb_run(SETUP + [eb_c('arch.like', **{'from': 'o0', 'ids': ['o1'], 'what': 'style'}), EB_OPENINGS], 'the style alone')
now = eb_by_id(rr)['o1']
same(now, a, STYLE, 'the style of o0')
same(now, before['o1'], PLACE + SIZE, 'what: style keeps the size')

rr = eb_run(SETUP + [eb_c('arch.like', **{'from': 'w4', 'ids': ['w5']}), EB_WALLS], 'a wall like another')
w = eb_by_id(rr, 'walls')
if abs(w['w5']['thickness'] - 0.3) > 1e-9 or abs(w['w5']['height'] - 2.2) > 1e-9 or w['w5']['start'] != [0.0, 12.0] or w['w5']['end'] != [5.0, 12.0]:
    fail('w5 takes 0.3 thick and 2.2 high and stays where it is: ' + str({k: w['w5'][k] for k in ('thickness', 'height', 'start', 'end')}))

eb_refused(SETUP, eb_c('arch.like', **{'from': 'o0', 'ids': ['o3']}), EB_OPENINGS, 'openings', ['window', 'door'], 'a window like a door')
eb_refused(SETUP, eb_c('arch.like', **{'from': 'o0', 'ids': ['o0']}), EB_OPENINGS, 'openings', ['o0'], 'a door like itself')
print('PASS 02')
