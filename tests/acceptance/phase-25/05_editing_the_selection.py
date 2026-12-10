# Editing what is selected: a click on a door in the plan selects it and Edit Opening then asks for its new
# width; Move Opening moves it along its wall to a clicked point; Split Wall splits the clicked wall; a furnishing
# picked up in the plan is put down somewhere else (selected by a click, Move from its context menu, base point, new point;
# the menu's first "Move" is the furnishing's own entry, the second the drafting one).
# needs: p25-edit-opening-on-selection, p25-move-opening-by-click, p25-tool-split-wall, p25-furnishing-moves-in-plan
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p25lib.inc')).read())

E = [{"key": "Enter"}]
INS = {"run": "arch.inspect", "params": {"walls": True, "openings": True, "furnishings": True}}
steps = house() + [{"run": "door", "params": {"wall": "w0", "offset": 4, "width": 0.9}}, INS]
a = len(steps) - 1
steps += [{"plan": [12.45, 5]}] + tool("Edit Opening") + [{"label": "Width"}, {"text": "1.0"}, {"key": "Enter"}] + E + idle() + [INS]
b = len(steps) - 1
steps += tool("Move Opening") + [{"plan": [12.5, 5]}, {"plan": [10, 5]}] + E + idle() + [INS]
c = len(steps) - 1
steps += tool("Split Wall") + [{"plan": [16, 9]}] + E + idle() + [INS]
d = len(steps) - 1
steps += [{"run": "library.place", "params": {"item": "chair-dining-wood", "at": [12, 9]}}, INS]
e = len(steps) - 1
steps += [{"plan": [12, 9]}, {"plan": [12, 9], "button": "secondary"}] + [{"label": "Move", "index": 0}, {"plan": [12, 9]}, {"plan": [14, 11]}] + idle() + [INS]
f = len(steps) - 1
r, out, _ = ui_script(steps, timeout=850)


def rep(i):
    return ok(r, i, 'arch.inspect')


o0, o1, o2 = rep(a)['openings'][0], rep(b)['openings'][0], rep(c)['openings'][0]
if abs(o1.get('width', 0) - 1.0) > 1e-6:
    fail(f"Edit Opening on the selected door, Width, 1.0, Enter: the door's width must be 1.0, it is {o1.get('width')} (was {o0.get('width')})")
if abs(o2.get('offset', 0) - o1.get('offset', 0)) < 0.5:
    fail(f"Move Opening, a click on the door, a click 2.5 m to the left: the door's offset must change, it stayed {o2.get('offset')}")
if len(rep(d)['walls']) != len(rep(c)['walls']) + 1:
    fail(f"Split Wall and a click on the east wall must make one more wall: {len(rep(c)['walls'])} before, {len(rep(d)['walls'])} after")
f0, f1 = rep(e)['furnishings'][-1]['at'], rep(f)['furnishings'][-1]['at']
if abs(f1[0] - 14) > 0.3 or abs(f1[1] - 11) > 0.3:
    fail(f"a furnishing selected by a click, the Move tool, a click on it and a click at (14, 11) must put it there: it is at {f1} (was {f0})")
print(f"ok: the door is {o1['width']} m wide at offset {o2['offset']:.2f}, the east wall is split, the chair stands at ({f1[0]:.1f}, {f1[1]:.1f})")
print("PASS 05")
