#!/usr/bin/env python3
# Nothing changes for who changed nothing: a drawing without changes by hand saves none of the new words, with or without a frame,
# and gives the frame, the plan and the elevation it gave before; the phase-31 and phase-32 houses keep their numbers.
# A stub fails: a key that is always written, a frame laid out in another order.
# needs: p33-edit-data, p33-apply-edits
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())

with tempfile.TemporaryDirectory() as tmp:
    for name, cmds in (('bare', FR_HOUSE), ('framed', FR_HOUSE + [FR_ON, cmd('wall.framing', {"ids": ["w0"], "studSpacing": 0.3}),
                                                                 cmd('room.framing', {"ids": ["r0"], "joistDirection": 90}), cmd('roof.framing', {"ids": ["r0"], "ties": False})])):
        path = os.path.join(tmp, name + '.dxf')
        fr_go(cmds, name, save=path)
        text = open(path, errors='replace').read()
        for word in ('"edits"', 'sleeping'):
            if word in text:
                fail(f"a {name} house without changes by hand saves the word {word}")
f = fr_last(FR_HOUSE + [FR_ON], "the plain house")
want = {'stud': 41, 'rafter': 20, 'joist': 28, 'plate': 17, 'corner': 12, 'king': 4, 'trimmer': 4, 'header': 4, 'lookout': 16, 'ridge': 1, 'tie': 5}
if {k: f['members'].get(k) for k in want} != want:
    fail(f"the plain house has the pieces it had: {f['members']}")
if any(m.get('edited') for m in f['memberList']) or fr_asleep(f, "the plain house"):
    fail("nobody changed anything")
print("PASS 09")
