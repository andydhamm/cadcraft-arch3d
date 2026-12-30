#!/usr/bin/env python3
# A change whose piece is gone sleeps: it is kept, the reply and the notes say so, it changes no other piece, it wakes when the
# piece is back, and `framing.reset {"asleep": true}` drops it. An automatic roof that is made again says how many changes
# have no place any more.
# A stub fails: a change that is lost without a word, or lands on another piece.
# needs: p33-member-commands, p33-roof-edits
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())

base = fr_last(FR_HOUSE + [FR_ON], "the house")
header = fr_ids(base, 'w0/', 'header')[0]
CH = [FR_ON, cmd('member.edit', {"id": header, "size": "2x12"})]
GONE = cmd('opening.delete', {"id": "o0"})
rr = fr_go(FR_HOUSE + CH + [GONE, FR_LIST, cmd('undo', {}), FR_LIST], "the window gone, and back")
asleep, awake = fr_lists(rr)[-2:]
s = fr_asleep(asleep, "without the window")
if len(s) != 1 or s[0].get('id') != header or not s[0].get('on') == 'w0':
    fail(f"one change sleeps, and says of what: {s}")
if not any('has no place any more' in n['note'] for n in asleep['notes']):
    fail(f"the notes say it: {asleep['notes']}")
plain = fr_last(FR_HOUSE + [FR_ON, GONE], "without the window and without changes")
if [(m['id'], m['size']) for m in asleep['memberList']] != [(m['id'], m['size']) for m in plain['memberList']]:
    fail("a sleeping change changes no piece")
if fr_asleep(awake, "the window back") or [m['size'] for m in awake['memberList'] if m['id'] == header] != ['2x12']:
    fail(f"the change is awake again when the window is back: {awake.get('sleeping')}")
f = fr_last(FR_HOUSE + CH + [GONE, cmd('framing.reset', {"asleep": True})], "the sleeping one dropped")
if fr_asleep(f, "after the reset"):
    fail("framing.reset {asleep} drops what has no place")
f = fr_last(FR_HOUSE + CH + [cmd('framing.reset', {"asleep": True})], "nothing asleep")
if [m['size'] for m in f['memberList'] if m['id'] == header] != ['2x12']:
    fail("and leaves the changes that have one")
print("ok: a change sleeps, says so, wakes, and can be dropped")

# The frame switched off and on.
f = fr_last(FR_HOUSE + CH + [cmd('framing', {"enabled": False}), cmd('framing', {"enabled": True})], "off and on")
if [m['size'] for m in f['memberList'] if m['id'] == header] != ['2x12']:
    fail("a frame switched off and on has its changes")

# A roof made again.
raf = fr_ids(base, 'r0/rafter', 'rafter')
R = [FR_ON, cmd('member.edit', {"id": raf[3], "size": "2x10"}), cmd('member.delete', {"id": raf[-1]})]
f = fr_last(FR_HOUSE + R + [cmd('arch.wall.stretch', {"id": "w0", "end": "end", "to": [6.5, 0]})], "a longer roof")
if len([m for m in f['memberList'] if m['id'].startswith('r0/rafter') and m['size'] == '2x10']) + len([a for a in fr_asleep(f, 'a longer roof') if a['on'] == 'r0']) < 1:
    fail("after the roof is made again its change is on the nearest rafter, or sleeps: it is not gone")
rr = fr_go(FR_HOUSE + R + [cmd('roof.edit', {"id": "r0", "style": "hip"}), FR_LIST], "a hip roof now")
f = fr_lists(rr)[-1]
changed = [m for m in f['memberList'] if m['id'].startswith('r0/rafter') and m['size'] == '2x10']
if len(changed) + len([a for a in fr_asleep(f, "a hip roof") if a['on'] == 'r0']) < 1:
    fail(f"the change of the rafter is kept or sleeps when the roof gets another shape: {f.get('sleeping')}")
print("PASS 05")
