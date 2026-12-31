#!/usr/bin/env python3
# Roofs trusses are not for keep every rafter they had, and say why in plain words; taking the trusses off gives the rafters back
# byte for byte; undo and redo, saving and opening keep the choice; the drawn roof is the same with either.
# A stub fails: a reason without the roof it is about, trusses under half an L, a frame that is laid out in another order after.
# needs: p34-truss-lay, p34-truss-command
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p34lib.inc')).read())

same = lambda a, b: json.dumps(a['memberList'], sort_keys=True) == json.dumps(b['memberList'], sort_keys=True)
ELL = [[0, 0], [10, 0], [10, 5], [5, 5], [5, 9], [0, 9]]
CASES = [("an L house", dict(points=ELL), 'rectangle'), ("a hip roof", dict(style='hip'), 'hip'),
         ("a ceiling over the eave", dict(height=2.2), 'ceiling'), ("over 18 m", dict(length=22, depth=20, pitch=3), '18')]
for what, args, word in CASES:
    old, new = fr_last(tr_house(**args), what), fr_last(tr_house(**args) + [tr_on()], what)
    if tr_list(new, what) or not same(old, new):
        fail(f"{what}: it keeps its rafters as they were")
    said = tr_notes(new)
    if 'keeps rafters:' not in said or word not in said:
        fail(f"{what}: the note says why (`{word}`): {said!r}")
hip = tr_notes(fr_last(tr_house(style='hip') + [tr_on()], "a hip"))
if 'keeps rafters: a hip is not framed with trusses' not in hip:
    fail(f"a hip: {hip!r}")
base, on = tr_house(), tr_house() + [tr_on()]
old = fr_last(base, "rafters")
if not same(old, fr_last(on + [tr_off()], "off again")):
    fail("trusses off: the rafters are as they were, byte for byte")
if not same(old, fr_last(on + [cmd('undo', {})], "undone")):
    fail("undo gives the rafters back")
if len(tr_list(fr_last(on + [cmd('undo', {}), cmd('redo', {})], "redone"), "redone")) != 16:
    fail("redo gives the trusses back")
with tempfile.TemporaryDirectory() as tmp:
    a, b = os.path.join(tmp, 'a.dxf'), os.path.join(tmp, 'b.dxf')
    fr_go(on, "saved", save=a)
    if not same(fr_last(on, "trusses"), fr_last([], "opened", file=a)):
        fail("a saved drawing opens with the same trusses")
    fr_go(base, "saved without", save=b)
    text = open(b, errors='replace').read()
    if 'trussKind' in text or '"system"' in text:
        fail("a drawing without trusses saves none of the new words")
print("PASS 04")
