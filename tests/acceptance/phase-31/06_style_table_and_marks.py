#!/usr/bin/env python3
# The exact style table: every built-in door, garage-door and window style name places an opening whose inspected type
# fields and mark are the table's (doors on an exterior wall carry location digit 0, on an interior wall 1; names whose
# leaves follow the width are placed at 0.9 m and 1.4 m), and every mark placed again with {mark} reads back the same
# fields and mark. (Cased openings have no placing command; phase 31's old-drawing check covers "cased".)
# A stub fails: no type fields; a field read from a word ("bay" in "bay" is fine, but "hinged double" must be 2 leaves
# from the table, a 1.4 m "pocket" 2 by the width rule, a 0.9 m "bifold" 1); a mark that does not read back.
# needs: p31-opening-types, p31-style-table, p31-marks, p31-cmd-type-params, p31-inspect-types
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

WALLS = [cmd('wall', {"points": [[0.0, 0.0], [34.0, 0.0]], "thickness": 0.2, "height": 2.6, "exterior": True}),     # w0
         cmd('wall', {"points": [[0.0, 6.0], [34.0, 6.0]], "thickness": 0.12, "height": 2.6, "exterior": False}),   # w1
         cmd('wall', {"points": [[0.0, 12.0], [40.0, 12.0]], "thickness": 0.2, "height": 2.6, "exterior": True}),   # w2
         cmd('wall', {"points": [[0.0, 18.0], [4.0, 18.0]], "type": "glass"})]                                     # w3
WIDE = {'hinged double', 'french', 'pocket double', 'bifold double', 'sliding'}

# (command, wall, offset, width, height, sill, style, expected fields, expected mark)
placements = []
for wall, ext in (('w0', True), ('w1', False)):
    slot = 1.2
    for name, (op, leaves, leaf) in TY_DOOR_TABLE.items():
        if name == 'shower':
            continue
        widths = [0.9, 1.4] if leaves == 'w' and op != 'dual-swing' else [1.4 if name in WIDE else 0.9]
        for w in widths:
            n = ty_leaves_by_width(op, w) if leaves == 'w' else leaves
            placements.append(('door', wall, slot, w, 2.1, None, name, (op, n, leaf, 1), ty_door_mark(ext, op, n, leaf)))
            slot += 1.8
op, n, leaf = TY_DOOR_TABLE['shower']
placements.append(('door', 'w3', 2.0, 0.7, 1.9, None, 'shower', (op, n, leaf, 1), ty_door_mark(False, op, n, leaf)))
slot = 1.5
for name, (op, n, leaf) in TY_GARAGE_TABLE.items():
    placements.append(('garagedoor', 'w2', slot, 2.4, 2.1, None, name, (op, n, leaf, 1), ty_door_mark(True, op, n, leaf)))
    slot += 3.0
slot = 10.0
for name, (op, proj, sashes) in TY_WINDOW_TABLE.items():
    if proj != 'flat':
        continue
    placements.append(('window', 'w2', slot, 1.2, 1.2, 0.9, name, (op, proj, sashes, 1), ty_window_mark(op, proj, sashes)))
    slot += 1.6
slot = 24.0
for name, (op, proj, sashes) in TY_WINDOW_TABLE.items():
    if proj == 'flat':
        continue
    placements.append(('window', 'w2', slot, 1.8, 1.2, 0.9, name, (op, proj, sashes, 1), ty_window_mark(op, proj, sashes)))
    slot += 4.0


def place(p, by_mark):
    kind, wall, off, w, h, sill, name, _, mark = p
    q = {"wall": wall, "offset": round(off, 3), "width": w, "height": h}
    if sill is not None:
        q["sill"] = sill
    if by_mark:
        q["mark"] = mark
    else:
        q["style"] = name
    return cmd(kind, q)


for by_mark in (False, True):
    what = 'placed by mark' if by_mark else 'placed by style name'
    rc, rr, so, se = run(WALLS + [place(p, by_mark) for p in placements] + [TY_INSPECT], expect_ok=False)
    if rc != 0 or errors(se):
        fail(f"every built-in style {what}: a table entry was refused (every name in the table, the appended "
             f"'... double' forms and the new names included, must place): {' | '.join(errors(se)) or se[-600:]}")
    rows = ty_rows(rr)
    if len(rows) != len(placements):
        fail(f"{what}: {len(placements)} openings, inspect lists {len(rows)}")
    for i, p in enumerate(placements):
        oid, name, fields, mark = f"o{i}", p[6], p[7], p[8]
        row = rows.get(oid)
        if row is None:
            fail(f"{what}: {oid} ({name}) is missing: {sorted(rows)}")
        got = ty_fields(row, f"{oid} {name} {what}")
        if tuple(got) != fields:
            fail(f"{oid} {p[0]} style {name!r} at {p[3]} m on {p[1]} ({what}): fields {fields}, got {tuple(got)}")
        if row.get('mark') != mark:
            fail(f"{oid} {p[0]} style {name!r} at {p[3]} m on {p[1]} ({what}): mark {mark}, got {row.get('mark')!r}")
        if row.get('exterior') is not (p[1] in ('w0', 'w2')):
            fail(f"{oid} on {p[1]}: exterior {p[1] in ('w0', 'w2')}, got {row.get('exterior')!r}")
    print(f"ok: {len(placements)} openings {what} have the table's fields and marks")
print("PASS 06")
