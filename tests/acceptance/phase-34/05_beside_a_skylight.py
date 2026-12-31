#!/usr/bin/env python3
# A skylight between two trusses changes nothing; one that a truss would cross moves that truss to its side and gets two on each side;
# no piece of a truss lies in the hole. One too wide for that keeps the roof's rafters and says so; so does a dormer.
# A stub fails: a chord through the glass, a gap wider than asked for without a word.
# needs: p34-truss-holes, p34-truss-command
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p34lib.inc')).read())


def lit(x, width, what):
    return fr_last(tr_house() + [cmd('skylight', {"at": [x, 1.8], "width": width, "length": 0.9}), tr_on()], what)


plain = tr_list(fr_last(tr_house() + [tr_on()], "no skylight"), "no skylight")
at = sorted(t['at'][0] for t in plain)
mid = (at[7] + at[8]) / 2
f = lit(mid, 0.45, "between two trusses")
if [round(x, 3) for x in sorted(t['at'][0] for t in tr_list(f, "between"))] != [round(x, 3) for x in at]:
    fail("a skylight that fits between two trusses moves none")
f = lit(at[7], 0.5, "over a truss")
xs = sorted(t['at'][0] for t in tr_list(f, "over a truss"))
lo, hi = at[7] - 0.25, at[7] + 0.25
if any(lo - 0.018 < x < hi + 0.018 for x in xs):
    fail(f"no truss stands in the hole from {lo:.2f} to {hi:.2f}: {xs}")
left, right = [x for x in xs if lo - 0.12 < x < lo], [x for x in xs if hi < x < hi + 0.12]
if len(left) != 2 or len(right) != 2:
    fail(f"two trusses side by side on each side of it: {left} and {right} of {xs}")
near(left[1] - left[0], 0.038, 0.002, "the two lie face to face")
gaps = [b - a for a, b in zip(xs, xs[1:])]
if max(gaps) > TR_STEP + 0.05:
    fail(f"nowhere further apart than asked for: {max(gaps):.3f}")
for what, f in [("a wide skylight", lit(5.0, 1.5, "a wide skylight")),
                ("a dormer", fr_last(tr_house(depth=9, pitch=9) + [cmd('dormer', {"at": [5, 1.5], "width": 2.0}), tr_on()], "a dormer"))]:
    if tr_list(f, what) or 'keeps rafters' not in tr_notes(f) or what.split()[-1] not in tr_notes(f):
        fail(f"{what}: the roof keeps rafters and says why: {tr_notes(f)}")
print("PASS 05")
