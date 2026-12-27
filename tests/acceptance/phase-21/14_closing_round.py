#!/usr/bin/env python3
# The phase-21 closing round, through the CLI.
# (1) A wall with a window and a door, on a level that is not at elevation 0, keeps its solid, with each hole at the
#     opening's own height. The 10 x 8 house (walls 2.7 high) with its one level at 0, at 1.5 and at -1.2: on the
#     south wall a 0.9 x 2.1 door at x = 3 and a 1.2 x 1.2 window (sill 1.0) at x = 6. At every elevation E the wall is
#     solid beside the openings, between them, under and over the window and over the door, from E to E + 2.7; the
#     window is open from E + 1.0 to E + 2.2 (no wall at its centre, the glass at E + 1.6) although the door notches
#     the same wall; the doorway is open from E to E + 2.1; the wall is whole on both faces away from the two openings
#     (its GLB mesh has the triangle count of the wall at elevation 0 and every vertex height moved by E). So the same
#     wall's holes stand at another absolute height on each level.
# (2) A wall with both a window and a niche keeps its whole face: on the 26 x 16 house's north wall (the showcase's
#     window at x = 21 and niche at x = 25.2, in either order) every sample point of the outer face away from the
#     window, and of the inner face away from both, has the face there; the window is open; the niche's back is 0.1 m
#     behind the inner face and does not show outside. The sample grid does see a missing face: the window's own
#     points are the only ones without one.
# (3) Counter outlets sit above the counter on a level not at elevation 0: in the 6 x 4 kitchen at elevation 0 and at
#     1.5, a counter outlet and the GFCI outlets `outlets.auto` places are 0.15 m above the counter top (E + 0.914),
#     their cover plates are there in 3D, the automatic outlets are as many (at least two GFCI) at the same places on
#     both levels, and every device is exactly 1.5 m higher on the raised one.
# (4) `cadcraft-cli run` with several steps defers regenerating elevations and sections, and saves the same views as
#     running the steps one at a time: an elevation and a section created before a door and two windows are added
#     hold, in the saved DXF (proxy linework on A-ELEV, A-SECT and A-SECT-MCUT) and in arch.inspect after reopening
#     it, exactly the lines of the drawing built one step per run, whether the steps come from --cmd-file or --cmd;
#     a reading arch.inspect in the same run sees them too. The drawing saved before the door and windows has fewer
#     lines, so a stale view would show.
# (5) The showcase house (docs/arch3d/showcase/bilevel.json, then phase-20-showcase.json and phase-21-showcase.json,
#     replayed once): every room but the deck lies inside the 26 x 16 shell, with its three bedrooms, two baths, one
#     kitchen, living and dining room; no wall is drawn twice; the Main level's walls are solid beside their windows
#     and open at one; the phase-16 ceilings (vaulted Living 6.25, Dining tray 4.2, 3.9 elsewhere; Lower 0.9713 under
#     the suspended ceiling and 1.2), the tray in the Dining room, the soffit over cb6 and cb7 and the stem foundation
#     with footings under all four sides; the phase-19 cameras Front, Back, Kitchen, Living, dusk, noon-hdri and
#     overview with their looks, sun angles, strips and light sets, the overview hiding walls and showing a Main
#     floor; and the Entry landing's three plan views (from the Floor Plan, Electrical and Reflected Ceiling
#     templates, bound to the landing, each labelling the Entry room) on sheet A-121 "Entry Plans" at 1:50, between
#     A-112 and A-201 in a set of 14 sheets with unique numbers.
# needs: p21t-showcase-house-c, p21t-wall-window-and-niche-b, p21t-counter-outlets-level, p21t-cli-run-defers-views, p21t-entry-landing-views-b
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p21lib.inc')).read())

tmp = sh_tmp()


def wall_triangles(j, binc, label):
    """Every triangle (three (x, y, z)) of the GLB nodes of wall `label` (wall-w2 and its parts, such as
    wall-w2-niche-o1)."""
    out = []
    for name in node_names(j):
        if name != f'wall-{label}' and not str(name).startswith(f'wall-{label}-'):
            continue
        for m in node_meshes(j, name):
            for prim in m['primitives']:
                pos = [tuple(p[:3]) for p in _acc(j, binc, prim['attributes']['POSITION'])]
                idx = [t[0] for t in _acc(j, binc, prim['indices'])] if 'indices' in prim else list(range(len(pos)))
                out += [(pos[idx[t]], pos[idx[t + 1]], pos[idx[t + 2]]) for t in range(0, len(idx) - 2, 3)]
    if not out:
        fail(f"the GLB has no triangles for wall {label}: {node_names(j)[:40]}")
    return out


def crossings(tris, x, z):
    """Where the line through (x, z) along the y axis meets the triangles: the sorted y values."""
    ys = []
    for a, b, c in tris:
        det = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2])
        if abs(det) < 1e-12:
            continue
        u = ((x - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (z - a[2])) / det
        v = ((b[0] - a[0]) * (z - a[2]) - (x - a[0]) * (b[2] - a[2])) / det
        if u < -1e-9 or v < -1e-9 or u + v > 1.0 + 1e-9:
            continue
        ys.append(a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]))
    return sorted(ys)


def face_gaps(tris, grid, south_y, north_y, skip):
    """(points whose southmost crossing is not the face at south_y, points whose northmost is not the face at north_y)
    over the grid points `skip` does not exclude."""
    south, north = [], []
    for x, z in grid:
        if skip(x, z):
            continue
        ys = crossings(tris, x, z)
        if not ys or abs(ys[0] - south_y) > 1e-3:
            south.append((x, z))
        if not ys or abs(ys[-1] - north_y) > 1e-3:
            north.append((x, z))
    return south, north


# ---- (1) openings on a level that is not at elevation 0 -----------------------------------------------------------
RING = cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8], [0, 0]], "thickness": 0.2, "height": 2.7, "exterior": True})
WINDOW = cmd('window', {"wall": "w0", "offset": 6.0, "width": 1.2, "height": 1.2, "sill": 1.0})     # x = 6 on y = 0
DOOR = cmd('door', {"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})                      # x = 3 on y = 0
ELEVATIONS = (0.0, 1.5, -1.2)
GLASS = {e: [5.73, -0.05, e + 1.6] for e in ELEVATIONS}
# Within 0.15 m of the window's rough opening (x 5.34..6.66, z E + 1.0..E + 2.32) or the door's (x 2.49..3.51, to E + 2.22).
near_openings = lambda e: (lambda x, z: (5.25 <= x <= 6.75 and e + 0.85 <= z <= e + 2.35) or (2.4 <= x <= 3.6 and z <= e + 2.35))
wall_z, glass_at = {}, {}
for e in ELEVATIONS:
    # ([x, y, z], the wall the point is inside, or None for no wall there)
    cases = [([1.5, 0, e + 1.0], 'w0'), ([1.5, 0, e + 0.1], 'w0'), ([1.5, 0, e + 2.6], 'w0'),    # beside the openings
             ([4.5, 0, e + 1.0], 'w0'), ([8.5, 0, e + 1.6], 'w0'),                               # between and past them
             ([1.5, 0, e + 2.8], None), ([1.5, 0, e - 0.1], None),                               # over and under the wall
             ([6, 0, e + 0.7], 'w0'), ([6, 0, e + 2.62], 'w0'),                                  # under and over the window
             ([6, 0, e + 1.1], None), ([6, 0, e + 1.6], None), ([6, 0, e + 2.1], None),          # in the window's hole
             ([3, 0, e + 2.5], 'w0'),                                                            # over the door
             ([3, 0, e + 0.1], None), ([3, 0, e + 1.0], None), ([3, 0, e + 2.0], None)]          # in the doorway
    pts = [p for p, _ in cases] + [GLASS[k] for k in ELEVATIONS]
    rr, (j, binc) = export_glb([cmd('level.edit', {"level": 0, "elevation": e}), RING, WINDOW, DOOR,
                                cmd('arch.inspect', {"walls": True, "openings": True, "levels": True}),
                                cmd('build3d', {"probe": pts})], tmp, f'raised-{e}.glb')
    insp = inspected(rr)
    near(level_row(insp, 0).get('elevation'), e, 1e-9, "(1) the level's elevation")
    w0 = by_id(objects_named(insp, 'walls', 'walls'), 'w0', 'walls')
    near(w0.get('bottom'), e, 1e-9, f"(1) E = {e}: the south wall's bottom")
    near(w0.get('top'), e + 2.7, 1e-9, f"(1) E = {e}: the south wall's top")
    o0 = by_id(objects_named(insp, 'openings', 'openings'), 'o0', 'openings')
    o1 = by_id(objects_named(insp, 'openings', 'openings'), 'o1', 'openings')
    if (o0.get('kind'), o0.get('host'), o1.get('kind'), o1.get('host')) != ('window', 'w0', 'door', 'w0'):
        fail(f"(1) o0 is the window and o1 the door, both in w0: {o0}, {o1}")
    near((o0.get('glassCentre') or [0, 0, None])[2], e + 1.6, 1e-6, f"(1) E = {e}: the window's glass centre height")
    got = probed(rr, pts, what=f"(1) E = {e}")
    for (p, want), g in zip(cases, got):
        is_wall = isinstance(g, dict) and part(g) == 'wall'
        if want is None and is_wall:
            fail(f"(1) E = {e}: {p} is in the window's hole, in the doorway or outside the wall, the probe answered {g}")
        if want is not None and not (is_wall and g.get('id') == want):
            fail(f"(1) E = {e}: {p} is inside wall {want} (a wall with an opening keeps its solid), the probe answered {g}")
    for k, g in zip(ELEVATIONS, got[len(cases):]):
        in_glass = isinstance(g, dict) and part(g) == 'glass' and g.get('id') == 'o0'
        if in_glass != (k == e):
            fail(f"(1) E = {e}: the window's glass is at z = {e + 1.6} and not at {GLASS[k][2]}: the probe at {GLASS[k]} "
                 f"answered {g}")
    glass_at[e] = GLASS[e][2]
    tris = wall_triangles(j, binc, 'w0')
    grid = [(0.5 + 0.5 * i, e + 0.1 + 0.25 * k) for i in range(19) for k in range(11)]
    south, north = face_gaps(tris, grid, -0.1, 0.1, near_openings(e))
    if south or north:
        fail(f"(1) E = {e}: the south wall is whole on both faces away from its window and door: no face at "
             f"{len(south)} outer and {len(north)} inner sample points, e.g. {(south + north)[:6]}")
    open_pts = [(x, e + z) for x in (5.5, 6.0, 6.5) for z in (1.1, 1.35, 1.6, 1.85, 2.1)]
    shut = [q for q in open_pts if crossings(tris, *q)]
    if shut:
        fail(f"(1) E = {e}: the window's hole is open from z = {e + 1.0} to {e + 2.2}: wall faces at {shut[:6]}")
    shut = [(3.0, e + z) for z in (0.1, 0.6, 1.1, 1.6, 2.1) if crossings(tris, 3.0, e + z)]
    if shut:
        fail(f"(1) E = {e}: the doorway is open from z = {e} to {e + 2.1}: wall faces at {shut}")
    over = crossings(tris, 3.0, e + 2.5)
    if not over or abs(over[0] + 0.1) > 1e-3 or abs(over[-1] - 0.1) > 1e-3:
        fail(f"(1) E = {e}: the wall has both faces over the door at z = {e + 2.5}: {over}")
    wall_z[e] = (len(tris), sorted(p[2] for t in tris for p in t))
n0, z0 = wall_z[0.0]
for e in ELEVATIONS[1:]:
    n, z = wall_z[e]
    if n != n0 or len(z) != len(z0) or any(abs(b - a - e) > 1e-4 for a, b in zip(z0, z)):
        fail(f"(1) the south wall at elevation {e} is the wall at elevation 0 moved by {e} ({n0} triangles): {n} triangles, "
             f"z {z[0]:.3f}..{z[-1]:.3f} against {z0[0]:.3f}..{z0[-1]:.3f}")
if len(set(glass_at.values())) != len(ELEVATIONS):
    fail(f"(1) the hole stands at a different absolute height on each level: {glass_at}")
print(f"ok: (1) the wall with a window and a door keeps its solid at elevations {list(ELEVATIONS)} ({n0} triangles each), its hole at "
      f"{[round(glass_at[e], 3) for e in ELEVATIONS]}, with a door-high doorway in the same wall")

# ---- (2) a window and a niche in one wall ---------------------------------------------------------------------------
# The north wall w2 runs from (26, 16) to (0, 16): outer face y = 16.1, inner face y = 15.9. Window: offset 5 (x = 21),
# rough opening x 20.34..21.66, z 1.0..2.32. Niche: offset 0.8 (x = 25.2), x 24.9..25.5, z 1.0..1.9, 0.1 deep.
RING26 = cmd('wall', {"points": [[0, 0], [26, 0], [26, 16], [0, 16], [0, 0]], "thickness": 0.2, "height": 2.7,
                      "exterior": True})
WINDOW26 = cmd('window', {"wall": "w2", "offset": 5.0, "width": 1.2, "height": 1.2, "sill": 1.0})
NICHE26 = cmd('niche', {"wall": "w2", "offset": 0.8, "width": 0.6, "height": 0.9, "sill": 1.0, "depth": 0.1, "face": "left"})
GRID26 = [(0.5 + 0.5 * i, 0.1 + 0.25 * k) for i in range(51) for k in range(11)]
by_window = lambda x, z: 20.25 <= x <= 21.75 and 0.85 <= z <= 2.35
by_niche = lambda x, z: 24.7 <= x <= 25.7 and 0.8 <= z <= 2.1
INNER, OUTER = 15.9, 16.1
for what, ops in (("window then niche", [WINDOW26, NICHE26]), ("niche then window", [NICHE26, WINDOW26]),
                  ("niche only", [NICHE26]), ("window only", [WINDOW26])):
    has_window, has_niche = WINDOW26 in ops, NICHE26 in ops
    rr, (j, binc) = export_glb([RING26] + ops + [cmd('arch.inspect', {"walls": True, "openings": True})], tmp,
                               f"niche-{what.replace(' ', '-')}.glb")
    kinds = sorted(o.get('kind') for o in objects_named(inspected(rr), 'openings', 'openings') if o.get('host') == 'w2')
    if kinds != sorted(['window'] * has_window + ['niche'] * has_niche):
        fail(f"(2) {what}: the north wall carries {kinds}")
    tris = wall_triangles(j, binc, 'w2')
    inner, outer = face_gaps(tris, GRID26, INNER, OUTER, lambda x, z: False)
    stray = [q for q in outer if not (has_window and by_window(*q))]
    if stray:
        fail(f"(2) {what}: the outer face is whole away from the window: no face at {len(stray)} of {len(GRID26)} sample "
             f"points, e.g. {stray[:8]}")
    stray = [q for q in inner if not (has_window and by_window(*q)) and not (has_niche and by_niche(*q))]
    if stray:
        fail(f"(2) {what}: the inner face is whole away from the openings: no face at {len(stray)} sample points, e.g. "
             f"{stray[:8]}")
    if has_window:
        # The grid is not blind: the window's own sample points are exactly where the outer face is missing.
        want = sorted(q for q in GRID26 if 20.4 < q[0] < 21.6 and 1.0 < q[1] < 2.2)
        if sorted(outer) != want or len(want) != 15:
            fail(f"(2) {what}: the outer face is missing at the window's 15 sample points and nowhere else: {sorted(outer)}")
        for z in (1.2, 1.6, 2.0):
            if crossings(tris, 21.0, z):
                fail(f"(2) {what}: the window is open at (21, z = {z}): wall faces at y = {crossings(tris, 21.0, z)}")
    elif outer:
        fail(f"(2) {what}: the outer face is whole: {outer[:8]}")
    if has_niche:
        for z in (1.15, 1.45, 1.75):
            back, beside = crossings(tris, 25.2, z), crossings(tris, 24.5, z)
            if not back or abs(back[0] - (INNER + 0.1)) > 2e-3:
                fail(f"(2) {what}: from inside, the niche's back at z = {z} is 0.1 m behind the inner face (y = 16.0): {back}")
            if abs(back[-1] - OUTER) > 1e-3:
                fail(f"(2) {what}: the niche does not show outside at z = {z}: {back}")
            if not beside or abs(beside[0] - INNER) > 1e-3:
                fail(f"(2) {what}: beside the niche the wall is at its inner face at z = {z}: {beside}")
print("ok: (2) a wall with a window and a niche (either order) has its whole outer and inner face, the window open, the "
      "niche 0.1 m deep; the single-opening walls too")

# ---- (3) counter outlets on a raised level --------------------------------------------------------------------------
KITCHEN3 = [cmd('room', {"id": "r0", "type": "kitchen"}),
            cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 1.0, "widths": [0.6, 0.9, 0.6]}),
            cmd('cabinet', {"kind": "base", "wall": "w1", "offset": 1.5, "width": 0.6}),
            cmd('outlet', {"kind": "gfci", "wall": "w0", "offset": 1.2, "side": "left", "counter": True})]
devices = {}
for e in (0.0, 1.5):
    build = [cmd('level.edit', {"level": 0, "elevation": e})] + ROOM64 + KITCHEN3 + [cmd('outlets.auto', {"room": "r0"})]
    rr = run_ok(build + [INSPECT15], f"(3) the kitchen at elevation {e}")
    first, auto, insp = device(rr, 0), reply_with(rr, 'placed', -1, 'outlets.auto'), inspected(rr)
    tops = {num(c.get('counterTop'), 'counterTop') for c in rows_of(insp, 'cabinets')}
    if len(tops) != 1:
        fail(f"(3) E = {e}: the four base cabinets share one counter top: {sorted(tops)}")
    top = near(tops.pop(), e + 0.914, 1e-6, f"(3) E = {e}: the counter top (absolute)")
    near(first.get('z'), top + 0.15, 1e-6, f"(3) E = {e}: the counter outlet's height, 0.15 above the counter top")
    rows = rows_of(insp, 'electrical')
    placed = [r for r in rows if r.get('id') in (auto.get('placed') or [])]
    gfci = [r for r in placed if r.get('kind') == 'gfci']
    if auto.get('kitchen') is not True or len(gfci) < 2:
        fail(f"(3) E = {e}: outlets.auto runs the counter rule (at least two GFCI outlets): {auto}, {len(gfci)} GFCI")
    for r in placed:
        want = top + 0.15 if r.get('kind') == 'gfci' else e + 0.3
        near(r.get('z'), want, 1e-6, f"(3) E = {e}: {r.get('id')} ({r.get('kind')}) height")
    gap = [g for g in rows_of(insp, 'outletGaps') if g.get('room') == 'r0']
    if len(gap) != 1 or not gap[0].get('counter') or gap[0]['counter']['maxSpacing'] > 1.2 + 1e-6 or gap[0]['maxGap'] > 1.8 + 1e-6:
        fail(f"(3) E = {e}: the kitchen meets the wall and counter spacing rules: {gap}")
    pts = [[r['at'][0], r['at'][1], r['z']] for r in rows]
    expect_hits(run_ok(build + [cmd('build3d', {"probe": pts})], f"(3) plates at elevation {e}"),
                [(p, ('electrical', r['id'])) for p, r in zip(pts, rows)], f"(3) E = {e}: each device's cover plate")
    devices[e] = {r['id']: (r.get('kind'), r.get('wall'), round(num(r.get('offset'), 'offset'), 6), num(r.get('z'), 'z'))
                  for r in rows}
low, high = devices[0.0], devices[1.5]
if sorted(low) != sorted(high) or any(low[k][:3] != high[k][:3] for k in low):
    fail(f"(3) the raised kitchen gets the same outlets at the same places as the one at elevation 0: "
         f"{sorted(low.items())} against {sorted(high.items())}")
for k in low:
    near(high[k][3] - low[k][3], 1.5, 1e-9, f"(3) {k} is 1.5 m higher on the level at 1.5")
n_gfci = sum(1 for v in high.values() if v[0] == 'gfci')
print(f"ok: (3) {len(high)} devices, {n_gfci} GFCI over the counters at counter top + 0.15 on both levels, each 1.5 m "
      f"higher on the raised one, plates in place")

# ---- (4) a run of several steps saves the views that one step per run saves ---------------------------------------
STEPS = [("wall", {"points": [[0, 0], [10, 0], [10, 8], [0, 8], [0, 0]], "thickness": 0.2, "exterior": True}),
         ("elevation", {"side": "south", "name": "South", "insert": [0, 25], "scale": 50}),
         ("section", {"from": [3.0, -2.0], "to": [3.0, 10.0], "name": "Cut", "insert": [0, 45]}),
         ("door", {"wall": "w0", "offset": 3.0, "width": 0.9}),
         ("window", {"wall": "w0", "offset": 6.0, "width": 1.0, "height": 1.5}),
         ("window", {"wall": "w0", "offset": 8.0, "width": 1.0, "height": 1.5})]
VIEWS = cmd('arch.inspect', {"views": True})
VIEW_LAYERS = ('A-ELEV', 'A-SECT', 'A-SECT-MCUT')


def view_lines(insp):
    """{view name: its lines as sorted (kind, id, a, b)} of an arch.inspect reply."""
    out = {}
    for v in sh_list(insp, 'views'):
        out[v.get('name')] = sorted((str(l.get('kind')), str(l.get('id')), tuple(round(c, 6) for c in sh_pt(l.get('a'), 'a')),
                                     tuple(round(c, 6) for c in sh_pt(l.get('b'), 'b'))) for l in sh_items(v, 'lines'))
    return out


def saved_views(path):
    """(the view linework a saved DXF carries, per view layer; the views arch.inspect lists on reopening it)."""
    if not os.path.exists(path):
        fail(f"(4) no drawing was saved at {os.path.basename(path)}")
    proxies = {}
    for kind, layer, pairs in entities(dxf_text(path)):
        if layer in VIEW_LAYERS:
            proxies.setdefault(layer, []).append((kind,) + tuple((c, v.strip()) for c, v in pairs
                                                                 if c in ('10', '20', '11', '21', '70', '90')))
    return ({k: sorted(v) for k, v in proxies.items()},
            view_lines(inspected(run_ok([VIEWS], f"(4) reopening {os.path.basename(path)}", file=path))))


script = os.path.join(tmp, 'house.json')
with open(script, 'w', encoding='utf-8') as f:
    json.dump([{"cmd": c, "params": p} for c, p in STEPS], f)
P4 = {k: os.path.join(tmp, f'views-{k}.dxf') for k in ('commands', 'cmds')}
live = view_lines(inspected(replay_file(script, [VIEWS], "(4) the steps from --cmd-file, then arch.inspect")))
p = subprocess.run(cli_args('run') + ['--metric', '--cmd-file', script, '--save', P4['commands']], capture_output=True,
                   text=True, timeout=900)
if p.returncode != 0 or errors(p.stderr) or 'panicked' in p.stderr:
    fail(f"(4) run --cmd-file --save is refused (exit {p.returncode}): {errors(p.stderr)[:3] or p.stderr[-400:]}")
run_ok([cmd(c, q) for c, q in STEPS], "(4) the steps as --cmd", save=P4['cmds'])
single = []
for i, (c, q) in enumerate(STEPS):                       # one step per run, each on the drawing the last run saved
    single.append(os.path.join(tmp, f'views-step-{i}.dxf'))
    run_ok([cmd(c, q)], f"(4) step {i} ({c}) alone", file=single[i - 1] if i else None, save=single[i])
want_proxies, want_views = saved_views(single[-1])
if sorted(want_views) != ['Cut', 'South'] or sorted(want_proxies) != sorted(VIEW_LAYERS):
    fail(f"(4) the drawing built one step per run holds the South elevation and the Cut section, drawn on "
         f"{VIEW_LAYERS}: views {sorted(want_views)}, layers {sorted(want_proxies)}")
for name, opening in (('South', 'o0'), ('South', 'o1'), ('South', 'o2'), ('Cut', 'o0')):
    if not any(l[0] == 'opening' and l[1] == opening for l in want_views[name]):
        fail(f"(4) the {name} view shows opening {opening}, added after the view: "
             f"{sorted({(l[0], l[1]) for l in want_views[name]})}")
early_proxies, early_views = saved_views(single[2])
if early_proxies == want_proxies or early_views == want_views \
        or not all(len(early_views[k]) < len(want_views[k]) for k in want_views):
    fail(f"(4) the views grow when the door and windows are added (a stale view would be seen): "
         f"{ {k: len(v) for k, v in early_views.items()} } then { {k: len(v) for k, v in want_views.items()} }")
if live != want_views:
    fail(f"(4) arch.inspect at the end of a --cmd-file run sees the views one step per run gives: "
         f"{ {k: len(v) for k, v in live.items()} } against { {k: len(v) for k, v in want_views.items()} }")
for k in ('commands', 'cmds'):
    got_proxies, got_views = saved_views(P4[k])
    if got_views != want_views:
        fail(f"(4) the drawing saved by one run of all the steps (--{k}) reopens with the views one step per run gives: "
             f"{ {n: len(v) for n, v in got_views.items()} } against { {n: len(v) for n, v in want_views.items()} }")
    if got_proxies != want_proxies:
        fail(f"(4) the drawing saved by one run of all the steps (--{k}) carries the same view linework as one step per "
             f"run: { {n: len(v) for n, v in got_proxies.items()} } against { {n: len(v) for n, v in want_proxies.items()} }")
print(f"ok: (4) --cmd-file, --cmd and one step per run save the same views: "
      f"{ {k: len(v) for k, v in want_views.items()} } lines, { {k: len(v) for k, v in want_proxies.items()} } in the DXF "
      f"(before the door and windows: { {k: len(v) for k, v in early_views.items()} })")

# ---- (5) the showcase house -----------------------------------------------------------------------------------------
SHOW = os.path.join(ROOT, 'docs', 'arch3d', 'showcase')
FILES = [os.path.join(SHOW, n) for n in ('bilevel.json', 'phase-20-showcase.json', 'phase-21-showcase.json')]
for f in FILES:
    if not os.path.exists(f):
        fail(f"{os.path.relpath(f, ROOT)} is missing")
INSPECT5 = cmd('arch.inspect', {"walls": True, "rooms": True, "levels": True, "openings": True, "cabinets": True,
                                "lights": True, "lightSets": True, "trays": True, "soffits": True, "foundations": True,
                                "cameras": True, "sunAngles": True, "planViews": True, "sheets": True})
PROBES = [[14.5, 0.0, 2.0], [26.0, 8.0, 2.0], [13.0, 16.0, 2.0], [0.0, 8.0, 2.0], [12.0, 0.0, 3.2],
          [11.4, 15.75, 3.7], [14.5, 0.25, -1.62], [26.0, 8.0, -1.62], [13.0, 16.0, -1.62], [0.0, 8.0, -1.62]]
MAIN_PTS, LOWER_PTS = [[22, 5], [22, 13.5], [18.5, 11.5], [12, 10]], [[4, 12], [15, 4]]
ENTRY_VIEWS = [("Entry Floor Plan", "Floor Plan"), ("Entry Electrical", "Electrical"),
               ("Entry Reflected Ceiling", "Reflected Ceiling")]
args = cli_args('run') + ['--metric']
for f in FILES:
    args += ['--cmd-file', f]
for c in [INSPECT5, cmd('build3d', {"probe": PROBES}), cmd('build3d', {"ceiling": MAIN_PTS, "level": "Main"}),
          cmd('build3d', {"ceiling": LOWER_PTS, "level": "Lower"}),
          cmd('pick3d', {"camera": "overview", "size": [320, 240], "pixel": [160, 120]}),
          cmd('pick3d', {"camera": "overview", "size": [320, 240], "pixel": [160, 120], "cutaway": False})] \
        + [cmd('arch.inspect', {"plan": name}) for name, _ in ENTRY_VIEWS]:
    args += ['--cmd', c]
env = dict(os.environ)
env.setdefault('CADCRAFT_RENDER_ADAPTER', 'fallback')
p = subprocess.run(args, capture_output=True, text=True, timeout=1800, env=env)
if 'panicked' in p.stderr or 'panicked' in p.stdout:
    fail(f"(5) panic replaying the showcase: {(p.stderr + p.stdout)[-800:]}")
if p.returncode != 0 or errors(p.stderr):
    fail(f"(5) a showcase step is refused (exit {p.returncode}): {' | '.join(errors(p.stderr)[:4]) or p.stderr[-400:]}")
rr = parse_rows(p.stdout)
insp = [r for r in rr if isinstance(r, dict) and isinstance(r.get('sheets'), list) and isinstance(r.get('cameras'), list)]
if len(insp) != 1:
    fail(f"(5) one arch.inspect reply with the sheets and cameras after the replay: {len(insp)}")
insp = insp[0]
rooms = objects_named(insp, 'rooms', 'rooms')
walls = objects_named(insp, 'walls', 'walls')
levels = [l for l in insp.get('levels') or [] if isinstance(l, dict)]

# Rooms inside the shell.
if not rooms:
    fail("(5) the showcase has rooms")
for r in rooms:
    if r.get('type') in ('deck', 'porch'):
        continue
    out = [q for q in r.get('polygon') or []
           if not (-0.1 - 1e-6 <= q[0] <= 26.1 + 1e-6 and -0.1 - 1e-6 <= q[1] <= 16.1 + 1e-6)]
    if out or not r.get('polygon'):
        fail(f"(5) room {r.get('id')} ({r.get('name')}) lies inside the shell -0.1..26.1 x -0.1..16.1: {out[:3]}")
for name in ("Dining", "Bedroom 2", "Bedroom 3"):
    if sum(1 for r in rooms if r.get('name') == name) != 1:
        fail(f"(5) exactly one room named {name}: {[r.get('name') for r in rooms]}")
for ty, want in (('bedroom', 3), ('dining', 1), ('kitchen', 1), ('living', 1), ('bath', 2)):
    if sum(1 for r in rooms if r.get('type') == ty) != want:
        fail(f"(5) {want} room(s) of type {ty}: {sorted((r.get('type'), r.get('name')) for r in rooms)}")

# No wall drawn twice (collinear within 0.05 m, overlapping by more than 0.5 m in plan and 0.01 m in height).
if len(walls) < 20:
    fail(f"(5) the showcase has at least 20 walls: {len(walls)}")
for i, a in enumerate(walls):
    for b in walls[i + 1:]:
        if num(a.get('thickness'), 'thickness') <= 0 or num(b.get('thickness'), 'thickness') <= 0:
            continue
        shared = min(num(a.get('top'), 'top'), num(b.get('top'), 'top')) \
            - max(num(a.get('bottom'), 'bottom'), num(b.get('bottom'), 'bottom'))
        if shared <= 0.01:
            continue
        (ax0, ay0), (ax1, ay1) = pv_xy(a.get('start'), 'start'), pv_xy(a.get('end'), 'end')
        la = math.hypot(ax1 - ax0, ay1 - ay0)
        if la < 1e-9:
            continue
        ux, uy = (ax1 - ax0) / la, (ay1 - ay0) / la
        ends = [pv_xy(b.get(k), k) for k in ('start', 'end')]
        if max(abs((x - ax0) * uy - (y - ay0) * ux) for x, y in ends) > 0.05:
            continue
        t = sorted((x - ax0) * ux + (y - ay0) * uy for x, y in ends)
        if min(la, t[1]) - max(0.0, t[0]) > 0.5:
            fail(f"(5) walls {a.get('id')} and {b.get('id')} are one wall drawn twice (overlap "
                 f"{min(la, t[1]) - max(0.0, t[0]):.2f} m)")

# Main walls solid beside their windows, the phase-16 ceilings and foundation.
got = probed(rr, PROBES, what="(5) the showcase probes")
for k, wid in enumerate(('w7', 'w8', 'w9', 'w10')):
    if part(got[k]) != 'wall' or got[k].get('id') != wid:
        fail(f"(5) {PROBES[k]} is inside the Main wall {wid}, solid beside its windows: {got[k]}")
if part(got[4]) == 'wall':
    fail(f"(5) {PROBES[4]} is in the kitchen's south window, not in a wall: {got[4]}")
if part(got[5]) != 'soffit':
    fail(f"(5) {PROBES[5]} is in the kitchen soffit: {got[5]}")
for k in range(6, 10):
    if part(got[k]) != 'footing':
        fail(f"(5) {PROBES[k]} is in a footing of the stem foundation: {got[k]}")
expect_ceilings(rr, MAIN_PTS, [6.25, 4.2, 3.9, 3.9], "(5) the Main level's finished ceilings", nth=0)
expect_ceilings(rr, LOWER_PTS, [0.9713, 1.2], "(5) the Lower level's finished ceilings", nth=1)
dining = [r for r in rooms if r.get('type') == 'dining'][0]
trays, soffits, founds = trays_of(insp), soffits_of(insp), foundations_of(insp)
if len(trays) != 1 or trays[0].get('room') != dining.get('id'):
    fail(f"(5) one tray, in the Dining room {dining.get('id')}: {[(t.get('id'), t.get('room')) for t in trays]}")
if len(soffits) != 1 or soffits[0].get('over') != ['cb6', 'cb7'] or abs(num(soffits[0].get('bottomZ'), 'bottomZ') - 3.634) > 1e-3:
    fail(f"(5) one soffit over the kitchen's wall cabinets cb6 and cb7, its bottom at 3.634 above the drawing's zero: {soffits}")
if len(founds) != 1 or founds[0].get('type') != 'stem':
    fail(f"(5) one stem foundation: {founds}")

# The phase-19 look cameras.
cams = [c for c in insp.get('cameras') or [] if isinstance(c, dict)]
names = [c.get('name') for c in cams]
if names != ["Front", "Back", "Kitchen", "Living", "dusk", "noon-hdri", "overview"]:
    fail(f"(5) the showcase's cameras: {names}")
cam = {c.get('name'): c for c in cams}
look = lambda n: cam[n].get('look') if isinstance(cam[n].get('look'), dict) else {}
if pv_xy(cam['Front'].get('eye'), 'Front eye')[1] != -24.0 or cam['Front'].get('eyeHeight') != 4.5:
    fail(f"(5) Front stands back at y = -24, 4.5 m up: {cam['Front'].get('eye')}, {cam['Front'].get('eyeHeight')}")
d = look('dusk')
if (d.get('sun') or {}).get('angle') != 'dusk' or d.get('lightSet') != 'Evening' or d.get('exposure') != {"ev100": 3.0} \
        or d.get('technique') != 'path' or (d.get('backdrop') or {}).get('kind') != 'sky' \
        or pv_xy(cam['dusk'].get('eye'), 'dusk eye') != (16.0, -12.0):
    fail(f"(5) dusk: path-traced at EV100 3 under the sky at the dusk sun angle with the Evening lights, from "
         f"(16, -12): {json.dumps(cam['dusk'])[:500]}")
nb = look('noon-hdri').get('backdrop') or {}
if look('noon-hdri').get('technique') != 'path' or nb.get('kind') != 'hdri' or nb.get('image') != "polyhaven:kloofendal-puresky":
    fail(f"(5) noon-hdri: path-traced under the sample HDRI: {look('noon-hdri')}")
if cam['overview'].get('kind') != 'overview' or look('overview').get('cutaway') is not True:
    fail(f"(5) overview: a cutaway overview: {json.dumps(cam['overview'])[:300]}")
angles = {a.get('name'): a for a in insp.get('sunAngles') or [] if isinstance(a, dict)}
if 'noon' not in angles or 'dusk' not in angles or abs(num(angles['dusk'].get('sunElevation'), 'dusk elevation') + 5.0) > 1e-9:
    fail(f"(5) the sun angles noon and dusk (5 degrees under the horizon): {angles}")
lights = objects_named(insp, 'lights', 'lights')
if sum(1 for l in lights if l.get('kind') == 'strip') != 3:
    fail(f"(5) three strip lights: {[l.get('id') for l in lights if l.get('kind') == 'strip']}")
sets = {s.get('name'): s for s in insp.get('lightSets') or [] if isinstance(s, dict)}
day = (sets.get('Day') or {}).get('lights')
if 'Evening' not in sets or not isinstance(day, dict) or len(day) != len(lights) \
        or any(not isinstance(s, dict) or s.get('on') is not False for s in day.values()):
    fail(f"(5) the light sets Evening and Day, Day naming every one of the {len(lights)} lights and turning it off: "
         f"{sorted(sets)}, {len(day) if isinstance(day, dict) else day}")
if insp.get('activeCamera') != 'Front':
    fail(f"(5) Front stays the active camera: {insp.get('activeCamera')}")
picks = [r for r in rr if isinstance(r, dict) and 'hit' in r and isinstance(r.get('filter'), dict)]
main = level_row(insp, 'Main')
if len(picks) != 2 or cam['overview'].get('level') != main.get('index'):
    fail(f"(5) two picks through the overview of the Main level: {len(picks)} picks, camera level {cam['overview'].get('level')}")
hit = picks[0]['hit'] if isinstance(picks[0]['hit'], dict) else {}
if not picks[0]['filter'].get('hidden') or hit.get('part') != 'floor' \
        or abs(num((hit.get('point') or [0, 0, None])[2], 'floor z') - num(main.get('elevation'), 'Main elevation')) > 1e-3:
    fail(f"(5) the overview hides the Main level's camera-facing walls and its centre shows a Main floor: {picks[0]}")
if picks[1]['filter'].get('hidden') != 0:
    fail(f"(5) with the cutaway off for the pick the overview hides nothing: {picks[1]}")

# The Entry landing's plan views and their sheet.
landing = [l for l in levels if l.get('kind') == 'landing']
if len(landing) != 1 or landing[0].get('name') != 'Entry':
    fail(f"(5) one landing level, Entry: {[(l.get('index'), l.get('name'), l.get('kind')) for l in levels]}")
views = objects_named(insp, 'planViews', 'plan views')
plans = [r['plan'] for r in rr if isinstance(r, dict) and isinstance(r.get('plan'), dict)]
if len(plans) != len(ENTRY_VIEWS):
    fail(f"(5) arch.inspect draws each of the three Entry plan views: {len(plans)} plan replies")
for (name, template), plan in zip(ENTRY_VIEWS, plans):
    v = pv_view(views, name)
    if v.get('level') != landing[0].get('index'):
        fail(f"(5) plan view {name!r} is bound to the landing (level {landing[0].get('index')}): {v.get('level')}")
    pv_expect_template(v, template)
    if plan.get('view') != name or plan.get('level') != landing[0].get('index') \
            or "Entry" not in [l.get('text') for l in pv_labels(plan, 'roomName')]:
        fail(f"(5) the plan of {name!r} is the landing's, labelling the Entry room: view {plan.get('view')!r}, level "
             f"{plan.get('level')}, room names {[l.get('text') for l in pv_labels(plan, 'roomName')]}")
sheets = sh_list(insp, 'sheets')
numbers = [s.get('number') for s in sheets]
if len(sheets) != 14 or len(set(numbers)) != len(numbers):
    fail(f"(5) the drawing set has 14 sheets with unique numbers: {numbers}")
entry = sh_one(sheets, 'number', 'A-121', "(5) the sheets")
tb = entry.get('titleBlock') or {}
if entry.get('name') != "Entry Plans" or tb.get('sheetTitle') != "Entry Plans" or tb.get('sheetNumber') != "A-121":
    fail(f"(5) sheet A-121 is \"Entry Plans\": name {entry.get('name')!r}, title block {tb}")
placed = [(sv.get('source') or {}) for sv in entry.get('views') or [] if isinstance(sv, dict)]
if [(s.get('kind'), s.get('name')) for s in placed] != [('plan', n) for n, _ in ENTRY_VIEWS]:
    fail(f"(5) sheet A-121 holds the three Entry plan views: {placed}")
for sv in entry['views']:
    if abs(num(sv.get('scale'), 'scale') - 50.0) > 1e-9 or not sv.get('viewport'):
        fail(f"(5) each Entry plan view has a viewport at 1:50 on A-121: {sv}")
if 'A-112' not in numbers or 'A-201' not in numbers \
        or not numbers.index('A-112') < numbers.index('A-121') < numbers.index('A-201'):
    fail(f"(5) A-121 comes after A-112 and before A-201: {numbers}")
print(f"ok: (5) the showcase: {len(rooms)} rooms inside the shell, {len(walls)} walls none drawn twice, its phase-16 "
      f"ceilings and foundation, its seven cameras (the overview hides {picks[0]['filter']['hidden']} objects), the "
      f"Entry landing's three plan views on sheet A-121 of {len(sheets)}")
print("PASS 14")
