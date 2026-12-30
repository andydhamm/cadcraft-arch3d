#!/usr/bin/env python3
# Changes by hand. `member.edit` moves a stud along its wall and gives it another size, `member.delete` takes one out, `member` adds
# one, `framing.reset` takes the changes back; the rest of the frame does not move. The list says where each piece is (`at`), and
# which are changed (`edited`). Undo and redo, saving and opening keep them. Joists and rafters can be changed too.
# A stub fails: a change that is stored and not built, one that moves other pieces, one that is gone in the file.
# needs: p33-member-commands, p33-count-inspect
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())

base = fr_last(FR_HOUSE + [FR_ON], "the house")
stud = fr_ids(base, 'w0/', 'stud')[3]
u = fr_place(stud)
if abs(fr_one(base, stud, "the list").get('at', -1) - u) > FR_MM or fr_one(base, stud, "the list").get('edited') not in (None, False):
    fail(f"a piece of a wall says how far its middle is from the wall's start, and that nobody changed it: {fr_one(base, stud, 'the list')}")


def others(f, *but):
    return sorted((m['id'], m['size'], round(m['length'], 4)) for m in f['memberList'] if m['id'] not in but)


# 1. Move and size.
MOVE = cmd('member.edit', {"id": stud, "offset": 0.1})
f = fr_last(FR_HOUSE + [FR_ON, MOVE], "a stud moved")
m = fr_one(f, stud, "a moved stud keeps its name")
if abs(m['at'] - u - 0.1) > FR_MM or m.get('edited') != 'changed':
    fail(f"the stud stands 0.1 m further along: {m}")
if others(f, stud) != others(base, stud):
    fail("nothing else moved")
f = fr_last(FR_HOUSE + [FR_ON, MOVE, cmd('member.edit', {"id": stud, "size": "2x4"})], "a stud moved, then of another size")
m = fr_one(f, stud, "still one piece")
if m['size'] != '2x4' or abs(m['at'] - u - 0.1) > FR_MM:
    fail(f"the size is changed and the place kept: {m}")
f = fr_last(FR_HOUSE + [FR_ON, MOVE, cmd('member.edit', {"id": stud, "offset": 0.05})], "moved twice")
if abs(fr_one(f, stud, "moved twice")['at'] - u - 0.05) > FR_MM:
    fail("the offset is measured from the place it was laid out at, not from the last one")
print("ok: a stud moved and sized; nothing else changes")

# 2. Delete, add, reset.
f = fr_last(FR_HOUSE + [FR_ON, cmd('member.delete', {"id": stud})], "a stud less")
if stud in fr_ids(f) or others(f) != others(base, stud):
    fail("the one stud is gone and no other")
ADD = cmd('member', {"on": "w0", "role": "stud", "at": 0.55, "size": "2x4"})
rr = fr_go(FR_HOUSE + [FR_ON, ADD, FR_COUNT], "a stud more")
f = fr_lists(rr)[-1]
new = [m for m in f['memberList'] if m.get('edited') == 'added']
if len(new) != 1 or not new[0]['id'].startswith('w0/stud@') or abs(new[0]['at'] - 0.55) > FR_MM or new[0]['size'] != '2x4':
    fail(f"one new 2x4 at 0.55: {new}")
near(new[0]['length'], fr_one(base, stud, 'a stud')['length'], 0.002, "the new stud is as long as those beside it")
if len(f['memberList']) != len(base['memberList']) + 1 or sum(r['count'] for r in fr_rows(f, "a stud more")) != len(f['memberList']):
    fail("it is in the list and in the count")
CHANGES = [MOVE, cmd('member.delete', {"id": fr_ids(base, 'w2/', 'stud')[2]}), ADD]
one = fr_last(FR_HOUSE + [FR_ON] + CHANGES + [cmd('framing.reset', {"ids": ["w0"]})], "one wall as laid out")
if [m['id'] for m in one['memberList'] if m['id'].startswith('w0/')] != fr_ids(base, 'w0/') or len(fr_ids(one, 'w2/')) != len(fr_ids(base, 'w2/')) - 1:
    fail("framing.reset of w0 takes back its changes and leaves those of w2")
if others(fr_last(FR_HOUSE + [FR_ON] + CHANGES + [cmd('framing.reset', {"ids": "all"})], "all as laid out")) != others(base):
    fail("framing.reset of all gives back the frame as it was laid out")
print("ok: delete, add, reset")

# 3. A joist and a rafter.
for start, role in (('r0/joist', 'joist'), ('r0/rafter', 'rafter')):
    i = fr_ids(base, start, role)[4]
    a, b = fr_one(base, i, role), fr_one(fr_last(FR_HOUSE + [FR_ON, cmd('member.edit', {"id": i, "offset": 0.1})], f"a {role} moved"), i, role)
    d = ((a['at'][0] - b['at'][0]) ** 2 + (a['at'][1] - b['at'][1]) ** 2) ** 0.5
    if abs(d - 0.1) > FR_MM or abs(a['at'][1] - b['at'][1]) > FR_MM or abs(a['length'] - b['length']) > 0.002:
        fail(f"a {role} moves 0.1 m to its side, square to its run: {a} {b}")
print("ok: joists and rafters")

# 4. Undo, redo, file.
f = fr_last(FR_HOUSE + [FR_ON] + CHANGES + [cmd('undo', {}), cmd('undo', {}), cmd('undo', {})], "three changes taken back")
if others(f) != others(base):
    fail("undo takes back one change after the other")
want = others(fr_last(FR_HOUSE + [FR_ON] + CHANGES, "three changes"))
if others(fr_last(FR_HOUSE + [FR_ON] + CHANGES + [cmd('undo', {})] * 3 + [cmd('redo', {})] * 3, "and made again")) != want:
    fail("redo makes them again")
with tempfile.TemporaryDirectory() as tmp:
    path = os.path.join(tmp, 'house.dxf')
    fr_go(FR_HOUSE + [FR_ON] + CHANGES, "a house saved", save=path)
    rc, rr, so, se = run([FR_LIST], file=path, expect_ok=False)
    if rc != 0 or others(fr_lists(rr)[-1]) != want:
        fail(f"the file keeps the changes: {se[-300:]}")
print("PASS 03")
