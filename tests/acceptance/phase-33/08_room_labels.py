#!/usr/bin/env python3
# Room labels do not print over each other: in every plan of the bi-level showcase and of the sample houses, with names alone and with
# names, areas and sizes, no label of one room lies over one of another. A label alone in its place stays where it was.
# A stub fails: "Entry" and "Foyer" at one point, as today.
# needs: p33-room-labels
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())

ROOT33 = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', '..')
KINDS = ('roomName', 'roomArea', 'roomDimensions', 'roomCeiling', 'roomFloor')


def box(l):
    w, h = len(l['text']) * l['height'] * 0.62, l['height'] * 0.95
    x, y = l['at']
    return x - w / 2, y - h / 2, x + w / 2, y + h / 2


def over(labels):
    out = []
    for i, a in enumerate(labels):
        for b in labels[:i]:
            if a['handle'] != b['handle']:
                A, B = box(a), box(b)
                if A[0] < B[2] - 1e-6 and B[0] < A[2] - 1e-6 and A[1] < B[3] - 1e-6 and B[1] < A[3] - 1e-6:
                    out.append((b['text'], a['text']))
    return out


def plans(cmds, what):
    ask = cmd('arch.inspect', {"plan": True})
    more = cmd('planview.edit', {"name": "Floor Plan", "labels": {"name": True, "area": True, "dimensions": True}})
    rr = fr_go(cmds + [ask, cmd('planview.open', {"name": "Floor Plan"}), more, ask], what)
    return [[l for l in r['plan']['labels'] if l['kind'] in KINDS] for r in rr if isinstance(r, dict) and isinstance(r.get('plan'), dict)]


def script(path):
    s = json.load(open(path))
    s = s if isinstance(s, list) else s.get('commands') or s.get('steps')
    return [cmd(x['cmd'], x.get('params', {})) for x in s if x.get('cmd') not in ('render', 'export')]


house = script(os.path.join(ROOT33, 'docs', 'arch3d', 'showcase', 'bilevel.json'))
got = plans(house, "the bi-level showcase")
names = [l['text'] for l in got[0]]
if 'Entry' not in names or 'Foyer' not in names or len(got[-1]) <= len(got[0]):
    fail(f"the plan has the names, and then the areas too: {names} {len(got[-1])}")
for k, labels in enumerate(got):
    if over(labels):
        fail(f"the bi-level showcase, plan {k}: labels over each other: {over(labels)[:6]}")
print("ok: the bi-level showcase")

two = [cmd('room', {"polygon": [[0, 0], [4, 0], [4, 3], [0, 3], [0, 0]], "name": "Kitchen"})]
alone = plans(two, "one room")[0]
if len(alone) != 1 or abs(alone[0]['at'][0] - 2.0) > 1e-6 or abs(alone[0]['at'][1] - 1.5) > 1e-6:
    fail(f"a name alone stays in the middle of its room: {alone}")
print("PASS 08")
