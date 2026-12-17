#!/usr/bin/env python3
# The IFC export writes each door's OperationType and each window's PartitioningType from its type fields, with the
# standard IFC4 values: a hinged single SINGLE_SWING_LEFT|RIGHT, a hinged pair DOUBLE_DOOR_SINGLE_SWING, a dual-swing
# single DOUBLE_SWING_LEFT|RIGHT, a sliding pair DOUBLE_DOOR_SLIDING, a four-leaf bifold DOUBLE_DOOR_FOLDING, a garage
# door ROLLINGUP; a double-hung window DOUBLE_PANEL_HORIZONTAL, a slider DOUBLE_PANEL_VERTICAL, a one-sash casement
# SINGLE_PANEL, a bay TRIPLE_PANEL_VERTICAL. A door labelled "Double Sliding" that is a hinged single stays
# SINGLE_SWING_*. Doors and windows are matched to openings by name (door-o<n>, window-o<n>).
# A stub fails: NOTDEFINED everywhere, a value from the style or label words, one value for every door.
# needs: p31-opening-types, p31-style-table, p31-cmd-type-params, p31-ifc-operation
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

# A 12 x 8 house: windows on the north wall w2, a garage door on the south wall w0, interior doors on a free wall w4.
SET = room_cmds(0, 0, 12, 8) + [cmd('wall', {"points": [[0.0, 10.0], [12.0, 10.0]], "thickness": 0.12, "height": 2.4, "exterior": False})]
OPS = [cmd('door', {"wall": "w4", "offset": 1.0, "width": 0.9, "height": 2.1, "style": "hinged"}),                          # o0
       cmd('door', {"wall": "w4", "offset": 2.6, "width": 1.4, "height": 2.1, "style": "hinged"}),                          # o1
       cmd('door', {"wall": "w4", "offset": 4.2, "width": 0.9, "height": 2.1, "style": "dual-swing"}),                      # o2
       cmd('door', {"wall": "w4", "offset": 6.2, "width": 1.8, "height": 2.1, "style": "sliding"}),                         # o3
       cmd('door', {"wall": "w4", "offset": 8.8, "width": 2.0, "height": 2.1, "style": "bifold", "leaves": 4}),             # o4
       cmd('door', {"wall": "w4", "offset": 10.9, "width": 0.9, "height": 2.1, "style": "hinged", "label": "Double Sliding"}),  # o5
       cmd('garagedoor', {"wall": "w0", "offset": 3.0, "width": 2.4, "height": 2.1, "style": "sectional"}),                 # o6
       cmd('window', {"wall": "w2", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "style": "double-hung"}),      # o7
       cmd('window', {"wall": "w2", "offset": 4.0, "width": 1.2, "height": 1.2, "sill": 0.9, "style": "slider"}),           # o8
       cmd('window', {"wall": "w2", "offset": 6.0, "width": 0.6, "height": 1.2, "sill": 0.9, "style": "casement"}),         # o9
       cmd('window', {"wall": "w2", "offset": 9.0, "width": 2.0, "height": 1.2, "sill": 0.9, "style": "bay"})]              # o10
WANT = {'door-o0': ('IFCDOOR', ('SINGLE_SWING_LEFT', 'SINGLE_SWING_RIGHT')),
        'door-o1': ('IFCDOOR', ('DOUBLE_DOOR_SINGLE_SWING',)),
        'door-o2': ('IFCDOOR', ('DOUBLE_SWING_LEFT', 'DOUBLE_SWING_RIGHT')),
        'door-o3': ('IFCDOOR', ('DOUBLE_DOOR_SLIDING',)),
        'door-o4': ('IFCDOOR', ('DOUBLE_DOOR_FOLDING',)),
        'door-o5': ('IFCDOOR', ('SINGLE_SWING_LEFT', 'SINGLE_SWING_RIGHT')),
        'door-o6': ('IFCDOOR', ('ROLLINGUP',)),
        'window-o7': ('IFCWINDOW', ('DOUBLE_PANEL_HORIZONTAL',)),
        'window-o8': ('IFCWINDOW', ('DOUBLE_PANEL_VERTICAL',)),
        'window-o9': ('IFCWINDOW', ('SINGLE_PANEL',)),
        'window-o10': ('IFCWINDOW', ('TRIPLE_PANEL_VERTICAL',))}

# 0. The set-up without phase 31's door styles and params (true today): the same openings export to IFC.
BASIC = [c.replace('"style": "dual-swing"', '"style": "hinged"').replace(', "leaves": 4', '').replace(', "label": "Double Sliding"', '')
         for c in OPS]
tmp = tempfile.mkdtemp(prefix='p31-ifc-')
out0 = os.path.join(tmp, 'basic.ifc')
rc, rr, so, se = export(SET + BASIC, out0, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"set-up: the house and its openings export: {' | '.join(errors(se)[:3]) or se[-400:]}")
header, inst = step_file(out0)
names = {a[2]: (e, a) for n, (e, a) in inst.items() if e in ('IFCDOOR', 'IFCWINDOW') and isinstance(a[2], str)}
if sorted(names) != sorted(WANT):
    fail(f"set-up: one IfcDoor or IfcWindow per opening, named door-o<n> / window-o<n>: {sorted(names)}")
print("ok: set-up, eleven doors and windows in the IFC file")

# 1. The typed openings.
out = os.path.join(tmp, 'typed.ifc')
rc, rr, so, se = export(SET + OPS, out, expect_ok=False)
bad = errors(se)
if rc != 0 or bad:
    fail(f"the dual-swing door, the four-leaf bifold and the label are phase 31 inputs, refused: {' | '.join(bad[:3]) or se[-400:]}")
header, inst = step_file(out)
names = {a[2]: (e, a) for n, (e, a) in inst.items() if e in ('IFCDOOR', 'IFCWINDOW') and isinstance(a[2], str)}
for name, (entity, values) in WANT.items():
    if name not in names:
        fail(f"no {entity} named {name}: {sorted(names)}")
    e, a = names[name]
    got = str(a[11]) if len(a) > 11 else None
    if e != entity or got not in values:
        fail(f"{name}: the {'OperationType' if entity == 'IFCDOOR' else 'PartitioningType'} is {' or '.join(values)}, got {got!r}")
print("PASS 12")
