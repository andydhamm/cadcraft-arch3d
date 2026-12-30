#!/usr/bin/env python3
# The count of the frame. `arch.inspect {"framing": true, "count": true}` gives rows of role, size, stock length and level that
# add up to the member list, piece for piece and metre for metre; every stock length is one a yard sells and no shorter than
# the longest piece in its row; a piece longer than the longest board is marked and still counted; posts, beams and the deck's
# own frame are counted; keys are stable. The rafters and the studs of a plain house are counted by hand here.
# A stub fails: a count that is a constant, that leaves pieces out, or that rounds a piece down to a shorter board.
# needs: p33-count, p33-count-inspect
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())

FT = 0.3048
NA = [round(n * FT, 4) for n in (8, 10, 12, 14, 16, 18, 20)]
METRIC = [2.4, 3.0, 3.6, 4.2, 4.8, 5.4, 6.0]


def agree(f, what, stock, hand=0):
    """The rows against the member list. `hand`: how many rows of posts, beams and decks are beside it."""
    rows = fr_rows(f, what)
    keys = [(r['key'], r['role'], r['level'], r['cutLength'] if r['tooLong'] else None) for r in rows]
    if len(set(keys)) != len(keys):
        fail(f"{what}: two rows are the same: {keys}")
    laid = {}
    for m in f['memberList']:
        laid.setdefault((m['role'], m['size']), []).append(m['length'])
    got = {}
    for r in rows:
        if r['role'] in ('post', 'beam') or r['role'].startswith('deck'):
            continue
        n, total = got.get((r['role'], r['size']), (0, 0.0))
        got[(r['role'], r['size'])] = (n + r['count'], total + r['totalLength'])
        if r['tooLong']:
            if r['stockLength'] is not None or r['cutLength'] <= stock[-1]:
                fail(f"{what}: a piece is too long only past the longest board: {r}")
        elif not any(abs(r['stockLength'] - s) < 1e-3 for s in stock) or r['cutLength'] > r['stockLength'] + 1e-6:
            fail(f"{what}: {r['stockLength']} is no board a yard sells, or too short for its longest piece: {r}")
        else:
            shorter = [s for s in stock if s < r['stockLength'] - 1e-3]
            if shorter and r['cutLength'] <= shorter[-1] - 1e-6:
                fail(f"{what}: {r['cutLength']} fits in a board of {shorter[-1]}: {r}")
    want = {k: (len(v), sum(v)) for k, v in laid.items()}
    if set(got) != set(want):
        fail(f"{what}: the count has other roles and sizes than the frame: {sorted(set(got) ^ set(want))[:6]}")
    for k, (n, total) in want.items():
        if got[k][0] != n or abs(got[k][1] - total) > 1e-3 * max(1, n):
            fail(f"{what}: {k}: {got[k]} counted, {n} pieces of {total:.3f} m in the frame")
    return rows


# 1. A plain house, and two kinds of piece by hand.
f = fr_last(FR_HOUSE + [FR_ON], "a plain house", FR_COUNT)
rows = agree(f, "a plain house", NA)
# Rafters 0.6096 apart over 6.0 m: the first and the last stand inside the gable walls, ten pairs. Each goes from 0.4 m outside the
# wall's face to the ridge board: run 2.0 + 0.1 + 0.4 - 0.019, times the slope's sqrt(1 + 0.25), and the plumb cut's half inch.
raf = [r for r in rows if r['role'] == 'rafter']
if sum(r['count'] for r in raf) != 20 or any(abs(r['stockLength'] - 10 * FT) > 1e-3 or r['size'] != '2x8' for r in raf):
    fail(f"twenty 2x8 rafters of about 2.73 m, each from a board of 10 feet: {raf}")
if not all(r['key'] == 'lumber/2x8/10ft' for r in raf):
    fail(f"the key of a 2x8 from a board of 10 feet is lumber/2x8/10ft: {[r['key'] for r in raf]}")
studs = sum(r['count'] for r in rows if r['role'] == 'stud')
if studs != len(fr_ids(f, '', 'stud')) or studs < 38:
    fail(f"the studs of four walls: {studs}")
print("ok: the count adds up to the member list; twenty rafters from 10-foot boards; keys as agreed")

# 2. Metric boards, and a wall longer than any board.
f = fr_last([fr_wall([[0, 0], [9, 0], [9, 4], [0, 4]]), cmd('roomdetect', {}), cmd('framing', {"enabled": True, "standard": "metric"})], "a metric house", FR_COUNT)
rows = agree(f, "a metric house", METRIC)
long = [r for r in rows if r['tooLong']]
if not long or not all(r['key'].startswith('lumber/45x') and r['key'].endswith('/long') for r in long):
    fail(f"the plates of a wall of 9 m are longer than a board of 6 m: they are marked and keyed .../long: {[r['key'] for r in rows]}")
if not any(r['key'] == 'lumber/45x145/3m' for r in rows):
    fail(f"studs of 45x145 come from boards named in metres: {sorted({r['key'] for r in rows})}")
print("ok: metric boards; what is longer than a board is marked and counted")

# 3. Posts, beams and a deck.
f = fr_last(FR_HOUSE + [cmd('post', {"at": [9, 1], "size": 0.14, "height": 2.4}), cmd('post', {"at": [9, 3], "size": 0.14, "height": 2.4}),
                        cmd('beam', {"from": [9, 1], "to": [9, 3], "width": 0.14, "depth": 0.24, "bottom": 2.4}), FR_ON], "a house with posts", FR_COUNT)
rows = agree(f, "a house with posts", NA)
posts, beams = ([r for r in rows if r['role'] == k] for k in ('post', 'beam'))
if sum(r['count'] for r in posts) != 2 or sum(r['count'] for r in beams) != 1 or abs(sum(r['totalLength'] for r in posts) - 4.8) > 1e-3:
    fail(f"two posts of 2.4 m and one beam are counted: {posts} {beams}")
f = fr_last(FR_HOUSE + [cmd('level.edit', {"level": 0, "elevation": 0.6}), cmd('deck', {"polygon": [[6.1, 0], [9.1, 0], [9.1, 4], [6.1, 4], [6.1, 0]]}), FR_ON], "a house with a deck", FR_COUNT)
rows = agree(f, "a house with a deck", NA)
if not [r for r in rows if r['role'] == 'deckJoist' and r['count'] > 3]:
    fail(f"the joists of a deck are counted as deckJoist: {sorted({r['role'] for r in rows})}")
print("ok: posts, beams and the deck's frame are counted")

# 4. No frame, no count; and the same drawing gives the same rows.
rr = fr_go(FR_HOUSE + [cmd('arch.inspect', {"framing": True, "count": True})], "a house without a frame")
if reply_with(rr, 'framing')['framing'].get('count') not in ([], None):
    fail("a house without a frame has nothing to count")
a, b = (fr_last(FR_HOUSE + [FR_ON], "again", FR_COUNT)['count'] for _ in range(2))
if a != b:
    fail("the same house gives the same rows in the same order")
print("PASS 01")
