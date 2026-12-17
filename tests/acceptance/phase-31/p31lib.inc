# Phase-31 check helpers (typed doors, windows and cabinets; marks). A fixture, not a check (the gate runs only *.sh and *.py):
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())
# It loads phase 21's library (which loads 20, 19, 17, 16, 15, 14, 13, 12, 11 and 10), so run, cmd, fail, near, num,
# errors, was_refused, inspected, objects_named, by_id, room_cmds, ROOM, the probe helpers (probe_cmd, expect_hits),
# the GLB and IFC readers and the sh_ schedule/elevation/plan helpers are available. Names defined here start with
# ty_ / TY_, so no earlier library's name is redefined.
#
# What phase 31 adds (lengths in metres; JSON strings kebab-case; params, replies and inspect keys camelCase):
#  1. Types. A door's type: operation none|swing|dual-swing|sliding|pocket|bifold|overhead|fixed|shower, leaves 0..4,
#     leaf none|slab|panelled|glazed|half-glazed|sectional|one-piece, styleNumber 1..99 (default 1). A window's type:
#     operation single-hung|double-hung|slider|casement|awning|hopper|fixed|picture, projection flat|bay|box|bow,
#     sashes 1..9, styleNumber, projectionDepth (default 0.6, 0.3..1.2), sideAngle (degrees, default 45, 30..60; a box
#     is always 90). Garage doors are always overhead (leaf sectional or one-piece); a cased opening is none/0/none.
#     Leaves follow the width unless a command set them: swing, dual-swing or pocket >= 1.2 m -> 2, bifold > 0.9 m -> 2,
#     else 1 (sliding 2).
#  2. door / window / garagedoor take style (a table name, unknown names refused as before), label (free text that
#     changes nothing), mark, and the field params operation, leaves, leaf, styleNumber (doors) / operation,
#     projection, sashes, styleNumber, projectionDepth, sideAngle (windows). Order: style -> mark -> fields. The
#     replies' openings[] rows gain mark. opening.edit takes the same params.
#  3. Marks: door D + location (0 exterior, 1 interior: the host wall's `exterior` flag) + operation + leaves + leaf
#     digits + 2-digit styleNumber (D112101 = interior swing, 2 slab leaves, 01); window W + operation + projection +
#     sashes + 2-digit styleNumber (double-hung W20201). Digits: door operation none 0 swing 1 dual-swing 2 sliding 3
#     pocket 4 bifold 5 overhead 6 fixed 7 shower 8; leaf none 0 slab 1 panelled 2 glazed 3 half-glazed 4 sectional 5
#     one-piece 6; window operation single-hung 1 double-hung 2 slider 3 casement 4 awning 5 hopper 6 fixed 7 picture 8;
#     projection flat 0 bay 1 box 2 bow 3. A refused mark's error says "digit N (field)" with N counted after the
#     letter; a location digit that disagrees with the wall also names the wall id.
#  4. arch.inspect {"openings": true} rows gain operation, leaves, leaf (doors) | projection, sashes, projectionDepth,
#     sideAngle (windows), styleNumber, mark, label (null if none), exterior, panes [{centre, normal, width, height}]
#     (every glass pane, centre in the middle of the glass) and leafBoxes [{centre, normal, width, height, thickness}]
#     (every door leaf, closed). Cabinet rows gain mark (trade code) and sinkBase.
#  5. build3d probe parts gain sash, mullion, seat, headboard; a projecting window's roof probes as roof.
#  6. Cabinet trade codes in whole inches (round(m / 0.0254)): B24, DB18, SB36, W3030, T2484, BBC/WBC/BDC/WDC/LS + width.
#     Placing fixture {"kind": "sink"} with its centre over a base cabinet makes it a sink base; cabinet.edit {sinkBase}.
#  7. schedule / schedule.edit {"group": "type" | "none"} and the column "type" (title "Type"); grouped rows: number =
#     the mark, count = members. planview.edit {"labels": {"marks": true}} -> plan labels of kind typeMark.
import os, json, math
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-21', 'p21lib.inc')).read())

# A 4 x 4 room with exterior 0.2 m walls w0 (south, +x along y = -0.1; exterior face y = -0.2) .. w3, plus a free
# interior wall w4 along y = 6 (0.12 m thick, x 0..6).
TY_SETUP = ROOM + [cmd('wall', {"points": [[0.0, 6.0], [6.0, 6.0]], "thickness": 0.12, "height": 2.4, "exterior": False})]
TY_INSPECT = cmd('arch.inspect', {"walls": True, "levels": True, "rooms": True, "openings": True, "cabinets": True,
                                  "fixtures": True})
DOOR_OPS = {'none': 0, 'swing': 1, 'dual-swing': 2, 'sliding': 3, 'pocket': 4, 'bifold': 5, 'overhead': 6, 'fixed': 7,
            'shower': 8}
LEAF_KINDS = {'none': 0, 'slab': 1, 'panelled': 2, 'glazed': 3, 'half-glazed': 4, 'sectional': 5, 'one-piece': 6}
WINDOW_OPS = {'single-hung': 1, 'double-hung': 2, 'slider': 3, 'casement': 4, 'awning': 5, 'hopper': 6, 'fixed': 7,
              'picture': 8}
PROJECTIONS = {'flat': 0, 'bay': 1, 'box': 2, 'bow': 3}
# The exact style table: name -> (operation, leaves ('w' = follows the width), leaf) for doors, (operation, projection,
# sashes) for windows. styleNumber is 1 for all of them.
TY_DOOR_TABLE = {'hinged': ('swing', 'w', 'slab'), 'hinged double': ('swing', 2, 'slab'), 'french': ('swing', 2, 'glazed'),
                 'glass': ('swing', 1, 'glazed'), 'dual-swing': ('dual-swing', 'w', 'slab'),
                 'sliding': ('sliding', 2, 'glazed'), 'pocket': ('pocket', 'w', 'slab'),
                 'pocket double': ('pocket', 2, 'slab'), 'bifold': ('bifold', 'w', 'slab'),
                 'bifold double': ('bifold', 2, 'slab'), 'fixed': ('fixed', 1, 'glazed'),
                 'glass-panel': ('fixed', 1, 'glazed'), 'shower': ('shower', 1, 'glazed')}
TY_GARAGE_TABLE = {'garage': ('overhead', 1, 'sectional'), 'sectional': ('overhead', 1, 'sectional'),
                   'one-piece': ('overhead', 1, 'one-piece')}
TY_WINDOW_TABLE = {'single-hung': ('single-hung', 'flat', 2), 'double-hung': ('double-hung', 'flat', 2),
                   'slider': ('slider', 'flat', 2), 'casement': ('casement', 'flat', 1), 'awning': ('awning', 'flat', 1),
                   'hopper': ('hopper', 'flat', 1), 'fixed': ('fixed', 'flat', 1), 'picture': ('picture', 'flat', 1),
                   'bay': ('fixed', 'bay', 3), 'box': ('fixed', 'box', 3), 'bow': ('fixed', 'bow', 5)}


def ty_leaves_by_width(op, width):
    if op in ('swing', 'dual-swing', 'pocket'):
        return 2 if width >= 1.2 - 1e-9 else 1
    if op == 'bifold':
        return 2 if width > 0.9 + 1e-9 else 1
    return {'sliding': 2, 'none': 0}.get(op, 1)


def ty_door_mark(exterior, op, leaves, leaf, style_no=1):
    return 'D%d%d%d%d%02d' % (0 if exterior else 1, DOOR_OPS[op], leaves, LEAF_KINDS[leaf], style_no)


def ty_window_mark(op, projection, sashes, style_no=1):
    return 'W%d%d%d%02d' % (WINDOW_OPS[op], PROJECTIONS[projection], sashes, style_no)


def ty_go(cmds, what, file=None, save=None):
    """Run; fail on a refused step or a non-zero exit. Returns the replies."""
    rc, rr, so, se = run(cmds, file=file, save=save, expect_ok=False)
    bad = errors(se)
    if rc != 0 or bad:
        fail(what + ': ' + (' | '.join(bad) or se[-600:]))
    return rr


def ty_refused(setup, bad, what):
    """`bad` must be refused after `setup`; returns the error lines joined."""
    rc, rr, so, se = run(setup + [bad], expect_ok=False)
    if not was_refused(rc, se):
        fail(what + ' must be refused: ' + bad)
    return ' | '.join(errors(se)) or se[-600:]


def ty_rows(rows, key='openings', nth=-1):
    """{id: row} of the nth arch.inspect reply's `key` list."""
    return {o.get('id'): o for o in objects_named(inspected(rows, nth), key, key)}


def ty_need(row, keys, what):
    """Fail with a phase-31 message if an inspect row lacks any of `keys` (the type fields are not reported yet)."""
    missing = [k for k in keys if k not in row]
    if missing:
        fail(f"{what}: the inspect row has no {missing} (phase 31 type fields not reported yet): {json.dumps(row)[:400]}")
    return row


def ty_fields(row, what):
    """The type fields of an inspected door/garage/cased (operation, leaves, leaf, styleNumber) or window (operation,
    projection, sashes, styleNumber) row, as a tuple, after checking they are present."""
    if 'projection' in row or row.get('kind') == 'window':
        ty_need(row, ['operation', 'projection', 'sashes', 'styleNumber', 'mark'], what)
        return (row['operation'], row['projection'], row['sashes'], row['styleNumber'])
    ty_need(row, ['operation', 'leaves', 'leaf', 'styleNumber', 'mark'], what)
    return (row['operation'], row['leaves'], row['leaf'], row['styleNumber'])


def ty_vec(v, what):
    if not isinstance(v, list) or len(v) != 3:
        fail(f"{what} is not an [x, y, z] point: {v!r}")
    return [num(c, what) for c in v]


def ty_probe(points, setup, what):
    """build3d probe rows ({id, part, level} or None) for `points` after `setup`."""
    rr = ty_go(setup + [probe_cmd(points)], what)
    hits = [r for r in rr if isinstance(r, dict) and isinstance(r.get('probe'), list)]
    if not hits or len(hits[-1]['probe']) != len(points):
        fail(f"{what}: no build3d probe reply with {len(points)} rows: {json.dumps(rr)[-400:]}")
    return hits[-1]['probe']


def ty_part(hit):
    return hit.get('part') if isinstance(hit, dict) else None
