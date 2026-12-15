# The ground floor draws the same after a second storey is drawn over it; the level tab names the shown level.
# needs: p29-join-per-level, p29-level-show-follows-view, p29-inspect-level-tab
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
s = house()[:-1] + [INSPECT, {'shot': 'ground.png'}, {'label': 'Level'}, ENTER, {'label': 'Show Level'}, KW('Level 2'), INSPECT,
                    {'label': 'Wall'}, P(8, 5), P(16, 5), P(16, 13), P(8, 13), P(8, 5), ESC, ESC, ARCH(walls=True), {'shot': 'upper.png'},
                    {'label': 'Show Level'}, KW('Level 1'), ARCH(plan=True), INSPECT, {'shot': 'back.png'}]
r, out = run_shots(s, 'two levels')
n = len(s)
if len(ok(r, n - 7, 'arch.inspect walls').get('walls') or []) != 8:
    fail('four walls on each of two levels were drawn: ' + json.dumps(ok(r, n - 7, 'walls'))[:300])
if (ok(r, n - 3, 'arch.inspect plan').get('plan') or {}).get('level') != 0:
    fail('Show Level, Level 1 must show the ground level')
ground, back = shot_img(out, 'ground', 'phase-29-ground.png'), shot_img(out, 'back', 'phase-29-back-to-ground.png')
rep = ok(r, n - 2, 'ui.inspect')
canvas = panel_rect(view(r, n - 2), 'canvas')
for x, y in ((8, 5), (16, 5), (16, 13), (8, 13)):
    d = diff_count(ground, back, box(plan_px(rep, x, y), 22, canvas), 24)
    if d > 12:
        fail('back on the ground level its corner at ' + str([x, y]) + ' draws differently from before the upper storey existed (' + str(d) + ' pixels differ): walls of another level changed its joins')
i_l2 = s.index(KW('Level 2')) + 1   # the ui.inspect right after Show Level, Level 2 (step 6 was inside house())
for i, text, level in ((i_l2, 'Level 2', 1), (n - 2, 'Level 1', 0)):
    v = view(r, i)
    tab = v.get('levelTab')
    if not isinstance(tab, dict) or tab.get('text') != text or tab.get('level') != level or v.get('planLevel') != level:
        fail('with ' + text + ' shown the level tab must read ' + text + ' (levelTab level ' + str(level) + ', planLevel ' + str(level) + '); ui.inspect has levelTab ' + json.dumps(tab) + ', planLevel ' + json.dumps(v.get('planLevel')))
    if not is_rect(tab.get('rect')):
        fail('levelTab needs the rect of the tab')
print('PASS')
