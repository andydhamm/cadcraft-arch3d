#!/usr/bin/env python3
# A type that walls have cannot be deleted: the message names them. When none has it any more it goes, and undo brings it
# back. A type goes into the user catalog and comes out in another drawing with its layers, its studs, its colours and the
# type below it. A wall that is copied to another drawing brings its type along, with its door and its R-values: where that
# drawing has no type of the name it gets it; where it has the same one that is used; where it has another one of the same
# name both stay, the new one under a name of its own; an everyday wall brings no type. All of a paste is one step back.
# A stub fails: a type deleted under its walls, a pasted wall of an unknown type, a drawing's own type replaced.
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = tempfile.mkdtemp(prefix='cc-lib-')

ONE = cmd('wall', {"points": [[0, 0], [5, 0]], "type": "Brick veneer", "exterior": True, "height": 2.4})
OTHER = cmd('wall.edit', {"id": "w0", "type": "Partition"})
said = wt_refused(WT_HOUSE, cmd('walltype.delete', {"name": "Brick veneer"}), ['Brick veneer', 'w0', 'w1', 'w2', 'w3'], "deleting a type of four walls")
rr = wt_go(WT_TYPES + [ONE, OTHER, cmd('walltype.delete', {"name": "brick veneer"}), WT_LOOK, 'undo {}', WT_LOOK], "deleting a type no wall has any more")
if [t['name'] for t in reply_with(rr, 'wallTypes', 0)['wallTypes'] if not t['builtIn']] != ['Partition']:
    fail("the type is gone")
wt_type(rr, 'Brick veneer')
wt_refused(WT_TYPES, cmd('walltype.delete', {"name": "Exterior"}), ['Exterior'], "a type of the program")
wt_refused(WT_TYPES, cmd('walltype.delete', {"name": "No such"}), ['No such'], "a type that isn't there")
print("ok: a type in use stays")

# The user catalog. Bare walls below, a brick one over it, a colour and studs.
CON = [{"material": "concrete", "thickness": 0.320, "function": "structure"}]
TWO = [dict(WT_VENEER[0], material="#a04030", line=0.35, rValue=0.44)] + WT_VENEER[1:]
UP = {"name": "House wall", "layers": TWO, "studSize": "2x6", "studSpacing": 0.6096, "dimensionTo": "mainLayer", "reference": "inside",
      "below": {"type": "Plinth", "height": 0.6}}
make = [cmd('walltype', {"name": "Plinth", "layers": CON}), cmd('walltype', UP)]
rr = wt_go(make + [cmd('library.add', {"kind": "wallType", "objects": ["House wall"], "name": "My wall"}), cmd("library", {"text": "My wall"}), WT_LOOK], "into the catalog")
item = reply_with(rr, 'item')['item']
want = wt_type(rr, 'House wall')
rr = wt_go([cmd('walltype.add', {"item": item}), WT_LOOK, 'undo {}', WT_LOOK, 'redo {}', cmd('walltype.add', {"item": item, "name": "Second"}), WT_LOOK,
            cmd('wall', {"points": [[0, 0], [5, 0]], "type": "My wall", "exterior": True, "height": 2.4}), WT_LOOK], "out of the catalog, in another drawing")
got = wt_type(rr, 'My wall', 0)
if {k: v for k, v in got.items() if k != 'name'} != {k: v for k, v in want.items() if k != 'name'}:
    fail(f"the type is whole: {got}\n{want}")
if [t['name'] for t in reply_with(rr, 'wallTypes', 1)['wallTypes'] if not t['builtIn']]:
    fail("bringing it in, with the one below it, is one step back")
if sorted(t['name'] for t in reply_with(rr, 'wallTypes', 2)['wallTypes'] if not t['builtIn']) != ['My wall', 'Plinth', 'Second']:
    fail("a second one shares the type below")
near(wt_wall(rr, 'w0')['thickness'], 0.320, WT_TOL, "a wall drawn with it, below")
wt_refused([], cmd('walltype.add', {"item": "user:none"}), ['user:none'], "an item that is not there")
# Brought in twice it is the one that is there; one below whose name another type has comes in under a number.
rr = wt_go([cmd('walltype.add', {"item": item}), cmd('walltype.add', {"item": item}), WT_LOOK], "the same type twice")
if reply_with(rr, 'added', 1)['added'] != [] or sorted(t['name'] for t in reply_with(rr, 'wallTypes')['wallTypes'] if not t['builtIn']) != ['My wall', 'Plinth']:
    fail("a type brought in twice is there once")
rr = wt_go([cmd('walltype', {"name": "Plinth", "layers": WT_VENEER}), cmd('walltype.add', {"item": item}), WT_LOOK], "a type below whose name is taken")
if wt_type(rr, 'My wall')['below']['type'] != 'Plinth (2)' or len(wt_type(rr, 'Plinth')['layers']) != len(WT_VENEER):
    fail("another type of the name stays as it is, and the one below comes in as `Plinth (2)`")
wt_refused([], cmd('library.add', {"kind": "wallType", "objects": ["Glass"], "name": "Pane"}), ['Glass'], "a type without layers")
print("ok: into the user catalog and out again")

# Another drawing.
look = lambda rows, nth: reply_with(rows, 'wallTypes', nth)


def at(rows, wall, nth):
    hit = [w for w in look(rows, nth)['walls'] if w['id'] in (wall, int(wall[1:]))]
    return hit[0] if len(hit) == 1 else fail(f"no wall {wall}: {look(rows, nth)['walls']}")


DOOR = cmd('door', {"wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.05})
handle = [wt_wall(wt_go(WT_TYPES + [ONE, WT_LOOK], "one wall"), 'w0')['handle']]
take = WT_TYPES + [ONE, DOOR, WT_LOOK, cmd('copyclip', {"handles": handle}), 'new {}']
first = lambda rows: wt_type(rows, 'Brick veneer', 0)
paste = cmd('pasteclip', {"at": [10, 3]})
rr = wt_go(take + [paste, cmd('arch.inspect', {"walls": True, "openings": True, "wallTypes": True, "wallLayers": True}), 'undo {}', WT_LOOK, 'redo {}', WT_LOOK],
           "into an empty drawing")
if {k: v for k, v in wt_type(rr, 'Brick veneer', 1).items() if k != 'walls'} != {k: v for k, v in first(rr).items() if k != 'walls'}:
    fail("the type came along whole")
w = at(rr, 'w0', 1)
if [t['name'] for t in reply_with(rr, 'wallTypes', 1)['wallTypes'] if not t['builtIn']] != ['Brick veneer']:
    fail("only the type that the wall has came along")
near(w['thickness'], WT_SUM, WT_TOL, "the pasted wall")
o = reply_with(rr, 'openings')['openings']
if len(o) != 1 or abs(o[0]['offset'] - 2.0) > WT_TOL:
    fail(f"its door came along: {o}")
if look(rr, 2)['walls'] or [t for t in reply_with(rr, 'wallTypes', 2)['wallTypes'] if not t['builtIn']]:
    fail("one step back: neither the wall nor its type")
at(rr, 'w0', 3)

rr = wt_go(take + WT_TYPES + [paste, WT_LOOK], "where the same type is")
if sorted(t['name'] for t in reply_with(rr, 'wallTypes')['wallTypes'] if not t['builtIn']) != ['Brick veneer', 'Partition']:
    fail("the same type is not doubled")
mine = cmd('walltype', {"name": "Brick veneer", "layers": WT_PARTITION})
keep = cmd('wall', {"points": [[0, 8], [5, 8]], "type": "Brick veneer", "exterior": True, "height": 2.4})
rr = wt_go(take + [mine, keep, paste, WT_LOOK], "where another type has the name")
near(wt_wall(rr, 'w0')['thickness'], 0.115, WT_TOL, "the wall that was there keeps its type")
near(wt_wall(rr, 'w1')['thickness'], WT_SUM, WT_TOL, "the pasted wall keeps its own")
if wt_wall(rr, 'w1')['type'] in ('Brick veneer', None) or wt_type(rr, wt_wall(rr, 'w1')['type'])['thickness'] != first(rr)['thickness']:
    fail(f"under a name of its own: {wt_wall(rr, 'w1')['type']}")
plain = [cmd('wall', {"points": [[0, 0], [5, 0]], "thickness": 0.2, "exterior": True, "height": 2.4}), cmd('copyclip', {"handles": handle}), 'new {}', paste, WT_LOOK]
rr = wt_go(plain, "an everyday wall")
near(wt_wall(rr, 'w0')['thickness'], 0.2, WT_TOL, "an everyday wall")
if [t for t in reply_with(rr, 'wallTypes')['wallTypes'] if not t['builtIn']]:
    fail("an everyday wall brings no type")
rr = wt_go(WT_TYPES + [ONE, cmd('cutclip', {"handles": handle}), WT_LOOK, paste, WT_LOOK], "cut and paste in one drawing")
if look(rr, 0)['walls'] or len(look(rr, 1)['walls']) != 1:
    fail("a wall that is cut is gone until it is pasted")
print("PASS 08")
