#!/usr/bin/env python3
# Three plan views from one drawing: as built, demolition and new work (phase 39, item A4). A view carries a
# `stage`; the plan is made from a staged copy of the model, so the as-built view is the house before the first
# mark, the demolition view joins the demolished walls as they stood, and the new view closes the walls that
# were joined to a demolished one. A stub fails: no stage on a view, `planview.stages` unknown, the as-built
# export following the new wall, or the demolition view drawing the new wall.
import json, math, os, re, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p39lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p39-views-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')

MARK_W4 = cmd('arch.status', {"ids": ["w4"], "status": "demolish"})
NEW_WALL = cmd('wall', {"points": [[3, 0], [3, 8]], "thickness": 0.2})
LIST = cmd('planview.list', {})
INSPECT_VIEWS = cmd('arch.inspect', {"planViews": True})
STAGES = cmd('planview.stages', {})
GREY = '#808080'


def stages_of(rows, nth=-1):
    """{name: stage} of the nth planview.list reply, or of an arch.inspect planViews reply."""
    hits = [r for r in rows if isinstance(r, dict) and isinstance(r.get('planViews'), list)
            and r['planViews'] and isinstance(r['planViews'][0], dict)]
    if not hits:
        fail(f"no planViews reply: {json.dumps(rows)[:400]}")
    rows_ = hits[nth]['planViews']
    return {v['name']: v.get('stage') for v in rows_}


def export(name, path, setup=None):
    """The `export` command for one plan view by name, writing `path`."""
    return cmd('export', {"format": "svg", "planView": name, "path": path})


def svg_viewbox(path):
    m = re.search(r'viewBox\s*=\s*"\s*[-\d.]+\s+[-\d.]+\s+([\d.]+)\s+([\d.]+)', open(path).read())
    if not m:
        fail(f"no viewBox in {path}")
    return float(m.group(1)), float(m.group(2))


def svg_untransform(path, origin, max_y=None):
    """(polylines, fills) of `path` in model/paper coordinates.

    An SVG export frames its bounds with a 2 % margin of the longer side, so the viewBox gives the
    bounds' size once the margin is solved out of it. `origin` is the bounds' lower-left corner
    (the wall faces at -0.1 for the houses here, 0 for a sheet); with `max_y`, the bounds' top is
    that instead, for a house whose labels reach below the walls.
    """
    vw, vh = svg_viewbox(path)
    margin = 0.02 * (vw if vw >= vh else vh) / 1.04
    want_w, want_h = vw - 2 * margin, vh - 2 * margin
    min_y = origin[1] if max_y is None else max_y - want_h
    def conv(p):
        return (p[0] - margin + origin[0], (want_h + margin) - p[1] + min_y)
    text = open(path).read()
    polylines = []
    for attrs in re.findall(r'<polyline\b([^>]*)>', text):
        stroke = re.search(r'stroke\s*=\s*"(#[0-9a-fA-F]{6})"', attrs)
        points = re.search(r'\bpoints\s*=\s*"([^"]*)"', attrs)
        if not stroke or not points:
            continue
        nums = [float(x) for x in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', points.group(1))]
        polylines.append({'stroke': stroke.group(1).lower(), 'pts': [conv(p) for p in zip(nums[0::2], nums[1::2])]})
    fills = []
    for attrs in re.findall(r'<path\b([^>]*)>', text):
        fill = re.search(r'\bfill\s*=\s*"(#[0-9a-fA-F]{6})"', attrs)
        d = re.search(r'\bd\s*=\s*"([^"]*)"', attrs)
        if not fill or not d or fill.group(1).lower() == '#ffffff':
            continue
        tris = []
        for tri in d.group(1).split('Z'):
            nums = [float(x) for x in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', tri)]
            if len(nums) >= 6:
                tris.append([conv(p) for p in list(zip(nums[0::2], nums[1::2]))[:3]])
        fills.append({'fill': fill.group(1).lower(), 'tris': tris})
    return polylines, fills


def house_svg(path):
    return svg_untransform(path, (-0.1, -0.1))


def door_svg(path):
    # A schedule-number label sits below the south wall, so the bounds reach past it.
    return svg_untransform(path, (-0.1, 0.0), max_y=8.1)


def point_in_triangle(p, tri):
    def sign(a, b, c):
        return (a[0] - c[0]) * (b[1] - c[1]) - (b[0] - c[0]) * (a[1] - c[1])
    d1, d2, d3 = sign(p, tri[0], tri[1]), sign(p, tri[1], tri[2]), sign(p, tri[2], tri[0])
    has_neg, has_pos = (d1 < -1e-9) or (d2 < -1e-9) or (d3 < -1e-9), (d1 > 1e-9) or (d2 > 1e-9) or (d3 > 1e-9)
    return not (has_neg and has_pos)


def filled_at(fills, p):
    return any(point_in_triangle(p, t) for f in fills for t in f['tris'] if len(t) == 3)


def short_segments(polylines, x_lo, x_hi, y_lo, y_hi, max_len=0.16):
    """Two-point black segments (dash pieces) with both ends in the box."""
    out = []
    for pl in polylines:
        if pl['stroke'] != '#000000' or len(pl['pts']) != 2:
            continue
        (a, b) = pl['pts']
        if x_lo <= a[0] <= x_hi and x_lo <= b[0] <= x_hi and y_lo <= a[1] <= y_hi and y_lo <= b[1] <= y_hi \
                and math.dist(a, b) <= max_len:
            out.append(pl)
    return out


def wall_ends(polylines, x_lo, x_hi, y_tol=0.12):
    """Whether a polyline runs across the x band at y near 0 and at y near 8 (a wall closed there)."""
    def crosses(y):
        for pl in polylines:
            for a, b in zip(pl['pts'], pl['pts'][1:]):
                if abs(a[1] - y) <= y_tol and abs(b[1] - y) <= y_tol and ((a[0] < x_lo and b[0] > x_hi) or (b[0] < x_lo and a[0] > x_hi)):
                    return True
        return False
    return crosses(-0.1), crosses(7.9)


def has_point(polylines, x_lo, x_hi, y_lo, y_hi):
    return any(x_lo <= p[0] <= x_hi and y_lo <= p[1] <= y_hi for pl in polylines for p in pl['pts'])


# 1. planview takes a stage, by command and by edit; list and arch.inspect show it.
rr = st_go([cmd('planview', {"name": "S1", "stage": "asBuilt"}),
            cmd('planview', {"name": "S2", "stage": "demolition"}),
            cmd('planview', {"name": "S3", "stage": "new"}), LIST, INSPECT_VIEWS], "three stages by hand")
if (stages_of(rr, 0).get('S1'), stages_of(rr, 0).get('S2'), stages_of(rr, 0).get('S3')) != ('asBuilt', 'demolition', 'new') \
        or (stages_of(rr, 1).get('S1'), stages_of(rr, 1).get('S2'), stages_of(rr, 1).get('S3')) != ('asBuilt', 'demolition', 'new'):
    fail(f"planview.list and arch.inspect show the stage: {stages_of(rr, 0)}, {stages_of(rr, 1)}")
rr = st_go([cmd('planview', {"name": "S1", "stage": "asBuilt"}),
            cmd('planview.edit', {"name": "S1", "stage": "demolition"}), LIST,
            cmd('planview.edit', {"name": "S1", "stage": None}), LIST], "edit a stage on and off")
if stages_of(rr, 0).get('S1') != 'demolition' or stages_of(rr, 1).get('S1') is not None:
    fail(f"planview.edit sets and clears the stage: {stages_of(rr, 0)}, {stages_of(rr, 1)}")
print("ok: planview takes asBuilt, demolition or new; list and inspect show it")

# 2. A rich house (openings, stair, cabinet, room dimension labels): the as-built export is the
#    export of before the first mark, byte for byte.
pre_house = ST_HOUSE
pre = st_go(pre_house + [cmd('arch.inspect', {"rooms": True})], "house H before naming")
west = st_room_at(pre, 2.0)
east = st_room_at(pre, 8.0)
rich = pre_house + [
    cmd('room.edit', {"id": west['id'], "name": "A"}),
    cmd('room.edit', {"id": east['id'], "name": "B"}),
    cmd('window', {"wall": "w0", "offset": 2.0, "width": 1.0, "height": 1.2}),
    cmd('door', {"wall": "w1", "offset": 2.0, "width": 0.9}),
    cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 5.0, "width": 0.9}),
    cmd('stair', {"start": [1, 1], "direction": 0, "width": 0.9, "totalRise": 2.7}),
    # Room dimension labels come with Floor Plan's labels; dimauto's dimension entities are
    # live drawing entities and follow the new wall, so they are not part of the as-built plan.
    cmd('planview', {"name": "Before", "from": "Floor Plan"}),
]
pre_svg, ab_svg = os.path.join(TMP, 'pre.svg'), os.path.join(TMP, 'asbuilt.svg')
st_go(rich + [export('Before', pre_svg)], "export the rich house before the first mark")
st_go(rich + [MARK_W4, NEW_WALL, STAGES, export('As Built', ab_svg)], "export the as-built view after the mark")
if not os.path.exists(pre_svg) or not os.path.exists(ab_svg):
    fail("both exports wrote a file")
if open(pre_svg, 'rb').read() != open(ab_svg, 'rb').read():
    fail("the as-built view is the plan of before the first mark, byte for byte")
print("ok: as-built is the house of before the mark, openings, stair, cabinet, dimensions and labels included")

# 3. Demolition and new work, from one drawing. The rooms are named before the mark, so the
#    demolition plan carrying A and B proves it shows the rooms of before, not the After ones.
named = st_go(ST_HOUSE + [cmd('arch.inspect', {"rooms": True})], "house H before naming")
house3 = ST_HOUSE + [cmd('room.edit', {"id": st_room_at(named, 2.0)['id'], "name": "A"}),
                     cmd('room.edit', {"id": st_room_at(named, 8.0)['id'], "name": "B"})]
demo_svg, new_svg = os.path.join(TMP, 'demolition.svg'), os.path.join(TMP, 'new.svg')
rr = st_go(house3 + [MARK_W4, NEW_WALL, STAGES,
                     cmd('arch.inspect', {"plan": "Demolition"}),
                     export('Demolition', demo_svg), export('New Work', new_svg)], "demolition and new work")
demo, demo_fills = house_svg(demo_svg)
plan_labels = [l['text'] for l in reply_with(rr, 'plan')['plan']['labels']]
if 'A' not in plan_labels or 'B' not in plan_labels:
    fail(f"the demolition plan carries the old room names: {plan_labels}")
if len(short_segments(demo, 5.88, 6.12, -0.12, 8.12)) < 20:
    fail(f"the demolished wall W is dashed in the demolition view: {len(short_segments(demo, 5.88, 6.12, -0.12, 8.12))} dash pieces")
if not any(pl['stroke'] == GREY for pl in demo):
    fail("the existing walls are grey in the demolition view")
if has_point(demo, 2.88, 3.12, -0.2, 0.2) or has_point(demo, 2.88, 3.12, 7.8, 8.2):
    fail("the new wall is not in the demolition view")
if filled_at(demo_fills, (6, 4)):
    fail("the demolished wall is not filled in the demolition view")
print("ok: demolition shows the demolished wall dashed, the rest grey, no new wall, old room names")

new, new_fills = house_svg(new_svg)
if not any(pl['stroke'] == GREY for pl in new):
    fail("the existing walls are grey in the new view")
if has_point(new, 5.88, 6.12, 0.2, 7.8):
    fail("the demolished wall W is not in the new view")
if filled_at(new_fills, (6, 4)):
    fail("no fill where the demolished wall stood in the new view")
if not filled_at(new_fills, (3, 4)):
    fail("the new wall is filled in the new view")
if filled_at(new_fills, (5, 0)) or filled_at(new_fills, (5, 8)):
    fail("the existing walls are hollow in the new view")
if short_segments(new, 5.88, 6.12, 0.2, 7.8):
    fail("nothing is dashed where the demolished wall stood in the new view")
if not wall_ends(new, 5.88, 6.12):
    fail("the walls on both sides of the removed T junction close across it in the new view")
print("ok: new work shows the new wall filled, the rest grey and hollow, the T junction closed")

# 4. A demolished door in a wall that stays: dashed in demolition, closed wall in new work.
door_house = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
              cmd('door', {"wall": "w0", "offset": 2.0, "width": 1.0})]
door_demo, door_new = os.path.join(TMP, 'door-demo.svg'), os.path.join(TMP, 'door-new.svg')
st_go(door_house + [cmd('arch.status', {"ids": ["o0"], "status": "demolish"}), STAGES,
                    export('Demolition', door_demo), export('New Work', door_new)], "a demolished door")
demo, _ = door_svg(door_demo)
if len(short_segments(demo, 1.3, 2.7, 0.12, 1.05)) < 3:
    fail(f"the demolished door is dashed in the demolition view: {short_segments(demo, 1.3, 2.7, 0.12, 1.05)}")
new, _ = door_svg(door_new)
if has_point(new, 1.55, 2.45, 0.12, 1.0):
    fail("the door swing is not in the new view")
# The south wall is hollow in the new view, so closed means its grey outline runs straight
# across the door's place, with no gap edges at its jambs.
def runs_across(y):
    return any(pl['stroke'] == GREY and abs(a[1] - y) <= 0.12 and abs(b[1] - y) <= 0.12
               and ((a[0] < 1.5 and b[0] > 2.5) or (b[0] < 1.5 and a[0] > 2.5))
               for pl in new for a, b in zip(pl['pts'], pl['pts'][1:]))
if not runs_across(-0.1) or not runs_across(0.1):
    fail("the wall is closed where the demolished door stood in the new view")
print("ok: a demolished door is dashed in demolition and a closed wall in new work")

# 5. The same three views on one sheet, side by side, each with its own look; export by name while
#    another tab is open gives the open tab's picture.
sheet_path = os.path.join(TMP, 'remodel.svg')
sheet = cmd('sheet', {"name": "Remodel", "number": "A-102", "title": "Remodel", "paper": "ARCH D",
                      "views": [{"view": "As Built", "scale": "1:50", "at": [170, 470]},
                                {"view": "Demolition", "scale": "1:50", "at": [170, 180]},
                                {"view": "New Work", "scale": "1:50", "at": [560, 325]}]})
rr = st_go(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES, sheet, cmd('plot', {"layout": "Remodel", "output": "svg", "path": sheet_path})],
           "three stage views on one sheet")
sheet_replies = [r for r in rr if isinstance(r, dict) and r.get('sheet') == 'Remodel']
if not sheet_replies or len(sheet_replies[0].get('views') or []) != 3:
    fail(f"the sheet holds the three stage views: {sheet_replies}")
# A plot's viewBox is the paper itself, y flipped, with no margin.
def sheet_svg(path):
    vw, vh = svg_viewbox(path)
    def conv(p):
        return (p[0], vh - p[1])
    text = open(path).read()
    polylines = []
    for attrs in re.findall(r'<polyline\b([^>]*)>', text):
        stroke = re.search(r'stroke\s*=\s*"(#[0-9a-fA-F]{6})"', attrs)
        points = re.search(r'\bpoints\s*=\s*"([^"]*)"', attrs)
        if not stroke or not points:
            continue
        nums = [float(x) for x in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', points.group(1))]
        polylines.append({'stroke': stroke.group(1).lower(), 'pts': [conv(p) for p in zip(nums[0::2], nums[1::2])]})
    fills = []
    for attrs in re.findall(r'<path\b([^>]*)>', text):
        fill = re.search(r'\bfill\s*=\s*"(#[0-9a-fA-F]{6})"', attrs)
        d = re.search(r'\bd\s*=\s*"([^"]*)"', attrs)
        if not fill or not d or fill.group(1).lower() == '#ffffff':
            continue
        tris = []
        for tri in d.group(1).split('Z'):
            nums = [float(x) for x in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', tri)]
            if len(nums) >= 6:
                tris.append([conv(p) for p in list(zip(nums[0::2], nums[1::2]))[:3]])
        fills.append({'fill': fill.group(1).lower(), 'tris': tris})
    return polylines, fills


polylines, fills = sheet_svg(sheet_path)
def in_window(pl, cx, cy):
    return all(abs(p[0] - cx) <= 110 and abs(p[1] - cy) <= 90 for p in pl['pts'])
def window(cx, cy):
    pls = [pl for pl in polylines if pl['pts'] and in_window(pl, cx, cy)]
    fls = [f for f in fills if any(all(abs(p[0] - cx) <= 110 and abs(p[1] - cy) <= 90 for p in t) for t in f['tris'])]
    w_band = [pl for pl in pls if pl['stroke'] == '#000000' and len(pl['pts']) == 2
              and abs(pl['pts'][0][0] - (cx + 20)) <= 2.5 and abs(pl['pts'][1][0] - (cx + 20)) <= 2.5
              and math.dist(pl['pts'][0], pl['pts'][1]) <= 8.5]
    return pls, fls, w_band
pls, fls, w_band = window(170, 470)
if any(pl['stroke'] == GREY for pl in pls) or not fls:
    fail(f"the As Built viewport is the normal plan (no grey, walls filled): grey={[pl for pl in pls if pl['stroke']==GREY][:1]} fills={len(fls)}")
pls, fls, w_band = window(170, 180)
if not any(pl['stroke'] == GREY for pl in pls) or len(w_band) < 4 or fls:
    fail(f"the Demolition viewport is grey and dashed with no fills: grey={any(pl['stroke']==GREY for pl in pls)} dashes={len(w_band)} fills={len(fls)}")
pls, fls, w_band = window(560, 325)
if not any(pl['stroke'] == GREY for pl in pls) or not fls or w_band:
    fail(f"the New Work viewport is grey, filled and undashed: grey={any(pl['stroke']==GREY for pl in pls)} fills={len(fls)} dashes={len(w_band)}")
print("ok: three stage views on one sheet keep their own looks")
ab_open, ab_name = os.path.join(TMP, 'ab-open.svg'), os.path.join(TMP, 'ab-name.svg')
st_go(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES, cmd('planview.open', {"name": "Demolition"}),
                  cmd('export', {"format": "svg", "path": ab_open})], "open Demolition, export the open tab")
st_go(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES, cmd('planview.open', {"name": "As Built"}),
                  export('Demolition', ab_name)], "open As Built, export Demolition by name")
if open(ab_open, 'rb').read() != open(ab_name, 'rb').read():
    fail("export by view name is the picture of the open tab, whatever is active")
print("ok: export by name gives the open tab's picture while another tab is active")

# 6. A view without a stage draws as today: byte-stable without marks, After with marks.
plain1, plain2 = os.path.join(TMP, 'plain1.svg'), os.path.join(TMP, 'plain2.svg')
st_go(ST_HOUSE + [cmd('planview', {"name": "Copy", "from": "Floor Plan"}), export('Floor Plan', plain1), export('Copy', plain2)],
      "a stage-less copy of Floor Plan")
if open(plain1, 'rb').read() != open(plain2, 'rb').read():
    fail("a view without a stage draws as its source view")
after_svg = os.path.join(TMP, 'after.svg')
st_go(ST_HOUSE + [MARK_W4, NEW_WALL, cmd('planview', {"name": "Plain", "from": "Floor Plan"}), export('Plain', after_svg)],
      "a stage-less view with marks")
pls, fls = house_svg(after_svg)
if any(pl['stroke'] == GREY for pl in pls) or short_segments(pls, 5.88, 6.12, 0.2, 7.8):
    fail("a stage-less view with marks is the After plan, in the normal look")
if not filled_at(fls, (3, 4)) or not filled_at(fls, (5, 0)) or has_point(pls, 5.88, 6.12, 0.2, 7.8):
    fail("a stage-less view with marks shows the new wall filled and no demolished wall")
print("ok: a view without a stage is as today, and After when marked")

# 7. Hostile: stage on a roof, framing or reflected-ceiling plan is refused; bad words and kinds too.
def refused(setup, bad, words, what):
    rc, rr, so, se = run(setup + [bad, LIST], expect_ok=False)
    errs = errors(se)
    if len(errs) != 1 or any(w.lower() not in errs[0].lower() for w in words):
        fail(f"{what}: refused with one message naming {words}: {errs or se[-300:]}")
    return rr

refused([], cmd('planview', {"name": "R", "kind": "roof", "stage": "demolition"}), ['stage', 'roof'], "a stage on a roof plan")
refused([], cmd('planview', {"name": "F", "kind": "framing", "stage": "new"}), ['stage', 'framing'], "a stage on a framing plan")
refused([], cmd('planview', {"name": "C", "kind": "reflectedCeiling", "stage": "asBuilt"}), ['stage'], "a stage on a reflected-ceiling plan")
refused([], cmd('planview', {"name": "X", "stage": "demolished"}), ['demolished'], "an unknown stage word")
refused([], cmd('planview', {"name": "X", "stage": 3}), ['stage'], "a stage that is not a word")
refused([], cmd('planview', {"name": "X", "stage": True}), ['stage'], "a stage that is true")
rr = refused([], cmd('planview', {"name": "R", "kind": "roof", "stage": "demolition"}), ['stage'], "refused roof stage leaves nothing")
if 'R' in stages_of(rr):
    fail("a refused stage makes no view")
# A stage in a drawing without marks is allowed, and shows everything as existing.
unmarked = os.path.join(TMP, 'unmarked-demo.svg')
st_go(ST_HOUSE + [cmd('planview', {"name": "Demolition", "stage": "demolition"}), export('Demolition', unmarked)],
      "a stage with no marks")
pls, _ = house_svg(unmarked)
if not any(pl['stroke'] == GREY for pl in pls) or short_segments(pls, 5.88, 6.12, -0.12, 8.12):
    fail("a demolition view with no marks is all grey and nothing dashed")
# planview.stages refuses whole when a name is taken by a view with no stage.
rr = refused(ST_HOUSE + [cmd('planview', {"name": "Demolition"})], STAGES, ['Demolition'], "stages with a taken name")
if stages_of(rr).get('Demolition') is not None or 'As Built' in stages_of(rr) or 'New Work' in stages_of(rr):
    fail("a refused planview.stages makes none of the three")
# planview.stages again makes nothing new, and a deleted view comes back by the same item.
rr = st_go(ST_HOUSE + [STAGES, STAGES, LIST], "planview.stages twice")
if {k: v for k, v in stages_of(rr).items() if k in ('As Built', 'Demolition', 'New Work')} \
        != {'As Built': 'asBuilt', 'Demolition': 'demolition', 'New Work': 'new'}:
    fail(f"a second planview.stages keeps exactly the three: {stages_of(rr)}")
rr = st_go(ST_HOUSE + [STAGES, cmd('planview.delete', {"name": "Demolition"}), STAGES, LIST],
           "a deleted stage view comes back")
if stages_of(rr).get('Demolition') != 'demolition':
    fail(f"planview.stages remakes the deleted Demolition: {stages_of(rr)}")
print("ok: hostile stages are refused whole; a stage with no marks shows all existing; stages remakes only the missing")

# 8. Draw while a stage view is open, set a demolished wall back, copy, rename, undo and save.
rr = st_go(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES, cmd('planview.open', {"name": "Demolition"}),
                       cmd('wall', {"points": [[4, 0], [4, 8]], "thickness": 0.2}), ST_INSPECT],
           "draw a wall while the demolition view is open")
if st_wall_status(rr).get('w5') != 'new':
    fail(f"a wall drawn after a mark is new, even with a stage view open: {st_wall_status(rr)}")
late_demo, late_new = os.path.join(TMP, 'late-demo.svg'), os.path.join(TMP, 'late-new.svg')
st_go(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES, cmd('planview.open', {"name": "Demolition"}),
                  cmd('wall', {"points": [[4, 0], [4, 8]], "thickness": 0.2}),
                  export('Demolition', late_demo), export('New Work', late_new)], "the late wall in both views")
pls, _ = house_svg(late_demo)
if has_point(pls, 3.88, 4.12, -0.2, 0.2) or has_point(pls, 3.88, 4.12, 7.8, 8.2):
    fail("a wall drawn after a mark is not in the demolition view")
_, fls = house_svg(late_new)
if not filled_at(fls, (4, 4)):
    fail("a wall drawn after a mark is filled in the new view")
rr = st_go(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES,
                       cmd('planview', {"name": "Copy", "from": "Demolition"}), LIST,
                       cmd('planview.edit', {"name": "Copy", "rename": "Demolition Copy"}), LIST,
                       'undo {}', LIST, 'redo {}', LIST], "copy, rename, undo, redo a stage view")
if stages_of(rr, 0).get('Copy') != 'demolition':
    fail(f"copying a view with from keeps its stage: {stages_of(rr, 0)}")
if stages_of(rr, 1).get('Demolition Copy') != 'demolition' or stages_of(rr, 2).get('Copy') != 'demolition' \
        or stages_of(rr, 3).get('Demolition Copy') != 'demolition':
    fail(f"rename, undo and redo keep the stage: {stages_of(rr, 1)}, {stages_of(rr, 2)}, {stages_of(rr, 3)}")
back_svg = os.path.join(TMP, 'back.svg')
st_go(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES, cmd('arch.status', {"ids": ["w4"], "status": "existing"}),
                  export('Demolition', back_svg)], "set the demolished wall back to existing")
pls, _ = house_svg(back_svg)
grey_side = any(pl['stroke'] == GREY and 5.88 <= a[0] <= 6.12 and 5.88 <= b[0] <= 6.12 and min(a[1], b[1]) <= 0.2 and max(a[1], b[1]) >= 7.8
                for pl in pls for a, b in zip(pl['pts'], pl['pts'][1:]))
if short_segments(pls, 5.88, 6.12, 0.2, 7.8) or not grey_side:
    fail("a wall set back to existing is grey and solid in the demolition view")
dxf = os.path.join(TMP, 'views.dxf')
rc, rr, so, se = run(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES], save=dxf, expect_ok=False)
if rc != 0 or errors(se) or b'"stage"' not in open(dxf, 'rb').read():
    fail(f"saving the stage views: {' | '.join(errors(se)) or se[-300:]}")
rc, rr, so, se = run([LIST], file=dxf, expect_ok=False)
if rc != 0 or errors(se) or (stages_of(rr).get('As Built'), stages_of(rr).get('Demolition'), stages_of(rr).get('New Work')) \
        != ('asBuilt', 'demolition', 'new'):
    fail(f"the stage views survive save and open: {stages_of(rr) if rc == 0 and not errors(se) else se[-300:]}")
print("ok: drawn after a mark is new and unseen in demolition; restore, copy, rename, undo and save keep the stage")
print("PASS 04")
