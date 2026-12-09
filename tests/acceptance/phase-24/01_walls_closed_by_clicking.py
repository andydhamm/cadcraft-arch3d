# Closing a wall loop by clicking: from New Home Plan (Wall tool active), clicks at the four corners of an 8 m square
# and then on the first corner again leave exactly four walls joined at every corner, with the tool ended. Room
# detection then finds the one room and the automatic roof builds.
# needs: p24-walls-close-by-click
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p24lib.inc')).read())

steps = start_plan() + click_square() + [{"run": "arch.inspect", "params": {"walls": True}}]
n_first = len(steps) - 1
# With the run closed the tool has ended: two more clicks in the open draw no wall.
steps += [{"plan": [12, 15.5]}, {"plan": [14, 15.5]}, {"key": "Escape"}, {"key": "Escape"},
          {"run": "arch.inspect", "params": {"walls": True}}]
n_after = len(steps) - 1
steps += [{"run": "roomdetect", "params": {}}, {"run": "arch.inspect", "params": {"rooms": True}}, {"run": "roofauto", "params": {}}]
r, _, _ = ui_script(steps)
for i in range(1, 6):
    ok(r, i, f"plan click {i}")
rep, walls = walls_of(r, n_first)
if len(walls) != 4:
    fail(f"four corner clicks and a click on the first corner must leave exactly 4 walls, arch.inspect lists {len(walls)}")
for w in walls:
    if abs(length(w) - 8.0) > 0.001:
        fail(f"wall {w.get('id')} must be 8.0 m along its centreline within 1 mm, it is {length(w):.4f} from {w['start']} to {w['end']} "
             "(the closing wall has to end on the first wall's start, not on its face)")
if rep.get('joins') != 8:
    fail(f"the closed square has a join at both ends of each wall (joins 8, as wall with closed: true gives), got {rep.get('joins')}")
_, later = walls_of(r, n_after)
if len(later) != 4:
    fail(f"closing the loop ends the wall run: two more clicks must draw nothing, but there are {len(later)} walls")
ok(r, n_after + 1, 'roomdetect')
rooms = (ok(r, n_after + 2, 'arch.inspect') or {}).get('rooms')
if not isinstance(rooms, list) or len(rooms) != 1:
    fail(f"room detection must find the one room, found {len(rooms) if isinstance(rooms, list) else rooms}")
area = rooms[0].get('interiorArea')
if not isinstance(area, (int, float)) or abs(area - 60.84) > 0.01:
    fail(f"the room inside 0.2 m walls on an 8 m square is 60.84 m2, got {area}")
roof = ok(r, n_after + 3, 'roofauto')
if not isinstance(roof, dict) or roof.get('planes') != 4:
    fail(f"roofauto on the click-drawn square must build a hip roof of 4 planes, got {json.dumps(roof)[:300]}")
print("ok: five clicks closed the square (4 walls of 8.0 m, 8 joins), the tool ended, one room of 60.84 m2, a 4-plane roof")
print("PASS 01")
