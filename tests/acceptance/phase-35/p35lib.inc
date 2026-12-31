# Phase-35 check helpers for the commands (cadcraft-cli). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p35lib.inc')).read())
# It loads phase 31's library (which loads the earlier ones). Names defined here start with eb_ / EB_.
# Parameters are written as dict(...), never as a brace literal behind a command's name.
import os
__p35_file, __file__ = __file__, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')
exec(open(__file__).read())
__file__ = __p35_file

EB_OPENINGS = cmd('arch.inspect', dict(openings=True))
EB_WALLS = cmd('arch.inspect', dict(walls=True))
EB_UNDO = cmd('u', dict())
EB_ROOMS = cmd('roomdetect', dict())


def eb_c(name, /, **params):
    return cmd(name, params)


def eb_walls(points, **more):
    p = dict(points=points, closed=len(points) > 2, thickness=0.2, exterior=True, height=2.7)
    p.update(more)
    return cmd('wall', p)


# 6.0 x 4.0 m on the walls' middle lines, 0.2 thick: w0 south, w1 east, w2 north, w3 west; the room r0.
EB_HOUSE = [eb_walls([[0, 0], [6, 0], [6, 4], [0, 4]]), EB_ROOMS]


def eb_run(cmds, what):
    """Run them; every one must be accepted. The replies."""
    rc, rr, so, se = run(cmds, expect_ok=False)
    bad = errors(se)
    if rc != 0 or bad:
        fail(what + ': refused: ' + (' | '.join(bad[:3]) or se[-500:]))
    return rr


def eb_setup(cmds, what):
    """The set-up alone, so that a refused set-up is never taken for the missing feature."""
    rc, rr, so, se = run(cmds, expect_ok=False)
    if rc != 0 or errors(se):
        print('SETUP REFUSED: ' + what + ': ' + ' | '.join(errors(se)[:3]))
        sys.exit(3)
    return rr


def eb_list(rr, key='openings', nth=-1):
    hits = [r[key] for r in rr if isinstance(r, dict) and 'activeCamera' in r and isinstance(r.get(key), list)]
    if not hits:
        fail('no arch.inspect reply with ' + key)
    return hits[nth]


def eb_by_id(rr, key='openings', nth=-1):
    return {o['id']: o for o in eb_list(rr, key, nth)}


def eb_refused(setup, bad, ask, key, words, what):
    """`bad` is refused with all `words` in the message, and the list `key` stays as it was."""
    eb_setup(list(setup) + [ask], what)
    rc, rr, so, se = run(list(setup) + [ask, bad, ask], expect_ok=False)
    said = errors(se)
    if not said:
        fail(what + ': it must be refused')
    text = ' '.join(said)
    if 'unknown command' in text:
        fail(what + ': ' + text[:200])
    for w in words:
        if w.lower() not in text.lower():
            fail(f"{what}: the refusal must name {w!r}: {text[:300]}")
    if eb_list(rr, key, -1) != eb_list(rr, key, -2):
        fail(what + ': a refused command must change nothing')
