#!/usr/bin/env python3
# Cabinets carry the kitchen trade's codes, sizes in whole inches (round(m / 0.0254)). Along the south wall of a 6 x 4
# kitchen: a 0.6096 m base with doors B24, a 0.4572 m drawer base DB18, a 0.9144 m base with a sink placed over its
# centre SB36 (sinkBase true), two 0.6096 m bases with a sink centred in the 0.1 m gap between them (neither marked:
# B24, B24), a 0.762 m vanity base with a lavatory over it SB30, a 0.762 x 0.762 m wall cabinet W3030 and a 0.6096 x
# 2.1336 m tall cabinet T2484. cabinet.edit {"sinkBase": false} makes the sink base B36 again. Corners, after phase 18's
# corner set-ups: a blind base BBC<w>, a blind wall cabinet WBC<w>, a lazy susan LS<w>, a diagonal base BDC<w> and a
# diagonal wall cabinet WDC<w>, <w> the cabinet's width in inches.
# A stub fails: no mark, metres or truncated inches, a sink base from the style or from any fixture nearby, a sink
# across a gap marking a cabinet, corners coded as plain bases, a sinkBase that cannot be cleared.
# needs: p31-cabinet-codes, p31-sink-base, p31-marks, p31-inspect-types
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

KROOM = room_cmds(0, 0, 6, 4)          # inner faces x 0..6, y 0..4; w0 runs +x from x = -0.1 (offset = x + 0.1)


def _base(cx, w, **kw):
    return cmd('cabinet', dict({"kind": "base", "wall": "w0", "offset": round(cx + 0.1, 6), "width": w}, **kw))


RUN = [_base(0.2 + 0.6096 / 2, 0.6096),                                  # cb0 B24, x 0.2..0.8096
       _base(0.8096 + 0.4572 / 2, 0.4572, fronts="drawers"),             # cb1 DB18
       _base(1.2668 + 0.9144 / 2, 0.9144),                               # cb2 SB36 (sink below), x 1.2668..2.1812
       _base(2.4 + 0.6096 / 2, 0.6096),                                  # cb3 B24, x 2.4..3.0096
       _base(3.1096 + 0.6096 / 2, 0.6096),                               # cb4 B24, x 3.1096..3.7192 (gap 3.0096..3.1096)
       _base(4.2 + 0.762 / 2, 0.762),                                    # cb5 SB30 (lavatory), x 4.2..4.962
       cmd('cabinet', {"kind": "wall", "wall": "w0", "offset": round(0.2 + 0.381 + 0.1, 6), "width": 0.762, "height": 0.762}),  # cb6 W3030
       cmd('cabinet', {"kind": "tall", "wall": "w1", "offset": 2.0, "width": 0.6096, "height": 2.1336}),                       # cb7 T2484
       cmd('fixture', {"kind": "sink", "at": [round(1.2668 + 0.4572, 6), 0.0]}),    # centre over cb2
       cmd('fixture', {"kind": "sink", "at": [3.0596, 0.0]}),                       # centre in the cb3 | cb4 gap
       cmd('fixture', {"kind": "lavatory", "at": [4.581, 0.0]})]                    # centre over cb5
WANT = {'cb0': ('B24', False), 'cb1': ('DB18', False), 'cb2': ('SB36', True), 'cb3': ('B24', False), 'cb4': ('B24', False),
        'cb5': ('SB30', True), 'cb6': ('W3030', False), 'cb7': ('T2484', False)}


def _cabs(rr):
    return {c.get('id'): c for c in objects_named(inspected(rr), 'cabinets', 'cabinets')}


def _inch(m):
    return int(math.floor(num(m, 'a cabinet size') / 0.0254 + 0.5))


# 0. The set-up (true today): eight cabinets of the planned sizes, three fixtures.
rr = sh_run_ok(KROOM + RUN + [TY_INSPECT], "the kitchen run")
cabs = _cabs(rr)
if sorted(cabs) != sorted(WANT):
    fail(f"set-up: cabinets cb0..cb7: {sorted(cabs)}")
for cid, w in (('cb0', 24), ('cb1', 18), ('cb2', 36), ('cb5', 30), ('cb6', 30), ('cb7', 24)):
    if _inch(cabs[cid].get('width')) != w:
        fail(f"set-up: {cid} is {w} inches wide: width {cabs[cid].get('width')}")
if len(objects_named(inspected(rr), 'fixtures', 'fixtures')) != 3:
    fail("set-up: two sinks and a lavatory")
print("ok: set-up, eight cabinets and three fixtures")

# 0b. Corners (phase 18's set-ups, 12_corners.py, in the same 6 x 4 kitchen).
SOUTH = cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 0.55, "widths": [0.9, 0.6, 0.6]})       # x 0..0.9 into the corner
WEST = cmd('cabinet', {"kind": "base", "wall": "w3", "offset": 2.6, "widths": [0.6, 0.6]})               # ends at y 0.6 (blind)
SOUTH_W = cmd('cabinet', {"kind": "wall", "wall": "w0", "offset": 0.55, "widths": [0.9, 0.6]})          # wall cabinets x 0..1.5
WEST_W = cmd('cabinet', {"kind": "wall", "wall": "w3", "offset": 2.895, "widths": [0.6, 0.6]})          # ends at y 0.305 (blind)
S2 = cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 1.3, "widths": [0.6, 0.6]})                 # x 0.9..2.1
W2 = cmd('cabinet', {"kind": "base", "wall": "w3", "offset": 2.3, "widths": [0.6, 0.6]})                 # y 0.9..2.1
PUSH = cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 0.55, "width": 0.9})                      # lazy susan
S2W = cmd('cabinet', {"kind": "wall", "wall": "w0", "offset": 1.3, "widths": [0.6, 0.6]})
W2W = cmd('cabinet', {"kind": "wall", "wall": "w3", "offset": 2.3, "widths": [0.6, 0.6]})
PUSHW = cmd('cabinet', {"kind": "wall", "wall": "w0", "offset": 0.55, "width": 0.9, "corner": "diagonal"})


def _corners(rr, what):
    out = {}
    for c in objects_named(inspected(rr), 'cabinets', 'cabinets'):
        co = c.get('corner')
        if isinstance(co, dict):
            out[(c.get('kind'), co.get('style'))] = c
    return out


CASES = [(KROOM + [SOUTH, WEST, SOUTH_W, WEST_W], [('base', 'blind', 'BBC'), ('wall', 'blind', 'WBC')], "blind corners"),
         (KROOM + [S2, W2, PUSH, S2W, W2W, PUSHW], [('base', 'lazySusan', 'LS'), ('wall', 'diagonal', 'WDC')], "lazy susan and diagonal wall"),
         (KROOM + [S2, W2, PUSH, cmd('cabinet.edit', {"id": "cb4", "corner": "diagonal"})], [('base', 'diagonal', 'BDC')], "diagonal base")]
CORNER_ROWS = []
for setup, wants, what in CASES:
    rr = sh_run_ok(setup + [TY_INSPECT], what)
    got = _corners(rr, what)
    for kind, style, prefix in wants:
        c = got.get((kind, style))
        if c is None:
            fail(f"{what} set-up: a {kind} cabinet with a {style} corner: {[(k, s) for k, s in got]}")
        CORNER_ROWS.append((what, kind, style, prefix, c))
print("ok: set-up, the five corner cabinets (blind base and wall, lazy susan, diagonal base and wall)")

# 1. The codes and the sink bases.
for cid, (code, sink) in WANT.items():
    row = ty_need(cabs[cid], ['mark', 'sinkBase'], f"cabinet {cid}")
    if row['mark'] != code:
        fail(f"{cid} ({row.get('kind')}, width {row.get('width')}, height {row.get('height')}, fronts {row.get('fronts')}) is {code}, got {row['mark']!r}")
    if row['sinkBase'] is not sink:
        fail(f"{cid}: sinkBase is {sink} (a sink or lavatory centred over it; a sink across a gap marks neither): {row['sinkBase']!r}")
print("ok: B24 DB18 SB36 B24 B24 SB30 W3030 T2484; the sink across the gap marks neither cabinet")

# 2. The user clears the mark.
rr = sh_run_ok(KROOM + RUN + [cmd('cabinet.edit', {"id": "cb2", "sinkBase": False}), TY_INSPECT], "cabinet.edit sinkBase false")
c = _cabs(rr)
if c['cb2'].get('mark') != 'B36' or c['cb2'].get('sinkBase') is not False or c['cb5'].get('mark') != 'SB30':
    fail(f"cabinet.edit sinkBase false makes cb2 B36 and leaves cb5 SB30: cb2 {c['cb2'].get('mark')!r} "
         f"{c['cb2'].get('sinkBase')!r}, cb5 {c['cb5'].get('mark')!r}")
print("ok: cabinet.edit sinkBase false: cb2 is B36")

# 3. The corner codes.
for what, kind, style, prefix, c in CORNER_ROWS:
    want = f"{prefix}{_inch(c.get('width'))}"
    ty_need(c, ['mark'], f"{what}: the {style} {kind} corner {c.get('id')}")
    if c['mark'] != want:
        fail(f"{what}: the {style} {kind} corner cabinet {c.get('id')} (width {c.get('width')}) is {want}, got {c['mark']!r}")
print("ok: BBC, WBC, LS, WDC and BDC with their widths in inches")
print("PASS 09")
