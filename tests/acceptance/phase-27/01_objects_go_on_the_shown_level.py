# An object goes on the level the plan shows: with Level 2 shown (Show Level, a click on its name), four walls drawn by
# clicks over the ground floor's footprint land on level 1, where they were clicked (no snap onto the ground floor's
# faces), and the ground floor keeps its four walls; a room drawn by clicks and a base cabinet placed by a click are
# on level 1 too.
# needs: p27-level-walls-and-snap, p27-level-rooms-and-casework
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p27lib.inc')).read())

CORNERS = [[8, 5], [16, 5], [16, 13], [8, 13]]
steps, at = [], {}


def add(more, mark=None):
    steps.extend(more)
    if mark:
        at[mark] = len(steps) - 1


add(house() + [{'run': 'level', 'params': {'name': 'Level 2', 'above': 0}}, {'label': 'Show Level'}, KW('Level 2')] + idle())
add([{'run': 'arch.inspect', 'params': {'plan': True}}], 'plan')
add([{'label': 'Wall'}] + [{'plan': p} for p in CORNERS + [CORNERS[0]]] + idle())
add([{'run': 'arch.inspect', 'params': {'walls': True, 'levels': True}}], 'walls')
add([{'label': 'Room'}] + [{'plan': p} for p in ([8.3, 5.3], [15.7, 5.3], [15.7, 12.7], [8.3, 12.7], [8.3, 5.3])] + E + idle())
add([{'run': 'arch.inspect', 'params': {'rooms': True}}], 'rooms')
add([{'label': 'Cabinet'}, KW('Base'), {'plan': [12, 12.6]}] + idle())
add([{'run': 'arch.inspect', 'params': {'cabinets': True}}], 'cabinets')
r, out, _ = ui_script(steps, timeout=850)
all_ok(r, steps, 0, 'drawing on Level 2')
I_PLAN, I_WALLS, I_ROOMS, I_CABS = at['plan'], at['walls'], at['rooms'], at['cabinets']
plan = ok(r, I_PLAN, 'arch.inspect plan').get('plan') or {}
if plan.get('level') != 1:
    fail('after a click on Level 2 at Show Level the plan must show level 1, arch.inspect reports ' + json.dumps(plan)[:200])
rep, walls = walls_of(r, I_WALLS)
lower = [w for w in walls if w.get('level') == 0]
upper = [w for w in walls if w.get('level') == 1]
if len(lower) != 4 or len(upper) != 4:
    fail('with Level 2 shown, the four clicked walls must land on level 1 and the ground floor keep its four: level 0 has '
         + str(len(lower)) + ', level 1 has ' + str(len(upper)) + ' (' + json.dumps([[w.get('id'), w.get('level'), w.get('start'), w.get('end')] for w in walls])[:600] + ')')
for w in upper:
    for end in (w['start'], w['end']):
        if min(abs(end[0] - x) + abs(end[1] - y) for x, y in CORNERS) > 0.02:
            fail('a wall drawn on Level 2 must end where it was clicked (a ground-floor wall face is not a snap point on another '
                 'level): ' + str(w.get('id')) + ' ends at ' + json.dumps(end) + ', the clicks were ' + json.dumps(CORNERS))
for w in lower:
    if min(abs(w['start'][0] - x) + abs(w['start'][1] - y) for x, y in CORNERS) > 1e-6:
        fail('the ground floor walls must be unchanged: ' + json.dumps(w)[:300])


def on_level_two(row):
    return row.get('levelIndex') == 1 or row.get('level') == 1 or row.get('level') == 'Level 2' or row.get('levelName') == 'Level 2'


rooms = ok(r, I_ROOMS, 'arch.inspect rooms').get('rooms') or []
mine = [x for x in rooms if on_level_two(x)]
if len(mine) != 1:
    fail('a room drawn by clicks with Level 2 shown must be on level 1; the rooms are '
         + json.dumps([[x.get('id'), x.get('level'), x.get('levelIndex')] for x in rooms]))
cabs = ok(r, I_CABS, 'arch.inspect cabinets').get('cabinets') or []
if len(cabs) != 1 or not on_level_two(cabs[0]):
    fail('a base cabinet placed by a click with Level 2 shown must be on level 1; the cabinets are '
         + json.dumps([[c.get('id'), c.get('level'), c.get('levelIndex')] for c in cabs]))
print('ok: with Level 2 shown, 4 walls drawn by clicks are on level 1 where they were clicked, the ground floor keeps 4, '
      'and the room and the cabinet are on level 1')
print('PASS 01')
