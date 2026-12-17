#!/usr/bin/env python3
# Schedules name each item's type. Four identical interior double slab doors (hinged 1.4 m on interior walls), an
# interior single (0.9) and an exterior single (0.8): a door schedule with the column "type" has a "Type" header in its
# TABLE and the cells D112101 / D111101 / D011101 on the right rows; grouped by type it is one row D112101 with a count
# of 4 (members the four doors) and one row each for D111101 and D011101; schedule.edit {"group": "none"} gives the
# per-number rows back. A window schedule's Type is W20201 for a double-hung window, a cabinet schedule's B24 for a
# 0.6096 m base cabinet. The default columns stay as phase 21 pinned them (no Type).
# A stub fails: the column "type" refused or blank, a mark built from the style word, grouping that keeps the sizes,
# a grouped row numbered D01, a group that does not go back.
# needs: p31-opening-types, p31-style-table, p31-marks, p31-inspect-types, p31-schedule-type, p31-cabinet-codes
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

SET = TY_SETUP + [
    cmd('wall', {"points": [[0.0, 8.0], [6.0, 8.0]], "thickness": 0.12, "height": 2.4, "exterior": False}),   # w5, interior
    cmd('door', {"wall": "w4", "offset": 1.5, "width": 1.4, "height": 2.1, "style": "hinged"}),   # o0 interior double
    cmd('door', {"wall": "w4", "offset": 4.5, "width": 1.4, "height": 2.1, "style": "hinged"}),   # o1
    cmd('door', {"wall": "w5", "offset": 1.5, "width": 1.4, "height": 2.1, "style": "hinged"}),   # o2
    cmd('door', {"wall": "w5", "offset": 4.5, "width": 1.4, "height": 2.1, "style": "hinged"}),   # o3
    cmd('door', {"wall": "w5", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "hinged"}),   # o4 interior single
    cmd('door', {"wall": "w0", "offset": 2.0, "width": 0.8, "height": 2.1, "style": "hinged"}),   # o5 exterior single
    cmd('window', {"wall": "w2", "offset": 2.0, "width": 0.9, "height": 1.2, "sill": 0.9, "style": "double-hung"}),  # o6
    cmd('cabinet', {"kind": "base", "wall": "w1", "offset": 2.0, "width": 0.6096})]   # cb0
DOUBLES = ['o0', 'o1', 'o2', 'o3']
WANT_DOOR = {frozenset(DOUBLES): 'D112101', frozenset(['o4']): 'D111101', frozenset(['o5']): 'D011101'}


def _phase(cmds, what):
    rc, rr, so, se = run(cmds, expect_ok=False)
    bad = errors(se)
    if rc != 0 or bad:
        fail(f"{what}: refused (a phase-31 schedule feature is missing): {' | '.join(bad[:3]) or se[-400:]}")
    return rr


def _sched(rr, sid):
    return sh_one(sh_list(inspected(rr), 'schedules'), 'id', sid, 'schedules')


def _by_members(sc, what):
    out = {}
    for r in sc.get('rows') or []:
        if not isinstance(r, dict) or not isinstance(r.get('members'), list):
            fail(f"{what}: a row without a members list: {r!r}")
        out[frozenset(r['members'])] = r
    return out


# 0. The set-up and the defaults (phase 21's contract, true today): the default door columns carry no type.
rr = sh_run_ok(SET + [cmd('schedule', {"kind": "door"}), INSPECT21], "the set-up and a default door schedule")
sc = _sched(rr, 'sc0')
if sc.get('columns') != ['number', 'count', 'width', 'height', 'style']:
    fail(f"the default door columns stay number, count, width, height, style (phase 21/03): {sc.get('columns')}")
rows = _by_members(sc, "the default door schedule")
if set(rows) != set(WANT_DOOR):
    fail(f"the set-up gives three door rows (o0..o3, o4, o5): {[sorted(m) for m in rows]}")
print("ok: set-up and default columns as phase 21 pinned them")

# 1. A Type column: the right mark on each row, and a "Type" header in the TABLE.
S = [cmd('schedule', {"kind": "door", "columns": ["number", "count", "width", "type"], "name": "Door Types"}),   # sc0
     cmd('schedule', {"kind": "door", "group": "type"}),                                                         # sc1
     cmd('schedule', {"kind": "window", "columns": ["number", "count", "type"]}),                                # sc2
     cmd('schedule', {"kind": "cabinet", "columns": ["number", "count", "type"]})]                               # sc3
rr = _phase(SET + S + [INSPECT21], "door, window and cabinet schedules with the column type, one grouped by type")
sc = _sched(rr, 'sc0')
if sc.get('columns') != ['number', 'count', 'width', 'type']:
    fail(f"the door schedule keeps the chosen columns with type: {sc.get('columns')}")
ti = sc['columns'].index('type')
rows = _by_members(sc, "the door schedule with a Type column")
for members, mark in WANT_DOOR.items():
    r = rows.get(members)
    if r is None:
        fail(f"a row with members {sorted(members)}: {[sorted(m) for m in rows]}")
    cells = r.get('cells') or []
    if len(cells) <= ti or cells[ti] != mark:
        fail(f"the row of {sorted(members)} has Type {mark} (interior/exterior from the host wall, leaves from the width): {cells}")
table = sc.get('table')
rr2 = _phase(SET + S + [cmd('tableexport', {"handle": table})], "tableexport of the door schedule")
header, data = sh_table_rows(sh_csv(rr2), "the door TABLE")
if header != ['No.', 'Count', 'Width', 'Type']:
    fail(f"the door TABLE's header ends with 'Type': {header}")
if sorted(r[3] for r in data) != sorted(WANT_DOOR.values()):
    fail(f"the TABLE's Type cells are the three marks: {data}")
print("ok: the door schedule's Type column holds D112101, D111101, D011101; the TABLE says 'Type'")

# 2. Grouped by type: one row per mark, numbered by the mark, with its count.
g = _sched(rr, 'sc1')
got = {r.get('number'): (r.get('count'), frozenset(r.get('members') or [])) for r in g.get('rows') or [] if isinstance(r, dict)}
want = {'D112101': (4, frozenset(DOUBLES)), 'D111101': (1, frozenset(['o4'])), 'D011101': (1, frozenset(['o5']))}
if got != want:
    fail(f"grouped by type: rows D112101 x 4 (o0..o3), D111101 x 1, D011101 x 1; got "
         f"{ {k: (c, sorted(m)) for k, (c, m) in got.items()} }")
print("ok: grouped by type, 4 x D112101, 1 x D111101, 1 x D011101")

# 3. Window and cabinet schedules.
w = _sched(rr, 'sc2')
wr = [r for r in w.get('rows') or [] if isinstance(r, dict)]
if len(wr) != 1 or (wr[0].get('cells') or [None] * 3)[w['columns'].index('type')] != 'W20201':
    fail(f"the window schedule's Type is W20201 for a double-hung window: {wr}")
c = _sched(rr, 'sc3')
cr = [r for r in c.get('rows') or [] if isinstance(r, dict)]
if len(cr) != 1 or (cr[0].get('cells') or [None] * 3)[c['columns'].index('type')] != 'B24':
    fail(f"the cabinet schedule's Type is B24 for a 0.6096 m base cabinet: {cr}")
print("ok: window Type W20201, cabinet Type B24")

# 4. Ungrouping gives the per-number rows back.
rr = _phase(SET + S + [cmd('schedule.edit', {"id": "sc1", "group": "none"}), INSPECT21], "schedule.edit group none")
g = _sched(rr, 'sc1')
got = sorted((r.get('number'), r.get('count')) for r in g.get('rows') or [] if isinstance(r, dict))
if got != [('D01', 4), ('D02', 1), ('D03', 1)]:
    fail(f"after group none the rows are numbered again: D01 x 4, D02 x 1, D03 x 1; got {got}")
print("PASS 07")
