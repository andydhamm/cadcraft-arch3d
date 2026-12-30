#!/usr/bin/env python3
# A change goes with its piece. After a wall is stretched at its start or its end, split, mirrored, copied or turned, the piece
# that was put somewhere is still there in the world (or at the mirrored place), and what was taken out is still out. A piece of
# an opening goes with the opening. Settings that lay the wall out again leave a moved piece where it was put.
# A stub fails: a distance kept from the old start of the wall, a change left on one half of a split wall, a copy without it.
# needs: p33-edits-follow, p33-member-commands
import math, os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())

base = fr_last(FR_HOUSE + [FR_ON], "the house")
S = [i for i in fr_ids(base, 'w0/', 'stud')]
stud = min(S, key=lambda i: abs(fr_place(i) - 1.573))
X = fr_place(stud) + 0.1                                     # w0 runs along x from 0: where it is put in the world
CH = [FR_ON, cmd('member.edit', {"id": stud, "offset": 0.1, "size": "2x4"})]


def where(cmds, what, walls=True):
    """Where the one 2x4 stud of the outside walls stands in the world, one entry per wall that has it."""
    rr = fr_go(FR_HOUSE + CH + cmds + [FR_LIST, cmd('arch.inspect', {})], what)
    f = fr_lists(rr)[-1]
    ws = {f"w{w['id']}": w for w in [r for r in rr if isinstance(r, dict) and r.get('walls')][-1]['walls']}
    out = {}
    for m in f['memberList']:
        if m['size'] == '2x4' and m['role'] == 'stud':
            w = ws[m['id'].split('/')[0]]
            a, b = (w.get('start') or w['a'], w.get('end') or w['b'])
            n = math.dist(a, b)
            out[m['id'].split('/')[0]] = tuple(round(a[k] + (b[k] - a[k]) / n * m['at'], 3) for k in (0, 1))
    if f.get('sleeping'):
        fail(f"{what}: no change is without its place: {f['sleeping']}")
    return out


def there(got, want, what):
    if sorted(got) != sorted(want) or any(math.dist(got[k], want[k]) > 0.003 for k in want):
        fail(f"{what}: it stands at {got}, not at {want}")


there(where([], "moved"), {'w0': (X, 0)}, "moved")
there(where([cmd('arch.wall.stretch', {"id": "w0", "end": "end", "to": [7.3, 0]})], "end stretched"), {'w0': (X, 0)}, "the wall longer at its end")
there(where([cmd('arch.wall.stretch', {"id": "w0", "end": "start", "to": [-1, 0]})], "start stretched"), {'w0': (X, 0)}, "the wall longer at its start")
there(where([cmd('wall.split', {"id": "w0", "at": [4.6, 0]})], "split past it"), {'w0': (X, 0)}, "split past it")
there(where([cmd('wall.split', {"id": "w0", "at": [0.9, 0]})], "split before it"), {'w4': (X, 0)}, "split before it: it goes to the second wall")
there(where([cmd('framing', {"studSpacing": 0.6096})], "other spacing"), {'w0': (X, 0)}, "studs laid out at another distance")
ALL = ["a0000000", "a0000001", "a0000002", "a0000003"]
there(where([cmd('mirror', {"handles": ALL, "p1": [0, 10], "p2": [1, 10], "erase": False})], "mirrored"), {'w0': (X, 0), 'w4': (X, 20)}, "mirrored over y = 10")
there(where([cmd('mirror', {"handles": ALL, "p1": [10, 0], "p2": [10, 1], "erase": False})], "mirrored"), {'w0': (X, 0), 'w4': (20 - X, 0)}, "mirrored over x = 10")
there(where([cmd('copy', {"handles": ALL, "delta": [0, 9]})], "copied"), {'w0': (X, 0), 'w4': (X, 9)}, "copied")
there(where([cmd('move', {"handles": ALL, "delta": [2, 3]})], "moved"), {'w0': (X + 2, 3)}, "the walls moved")
print("ok: stretched, split, laid out again, mirrored, copied and moved")

# A piece round an opening goes with it.
king = fr_ids(base, 'w0/', 'trimmer')[0]
OP = [FR_ON, cmd('member.edit', {"id": king, "size": "2x4"})]
f = fr_last(FR_HOUSE + OP + [cmd('arch.opening.move', {"id": "o0", "offset": 3.8})], "the window moved")
if [m['size'] for m in f['memberList'] if m['id'] == king] != ['2x4'] or f.get('sleeping'):
    fail(f"the trimmer of the window keeps its size when the window moves: {[m for m in f['memberList'] if 'trimmer' in m['id']]}")
# And a joist goes with its room when the whole house moves.
j = fr_ids(base, 'r0/joist', 'joist')[4]
rr = fr_go(FR_HOUSE + [FR_ON, cmd('member.edit', {"id": j, "size": "2x8"}), cmd('arch.wall.stretch', {"id": "w0", "end": "end", "to": [6.4, 0]}), FR_LIST], "a wider house")
f = fr_lists(rr)[-1]
if len([m for m in f['memberList'] if m['id'].startswith('r0/joist') and m['size'] == '2x8']) != 1 or f.get('sleeping'):
    fail("the joist that was changed is the nearest one after the house grew")
print("PASS 04")
