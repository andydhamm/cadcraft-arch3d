#!/usr/bin/env python3
# Marks as input. door {mark: "D112101"} on the interior wall places an interior swing door with two slab leaves,
# style 01; door {mark: "D012437"} on an exterior wall a half-glazed pair, style 37; window {mark: "W71301"} a bay with
# three panels; window {mark: "W30212"} a slider, style 12; garagedoor {mark: "D061601"} a one-piece garage door.
# Impossible marks are refused, each naming the digit (counted after the letter) and its field, and leave the drawing
# without an opening: D115101 (digit 3, leaves), D191101 (digit 2, operation), D111501 (digit 4, leaf: sectional on a
# swing door), D111100 (digit 5, style), D012101 on the interior wall (digit 1, location, naming the wall w4), an
# overhead mark on `door` (digit 2, use garagedoor), a swing mark on `garagedoor` (digit 2), W90201 (digit 1,
# operation), W14201 (digit 2, projection), W71201 (digit 3, sashes: a bay has 3), and a mark of the wrong length.
# A stub fails: a mark that is ignored (today `door` places its default door), a refusal that does not name the digit,
# a refused mark that still places something.
# needs: p31-opening-types, p31-marks, p31-cmd-type-params, p31-inspect-types
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

GOOD = [(cmd('door', {"wall": "w4", "offset": 2.0, "width": 1.4, "height": 2.1, "mark": "D112101"}), ('swing', 2, 'slab', 1), True),
        (cmd('door', {"wall": "w1", "offset": 2.0, "width": 1.4, "height": 2.1, "mark": "D012437"}), ('swing', 2, 'half-glazed', 37), True),
        (cmd('window', {"wall": "w0", "offset": 2.0, "width": 1.8, "height": 1.2, "sill": 0.9, "mark": "W71301"}), ('fixed', 'bay', 3, 1), False),
        (cmd('window', {"wall": "w3", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "mark": "W30212"}), ('slider', 'flat', 2, 12), False),
        (cmd('garagedoor', {"wall": "w2", "offset": 2.0, "width": 2.4, "height": 2.1, "mark": "D061601"}), ('overhead', 1, 'one-piece', 1), True)]
rr = ty_go(TY_SETUP + [g[0] for g in GOOD] + [TY_INSPECT], "placing by mark")
rows = ty_rows(rr)
for i, (c, fields, _) in enumerate(GOOD):
    row = rows.get(f"o{i}")
    if row is None:
        fail(f"{c} placed nothing: {sorted(rows)}")
    got = ty_fields(row, c)
    if tuple(got) != fields:
        fail(f"{c}: fields {fields}, got {tuple(got)}")
    want = json.loads(c.split(' ', 1)[1])['mark']
    if row.get('mark') != want:
        fail(f"{c}: reads back as mark {want}, got {row.get('mark')!r}")

DOOR4 = {"wall": "w4", "offset": 2.0, "width": 0.9, "height": 2.1}
WIN0 = {"wall": "w0", "offset": 2.0, "width": 1.8, "height": 1.2, "sill": 0.9}
BAD = [('door', DOOR4, 'D115101', ['digit 3', 'leaves']),
       ('door', DOOR4, 'D191101', ['digit 2', 'operation']),
       ('door', DOOR4, 'D111501', ['digit 4', 'leaf']),
       ('door', DOOR4, 'D111100', ['digit 5', 'style']),
       ('door', DOOR4, 'D012101', ['digit 1', 'location', 'w4']),
       ('door', DOOR4, 'D161501', ['digit 2', 'garagedoor']),
       ('garagedoor', {"wall": "w2", "offset": 2.0, "width": 2.4, "height": 2.1}, 'D011101', ['digit 2', 'operation']),
       ('window', WIN0, 'W90201', ['digit 1', 'operation']),
       ('window', WIN0, 'W14201', ['digit 2', 'projection']),
       ('window', WIN0, 'W71201', ['digit 3', 'sashes']),
       ('door', DOOR4, 'D11210', ['D11210', 'characters'])]
for kind, base, mark, words in BAD:
    bad = cmd(kind, dict(base, mark=mark))
    rc, rr, so, se = run(TY_SETUP + [bad, TY_INSPECT], expect_ok=False)
    if not was_refused(rc, se):
        fail(f"an impossible mark must be refused: {bad}")
    text = ' | '.join(errors(se)) or se[-600:]
    missing = [w for w in words if w.lower() not in text.lower()]
    if missing:
        fail(f"{bad}: the refusal names {words}, it lacks {missing}: {text}")
    left = ty_rows(rr)
    if left:
        fail(f"{bad} was refused but left openings behind: {sorted(left)}")
print(f"ok: {len(GOOD)} marks place their types and read back; {len(BAD)} impossible marks refused naming the digit")
print("PASS 10")
