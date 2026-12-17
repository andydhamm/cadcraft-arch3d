#!/usr/bin/env python3
# Elevation swing lines come from the type fields, never from words. On the south wall of a 16 x 4 room, placed by
# field params and labels so that no style name tells the answer:
#   a 1.0 m door with operation swing and leaves 2 (below the 1.2 m width rule)      -> 2 triangles
#   a 1.4 m hinged door (leaves follow the width)                                    -> 2 triangles
#   a 0.9 m swing door with leaves 1 and the label "double"                          -> 1 triangle
#   a casement window labelled "double"                                              -> 1 triangle
#   an awning window                                                                 -> 1 triangle, apex at its head
#   a window with operation hopper and sashes 1 (no style)                           -> 1 triangle, apex at its sill
#   a window with operation double-hung (no style)                                   -> none
#   a pocket door and a bifold door with leaves 2 (below their width rules)          -> none
# Each opening's inspect row first shows its operation, leaves/sashes, label and mark.
# A stub fails: no type fields or marks; a count of triangles still read from words or from the width; an awning or
# hopper apex on the wrong rail.
# needs: p31-opening-types, p31-style-table, p31-marks, p31-cmd-type-params, p31-inspect-types, p31-elevation-from-type
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

W = {"wall": "w0"}
SET = room_cmds(0.0, 0.0, 16.0, 4.0) + [
    cmd('door', dict(W, offset=1.0, width=1.0, height=2.1, operation='swing', leaves=2)),                    # o0
    cmd('door', dict(W, offset=2.7, width=1.4, height=2.1, style='hinged')),                                 # o1
    cmd('door', dict(W, offset=4.4, width=0.9, height=2.1, operation='swing', leaves=1, label='double')),    # o2
    cmd('window', dict(W, offset=6.1, width=0.9, height=1.2, sill=0.9, style='casement', label='double')),   # o3
    cmd('window', dict(W, offset=7.8, width=0.9, height=0.6, sill=1.4, style='awning')),                     # o4
    cmd('window', dict(W, offset=9.5, width=0.9, height=0.6, sill=0.6, operation='hopper', sashes=1)),                 # o5
    cmd('window', dict(W, offset=11.2, width=0.9, height=1.2, sill=0.9, operation='double-hung')),           # o6
    cmd('door', dict(W, offset=12.9, width=1.0, height=2.1, operation='pocket', leaves=2)),                  # o7
    cmd('door', dict(W, offset=14.6, width=0.8, height=2.1, operation='bifold', leaves=2)),                   # o8
]
INSPECT = cmd('arch.inspect', {"walls": True, "levels": True, "openings": True, "views": True})
rr = ty_go(SET + [cmd('elevation', {"side": "south", "dimensions": False}), INSPECT], "the typed openings and the south elevation")
rows = ty_rows(rr)
# id: (fields, label, triangles, apex rail)
WANT = {'o0': (('swing', 2, 'slab', 1), None, 2, None), 'o1': (('swing', 2, 'slab', 1), None, 2, None),
        'o2': (('swing', 1, 'slab', 1), 'double', 1, None), 'o3': (('casement', 'flat', 1, 1), 'double', 1, None),
        'o4': (('awning', 'flat', 1, 1), None, 1, 'head'), 'o5': (('hopper', 'flat', 1, 1), None, 1, 'sill'),
        'o6': (('double-hung', 'flat', 2, 1), None, 0, None), 'o7': (('pocket', 2, 'slab', 1), None, 0, None),
        'o8': (('bifold', 2, 'slab', 1), None, 0, None)}
for oid, (fields, label, _, _) in WANT.items():
    row = rows.get(oid)
    if row is None:
        fail(f"{oid} was not placed: {sorted(rows)}")
    got = ty_fields(row, oid)
    if tuple(got) != fields:
        fail(f"{oid} ({row.get('kind')}, style {row.get('style')!r}): type fields {fields}, got {got}")
    want_mark = (ty_door_mark(True, *fields[:3], fields[3]) if row.get('kind') != 'window' else ty_window_mark(*fields))
    if row.get('mark') != want_mark:
        fail(f"{oid}: mark {want_mark}, got {row.get('mark')!r}")
    if row.get('label') != label:
        fail(f"{oid}: label {label!r}, got {row.get('label')!r}")

v = sh_view(inspected(rr), 'v0')
for oid, (_, _, n, rail) in WANT.items():
    lines = sh_items(v, 'indicators', oid)
    row = rows[oid]
    if len(lines) != 2 * n:
        fail(f"{oid} ({row['operation']}, {row.get('leaves', row.get('sashes'))} leaves/sashes, label {row.get('label')!r}): "
             f"{n} swing triangle(s) = {2 * n} lines, got {len(lines)}: {lines}")
    if rail:
        ends = [sh_pt(l.get(k), f"{oid} swing") for l in lines for k in ('a', 'b')]
        apex = [p for p in ends if sum(1 for q in ends if abs(p[0] - q[0]) <= SH_TOL and abs(p[1] - q[1]) <= SH_TOL) == 2]
        if not apex:
            fail(f"{oid}: the two lines share an apex: {lines}")
        sill, head = num(row['sill'], 'sill'), num(row['sill'], 'sill') + num(row['height'], 'height')
        want_z = head if rail == 'head' else sill
        if abs(apex[0][1] - want_z) > 0.08:
            fail(f"{oid} ({row['operation']}): the apex sits at its {rail} (z {want_z}), got {apex[0]}")
        others = [p for p in ends if abs(p[1] - apex[0][1]) > SH_TOL]
        other_z = sill if rail == 'head' else head
        if len(others) != 2 or any(abs(p[1] - other_z) > 0.08 for p in others):
            fail(f"{oid}: the other two ends sit on the opposite rail (z {other_z}): {others}")
print("ok: triangles from the type fields (2, 2, 1, 1, awning at its head, hopper at its sill, none for double-hung, "
      "pocket and bifold pairs); labels change nothing")
print("PASS 01")
