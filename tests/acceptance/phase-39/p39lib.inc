# Phase-39 check helpers (remodelling: existing, demolish, new). A fixture, not a check (the gate runs only
# *.sh and *.py):
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p39lib.inc')).read())
# It loads phase 38's library, so run, cmd, fail, near, num, errors, was_refused, reply_with, inspected,
# objects_named, by_id, ROOT and cli_args are available. Names defined here start with st_ / ST_.
#
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-38', 'p38lib.inc')).read())

# What phase 39 adds (lengths in metres):
#   arch.status {"ids": ["w4", "o0", ...] | "all", "status": "existing" | "demolish" | "new" | "none"}
#     -> {"status": ..., "ids": [...]}. `none` takes the mark away. One undo step.
#   arch.inspect {"walls": true, "openings": true}: a wall or opening row gains "status" only when the
#     drawing has at least one mark. An unmarked object of a marked drawing reads "existing"; an opening
#     without its own mark follows its wall.
# House H: outer walls [0,0] [10,0] [10,8] [0,8] closed, 0.2 thick (w0..w3), and an inner wall W from
# [6,0] to [6,8], also 0.2 thick (w4); then roomdetect.
ST_HOUSE = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
            cmd('wall', {"points": [[6, 0], [6, 8]], "thickness": 0.2}),
            cmd('roomdetect', {})]
ST_INSPECT = cmd('arch.inspect', {"walls": True, "openings": True})


def st_go(cmds, what):
    """Run; fail on a refused step or a non-zero exit. Returns the replies."""
    rc, rr, so, se = run(cmds, expect_ok=False)
    if rc != 0 or errors(se):
        fail(f"{what}: {' | '.join(errors(se)[:4]) or se[-600:]}")
    return rr


def st_status(rows, kind, wall=None, nth=-1):
    """{id: status} of the nth inspect reply's `kind` list (walls or openings), or None when no row has one."""
    insp = inspected(rows, nth)
    out = {}
    for row in objects_named(insp, kind, kind):
        if wall is None or row.get('wall') == wall or row.get('id') == wall:
            out[row['id']] = row.get('status')
    return out


def st_wall_status(rows, nth=-1):
    return {row['id']: row.get('status') for row in objects_named(inspected(rows, nth), 'walls', 'walls')}


def st_has_status(rows, nth=-1):
    """Whether any wall or opening row of the nth inspect reply carries a status key."""
    insp = inspected(rows, nth)
    for key in ('walls', 'openings'):
        if isinstance(insp.get(key), list) and any('status' in row for row in insp[key]):
            return True
    return False


def st_refused(setup, bad, words, what):
    """`bad` is refused with every one of `words` in the message, and the drawing is what it was before it."""
    rc, rr, so, se = run(setup + [ST_INSPECT, bad, ST_INSPECT], expect_ok=False)
    errs = errors(se)
    if len(errs) != 1:
        fail(f"{what}: refused with one message: {errs or se[-300:]}")
    low = errs[0].lower()
    missing = [w for w in words if w.lower() not in low]
    if missing:
        fail(f"{what}: the message says {missing}: {errs[0]}")
    before, after = inspected(rr, 0), inspected(rr, 1)
    if before.get('walls') != after.get('walls') or before.get('openings', []) != after.get('openings', []):
        fail(f"{what}: a refused step changes nothing")
    return errs[0]
