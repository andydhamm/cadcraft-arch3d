#!/usr/bin/env python3
# Twenty-two doors that open outwards are set to open inwards by ONE command and come back with ONE undo; everything else
# about them stays. A change that one of them cannot take changes none; objects of another kind, a command that is no edit
# command and a misspelled parameter are refused by name.
# A stub fails: a command that does the first door only, one undo step for each door, or half a change left behind.
# needs: p35-each
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35lib.inc')).read())

IDS = [f'o{n}' for n in range(22)]
SETUP = [eb_walls([[0, 0], [24, 0], [24, 6], [0, 6]])]
SETUP += [eb_c('door', wall=w, offset=1.5 + 2 * k, width=0.9, swing='out') for w in ('w0', 'w2') for k in range(11)]
before = eb_by_id(eb_setup(SETUP + [EB_OPENINGS], 'the 22 doors'))
if sorted(before) != sorted(IDS) or any(o['swing'] != 'out' for o in before.values()):
    fail('the set-up has 22 doors that open outwards')

IN = eb_c('arch.each', command='opening.edit', ids=IDS, params=dict(swing='in'))
rr = eb_run(SETUP + [IN, EB_OPENINGS, EB_UNDO, EB_OPENINGS], '22 doors in one step')
after, undone = eb_by_id(rr, nth=-2), eb_by_id(rr, nth=-1)
wrong = [i for i in IDS if after[i]['swing'] != 'in']
if wrong:
    fail(f'these doors still open outwards: {wrong}')
for i in IDS:
    for k in ('wall', 'offset', 'width', 'height', 'hinge', 'leaves', 'sill'):
        if after[i][k] != before[i][k]:
            fail(f'{i}: {k} went from {before[i][k]} to {after[i][k]}')
if undone != before:
    fail('one undo must bring all 22 doors back: ' + str([i for i in IDS if undone.get(i) != before[i]][:5]))

# The first door has room for 2.6 m between the wall's end and its neighbour; the second then has not.
eb_refused(SETUP, eb_c('arch.each', command='opening.edit', ids=['o0', 'o1'], params=dict(width=2.6)), EB_OPENINGS, 'openings', ['o'],
           'a width the second door has no room for')
eb_refused(SETUP, eb_c('arch.each', command='opening.edit', ids=['o0', 'w0'], params=dict(swing='in')), EB_OPENINGS, 'openings', ['w0'],
           'a wall among the doors')
eb_refused(SETUP, eb_c('arch.each', command='arch.sample', ids=['o0'], params=dict()), EB_OPENINGS, 'openings', ['arch.sample'],
           'a command that edits nothing')
eb_refused(SETUP, eb_c('arch.each', command='opening.edit', ids=['o0'], params=dict(swnig='in')), EB_OPENINGS, 'openings', ['swnig'],
           'a misspelled parameter')
eb_refused(SETUP, eb_c('arch.each', command='opening.edit', ids=[], params=dict(swing='in')), EB_OPENINGS, 'openings', ['ids'], 'no ids')
print('PASS 01')
