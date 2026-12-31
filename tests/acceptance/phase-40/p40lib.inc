# Phase-40 check helpers (house details; B1: shutters). A fixture, not a check (the gate runs only
# *.sh and *.py):
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p40lib.inc')).read())
# It loads phase 39's library, so run, cmd, fail, near, num, errors, was_refused, reply_with, inspected,
# objects_named, by_id, probe_cmd, probed, expect_hits, glb, _acc and ROOT are available. Names defined
# here start with sh_ / SH_ / SHUT_.
#
# What B1 adds (lengths in metres):
#   opening.edit {"id": "o0", "shutters": {"kind": "louvred|panelled|boardAndBatten", "width": m,
#       "material": key, "hardware": bool}} sets a pair of shutters beside the frame, on the wall's
#       outside face; "shutters": null takes them away. `width` omitted is half the opening's width.
#       The shutter's back stands 5 mm off the outer surface of the covering (the wall type's outer
#       face, plus any wall trim), its depth is 0.04 m, and its height is the opening's.
#   arch.inspect {"openings": true}: a row with shutters gains "shutters": {"kind", "width" (the size
#       of its own, or null for half the opening), "material", "hardware"}.
#   A window schedule (and a door schedule) can take the column "shutters": the kind and the
#       effective width, e.g. "louvred 0.600"; "" for an opening without shutters.
# House B: outer walls [0,0] [10,0] [10,8] [0,8] closed, 0.2 thick, 2.7 high (w0..w3); the south wall
# w0 runs +x with its outside on the right (y below -0.1).
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-39', 'p39lib.inc')).read())

SH_BOX = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2, "height": 2.7})]
SH_INSPECT = cmd('arch.inspect', {"walls": True, "openings": True, "views": True, "schedules": True})
SH_DIGEST = cmd('build3d', {"digest": True})
SH_DIGEST_INC = cmd('build3d', {"digest": True, "incremental": True})


def sh_window(wall, offset, width=1.2, height=1.2, sill=0.9, **extra):
    p = {"wall": wall, "offset": offset, "width": width, "height": height, "sill": sill, "casingSides": "none"}
    p.update(extra)
    return cmd('window', p)


def sh_shutters(oid, sh=None):
    """opening.edit setting `sh` (a dict, or None to take the shutters away) on `oid`."""
    return cmd('opening.edit', {"id": oid, "shutters": sh})


def sh_go(cmds, what, **kw):
    """Run; fail on a refused step or a non-zero exit. Returns the replies."""
    rc, rr, so, se = run(cmds, expect_ok=False, **kw)
    if rc != 0 or errors(se):
        fail(f"{what}: {' | '.join(errors(se)[:4]) or se[-600:]}")
    return rr


def sh_openings(rows, nth=-1):
    """{id: row} of the nth arch.inspect reply's openings."""
    return {row['id']: row for row in objects_named(inspected(rows, nth), 'openings', 'openings')}


def sh_shutter_row(rows, oid='o0', nth=-1):
    row = sh_openings(rows, nth).get(oid)
    if row is None:
        fail(f"no opening {oid} in {sh_openings(rows, nth)}")
    if 'shutters' not in row:
        fail(f"{oid} reports no shutters: {row}")
    return row['shutters']


def sh_no_shutters(rows, oid='o0', nth=-1):
    row = sh_openings(rows, nth).get(oid)
    if row is None:
        fail(f"no opening {oid} in {sh_openings(rows, nth)}")
    if row.get('shutters') is not None:
        fail(f"{oid} has shutters {row.get('shutters')} and should not")
    return row


def sh_refused(setup, bad, words, what):
    """`bad` is refused with every one of `words` in the message, and the drawing is what it was before it."""
    rc, rr, so, se = run(setup + [SH_INSPECT, bad, SH_INSPECT], expect_ok=False)
    errs = errors(se)
    if len(errs) != 1:
        fail(f"{what}: refused with one message: {errs or se[-300:]}")
    low = errs[0].lower()
    missing = [w for w in words if w.lower() not in low]
    if missing:
        fail(f"{what}: the message says {missing}: {errs[0]}")
    before, after = inspected(rr, 0), inspected(rr, 1)
    if before.get('walls') != after.get('walls') or before.get('openings') != after.get('openings'):
        fail(f"{what}: a refused step changes nothing")
    return errs[0]


def sh_export(cmds, out, fmt, what='export'):
    """Export through the `export` command; fail unless the file appears."""
    sh_go(cmds + [cmd('export', {"path": out, "format": fmt})], f"{what} {fmt} to {out}")
    if not os.path.exists(out):
        fail(f"{what}: export {fmt} wrote no {out}")
    return out


def sh_node_bounds(j, name):
    """(min, max) of the POSITION accessor of the one node called `name` in a glTF JSON chunk."""
    nodes = [nd for nd in j.get('nodes', []) if nd.get('name') == name and 'mesh' in nd]
    if len(nodes) != 1:
        fail(f"one node {name}: {[nd.get('name') for nd in j.get('nodes', []) if 'shutter' in nd.get('name', '')][:12]}")
    prim = j['meshes'][nodes[0]['mesh']]['primitives'][0]
    acc = j['accessors'][prim['attributes']['POSITION']]
    if 'min' not in acc or 'max' not in acc:
        fail(f"node {name}: its POSITION accessor has no min/max")
    return tuple(acc['min']), tuple(acc['max'])


def sh_node_positions(j, binc, name):
    """The POSITION triples of the one node called `name`."""
    nodes = [nd for nd in j.get('nodes', []) if nd.get('name') == name and 'mesh' in nd]
    if len(nodes) != 1:
        fail(f"one node {name}: {[nd.get('name') for nd in j.get('nodes', []) if 'shutter' in nd.get('name', '')][:12]}")
    prim = j['meshes'][nodes[0]['mesh']]['primitives'][0]
    return _acc(j, binc, prim['attributes']['POSITION'])


def sh_box_of(bounds, want, tol=1e-3):
    """Assert a (min, max) pair is the expected box, per axis."""
    (lo, hi), (want_lo, want_hi) = bounds, want
    for i, axis in enumerate('xyz'):
        if abs(lo[i] - want_lo[i]) > tol or abs(hi[i] - want_hi[i]) > tol:
            fail(f"box: expected {want_lo}..{want_hi}, got {lo}..{hi} (axis {axis})")
    return True


def sh_probe(rows, cases, what, nth=-1):
    """cases: [([x, y, z], want)] with want None (nothing there) or a part name; reads the nth probing reply."""
    expect_hits(rows, cases, what, nth=nth)
