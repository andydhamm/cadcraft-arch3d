#!/usr/bin/env python3
# What cannot be is refused, with the word that is wrong, and leaves the drawing as it was; nothing panics; many changes are
# still quick; there is a limit and it is said.
# A stub fails: a piece outside its wall, a role nobody knows, a size of nothing, an id of a piece that is not there.
# needs: p33-member-commands
import os, time
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())

H = FR_HOUSE + [FR_ON]
base = fr_last(H, "the house")
stud = fr_ids(base, 'w0/', 'stud')[3]
for name, prm, what, word in (
    ('member.edit', {"id": "w0/stud@2.900", "offset": 0.1}, "a stud that is not there (in the window)", "w0/stud"),
    ('member.edit', {"id": "w9/stud@1.000", "offset": 0.1}, "a wall that is not there", "w9"),
    ('member.edit', {"id": "nonsense", "offset": 0.1}, "no name of a piece", "id"),
    ('member.edit', {"id": stud}, "nothing to change", "offset"),
    ('member.edit', {"id": stud, "offset": 99}, "out of its wall", "offset"),
    ('member.edit', {"id": stud, "offset": 1e308}, "an endless offset", "offset"),
    ('member.edit', {"id": stud, "offset": "0.1x"}, "a word for a number", "offset"),
    ('member.edit', {"id": stud, "size": "0x0"}, "a size of nothing", "size"),
    ('member.edit', {"id": stud, "size": "2x99"}, "a size nobody sells", "size"),
    ('member', {"on": "w0", "role": "banana", "at": 1.0}, "a role nobody knows", "role"),
    ('member', {"on": "w0", "role": "rafter", "at": 1.0}, "a rafter in a wall", "role"),
    ('member', {"on": "w0", "role": "stud", "at": -3}, "before the wall", "at"),
    ('member', {"on": "w0", "role": "stud"}, "no place", "at"),
    ('member', {"on": "w7", "role": "stud", "at": 1.0}, "on a wall that is not there", "w7"),
    ('member.delete', {"id": ["w0"]}, "a list for an id", "id"),
    ('framing.reset', {}, "a reset of what", "ids"),
    ('framing.reset', {"ids": ["w99"]}, "a reset of a wall that is not there", "w99"),
):
    fr_refused(H, cmd(name, prm), what, word)
fr_refused(FR_HOUSE, cmd('member.edit', {"id": stud, "offset": 0.1}), "a house without a frame", "frame")
rc, rr, so, se = run(H + [cmd('member.edit', {"id": stud, "offset": 99}), FR_LIST], expect_ok=False)
print("ok: seventeen things that cannot be, each with its word")

# A hundred and twenty changes on one long wall.
LONG = [fr_wall([[0, 0], [60, 0], [60, 8], [0, 8]]), FR_ON]
ids = fr_ids(fr_last(LONG, "a long house"), 'w0/', 'stud')[:120]
t = time.time()
f = fr_last(LONG + [cmd('member.edit', {"id": i, "offset": 0.02}) for i in ids], "a hundred and twenty changes")
if len([m for m in f['memberList'] if m.get('edited') == 'changed']) != len(ids):
    fail("every one of them is made")
if time.time() - t > 60:
    fail(f"a hundred and twenty changes took {time.time() - t:.0f} s")
print("PASS 06")
