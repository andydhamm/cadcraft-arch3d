#!/usr/bin/env python3
# The changes of phase 33 on a whole truss: moved, taken out and reset; all its pieces go with it. One piece of a truss cannot be changed,
# and the refusal names the truss. A truss that is gone puts its change to sleep; back again it wakes.
# A stub fails: a truss whose webs stay behind, a web moved out of its truss.
# needs: p34-truss-edits
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p34lib.inc')).read())

ON = tr_house() + [tr_on()]
f = fr_last(ON, "trusses")
t = sorted(tr_list(f, "trusses"), key=lambda t: t['at'][0])
one = t[5]
moved = fr_last(ON + [cmd('member.edit', {"id": one['id'], "offset": 0.1})], "moved")
now = [m for m in tr_list(moved, "moved") if m['id'] == one['id']]
if len(now) != 1 or abs(abs(now[0]['at'][0] - one['at'][0]) - 0.1) > 0.002:
    fail(f"the truss stands 0.1 m beside its place: {one['at']} -> {now}")
by = now[0]['at'][0] - one['at'][0]
place = lambda g: {m['id']: m['at'] for m in g['memberList'] if m.get('truss') == one['id']}
a, b = place(f), place(moved)
if a.keys() != b.keys() or any(abs(b[k][0] - a[k][0] - by) > 0.002 or abs(b[k][1] - a[k][1]) > 0.002 for k in a):
    fail("every piece of it goes along")
if len([m for m in moved['memberList'] if m.get('edited')]) != len(a):
    fail("its pieces are marked changed and no other")
less = fr_last(ON + [cmd('member.delete', {"id": one['id']})], "taken out")
if len(tr_list(less, "taken out")) != 15 or place(less):
    fail("a truss taken out goes with all its pieces")
back = fr_last(ON + [cmd('member.delete', {"id": one['id']}), cmd('framing.reset', {"ids": ["r0"]})], "reset")
if json.dumps(back['memberList']) != json.dumps(f['memberList']):
    fail("reset gives the trusses as laid out")
web = tr_pieces(f, one, 'web')[0]['id']
for bad in (cmd('member.edit', {"id": web, "offset": 0.1}), cmd('member.delete', {"id": web})):
    fr_refused(ON, bad, "a single web", one['id'])
fr_refused(ON, cmd('member.edit', {"id": one['id'], "size": "2x6"}), "a size for a truss", 'size')
off = fr_last(ON + [cmd('member.edit', {"id": one['id'], "offset": 0.1}), tr_off()], "trusses off")
if len(fr_asleep(off, "off")) != 1:
    fail("without trusses the change sleeps")
again = fr_last(ON + [cmd('member.edit', {"id": one['id'], "offset": 0.1}), tr_off(), tr_on()], "on again")
if fr_asleep(again, "again") or place(again) != b:
    fail("with trusses again it wakes")
print("PASS 06")
