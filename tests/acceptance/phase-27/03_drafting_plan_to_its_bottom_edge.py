# Drafting's plan takes clicks down to its bottom edge, as Home Design's has since phase 26: in the Drafting
# workspace the canvas rect lies inside the plan panel, clear of the command line, and two Wall tool clicks 20 px
# above its bottom make a wall at the drawing points those pixels show.
# needs: p27-drafting-docked-command-line
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p27lib.inc')).read())

DRAFTING = [{'run': 'workspace', 'params': {'name': 'Drafting'}}]
steps = DRAFTING + start_plan() + [{'inspect': True}, STATE]
r, out, _ = ui_script(steps, timeout=850)
rep = ok(r, len(steps) - 2, 'ui.inspect')
v = view(r, len(steps) - 2)
if v.get('name') != 'Drafting':
    fail('the check must run in the Drafting workspace, ui.inspect names ' + json.dumps(v.get('name')))
st = session(r, len(steps) - 1)
if st.get('running') != 'wall':
    fail('a new home plan starts the Wall tool in Drafting too, cmdline.state reports ' + json.dumps(st.get('running')))
R, C = rep.get('canvasRect'), st.get('rect')
P = rect(open_panels(v).get('canvas'), 'the plan panel')
centre, height = (rep.get('view') or {}).get('center'), (rep.get('view') or {}).get('height')
if not is_rect(R) or not is_rect(C):
    fail('ui.inspect canvasRect and cmdline.state rect must both be rects with a size: ' + json.dumps([R, C]))
if not within(R, P, 1.0):
    fail('in Drafting the canvas rect ' + json.dumps(R) + ' must lie inside the plan panel ' + json.dumps(P))
if R[3] < 0.75 * P[3] or R[2] < 0.9 * P[2]:
    fail('in Drafting the canvas rect ' + json.dumps(R) + ' must keep at least 75 % of the height and 90 % of the width of the plan panel ' + json.dumps(P))
if overlap(R, C):
    fail('in Drafting the canvas rect ' + json.dumps(R) + ' must not include the command line ' + json.dumps(C) + ': a click there does not reach the plan')
if not (isinstance(centre, list) and len(centre) == 2 and isinstance(height, (int, float)) and height > 0):
    fail('ui.inspect must report the view of the plan: ' + json.dumps(rep.get('view')))
y = R[1] + R[3] - 20
x1, x2 = R[0] + R[2] * 0.4, R[0] + R[2] * 0.6
scale = height / R[3]
wy = centre[1] - (R[3] / 2 - 20) * scale
wx1, wx2 = centre[0] - 0.1 * R[2] * scale, centre[0] + 0.1 * R[2] * scale
steps2 = DRAFTING + start_plan() + [{'click': [x1, y]}, {'click': [x2, y]}] + idle() + [{'run': 'arch.inspect', 'params': {'walls': True}}]
r2, _, _ = ui_script(steps2, timeout=850)
rep2, walls = walls_of(r2, len(steps2) - 1)
if len(walls) != 1:
    fail('in Drafting, Wall tool clicks at ' + json.dumps([[x1, y], [x2, y]]) + ' (20 px above the bottom of the canvas rect ' + json.dumps(R)
         + ') must make one wall, there are ' + str(len(walls)) + ': the clicks did not reach the plan')
ends = sorted([walls[0]['start'], walls[0]['end']])
if abs(ends[0][1] - wy) > 0.3 or abs(ends[1][1] - wy) > 0.3 or abs(ends[0][0] - wx1) > 0.3 or abs(ends[1][0] - wx2) > 0.3:
    fail('the wall must run where the clicks were, from about (' + format(wx1, '.2f') + ', ' + format(wy, '.2f') + ') to (' + format(wx2, '.2f')
         + ', ' + format(wy, '.2f') + '), it runs ' + json.dumps(ends))
print('ok: in Drafting the plan ' + json.dumps(R) + ' ends above the command line ' + json.dumps(C) + '; a wall drawn 20 px above its bottom runs at y '
      + format(ends[0][1], '.2f'))
print('PASS 03')
