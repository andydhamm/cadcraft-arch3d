#!/usr/bin/env python3
# The net area of each layer with a door and a window in the wall, in a plain wall and in both parts of a two-part one, and
# layers in walls of other shapes: curved, up to a sloped ceiling, split by hand, and glass that becomes a wall of a type.
# By hand: the middle of a layer that lies n outside the wall's line is 4 + 2n long on the 4 m side of the house; the hole of
# the door is 1.02 x 2.22 m and that of the window 1.12 x 1.32 m from its sill, 0.6 m, up.
# A stub fails: openings taken off twice or in one part only, straight layers in a curve, a flat top under a slope.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

HOLES = [cmd('door', {"wall": "w1", "offset": 1.2, "width": 0.9, "height": 2.1}), cmd('window', {"wall": "w1", "offset": 3.0, "width": 1.0, "height": 1.2, "sill": 0.6})]
DOOR, WINDOW = 1.02 * 2.22, 1.12 * 1.32


def areas(cmds, part, what):
    return [l['netArea'] for l in wt_layers(wt_go(cmds + [WT_LOOK], what), 'w1', part)['layers']]


got = areas(WT_HOUSE + HOLES, None, "a door and a window")
for i, a in enumerate(got):
    near(a, (4 - (WT_AT[i] + WT_AT[i + 1])) * 2.4 - DOOR - WINDOW, WT_TOL, f"layer {i + 1} without the two holes")
BASE = [{"material": "brick", "thickness": 0.090, "function": "finish"}, {"material": "concrete", "thickness": 0.200, "function": "structure"}]
TWO = [cmd('walltype', {"name": "Base", "layers": BASE}), cmd('walltype', {"name": "On a base", "layers": WT_PARTITION, "below": {"type": "Base", "height": 0.9}}),
       cmd('wall', {"points": WT_RING, "closed": True, "type": "On a base", "exterior": True, "height": 2.4})]
low, high = (areas(TWO + HOLES, p, "a two-part wall") for p in ('below', 'above'))
for a, n in zip(low, (0.100, -0.045)):
    near(a, (4 + 2 * n) * 0.9 - 1.02 * 0.9 - 1.12 * 0.3, WT_TOL, "a layer of the lower part")
for a, n in zip(high, (0.0615, 0.0105, -0.0405)):
    near(a, (4 + 2 * n) * 1.5 - 1.02 * 1.32 - 1.12 * 1.02, WT_TOL, "a layer of the upper part")
print("ok: net areas, each opening once")

# Half a circle of radius 3 round [3, 0], drawn in chords: the first and the last point are half a millimetre inside at most.
rows = wt_go(WT_TYPES + [cmd('wall', {"points": [[0, 0], [6, 0]], "arc": {"through": [3, -3]}, "type": "Brick veneer", "exterior": True, "height": 2.4}), WT_LOOK], "a curve")
for b in wt_layers(rows, 'w0')['boundaries']:
    rs = [math.dist(p, (3, 0)) for line in b['lines'] for p in line]
    if len(rs) < 8 or max(rs) - min(rs) > 1e-3 or min(abs(max(rs) - 3 - n) for n in (b["offset"], -b["offset"])) > 1e-3:
        fail(f"boundary {b['boundary']} follows the curve: {len(rs)} points, {min(rs)} to {max(rs)}")
print("ok: a curved wall")

# A gable wall under the slopes of a roof: more than its 2.4 m, the same in every layer for its length.
SLOPE = [cmd('roomdetect', {}), cmd('roofauto', {"style": "gable", "pitch": 8}), cmd('room.edit', {"id": "r0", "flatCeiling": False})]
rows = wt_go(WT_HOUSE + SLOPE + [WT_LOOK], "a sloped ceiling")
tall = [w for w in ('w0', 'w1', 'w2', 'w3') if wt_layers(rows, w)['layers'][3]['netArea'] > (6 if w in ('w0', 'w2') else 4) * 2.4 * 1.1]
if len(tall) != 2:
    fail(f"two gable walls have layers up to the slope: {tall}")
print("ok: up to a sloped ceiling")

# Split by hand, both parts of a type; a type below is then refused, and the split stays.
SPLIT = WT_HOUSE + [cmd('wall.split', {"id": "w0", "height": 1.0, "upper": "Partition"})]
rows = wt_go(SPLIT + [WT_LOOK], "split by hand")
if (wt_layers(rows, 'w0', 'below')['type'], wt_layers(rows, 'w0', 'above')['type']) != ('Brick veneer', 'Partition'):
    fail("the two parts have the layers of their types")
near(wt_layers(rows, 'w0', 'below')['boundaries'][3]['offset'], wt_layers(rows, 'w0', 'above')['boundaries'][1]['offset'], WT_TOL, "studs over studs")
SPLIT += [cmd('walltype', {"name": "Base", "layers": [{"material": "concrete", "thickness": 0.35, "function": "structure"}]})]
wt_refused(SPLIT, cmd('walltype.edit', {"name": "Brick veneer", "below": {"type": "Base", "height": 0.5}}), ["w0", "split by hand"], "a type below a wall split by hand")
print("ok: split by hand")

rows = wt_go(WT_TYPES + [cmd('wall', {"points": [[0, 0], [6, 0]], "type": "glass"}), WT_LOOK, cmd('wall.edit', {"id": "w0", "type": "Brick veneer"}), WT_LOOK], "glass")
if reply_with(rows, 'wallLayers', 0)['wallLayers'] or len(wt_layers(rows, 'w0')['layers']) != 6:
    fail("glass has no layers, and a wall of the type has six")
print("ok: glass that becomes a wall")
print("PASS 13")
