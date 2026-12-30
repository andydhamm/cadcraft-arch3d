#!/usr/bin/env python3
# THE NUMBERS of the phase. A type of six layers is 0.318 m thick, and each line between its layers is where it was worked
# out by hand, to 1e-6 m: at the four corners of a 6 x 4 house the lines meet each other; where a partition runs into the
# house its studs go on to the studs of the outside wall, through the drywall and the insulation, and its boards stop at the
# drywall; where two partitions cross, the first one's studs run through, the other one's stop against them, and the boards
# go round the four corners. Each layer has its outline too, and together they fill the wall once.
# A stub fails: lines drawn from end to end, a mitre through unlike layers, a layer twice in one place.
import math, os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

CROSS = [cmd('wall', {"points": [[3, 0], [3, 4]], "type": "Partition", "exterior": False, "height": 2.4}),     # w4
         cmd('wall', {"points": [[0, 2], [6, 2]], "type": "Partition", "exterior": False, "height": 2.4})]     # w5, across it

# 1. The total, and the corners.
rr = wt_go(WT_HOUSE + [WT_LOOK], "a house of six layers")
t = wt_type(rr, "Brick veneer")
near(t['thickness'], WT_SUM, WT_TOL, "the six layers together")
if t['mainLayer'] != 4 or [l['layer'] for l in t['layers']] != [1, 2, 3, 4, 5, 6]:
    fail(f"the studs, layer 4, are the main layer: {t}")
for w in ('w0', 'w1', 'w2', 'w3'):
    near(wt_wall(rr, w)['thickness'], WT_SUM, WT_TOL, f"{w} is as thick as its type")
south, east = wt_layers(rr, 'w0'), wt_layers(rr, 'w1')
for k, n in enumerate(WT_AT):
    near(wt_boundary(south, k)['offset'], n, WT_TOL, f"boundary {k}")
    wt_same_lines(wt_boundary(south, k)['lines'], [[[n, n], [6 - n, n]]], f"w0, boundary {k}, between two corners")
    wt_same_lines(wt_boundary(east, k)['lines'], [[[6 - n, n], [6 - n, 4 - n]]], f"w1, boundary {k}, between two corners")
print("ok: 0.318 m, and seven lines that meet at each corner")

# 2. A T.
rr = wt_go(WT_HOUSE + CROSS[:1] + [WT_LOOK], "a partition in it")
south, stem = wt_layers(rr, 'w0'), wt_layers(rr, 'w4')
S, B = 0.0445, 0.0575                                       # half of its studs, half of it with its boards
for k in (0, 1, 2, 3, 4):
    n = WT_AT[k]
    wt_same_lines(wt_boundary(south, k)['lines'], [[[n, n], [6 - n, n]]], f"w0, boundary {k}, goes on past the T")
for k in (5, 6):
    n = WT_AT[k]
    wt_same_lines(wt_boundary(south, k)['lines'], [[[n, n], [3 - S, n]], [[3 + S, n], [6 - n, n]]], f"w0, boundary {k}, lets the studs in")
for k, x, y in ((0, 3 + B, 0.159), (1, 3 + S, 0.108), (2, 3 - S, 0.108), (3, 3 - B, 0.159)):
    wt_same_lines(wt_boundary(stem, k)['lines'], [[[x, y], [x, 4 - y]]], f"w4, boundary {k}, from wall to wall")
print("ok: at a T the studs meet the studs and the boards meet the drywall")

# 3. A crossing.
rr = wt_go(WT_HOUSE + CROSS + [WT_LOOK], "two partitions that cross")
first, second = wt_layers(rr, 'w4'), wt_layers(rr, 'w5')
for k, x in ((1, 3 + S), (2, 3 - S)):
    wt_same_lines(wt_boundary(first, k)['lines'], [[[x, 0.108], [x, 3.892]]], f"w4, boundary {k}, runs through the crossing")
for k, x in ((0, 3 + B), (3, 3 - B)):
    wt_same_lines(wt_boundary(first, k)['lines'], [[[x, 0.159], [x, 2 - S]], [[x, 2 + S], [x, 3.841]]], f"w4, boundary {k}, lets the studs of w5 in")
for k, y in ((1, 2 - S), (2, 2 + S)):
    wt_same_lines(wt_boundary(second, k)['lines'], [[[0.108, y], [3 - S, y]], [[3 + S, y], [5.892, y]]], f"w5, boundary {k}, stops at the studs of w4")
for k, y in ((0, 2 - B), (3, 2 + B)):
    wt_same_lines(wt_boundary(second, k)['lines'], [[[0.159, y], [3 - B, y]], [[3 + B, y], [5.841, y]]], f"w5, boundary {k}, stops at the boards of w4")
print("ok: at a crossing one wall's studs run through and the boards go round the corners")


# 4. The outlines fill each wall once: their areas together are the plan of the walls.
def area(p):
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(p, p[1:] + p[:1]))) / 2


rows = reply_with(rr, 'wallLayers')['wallLayers']
total = sum(area(p) for w in rows for l in w['layers'] for p in l['polygons'])
ring = 6.318 * 4.318 - 5.682 * 3.682
inside = 2 * B * 3.682 + 2 * B * 5.682 - (2 * B) ** 2
near(total, ring + inside, 1e-6, "all layers together cover the plan of the walls once")
# As it is printed: fitted to an A3 sheet the lines of every layer are there, and no line goes across a corner; at 1:1000 a
# wall is a surface as any other.
import re, tempfile
out = tempfile.mkdtemp()
big, small = (os.path.join(out, n) for n in ('big.svg', 'small.svg'))
page = {"output": "svg", "width": 420, "height": 297}
plain = [dict(l, fill='none') for l in WT_VENEER]
wt_go(WT_HOUSE + [cmd('walltype.edit', {"name": "Brick veneer", "layers": plain}), cmd('plot', dict(page, path=big)), cmd('plot', dict(page, path=small, fit=False, scale=1))], "printing")
lines = [[tuple(map(float, p.split(','))) for p in pts.split()] for pts in re.findall(r'<polyline[^>]*points="([^"]*)"', open(big).read())]
runs = [(a, b) for l in lines for a, b in zip(l, l[1:]) if math.dist(a, b) > 1]
if any(min(abs(a[0] - b[0]), abs(a[1] - b[1])) > 1e-5 for a, b in runs):
    fail("a line goes across a corner")
level = sorted({round(a[1], 4) for a, b in runs if abs(a[1] - b[1]) < 1e-6})
gaps = [b - a for a, b in zip(level, level[1:])]
if len(level) != 14 or any(abs(g - l['thickness']) > 2e-4 for g, l in zip(gaps, WT_VENEER)):
    fail(f"the printed plan has the seven lines of six layers on each side: {level}")
if '<path' not in open(small).read() or len(re.findall('<polyline', open(small).read())) > 4:
    fail("at 1:1000 the walls are solid")
print("PASS 01")
