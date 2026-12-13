# Countertops, backsplashes and railings draw.
# needs: p29-backsplash-in-plan, p29-paint-texture-once, p29-railing-on-deck, p29-guide-sections-e
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
# 1. guide section 12: the countertop picture is not the first-cabinet picture again
s1 = section_steps('12-cabinets-and-countertops', 'first-cabinet')
s2 = section_steps('12-cabinets-and-countertops', 'countertop') + [INSPECT]
r1, o1 = run_shots(s1, 'section 12 to first-cabinet')
r2, o2 = run_shots(s2, 'section 12 to countertop')
a, b = shot_img(o1, 'first-cabinet'), shot_img(o2, 'countertop', 'phase-29-countertop.png')
v = view(r2, len(s2) - 1)
d = diff_count(a, b, panel_rect(v, 'canvas'), 12, 2) + diff_count(a, b, pic_rect(r2, len(s2) - 1), 12, 2)
if d < 50:
    fail('section 12: the countertop picture shows the plan and the 3D view exactly as the first-cabinet picture (' + str(d) + ' pixels differ)')
# 2. a backsplash by clicks shows in the plan and in 3D
s = house() + [{'label': 'Cabinet'}, KW('Base'), P(9, 12.275), ESC, ESC, {'label': 'Cutaway'}, {'see': 'cb0'}, {'shot': 'cab.png'},
               {'label': 'Backsplash'}, P(9, 12.5), ENTER, ESC, ESC, ARCH(backsplashes=True),
               {'see': 'bs0', 'in': 'plan'}, {'see': 'bs0'}, INSPECT, {'shot': 'bs.png'}]
r, out = run_shots(s, 'backsplash by clicks')
n = len(s)
if len(ok(r, n - 5, 'arch.inspect').get('backsplashes') or []) != 1:
    fail('the Backsplash tool made no backsplash')
if r[n - 4].get('ok') is not True:
    fail('the plan does not draw the backsplash: ' + json.dumps(r[n - 4])[:300])
at_p, at_3 = seen(r, n - 4, 'see bs0 in plan')['at'], seen(r, n - 3, 'see bs0')['at']
cab, bs = shot_img(out, 'cab'), shot_img(out, 'bs', 'phase-29-backsplash.png')
d = diff_count(cab, bs, box(at_p, 30, panel_rect(view(r, n - 2), 'canvas')), 24)
if d < 15:
    fail('the plan looks the same with the backsplash as without it (' + str(d) + ' pixels differ round it)')
d = diff_count(cab, bs, box(at_3, 12, pic_rect(r, n - 2)), 12)
if d < 40:
    fail('the 3D view looks the same with the backsplash as without it (' + str(d) + ' pixels differ round it)')
# 3. a railing drawn over a deck stands on the deck; a deck edge takes one railing
s = house()[:-1] + [{'label': 'Deck'}, P(10, 2), P(14, 2), P(14, 4.9), P(10, 4.9), P(10, 2), ESC, ESC, ARCH(railings=True),
                    {'label': 'Railing'}, P(10, 3.5), P(14, 3.5), ENTER, ESC, ESC, ARCH(railings=True), STATE,
                    {'label': 'Railing'}, P(10, 2), P(14, 2), ENTER, STATE, ESC, ESC, ARCH(railings=True)]
r, _, _ = ui_script(s, timeout=850)
all_ok(r, s, 0, 'railing on a deck')
idx = [i for i, st in enumerate(s) if st == ARCH(railings=True)]
rows = [ok(r, i, 'arch.inspect railings').get('railings') or [] for i in idx]
new = [x for x in rows[1] if x.get('id') not in [y.get('id') for y in rows[0]]]
if len(new) != 1:
    fail('the Railing tool must add one railing over the deck; before ' + str(len(rows[0])) + ', after ' + str(len(rows[1])))
if new[0].get('host') != 'deck' or not isinstance(new[0].get('baseElevation'), (int, float)) or abs(new[0]['baseElevation'] - 0.9) > 0.02:
    fail('a railing drawn over the 0.9 m deck must stand on it (host deck, baseElevation 0.9): ' + json.dumps(new[0])[:300])
if len(rows[2]) != len(rows[1]):
    fail('a second railing on a deck edge that has one must be refused; railings went from ' + str(len(rows[1])) + ' to ' + str(len(rows[2])))
i_b = idx[1] + 1
said = ' | '.join(new_lines(session(r, i_b), session(r, i_b + 5)))
if 'already has a railing' not in said:
    fail('the refusal must say the edge already has a railing; the tool said: ' + (said or 'nothing'))
print('PASS')
