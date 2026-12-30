# Phase-38 check helpers (wall types of your own). A fixture, not a check (the gate runs only *.sh and *.py):
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())
# It loads phase 31's library, so run, cmd, fail, near, num, errors, was_refused, reply_with and ROOT are available.
# Names defined here start with wt_ / WT_.
#
# What phase 38 adds (metres; params, replies and inspect keys camelCase):
#  walltype {name, layers: [{material, thickness, function, name?, fill?, line?, rValue?}], mainLayer?, dimensionTo?,
#            reference?, studSize?, studSpacing?, below?: {type, height} | null}
#  walltype.edit {name, newName?, ...the same}; walltype.delete {name}; walltype.list {} -> {"types": [...]}
#  Layers go from outside to inside and are counted from 1. function: finish | sheathing | structure | insulation | air |
#  board. dimensionTo: surface | mainLayer | center. reference: outside | inside | center, the face that stays when the
#  type gets thicker.
#  arch.inspect {"wallTypes": true} -> "wallTypes": the rows of walltype.list
#  arch.inspect {"wallLayers": true} -> "wallLayers": [{wall, type, part, layers: [{layer, material, function, thickness,
#      netArea, polygons}], boundaries: [{boundary, offset, lines: [[[x, y], [x, y]], ...]}]}]. Boundary 0 is the outside
#      face, boundary n the inside one; `offset` is to the left of the wall's line.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')).read())

WT_TOL = 1e-6
# Six layers, 0.318 m: brick 0.090, air 0.025, board of the sheathing 0.012, studs 0.140, insulation 0.038, drywall 0.013.
WT_VENEER = [{"material": "brick", "thickness": 0.090, "function": "finish"},
             {"material": "air", "thickness": 0.025, "function": "air"},
             {"material": "osb", "thickness": 0.012, "function": "sheathing"},
             {"material": "wood", "thickness": 0.140, "function": "structure"},
             {"material": "mineral wool", "thickness": 0.038, "function": "insulation"},
             {"material": "drywall", "thickness": 0.013, "function": "board"}]
WT_SUM = 0.318
# The boundaries of its layers left of the line of a wall whose outside is on its right.
WT_AT = [-0.159, -0.069, -0.044, -0.032, 0.108, 0.146, 0.159]
WT_PARTITION = [{"material": "drywall", "thickness": 0.013, "function": "board"},
                {"material": "wood", "thickness": 0.089, "function": "structure"},
                {"material": "drywall", "thickness": 0.013, "function": "board"}]
WT_TYPES = [cmd('walltype', {"name": "Brick veneer", "layers": WT_VENEER}),
            cmd('walltype', {"name": "Partition", "layers": WT_PARTITION})]
WT_RING = [[0, 0], [6, 0], [6, 4], [0, 4]]
# w0 south, w1 east, w2 north, w3 west, counter-clockwise: outside is right of each.
WT_HOUSE = WT_TYPES + [cmd('wall', {"points": WT_RING, "closed": True, "type": "Brick veneer", "exterior": True, "height": 2.4})]
WT_LOOK = cmd('arch.inspect', {"walls": True, "levels": True, "rooms": True, "wallTypes": True, "wallLayers": True})


def wt_go(cmds, what, **kw):
    rc, rr, so, se = run(cmds, expect_ok=False, **kw)
    if rc != 0 or errors(se):
        fail(f"{what}: {' | '.join(errors(se)[:4]) or se[-600:]}")
    return rr


def wt_type(rows, name, nth=-1):
    types = reply_with(rows, 'wallTypes', nth)['wallTypes']
    hit = [t for t in types if t.get('name') == name]
    if len(hit) != 1:
        fail(f"one wall type {name!r}: {[t.get('name') for t in types]}")
    return hit[0]


def wt_layers(rows, wall, part=None, nth=-1):
    hits = [w for w in reply_with(rows, 'wallLayers', nth)['wallLayers'] if w.get('wall') == wall and (part is None or w.get('part') == part)]
    if len(hits) != 1:
        fail(f"one wallLayers row for {wall} {part or ''}: {[(w.get('wall'), w.get('part')) for w in reply_with(rows, 'wallLayers', nth)['wallLayers']]}")
    return hits[0]


def wt_wall(rows, wall, nth=-1):
    hits = [w for w in inspected(rows, nth)['walls'] if w.get('id') in (wall, int(wall[1:]))]
    if len(hits) != 1:
        fail(f"no wall {wall}")
    return hits[0]


def _wt_key(seg):
    a, b = sorted([tuple(seg[0]), tuple(seg[1])])
    return a, b


def wt_same_lines(got, want, what, tol=WT_TOL):
    """The same set of segments, whichever way each runs."""
    left = [_wt_key(s) for s in got]
    for w in want:
        wa, wb = _wt_key(w)
        hit = next((s for s in left if max(abs(p - q) for p, q in zip(s[0] + s[1], wa + wb)) <= tol), None)
        if hit is None:
            fail(f"{what}: no line {wa} to {wb}; there are {sorted(left)}")
        left.remove(hit)
    if left:
        fail(f"{what}: lines nobody asked for: {left}")


def wt_boundary(row, k):
    hits = [b for b in row['boundaries'] if b.get('boundary') == k]
    if len(hits) != 1:
        fail(f"{row['wall']}: boundary {k} is there once: {[b.get('boundary') for b in row['boundaries']]}")
    return hits[0]


def wt_refused(setup, bad, words, what):
    """`bad` is refused with every one of `words` in the message, and the drawing is what it was before it."""
    rc, rr, so, se = run(setup + [WT_LOOK, bad, WT_LOOK], expect_ok=False)
    errs = errors(se)
    if len(errs) != 1:
        fail(f"{what}: refused with one message: {errs or se[-300:]}")
    low = errs[0].lower()
    missing = [w for w in words if w.lower() not in low]
    if missing:
        fail(f"{what}: the message says {missing}: {errs[0]}")
    looks = [r for r in rr if isinstance(r, dict) and 'wallTypes' in r]
    if len(looks) != 2 or looks[0] != looks[1]:
        fail(f"{what}: a refused step changes nothing")
    return errs[0]
