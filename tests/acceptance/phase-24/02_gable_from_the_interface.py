# Gable ends from the interface: on the click-drawn square, the east and west walls are marked through their context
# menu (select the wall, secondary click, "Gable End"), then the Roof Automatic tool is clicked. No step passes a
# directive to a command. The roof has two planes and the two walls report "roof": "gable".
# needs: p24-walls-close-by-click, p24-plan-click-selects-arch, p24-wall-gable-command, p24-wall-gable-ui
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p24lib.inc')).read())

EAST, WEST = [16, 9], [8, 9]
steps = start_plan() + click_square() + idle()
for at in (EAST, WEST):
    steps += [{"plan": at}, {"plan": at, "button": "secondary"}, {"label": "Gable End", "index": 0}] + idle()
n_marked = len(steps)
steps += [{"run": "arch.inspect", "params": {"walls": True}}, {"label": "Roof Automatic"}, {"run": "roofauto", "params": {}},
          {"run": "arch.inspect", "params": {"walls": True}}]
r, _, _ = ui_script(steps)
for i, s in enumerate(steps):
    if 'label' in s:
        ok(r, i, f"the click on {s['label']!r}")
_, walls = walls_of(r, n_marked)
by_side = {}
for w in walls:
    mx, my = (w['start'][0] + w['end'][0]) / 2, (w['start'][1] + w['end'][1]) / 2
    side = 'east' if mx > 15 else 'west' if mx < 9 else 'north' if my > 12 else 'south'
    by_side[side] = w.get('roof')
want = {'east': 'gable', 'west': 'gable', 'north': 'hip', 'south': 'hip'}
if by_side != want:
    fail(f"after Gable End on the east and west walls arch.inspect must report their \"roof\" as gable and the others hip, got {by_side}")
ok(r, n_marked + 1, 'Roof Automatic')
roof = ok(r, n_marked + 2, 'roofauto {}')
if not isinstance(roof, dict) or roof.get('planes') != 2:
    fail(f"roofauto with no walls param must use the stored directives: 2 planes on a house with two gable ends, got {json.dumps(roof)[:300]}")
_, after = walls_of(r, n_marked + 3)
if sorted(str(w.get('roof')) for w in after) != ['gable', 'gable', 'hip', 'hip']:
    fail("building the roof must not change the walls' stored directives")
print("ok: two walls marked from their context menu, Roof Automatic built a 2-plane gable roof")
print("PASS 02")
