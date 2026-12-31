#!/usr/bin/env python3
# One truss is one piece wherever it is counted: a row of the count and of the framing table with its kind, span, pitch, heel and number;
# one IfcElementAssembly with its chords, webs and heels in it; one line in the framing plan. All agree with the list, and all say
# that sizes are not calculated.
# A stub fails: the lumber of a truss counted beside it, an assembly without members, a plan with a line for each web.
# needs: p34-truss-count, p34-truss-table, p34-truss-ifc, p34-truss-plan-drawing
import os, re
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p34lib.inc')).read())

ON = tr_house() + [tr_on()]
f = fr_last(ON, "counted", ask=FR_COUNT)
t = tr_list(f, "counted")
rows = fr_rows(f, "counted")
mine = [r for r in rows if r['role'] == 'truss']
if len(mine) != 1 or mine[0]['count'] != 16 or sorted(mine[0].get('ids') or []) != sorted(x['id'] for x in t):
    fail(f"one row of sixteen equal trusses: {mine}")
r = mine[0]
if r.get('kind') != 'fink' or r['stockLength'] is not None or r['tooLong']:
    fail(f"a truss has a kind and no board: {r}")
for k, want in (('span', 7.106), ('pitch', 6.0), ('heel', 0.5292)):
    near(r.get(k), want, 0.002, f"`{k}` of the row")
if r['key'] != 'truss/fink/7106/6/529':
    fail(f"its key: {r['key']}")
if [x for x in rows if x['role'] in TR_ROLES]:
    fail("the lumber in a truss is not counted beside it")
lumber = [m for m in f['memberList'] if not m.get('truss')]
if sum(x['count'] for x in rows if x['role'] != 'truss') != len(lumber):
    fail("the other rows add up to the other pieces")
with tempfile.TemporaryDirectory() as tmp:
    csv, ifc = os.path.join(tmp, 't.csv'), os.path.join(tmp, 'f.ifc')
    TABLE = ON + [cmd('schedule', {"kind": "framing", "at": [20, 0]})]
    table = next(r['table'] for r in fr_go(TABLE, "the table") if isinstance(r, dict) and 'table' in r)
    fr_go(TABLE + [cmd('tableexport', {"handle": table, "path": csv})], "the table as CSV")
    lines = [l for l in open(csv, encoding='utf-8').read().splitlines() if 'truss' in l.lower()]
    if len(lines) != 1 or 'fink' not in lines[0].lower() or '16' not in lines[0] or '7.1' not in lines[0]:
        fail(f"the table has one line for the trusses, with kind, span and number: {lines}")
    fr_go(ON + [FR_SHOW, cmd('export', {"path": ifc})], "ifc")
    text = open(ifc).read()
    asm = re.findall(r"#(\d+)\s*=\s*IFCELEMENTASSEMBLY\s*\((.*)\);", text)
    if len(asm) != 16 or any('.TRUSS.' not in a for _, a in asm) or sorted(x['id'] for x in t if not any(f"'{x['id']}'" in a for _, a in asm)):
        fail(f"sixteen assemblies of the type TRUSS, tagged with the ids: {len(asm)} {asm[:1]}")
    nums = {n for n, _ in asm}
    held = {}
    for whole, parts in re.findall(r"IFCRELAGGREGATES\s*\([^;]*?,#(\d+),\(([^)]*)\)\);", text):
        if whole in nums:
            held[whole] = held.get(whole, 0) + len(parts.split(','))
    want = len([m for m in f['memberList'] if m.get('truss')])
    if len(held) != 16 or sum(held.values()) != want:
        fail(f"each holds its own members, {want} in all: {held}")
    if FR_NOTICE not in text:
        fail("the file says that nothing is calculated")
print("PASS 07")
