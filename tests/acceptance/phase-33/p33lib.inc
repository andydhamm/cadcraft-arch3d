# Phase-33 check helpers (the count of the frame and changes by hand). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())
# It loads phase 31's library (which loads the earlier ones): run, cmd, fail, near, num, errors, was_refused, reply_with, inspected.
# Names defined here start with fr_ / FR_.
import os
__p33_file, __file__ = __file__, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')
exec(open(__file__).read())
__file__ = __p33_file

FR_NOTICE = 'Sizes are not calculated.'
FR_MM = 0.0015


def fr_wall(points, **k):
    return cmd('wall', {"points": points, "closed": len(points) > 2, "thickness": 0.2, "exterior": True, "height": 2.7, **k})


# A plain house of 6.0 x 4.0 m: w0 south with the window o0, w1 east, w2 north with the door o1, w3 west; a gable roof.
FR_HOUSE = [
    fr_wall([[0, 0], [6, 0], [6, 4], [0, 4]]),
    cmd('window', {"wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9}),
    cmd('door', {"wall": "w2", "offset": 2.0, "width": 0.9, "height": 2.05}),
    cmd('roomdetect', {}),
    cmd('roofauto', {"style": "gable", "pitch": 6, "overhang": 0.4, "thickness": 0.25}),
]
FR_ON = cmd('framing', {"enabled": True})
FR_SHOW = cmd('framing', {"show": "house"})
FR_LIST = cmd('arch.inspect', {"framing": True, "members": True})
FR_COUNT = cmd('arch.inspect', {"framing": True, "members": True, "count": True})


def fr_go(cmds, what, **kw):
    """Run them all; every one must be accepted. The replies."""
    rc, rr, so, se = run(cmds, expect_ok=False, **kw)
    if rc != 0 or errors(se):
        fail(f"{what}: refused: {' | '.join(errors(se)[:3]) or se[-500:]}")
    return rr


def fr_lists(rr):
    """The 'framing' object of every arch.inspect reply that has a member list, in order."""
    return [r['framing'] for r in rr if isinstance(r, dict) and isinstance(r.get('framing'), dict) and 'memberList' in r['framing']]


def fr_last(cmds, what, ask=None, **kw):
    hits = fr_lists(fr_go(list(cmds) + [ask or FR_LIST], what, **kw))
    if not hits:
        fail(f"{what}: arch.inspect gave no member list")
    if hits[-1].get('truncated'):
        fail(f"{what}: the list of a small house is whole")
    return hits[-1]


def fr_ids(f, start='', role=None):
    return [m['id'] for m in f['memberList'] if m['id'].startswith(start) and (role is None or m['role'] == role)]


def fr_one(f, mid, what):
    hits = [m for m in f['memberList'] if m['id'] == mid]
    if len(hits) != 1:
        fail(f"{what}: {len(hits)} pieces are called {mid}: {fr_ids(f, mid.split('@')[0])[:12]}")
    return hits[0]


def fr_place(mid):
    """The distance along its wall that the id of a laid-out piece says."""
    return float(mid.split('@')[1].split('#')[0])


def fr_rows(f, what):
    rows = f.get('count')
    if not isinstance(rows, list) or not rows:
        fail(f"{what}: arch.inspect {{framing, count}} has no list `count`: {sorted(f)[:40]}")
    for r in rows:
        for k in ('key', 'role', 'size', 'count', 'cutLength', 'totalLength', 'stockLength', 'tooLong', 'level'):
            if k not in r:
                fail(f"{what}: a row of the count has no `{k}`: {r}")
    return rows


def fr_asleep(f, what):
    s = f.get('sleeping')
    if not isinstance(s, list):
        fail(f"{what}: arch.inspect {{framing, members}} has no list `sleeping`: {sorted(f)[:40]}")
    return s


def fr_refused(setup, bad, what, word=None):
    rc, rr, so, se = run(list(setup) + [bad], expect_ok=False)
    if not errors(se):
        fail(f"{what}: it was taken")
    if 'panicked' in se:
        fail(f"{what}: it panicked: {se[-600:]}")
    if word and word.lower() not in ' '.join(errors(se)).lower():
        fail(f"{what}: the refusal does not say `{word}`: {errors(se)[:2]}")
