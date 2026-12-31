#!/usr/bin/env python3
# Two single doors that touch (0.8 m wide with middles at 2.0 and 3.0, so 0.08 m between their rough openings) are joined to one
# double door from the outer edge of one to that of the other: 1.6 to 3.4, so 1.8 wide with its middle at 2.5; one mark, one
# schedule row with a count of 1, one opening. Taken apart, also after saving and opening, both are as before to the last field.
# Doors far apart, of unlike height, in two walls, or a door and a window are refused.
# A stub fails: a double door that forgets the two it was made of, or two openings left in the wall.
# needs: p35-join
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35lib.inc')).read())

SETUP = EB_HOUSE + [
    eb_c('door', wall='w0', offset=2.0, width=0.8, hinge='left', leaf='panelled'), eb_c('door', wall='w0', offset=3.0, width=0.8, hinge='right'),
    eb_c('door', wall='w0', offset=4.0, width=0.8, height=2.0), eb_c('window', wall='w2', offset=2.0, width=0.8, height=2.1, sill=0.0),
    eb_c('window', wall='w2', offset=3.0, width=0.8), eb_c('door', wall='w2', offset=4.0, width=0.8)]
SCHEDULE = eb_c('schedule', kind='door', at=[0, -6])
JOIN = eb_c('opening.join', ids=['o0', 'o1'])
before = eb_by_id(eb_setup(SETUP + [SCHEDULE, EB_OPENINGS], 'four doors, two windows and a schedule'))

out = os.path.join(tempfile.mkdtemp(), 'joined.dxf')
rc, rr, so, se = run(SETUP + [JOIN, SCHEDULE, EB_OPENINGS], save=out, expect_ok=False)
if rc != 0 or errors(se):
    fail('two doors that touch: refused: ' + ' | '.join(errors(se)[:2]))
now = eb_by_id(rr)
if sorted(now) != ['o0', 'o2', 'o3', 'o4', 'o5']:
    fail('one opening is left of the two, with the id of the first: ' + str(sorted(now)))
d = now['o0']
if d['leaves'] != 2 or d['operation'] != 'swing' or abs(d['width'] - 1.8) > 1e-6 or abs(d['offset'] - 2.5) > 1e-6 or not d['mark']:
    fail('a double door 1.8 wide at 2.5 with a mark: ' + str({k: d[k] for k in ('leaves', 'operation', 'width', 'offset', 'mark')}))
rows = [r for t in rr if isinstance(t, dict) and t.get('kind') == 'door' and 'rows' in t for r in t['rows'] if 'o0' in r['members'] or 'o1' in r['members']]
if len(rows) != 1 or rows[0]['members'] != ['o0'] or rows[0]['count'] != 1 or '1.800' not in rows[0]['cells']:
    fail('one schedule row of its own: ' + str(rows))

rc, rr, so, se = run([eb_c('opening.unjoin', id='o0'), EB_OPENINGS], file=out, expect_ok=False)
if rc != 0 or errors(se):
    fail('taken apart after opening the file again: ' + ' | '.join(errors(se)[:2]))
back = eb_by_id(rr)
for i in before:
    if back.get(i) != before[i]:
        diff = {k: (before[i][k], (back.get(i) or {}).get(k)) for k in before[i] if (back.get(i) or {}).get(k) != before[i][k]}
        fail(f'taken apart {i} is not as before: {str(diff)[:400]}')
rr = eb_run(SETUP + [JOIN, EB_UNDO, EB_OPENINGS], 'one undo')
if eb_by_id(rr) != before:
    fail('one undo must take the joining back')

for ids, word, what in ((['o0', 'o2'], 'touch', 'doors 2 m apart'), (['o1', 'o2'], 'height', 'doors of unlike height'), (['o3', 'o4'], 'door', 'two windows'), (['o4', 'o5'], 'door', 'a window and a door'),
                        (['o0', 'o5'], 'wall', 'doors in two walls'), (['o0'], 'two', 'one door')):
    eb_refused(SETUP, eb_c('opening.join', ids=ids), EB_OPENINGS, 'openings', [word], what)
eb_refused(SETUP, eb_c('opening.unjoin', id='o0'), EB_OPENINGS, 'openings', ['o0'], 'a single door taken apart')
print('PASS 04')
