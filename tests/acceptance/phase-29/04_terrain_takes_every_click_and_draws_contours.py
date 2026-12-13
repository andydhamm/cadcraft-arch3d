# The Terrain tool takes every clicked corner; a slope draws contour lines and the Contours tool counts them truly.
# needs: p29-plan-without-viewcube, p29-terrain-point-elevations, p29-contours-report
import os, re
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
TER = [{'scroll': 'Tool Sets', 'to': 'Terrain'}, {'label': 'Terrain', 'in': 'Tool Sets'}]
CON = [{'scroll': 'Tool Sets', 'to': 'Contours'}, {'label': 'Contours', 'in': 'Tool Sets'}, ENTER]


def job(corners, name):
    s = house()[:-1] + TER + corners + [ENTER, ESC, ESC, ARCH(terrain=True), STATE] + CON + [STATE, ESC, ESC, INSPECT, {'shot': name + '.png'}]
    r, out = run_shots(s, 'terrain ' + name)
    i_t = len(s) - 9 - len(CON) + 3
    i_t = s.index(ARCH(terrain=True))
    t = ok(r, i_t, 'arch.inspect terrain').get('terrain')
    if not isinstance(t, dict):
        fail(name + ': the Terrain tool made no terrain')
    b = t.get('boundary')
    if not isinstance(b, list) or len(b) != 4:
        fail(name + ': four corners were clicked, the terrain boundary has ' + (str(len(b)) if isinstance(b, list) else 'no') + ' corners: ' + json.dumps(b)[:200])
    said = ' | '.join(new_lines(session(r, i_t + 1), session(r, i_t + 2 + len(CON))))
    return t, said, ok(r, len(s) - 2, 'ui.inspect'), shot_img(out, name, 'phase-29-terrain-' + name + '.png')


t, said, rep, flat = job([P(6, 2), P(18, 2), P(18, 16), P(6, 16)], 'flat')
if t.get('contourLines') != 0:
    fail('flat ground has no contour lines; arch.inspect terrain contourLines is ' + json.dumps(t.get('contourLines')))
if 'no contour lines' not in said.lower():
    fail('on flat ground the Contours tool must say No contour lines; it said: ' + (said or 'nothing'))
t, said, rep2, slope = job([P(6, 2), P(18, 2), KW('Elevation'), CMD, {'text': '3'}, ENTER, P(18, 16), P(6, 16)], 'slope')
n = t.get('contourLines')
if not isinstance(n, int) or n < 1:
    fail('ground rising 3 m must have contour lines; arch.inspect terrain contourLines is ' + json.dumps(n))
if 'contour line' not in said.lower() or str(n) not in re.findall('[0-9]+', said):
    fail('the Contours tool must say how many contour lines are drawn (' + str(n) + '); it said: ' + (said or 'nothing'))
a, b = plan_px(rep2, 6.3, 14.5), plan_px(rep2, 7.7, 3.5)
d = diff_count(flat, slope, [a[0], a[1], b[0] - a[0], b[1] - a[1]], 24)
if d < 20:
    fail('the Contours tool reports ' + str(n) + ' contour lines; the plan west of the house shows none (' + str(d) + ' pixels differ from flat ground)')
print('PASS')
