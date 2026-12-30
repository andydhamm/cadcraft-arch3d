#!/usr/bin/env python3
# Drawings of the frame. In a house of two storeys with `framing {"enabled": true}` the plans, sections and elevations it
# had stay exactly as they were. `framing.plan` opens a plan of kind framing: studs filled in thin walls, headers dashed,
# joists as double lines on S-FRAM-FLOR, a size and a distance with an arrow along the joists, and one notice that nothing is
# calculated; no text lies over another. `section {"framing": true}` empties what has a frame and puts the cut members in it.
# `elevation {"wall", "framing": true}` draws one wall with a number under every stud. DXF has the pieces as lines and the
# sizes as text on their layers while those are on, and none while they are off.
# A stub fails: a plan that only changes its name, labels that say settings and not what is there, a section still solid,
# framing that shows in views nobody asked for it.
# needs: framing-drawings
import math, os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')).read())


def ring(level, height):
    return cmd('wall', {"points": [[0, 0], [9, 0], [9, 7], [0, 7]], "closed": True, "thickness": 0.2, "exterior": True, "height": height, "level": level})


HOUSE = [
    ring(0, 2.7),                                                                                        # w0 to w3
    cmd('wall', {"points": [[0, 4], [9, 4]], "thickness": 0.12, "exterior": False, "height": 2.7}),    # w4
    cmd('garagedoor', {"wall": "w0", "offset": 3.2, "width": 4.9, "height": 2.0}),                    # o0
    cmd('window', {"wall": "w0", "offset": 7.6, "width": 1.5, "height": 1.2, "sill": 0.9}),            # o1
    cmd('door', {"wall": "w4", "offset": 2.0, "width": 0.9, "height": 2.05}),                          # o2
    cmd('level', {"above": 0, "name": "Upper"}),
    ring("Upper", 2.7),                                                                                  # w5 to w8
    cmd('window', {"wall": "w5", "offset": 4.5, "width": 1.5, "height": 1.2, "sill": 0.9}),            # o3
    cmd('roomdetect', {"level": 0}), cmd('roomdetect', {"level": 1}),
    cmd('roofauto', {"level": "Upper", "style": "gable", "pitch": 6, "walls": [{"wall": "w6", "roof": "gable"}, {"wall": "w8", "roof": "gable"}]}),
    cmd('section', {"from": [7.6, 9], "to": [7.6, -2]}),                                              # v0
    cmd('elevation', {"side": "south"}),                                                                # v1
]
ON = cmd('framing', {"enabled": True})
FLOOR = [cmd('arch.inspect', {"plan": "Floor Plan", "views": True})]


def ok(cmds, what, **more):
    rc, rr, so, se = run(cmds, expect_ok=False, **more)
    if rc != 0 or errors(se):
        fail(f"{what}: refused: {' | '.join(errors(se)[:3]) or se[-400:]}")
    return rr


def width(text, height):
    # Wide enough for every letter of the drafting font.
    return len(text) * height


def boxes(labels):
    """Each label with its box, a little smaller than the letters: (text, x0, y0, x1, y1) for texts along x or y."""
    out = []
    for l in labels:
        w, h = 0.75 * width(l['text'], l['height']) / 2, 0.9 * l['height'] / 2
        c, s = abs(math.cos(l['rotation'])), abs(math.sin(l['rotation']))
        if min(c, s) > 1e-6:
            fail(f"a text of a square house lies along it: {l}")
        x, y = (w, h) if s < 0.5 else (h, w)
        out.append((l['text'], l['at'][0] - x, l['at'][1] - y, l['at'][0] + x, l['at'][1] + y))
    return out


def expect_apart(labels, what):
    b = boxes(labels)
    for i, p in enumerate(b):
        for q in b[i + 1:]:
            if p[1] < q[3] and q[1] < p[3] and p[2] < q[4] and q[2] < p[4]:
                fail(f"{what}: {p[0]!r} is printed over {q[0]!r}")


# 1. What was there stays as it was.
before = reply_with(ok(HOUSE + FLOOR, "a house"), 'plan')
after = reply_with(ok(HOUSE + [ON] + FLOOR, "a house with a frame"), 'plan')
shown = reply_with(ok(HOUSE + [cmd('framing', {"show": "house"})] + FLOOR, "a frame shown in 3D"), 'plan')


def drawn(v):
    return {k: v[k] for k in ('lines', 'rings', 'dims', 'labels', 'patterns', 'indicators', 'extent')}


for other, what in ((after, "with a frame"), (shown, "with its frame shown in 3D")):
    if other['plan'] != before['plan'] or [drawn(v) for v in other['views']] != [drawn(v) for v in before['views']]:
        fail(f"the floor plan, the section and the elevation of a house {what} are those it had")
print("ok: plans and views without framing stay as they were, whatever the switch says")

# 2. The framing plan.
rr = ok(HOUSE + [cmd('framing', {"enabled": True, "joistSpacing": 0.45}), cmd('framing.plan', {"level": 0}), cmd('arch.inspect', {"plan": True, "framing": True, "members": True})],
        "the framing plan")
opened, got = reply_with(rr, 'planView'), reply_with(rr, 'plan')
plan, members = got['plan'], got['framing']['memberList']
if (opened['kind'], plan['kind'], plan['level']) != ('framing', 'framing', 0):
    fail(f"framing.plan opens a plan of kind framing at its level: {opened}")
lines = {}
for l in plan['lines']:
    lines.setdefault(l['kind'], []).append(l)
heads = lines.get('header', [])
if len(plan['fills']) < 60 or not all(f['layer'] == 'S-FRAM-WALL' for f in plan['fills']) or not heads or not all(h['dashed'] for h in heads):
    fail(f"studs are filled on S-FRAM-WALL and headers dashed: {len(plan['fills'])} fills, {len(heads)} header lines")
if not all(l['layer'] == 'S-FRAM-FLOR' and not l['dashed'] for l in lines.get('joist', [])) or len(lines.get('joist', [])) < 40:
    fail("joists are double lines on S-FRAM-FLOR")
if 'plate' in lines or 'rafter' in lines:
    fail(f"plates and the rafters of the roof are not in the plan of a floor: {sorted(lines)}")
sizes = [l['text'] for l in plan['labels'] if l['kind'] == 'frameSize']
joist = next(m['size'] for m in members if m['role'] == 'joist')
fields = [t for t in sizes if '@' in t]
if not fields or not all(joist in t and t.endswith('@ 450') for t in fields):
    fail(f"the joists' label says what lies there, {joist} 450 apart: {sizes}")
if not any('LVL' in t and t.startswith('(3)') for t in sizes) or '(2) 2x10' not in sizes:
    fail(f"each header has its size: three LVL over the garage door, two 2x10 over the window: {sizes}")
along = max(lines['joist'], key=lambda l: l['length'])
arrow = max(lines.get('spanArrow', [{"length": 0}]), key=lambda l: l['length'])
if arrow['length'] < 0.8 or abs((arrow['b'][0] - arrow['a'][0]) * (along['b'][1] - along['a'][1]) - (arrow['b'][1] - arrow['a'][1]) * (along['b'][0] - along['a'][0])) > 1e-6:
    fail(f"an arrow lies along the joists: {arrow}")
notices = [l['text'] for l in plan['labels'] if l['text'] == "Drawing aid. Sizes are not calculated."]
if len(notices) != 1:
    fail(f"the plan says once that nothing is calculated: {[l['text'] for l in plan['labels']]}")
expect_apart(plan['labels'], "the framing plan")
roof = reply_with(ok(HOUSE + [ON, cmd('framing.plan', {"roof": True}), cmd('arch.inspect', {"plan": True})], "the roof framing plan"), 'plan')['plan']
if not any(l['kind'] == 'rafter' and l['layer'] == 'S-FRAM-ROOF' for l in roof['lines']) or roof['fills'] or any(l['kind'] == 'joist' and l['layer'] == 'S-FRAM-FLOR' for l in roof['lines']):
    fail("the plan of the roofs has their rafters, no studs and no floor joists")
expect_apart(roof['labels'], "the roof framing plan")
level = reply_with(ok(HOUSE + [ON, cmd('framing.plan', {"roof": True, "level": "Upper"}), cmd('arch.inspect', {"plan": True})], "the roofs of a level"), 'plan')['plan']
if [l for l in level['lines'] if l['layer'] == 'S-FRAM-ROOF'] != [l for l in roof['lines'] if l['layer'] == 'S-FRAM-ROOF']:
    fail("the plan of the roofs of the one level that has any is the same")
print("ok: the framing plan has studs, headers, joists, sizes that say what is there, an arrow and one notice")

# 3. A section with its frame.
rr = ok(HOUSE + [ON, cmd('view.edit', {"id": "v0", "framing": True}), cmd('arch.inspect', {"views": True})], "a section with framing")
cut, plain = by_id(reply_with(rr, 'views')['views'], 'v0', 'the views'), by_id(before['views'], 'v0', 'the views')
inside = [r for r in cut['rings'] if r['material'].startswith('frame-')]
if len(inside) < 8 or not all(r['hollow'] for r in inside) or any(r['kind'] == 'wall' and not r['hollow'] for r in cut['rings']):
    fail(f"the walls are outlines with the cut members inside: {len(inside)} members, {[r['material'] for r in cut['rings'] if not r['hollow']][:5]}")
# As large as without its frame, but for the notice under it: a line of 2.5 mm of text at 1:50.
low = plain['extent'][1] - 0.25
said = [l for l in cut['labels'] if l['text'] == "Drawing aid. Sizes are not calculated."]
if len(said) != 1 or any('calculated' in l['text'] for l in plain['labels']):
    fail("the section with its frame says once that nothing is calculated, the other one does not")
same = [cut['extent'][k] == plain['extent'][k] for k in (0, 2, 3)] + [abs(cut['extent'][1] - low) < 1e-6]
if any(r['hollow'] for r in plain['rings']) or not all(same):
    fail("the same section, and without framing it is solid")
print("ok: a section with framing shows the cut members inside the outline of the finish")

# 4. The drawing of a wall.
rr = ok(HOUSE + [ON, cmd('elevation', {"wall": "w0", "framing": True}), cmd('arch.inspect', {"views": True, "framing": True, "members": True})], "the drawing of a wall")
got = reply_with(rr, 'views')
v = by_id(got['views'], 'v2', 'the views')
uprights = {m['id'].split('#')[0] for m in got['framing']['memberList'] if m['id'].startswith('w0/') and m['role'] in ('stud', 'corner', 'backing')}
numbers = sorted(int(l['text']) for l in v['labels'] if l['text'].isdigit())
if len(numbers) < len(uprights) - 2 or numbers[0] > 60 or not 8800 < numbers[-1] < 9200 or len(set(numbers)) != len(numbers):
    fail(f"each stud has its distance from the left end once: {numbers} for {len(uprights)} studs")
texts = ' | '.join(l['text'] for l in v['labels'])
for want in ("Studs 2x6 @ 406", "(3) LVL 1-3/4x11-7/8", "(2) 2x10", "hole 4980 x", "Drawing aid. Sizes are not calculated."):
    if want not in texts:
        fail(f"the drawing says {want!r}: {texts}")
expect_apart(v['labels'], "the drawing of a wall")
for bad_cmd, says in ((cmd('elevation', {"wall": "w0"}), 'framing: true'), (cmd('elevation', {"wall": "w0", "framing": True, "look": [1, 0]}), 'along the wall'),
                      (cmd('framing.walls', {}), 'ids'), (cmd('framing.plan', {"level": 7}), 'level')):
    rc, rr, so, se = run(HOUSE + [ON, bad_cmd], expect_ok=False)
    if not was_refused(rc, se) or says not in se:
        fail(f"{bad_cmd} is refused and the message says {says}: {se[-300:]}")
print("ok: the drawing of a wall has its header, its holes and a number under every stud, none over another")

# A gable wall has one plate at its foot, however high its header; a wall that is deleted leaves no drawing of the house.
rr = ok(HOUSE + [ON, cmd('window', {"wall": "w6", "offset": 3.0, "width": 1.5, "height": 1.8, "sill": 0.9}), cmd('framing.walls', {"ids": ["w0", "w6"]}),
                 cmd('wall.delete', {"id": "w0"}), cmd('arch.inspect', {"views": True})], "a gable wall and one that goes")
got = reply_with(rr, 'views')['views']
gone, gable = by_id(got, 'v2', 'the views'), by_id(got, 'v3', 'the views')
if 'w0 is gone' not in (gone['error'] or '') or gone['lines'] or len(gone['labels']) != 1:
    fail(f"the drawing of a deleted wall says that it is gone: {gone['error']}, {gone['labels']}")
if not any(l['text'] == "Plates 2x6: 1 below, 2 above" for l in gable['labels']):
    fail(f"one plate below and two above: {[l['text'] for l in gable['labels'] if 'Plate' in l['text']]}")
print("ok: a gable wall says how many plates it has; the drawing of a deleted wall says that it is gone")

# 5. Files: a sheet, and DXF with the layers that are on.
with tempfile.TemporaryDirectory() as tmp:
    pdf, on, off = (os.path.join(tmp, n) for n in ('set.pdf', 'on.dxf', 'off.dxf'))
    ok(HOUSE + [ON, cmd('framing.walls', {"ids": ["w0", "w6"]}), cmd('framing.plan', {"level": 0}),
                cmd('sheet', {"name": "Framing", "views": [{"view": opened['planView'], "scale": 100}, {"view": "v2", "scale": 100}, {"view": "v3", "scale": 100}]}),
                cmd('plot', {"sheets": "all", "path": pdf}), cmd('export', {"path": on}),
                cmd('planview.open', {"name": "Floor Plan"}), cmd('export', {"path": off})], "a sheet and two files")
    if os.path.getsize(pdf) < 5000:
        fail("the sheet has its views")

    def entities(path):
        """(kind, layer) of every entity of a DXF file, with the texts beside them."""
        rows = open(path, encoding='utf-8', errors='replace').read().split('\n')
        pairs = [(rows[i].strip(), rows[i + 1].strip()) for i in range(0, len(rows) - 1, 2)]
        start = next(i for i, p in enumerate(pairs) if p == ('2', 'ENTITIES'))
        out, kind, layer, text = [], None, None, None
        for code, value in pairs[start + 1:]:
            if code == '0':
                out.append((kind, layer, text))
                kind, layer, text = value, None, None
                if value == 'ENDSEC':
                    break
            elif code == '8':
                layer = value
            elif code == '1':
                text = value
        return out
    e = entities(on)
    count = lambda kind, layer: sum(1 for k, l, t in e if (k, l) == (kind, layer))
    if count('LINE', 'S-FRAM-FLOR') < 40 or count('LINE', 'S-FRAM-WALL') < 8 or count('LWPOLYLINE', 'S-FRAM-WALL') < 60:
        fail("the DXF has joists and headers as lines and studs as outlines on their layers")
    if not any(t and '@ 4' in t for k, l, t in e if l == 'S-FRAM-IDEN'):
        fail("the DXF has the sizes as text")
    if any((l or '').startswith('S-FRAM') for k, l, t in entities(off)):
        fail("a floor plan's DXF has nothing of the frame")
print("ok: a sheet takes the drawings; DXF has the pieces that are shown")

said = json.dumps([plan, roof, v]).lower().replace("sizes are not calculated", "")
for word in ('safe', 'strong', 'calculated', 'engineered', 'passes'):
    if word in said:
        fail(f"a drawing says {word!r}")
print("PASS")
