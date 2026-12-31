#!/usr/bin/env python3
# A1: a legend of the electrical and plan symbols a plan view really shows, each once. Two single-pole switches, a three-way
# switch, an outlet and a ceiling light in a house with a door and a window give one row a kind and no other, always in the
# same order. The last three-way switch deleted, its row is gone from the table without another command; undo brings it back.
# In the DXF the lines in a row's cell are those of the symbol in the plan, evenly scaled. A view that hides the electrical
# layers has no electrical row. The legend goes on a sheet, comes back from the file with its symbols, and exports its codes.
# A stub fails: a fixed list of all symbols, a row for each device, a table that only follows after `schedule.edit`, names
# without lines, lines that are not the plan's.
# needs: a1-legend
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p45lib.inc')).read())

HOUSE = [
    cmd('wall', {"points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": True, "thickness": 0.2, "exterior": True, "height": 2.7}),
    cmd('roomdetect', {}),
    cmd('door', {"wall": "w0", "offset": 1.5, "width": 0.9, "height": 2.05}),
    cmd('window', {"wall": "w2", "offset": 4.0, "width": 1.2, "height": 1.2, "sill": 0.9}),
    cmd('switch', {"kind": "single-pole", "wall": "w0", "offset": 3.0, "side": "left"}),      # el0
    cmd('switch', {"kind": "three-way", "wall": "w0", "offset": 5.0, "side": "left"}),        # el1
    cmd('outlet', {"kind": "duplex", "wall": "w0", "offset": 6.0, "side": "left"}),           # el2
    cmd('switch', {"kind": "single-pole", "wall": "w1", "offset": 3.0, "side": "left"}),      # el3
    cmd('lightfixture', {"type": "Surface ceiling fixture", "at": [4, 3]}),
]
LOOK = cmd('arch.inspect', {"schedules": True})
ALL = cmd('schedule', {"kind": "legend", "view": "all", "at": [12, 6], "columns": ["symbol", "code", "name", "count"]})
WANT = ['Duplex outlet', 'Single-pole switch', 'Three-way switch', 'Ceiling light', 'Hinged door', 'Window']


def rows(reply):
    found = objects_named(reply, 'schedules', 'schedules')
    if len(found) != 1:
        fail(f"one schedule expected: {json.dumps(found)[:300]}")
    return found[0]['rows']


def names(rr):
    return [r['cells'][2] for r in rr]


# 1. One row a kind, none other, in a fixed order.
rr = st_ok(HOUSE + [ALL, LOOK], "the legend")
got = rows(rr[-1])
if names(got) != WANT:
    fail(f"the rows are {WANT}: {names(got)}")
if [r['cells'][3] for r in got] != ['1', '2', '1', '1', '1', '1']:
    fail(f"the counts are 1, 2, 1, 1, 1, 1: {[r['cells'] for r in got]}")
if any(not r.get('symbol') for r in got):
    fail("a row has no drawn symbol")
moved = HOUSE[:4] + [HOUSE[7], HOUSE[8], HOUSE[6], HOUSE[5], HOUSE[4]]
if names(rows(st_ok(moved + [ALL, LOOK], "the house made in another order")[-1])) != WANT:
    fail("the order of the rows goes by the order the devices were placed in")
print("ok: one row for each symbol, always in the same order")

# 2. The last three-way switch goes, and with it its row; the second single-pole switch leaves one.
gone = st_ok(HOUSE + [ALL, cmd('electrical.delete', {"id": "el1"}), LOOK, cmd('electrical.delete', {"id": "el3"}), LOOK, 'undo', 'undo', LOOK],
             "deleting switches")
looks = [r for r in gone if isinstance(r, dict) and 'schedules' in json.dumps(r)[:4000] and objects_named(r, 'schedules', 'schedules')]
a, b, c = [rows(r) for r in looks[-3:]]
if names(a) != [n for n in WANT if n != 'Three-way switch']:
    fail(f"the row of the last three-way switch stayed: {names(a)}")
if names(b) != names(a) or b[1]['cells'][3] != '1':
    fail(f"one of two single-pole switches gone: its row stays, with 1: {[r['cells'] for r in b]}")
if names(c) != WANT:
    fail(f"undo brings the row back: {names(c)}")
print("ok: the last switch takes its row along, undo brings it back")


# 3. In the file: the table's cells and lines. The TABLE itself (not only what inspect works out) has followed.
def segments(records):
    """Line segments of LINE and LWPOLYLINE records."""
    out = []
    for kind, codes in records:
        if kind == 'LINE':
            v = {c: float(x) for c, x in codes if c in (10, 20, 11, 21)}
            out.append(((v[10], v[20]), (v[11], v[21])))
        elif kind == 'LWPOLYLINE':
            xs, ys = [float(x) for c, x in codes if c == 10], [float(x) for c, x in codes if c == 20]
            pts = list(zip(xs, ys))
            if any(c == 70 and int(x) & 1 for c, x in codes):
                pts.append(pts[0])
            out += list(zip(pts, pts[1:]))
    return out


def length(s):
    return math.dist(*s)


with tempfile.TemporaryDirectory() as tmp:
    path = os.path.join(tmp, 'legend.dxf')
    st_ok(HOUSE + [cmd('electrical.delete', {"id": "el3"}), ALL, cmd('electrical.delete', {"id": "el1"})], "saving", save=path)
    ents = st_entities(st_dxf(path))
    texts = [x for k, codes in ents if k == 'ACAD_TABLE' for c, x in codes if c in (1, 302)]
    if 'S' not in texts or 'S3' in texts or 'Three-way switch' in texts:
        fail(f"the table in the file has the code S and nothing of the three-way switch: {texts}")
    # The block the table is drawn with, from BLOCK to ENDBLK.
    blocks, cur = {}, None
    for kind, codes in ents:
        if kind == 'BLOCK':
            cur = next(x for c, x in codes if c == 2)
            blocks[cur] = []
        elif kind == 'ENDBLK':
            cur = None
        elif cur:
            blocks[cur].append((kind, codes))
    drawn = [b for n, b in blocks.items() if n.upper().startswith('*T')]
    if len(drawn) != 1:
        fail(f"one table block expected: {list(blocks)}")
    # The switch in the plan: el0 on w0, with the wall below it.
    plan = [r for r in ents if r[0] == 'LWPOLYLINE' and any(c == 8 and x.startswith('E-') for c, x in r[1])]
    near_el0 = [s for s in segments(plan) if all(2.6 < p[0] < 3.4 and 0 < p[1] < 0.6 for p in s)]
    if len(near_el0) < 20:
        fail(f"the switch in the plan has {len(near_el0)} segments")
    table = segments(drawn[0])
    lens = sorted(length(s) for s in near_el0)
    row = next(r for r in rows(st_ok([LOOK], "reading the file", file=path)[-1]) if r['number'] == 'S')
    inspect_lens = sorted(math.dist(a, b) for l in row['symbol'] for a, b in zip(l, l[1:]))
    if len(inspect_lens) != len(lens) or any(abs(a - b) > 1e-6 for a, b in zip(lens, inspect_lens)):
        fail("the row's symbol does not have the lines of the switch in the plan")
    # In the table the same segments are there, moved and evenly scaled: take the scale from one segment and match every one.
    cells = [s for s in table if length(s) < 1.0]
    hit = False
    for s in cells:                                  # one segment of the table against the longest of the plan
        big = max(near_el0, key=length)
        k = length(s) / length(big)
        dx, dy = s[0][0] - big[0][0] * k, s[0][1] - big[0][1] * k
        want = [((a[0] * k + dx, a[1] * k + dy), (b[0] * k + dx, b[1] * k + dy)) for a, b in near_el0]
        if all(any(math.dist(w[0], t[0]) < 1e-5 and math.dist(w[1], t[1]) < 1e-5 for t in cells) for w in want):
            hit, scale = True, k
            break
    if not hit:
        fail("the table's block has no copy of the switch's lines")
    print(f"ok: the symbol in the table is the plan's, {scale:.3f} times as large")

    # 4. Read back, the table is drawn as before: the block written again has the same segments.
    again = os.path.join(tmp, 'again.dxf')
    st_ok([LOOK], "opening and saving", file=path, save=again)
    ents2, blocks2, cur = st_entities(st_dxf(again)), [], False
    for kind, codes in ents2:
        if kind == 'BLOCK':
            cur = next(x for c, x in codes if c == 2).upper().startswith('*T')
        elif kind == 'ENDBLK':
            cur = False
        elif cur:
            blocks2.append((kind, codes))
    if len(segments(blocks2)) != len(table):
        fail(f"read back, the legend has {len(segments(blocks2))} segments, before {len(table)}")
    print("ok: the symbols are still there after saving and opening")

# 5. By view: Floor Plan hides E-*, Electrical shows it; on a sheet the legend is a schedule like the others.
fp = st_ok(HOUSE + [cmd('schedule', {"kind": "legend", "view": "Floor Plan"}), LOOK], "the legend of Floor Plan")
if names([{'cells': ['', '', *r['cells'][1:]]} for r in rows(fp[-1])]) != ['Hinged door', 'Window']:
    fail(f"Floor Plan hides the electrical layers: {[r['cells'] for r in rows(fp[-1])]}")
st_refused(HOUSE + [cmd('schedule', {"kind": "legend", "view": "Floor Plan"})], cmd('planview.delete', {"name": "Floor Plan"}),
           "deleting the plan view of a legend", say=['Legend', 'Floor Plan'])
rn = st_ok(HOUSE + [cmd('schedule', {"kind": "legend", "view": "Floor Plan"}), cmd('planview.edit', {"name": "Floor Plan", "rename": "Ground"}), LOOK], "renaming")
if objects_named(rn[-1], 'schedules', 'schedules')[0].get('view') != 'Ground':
    fail("the legend follows its view's new name")
sh = st_ok(HOUSE + [ALL, cmd('sheet', {"name": "E1", "views": [{"view": "Electrical", "scale": 50}, {"view": "sc0", "scale": 50}]}),
                    cmd('arch.inspect', {"sheets": True}), cmd('electrical.delete', {"id": "el1"}), cmd('arch.inspect', {"sheets": True})], "a legend on a sheet")
size = lambda r: next(v for v in objects_named(r, 'sheets', 'sheets')[0]['views'] if v['source']['kind'] == 'schedule')['size']
if not size(sh[-1])[1] < size(sh[-3])[1] - 1:
    fail(f"the sheet's window on the legend shrinks with it: {size(sh[-3])} then {size(sh[-1])}")
print("ok: a legend goes by its view, keeps to it, and stands on a sheet")

# 6. Refusals.
st_refused(HOUSE, cmd('schedule', {"kind": "legend", "view": "Nowhere"}), "a view that does not exist", say=['Nowhere', 'Floor Plan'])
st_refused([cmd('wall', {"points": [[0, 0], [4, 0]]})], cmd('schedule', {"kind": "legend"}), "a plan without a symbol", say=['no electrical or plan symbol'])
for bad in (7, "", [], {"a": 1}, True):
    st_refused(HOUSE, cmd('schedule', {"kind": "legend", "view": bad}), f"view {bad!r}")
st_refused(HOUSE, cmd('schedule', {"kind": "door", "view": "Floor Plan"}), "a view for a door schedule", say=['legend'])
st_refused(HOUSE, cmd('schedule', {"kind": "legend", "columns": ["width"]}), "a column a legend has not", say=['width'])
st_refused(HOUSE + [ALL], cmd('schedule.edit', {"id": "sc0", "view": "Nowhere"}), "another view that does not exist", say=['Nowhere'])
st_refused(HOUSE + [ALL, cmd('sheet', {"name": "E1", "views": [{"view": "sc0", "scale": 50}]}), cmd('sheet.delete', {"name": "E1"})],
           cmd('sheet.edit', {"name": "E1", "add": [{"view": "sc0"}]}), "a legend on a deleted sheet", say=['E1'])
print("PASS")
