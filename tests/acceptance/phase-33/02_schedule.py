#!/usr/bin/env python3
# The framing table. `schedule {"kind": "framing"}` places a table of the count, with the line that nothing is calculated; it
# follows the frame, takes a level, refuses a column it does not know, and exports to CSV like the others. The framing plans and
# drawings carry the line too. A stub fails: an empty table, one that stays when the frame changes, one without the line.
# needs: p33-schedule-framing
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())

AT = {"at": [20, 0]}
rr = fr_go(FR_HOUSE + [FR_ON, cmd('schedule', {"kind": "framing", **AT}), FR_COUNT, cmd('arch.inspect', {"schedules": True}),
                       cmd('framing', {"rafterSpacing": 0.4064}), cmd('arch.inspect', {"schedules": True}), FR_COUNT], "a framing table")
insp = [r for r in rr if isinstance(r, dict) and isinstance(r.get('schedules'), list) and r['schedules']]
if len(insp) < 2:
    fail(f"arch.inspect lists the schedule: {json.dumps(rr)[-400:]}")
first, second = insp[0]['schedules'][0], insp[1]['schedules'][0]
if first.get('kind') != 'framing':
    fail(f"a schedule of the kind framing: {first}")
count = fr_rows(fr_lists(rr)[0], "the house")


def cells(s):
    return [[str(c) for c in (r.get('cells') if isinstance(r, dict) else r)] for r in s.get('rows', [])]


t1, t2 = cells(first), cells(second)
if len(t1) != len(count):
    fail(f"the table has a row for each row of the count: {len(t1)} against {len(count)}: {t1[:3]}")
if t1 == t2:
    fail("rafters nearer to each other change the table")
for role, size, n in {(r['role'], r['size'], r['count']) for r in count if r['role'] in ('rafter', 'ridge')}:
    if not any(size in row and str(n) in row for row in t1):
        fail(f"the table has {n} x {size} ({role}): {t1[:6]}")
print("ok: the table is the count, and follows the frame")

with tempfile.TemporaryDirectory() as tmp:
    out, dxf = os.path.join(tmp, 'frame.csv'), os.path.join(tmp, 'frame.dxf')
    fr_go(FR_HOUSE + [FR_ON, cmd('schedule', {"kind": "framing", **AT}), cmd('tableexport', {"handle": first['table'], "path": out})], "the table as CSV", save=dxf)
    text = open(out).read()
    if FR_NOTICE not in text:
        fail(f"the table says that nothing is calculated: {text[:300]}")
    if text.count('\n') < len(count) or '2x8' not in text:
        fail(f"the CSV has every row: {text[:400]}")
    if FR_NOTICE not in open(dxf, errors='replace').read():
        fail("the line is in the drawing itself")
print("ok: CSV, with the line that nothing is calculated")

fr_refused(FR_HOUSE + [FR_ON], cmd('schedule', {"kind": "framing", "columns": ["colour"], **AT}), "a column nobody knows", "colour")
rr = fr_go(FR_HOUSE + [cmd('schedule', {"kind": "framing", **AT}), cmd('arch.inspect', {"schedules": True})], "a table in a house without a frame")
s = [r for r in rr if isinstance(r, dict) and r.get('schedules')][-1]['schedules'][0]
if cells(s):
    fail("a house without a frame has an empty table")
print("PASS 02")
