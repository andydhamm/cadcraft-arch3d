# The phase-19 closing round, through the CLI.
# (1) An overview camera's cutaway is computed for the overview's own level. A house drawn on Level 2 (index 1) of a
#     drawing whose plan shows the empty level 0: through an overview camera of level 1 with the cutaway on, `pick3d`
#     reports hidden walls, every wall the same camera without the cutaway shows and the cutaway camera never does is one
#     of them, a pixel that showed such a wall now shows the floor behind it, and the centre pixel shows the floor; the
#     same overview without the cutaway hides nothing, and a cutaway overview of the empty level 0 hides nothing and
#     shows nothing. The phase-19 demo (docs/arch3d/showcase/phase-19-demo.json) builds on the drawing's one level,
#     "Level 0"; its overview camera is of level 0, aims at (5, 2, 0), hides walls and shows a floor at its centre pixel,
#     and hides nothing when the pick turns the cutaway off.
# (2) An HDR backdrop's display picture (the sRGB picture the drawing keeps beside the HDR map, read here from the saved
#     DXF's CADCRAFT_ARCH record) is exposed for the typical pixel and tone-mapped. A 32 x 16 sky with one pixel of sun
#     (radiance 30 over a sky of 0.4 to 3.2, the unit test's map) gives a picture of more than 30 colours whose median
#     pixel is bright, whose sun pixel is its brightest, and which equals the picture of the same sky without the sun
#     within 2 levels everywhere else (exposing for the brightest pixel left the sky near black). The CC-0 sample
#     HDRI's display picture (1024 x 512) and its library icon (its opaque pixels: the icon is letterboxed) each hold
#     more than 30 colours.
# Not held here: the picture's highlights. At 6f56e0610 two thirds of the sample HDRI's display picture is pure white
# (its median pixel is 255, 255, 255), which the unit tests' "more than 30 colours" passes too; reported, not asserted.
# Not reachable from the CLI, so not here: the pane wiring of the look (segments p19t-pane-look-*), which is egui UI;
# and the RGBE re-encoding of a downsampled map (a map wider than 1024 px or taller than 512 px is refused by
# `backdrop`, so no CLI path downsamples one).
# needs: p19r-overview-cutaway, p19r-hdri-icon
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p19lib.inc')).read())

tmp = tempfile.mkdtemp()
SIZE = [320, 240]
CENTRE = [160, 120]


def pick(camera, pixel, **k):
    return cmd('pick3d', dict({"camera": camera, "size": SIZE, "pixel": pixel}, **k))


def picks_of(rows):
    out = [r for r in rows if isinstance(r, dict) and 'hit' in r]
    for r in out:
        if not isinstance(r.get('filter'), dict) or not isinstance(r['filter'].get('hidden'), int):
            fail(f"a pick3d reply reports its view filter with a hidden count: {r}")
    return out


def hit_id(r):
    return r['hit'].get('id') if isinstance(r['hit'], dict) else None


def hit_part(r):
    return r['hit'].get('part') if isinstance(r['hit'], dict) else None


# ---- (1) the overview's cutaway is for its own level --------------------------------------------------------------
# Level 2 (index 1, at 2.7) holds an 8 x 5 room; level 0, which the plan shows, holds nothing.
PIX = [[x, y] for y in range(20, 240, 20) for x in (60, 110, 160, 210, 260)]
SET = [cmd('level', {"above": 0}),
       cmd('wall', {"points": [[0, 0], [8, 0], [8, 5], [0, 5], [0, 0]], "thickness": 0.2, "height": 2.4, "exterior": True,
                    "level": 1}),
       cmd('roomdetect', {"level": 1}),
       cmd('camera', {"save": "cut", "kind": "overview", "level": 1, "cutaway": True}),
       cmd('camera', {"save": "plain", "kind": "overview", "level": 1}),
       cmd('camera', {"save": "ground", "kind": "overview", "level": 0, "cutaway": True}),
       cmd('arch.inspect', {"walls": True, "rooms": True, "levels": True, "cameras": True})]
rows = run_ok(SET + [pick(c, p) for c in ('cut', 'plain', 'ground') for p in PIX]
              + [pick('cut', CENTRE), pick('plain', CENTRE, cutaway=True)], "(1) the two-level model")
insp = inspected(rows)
walls = objects_named(insp, 'walls', 'walls')
if len(walls) != 4 or any(w.get('level') != 1 for w in walls):
    fail(f"(1) the four walls stand on level 1, none on level 0: {[(w.get('id'), w.get('level')) for w in walls]}")
room = room_at(insp, 4.0, 2.5)
cams = {c.get('name'): c for c in insp.get('cameras') or [] if isinstance(c, dict)}
for name, level, cutaway in (('cut', 1, True), ('plain', 1, False), ('ground', 0, True)):
    c = cams.get(name) or {}
    if c.get('kind') != 'overview' or c.get('level') != level or (c.get('look') or {}).get('cutaway') is not cutaway:
        fail(f"(1) camera {name!r} is an overview of level {level} with cutaway {cutaway}: {json.dumps(c)[:300]}")
got = picks_of(rows)
n = len(PIX)
if len(got) != 3 * n + 2:
    fail(f"(1) {3 * n + 2} pick3d replies: {len(got)}")
cut, plain, ground, centre, override = got[:n], got[n:2 * n], got[2 * n:3 * n], got[3 * n], got[3 * n + 1]
hidden = {r['filter']['hidden'] for r in cut}
if len(hidden) != 1 or min(hidden) < 1:
    fail(f"(1) the cutaway overview of level 1 hides that level's camera-facing walls (filter.hidden >= 1, the same in "
         f"every pick): {sorted(hidden)}")
hidden = min(hidden)
if any(r['filter']['hidden'] != 0 for r in plain):
    fail(f"(1) the overview without the cutaway hides nothing: {sorted({r['filter']['hidden'] for r in plain})}")
shown = {hit_id(r) for r in plain if hit_part(r) == 'wall'}
kept = {hit_id(r) for r in cut if hit_part(r) == 'wall'}
gone = shown - kept
if len(shown) != 4:
    fail(f"(1) without the cutaway the overview's pixels show all four walls: {sorted(shown)}")
if not gone or len(gone) != hidden or not kept <= shown:
    fail(f"(1) the walls the cutaway takes away ({sorted(gone)}) are the {hidden} it reports hidden, and it adds none "
         f"(shown {sorted(shown)}, kept {sorted(kept)})")
opened = [p for p, a, b in zip(PIX, plain, cut) if hit_id(a) in gone and hit_part(b) == 'floor' and hit_id(b) == room]
if not opened:
    fail(f"(1) a pixel that shows a camera-facing wall shows the floor of {room} behind it with the cutaway: "
         f"{[(p, hit_id(a), hit_part(b)) for p, a, b in zip(PIX, plain, cut) if hit_id(a) in gone]}")
if hit_part(centre) != 'floor' or hit_id(centre) != room or abs(num(centre['hit']['point'][2], 'floor z') - 2.7) > 1e-3:
    fail(f"(1) the cutaway overview's centre pixel shows the floor of {room} at z = 2.7: {centre}")
if override['filter']['hidden'] != hidden:
    fail(f"(1) a pick that turns the cutaway on through the plain overview hides the same {hidden} walls: {override}")
if any(r['filter']['hidden'] != 0 or r['hit'] is not None for r in ground):
    fail(f"(1) a cutaway overview of the empty level 0 hides nothing and shows nothing (the house is a level up): "
         f"{[(p, r['filter']['hidden'], hit_id(r)) for p, r in zip(PIX, ground) if r['filter']['hidden'] or r['hit']][:5]}")
print(f"ok: (1) an overview of level 1 over an empty plan level hides {hidden} walls ({', '.join(sorted(gone))}) and shows "
      f"the floor behind them at {len(opened)} of {n} pixels; no cutaway and the empty level hide nothing")

DEMO = os.path.join(ROOT, 'docs', 'arch3d', 'showcase', 'phase-19-demo.json')
if not os.path.exists(DEMO):
    fail(f"{os.path.relpath(DEMO, ROOT)} is missing")
rows = replay_file(DEMO, [cmd('arch.inspect', {"walls": True, "levels": True, "cameras": True}),
                          pick('overview', CENTRE), pick('overview', CENTRE, cutaway=False)], "the phase-19 demo")
insp = inspected(rows)
levels = [l for l in insp.get('levels') or [] if isinstance(l, dict)]
if len(levels) != 1 or levels[0].get('name') != "Level 0" or levels[0].get('index') != 0:
    fail(f"(1) the demo builds on the drawing's one level, named \"Level 0\": "
         f"{[(l.get('index'), l.get('name')) for l in levels]}")
walls = objects_named(insp, 'walls', 'walls')
if not walls or any(w.get('level') != 0 for w in walls):
    fail(f"(1) every wall of the demo stands on level 0: {[(w.get('id'), w.get('level')) for w in walls]}")
over = [c for c in insp.get('cameras') or [] if isinstance(c, dict) and c.get('name') == 'overview']
if len(over) != 1 or over[0].get('kind') != 'overview' or over[0].get('level') != 0 \
        or (over[0].get('look') or {}).get('cutaway') is not True:
    fail(f"(1) the demo's overview camera is a cutaway overview of level 0: {json.dumps(over)[:300]}")
tg = over[0].get('target')
if not (isinstance(tg, list) and len(tg) == 3) or any(abs(num(g, 'target') - w) > 1e-9 for g, w in zip(tg, (5.0, 2.0, 0.0))):
    fail(f"(1) the demo's overview aims at (5, 2, 0), a point on a floor: {tg}")
got = picks_of(rows)
if len(got) != 2:
    fail(f"(1) two pick3d replies through the demo's overview: {len(got)}")
if got[0]['filter']['hidden'] < 1 or hit_part(got[0]) != 'floor':
    fail(f"(1) the demo's overview hides camera-facing walls and its centre pixel shows a floor: {got[0]}")
if got[1]['filter']['hidden'] != 0:
    fail(f"(1) with the cutaway turned off for the pick the demo's overview hides nothing: {got[1]}")
print(f"ok: (1) the demo builds on its one level; its overview hides {got[0]['filter']['hidden']} objects and centres on "
      f"the floor of {hit_id(got[0])}")


# ---- (2) the HDR backdrop's display picture and library icon ------------------------------------------------------
def display_pictures(path):
    """{image key: (w, h, [(r, g, b)])} of the sRGB pictures in a saved DXF's CADCRAFT_ARCH record (its XRECORD's
    group-1 strings are the JSON payload in pieces)."""
    pairs = pairs_of(dxf_text(path))
    handle = None
    for i, (c, v) in enumerate(pairs[:-1]):
        if c == '3' and v.strip() == 'CADCRAFT_ARCH' and pairs[i + 1][0] == '350':
            handle = pairs[i + 1][1].strip()
    if handle is None:
        fail(f"{os.path.basename(path)} has no CADCRAFT_ARCH record")
    text, inside = [], False
    for i, (c, v) in enumerate(pairs[:-1]):
        if c == '0':
            inside = v.strip() == 'XRECORD' and pairs[i + 1][0] == '5' and pairs[i + 1][1].strip() == handle
        elif inside and c == '1':
            text.append(v)
    try:
        model = json.loads(''.join(text))['model']
    except (ValueError, KeyError, TypeError) as e:
        fail(f"the CADCRAFT_ARCH record of {os.path.basename(path)} is not the model's JSON: {e}")
    out = {}
    for key, im in (model.get('images') or {}).items():
        w, h, b = im.get('width'), im.get('height'), im.get('rgba')
        if not (isinstance(w, int) and isinstance(h, int) and isinstance(b, list) and len(b) == 4 * w * h and w * h > 0):
            fail(f"the saved picture {key!r} is not w x h RGBA bytes: {w} x {h}, {len(b) if isinstance(b, list) else b!r}")
        out[key] = (w, h, [tuple(b[k:k + 3]) for k in range(0, len(b), 4)])
    return out


def luma8(c):
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


W, H, SUN = 32, 16, (16, 8)
TERRAIN = cmd('terrain', {"boundary": [[0, 0], [40, 0], [40, 30], [0, 30]], "elevation": 0})


def sky(x, y, sun):
    """The unit test's sky: brighter down the map and to the right, blue; with `sun`, one pixel of radiance 30."""
    l = 30.0 if sun and (x, y) == SUN else (0.3 + y / H * 1.5) * 1.5 * (0.8 + 0.4 * x / (W - 1))
    return (l * 0.4, l * 0.5, l * 0.8)


sunny = write_rgbe(os.path.join(tmp, 'sunny.hdr'), W, H, lambda x, y: sky(x, y, True))
clear = write_rgbe(os.path.join(tmp, 'clear.hdr'), W, H, lambda x, y: sky(x, y, False))
dxf = os.path.join(tmp, 'sky.dxf')
rows = run_ok([TERRAIN, cmd('backdrop', {"kind": "hdri", "file": clear}), cmd('backdrop', {"kind": "hdri", "file": sunny})],
              "(2) the two written skies as HDR backdrops", save=dxf)
bd = backdrops(rows)
if len(bd) != 2 or not all(isinstance(b, dict) and b.get('kind') == 'hdri' for b in bd) or bd[1].get('image') != 'sunny':
    fail(f"(2) each written sky becomes the HDR backdrop: {bd}")
pics = display_pictures(dxf)
for key in ('sunny', 'clear'):
    if key not in pics or pics[key][:2] != (W, H):
        fail(f"(2) the saved drawing keeps a {W} x {H} display picture of {key}.hdr: "
             f"{ {k: v[:2] for k, v in pics.items()} }")
sp, cp = pics['sunny'][2], pics['clear'][2]
colours = len(set(sp))
if colours <= 30:
    fail(f"(2) the display picture of a sky with a sun is not flat (more than 30 colours): {colours}")
lum = sorted(luma8(c) for c in sp)
median = lum[len(lum) // 2]
if median < 128:
    fail(f"(2) the picture is exposed for the typical pixel, so the sky is bright, not near black: median luma {median:.1f}")
k_sun = SUN[1] * W + SUN[0]
if luma8(sp[k_sun]) < lum[-1]:
    fail(f"(2) the sun is the picture's brightest pixel: {sp[k_sun]} against a brightest luma of {lum[-1]:.1f}")
moved = max(abs(a[k] - b[k]) for i, (a, b) in enumerate(zip(sp, cp)) if i != k_sun for k in range(3))
if moved > 2:
    fail(f"(2) one pixel of sun leaves the rest of the picture as it is without it (2 levels at most): it moves a pixel "
         f"by {moved} levels")
print(f"ok: (2) a sky with a sun: {colours} colours, median luma {median:.0f}, the sun brightest, the sky within {moved} "
      f"level(s) of the sunless picture")

ITEM = "polyhaven:kloofendal-puresky"
dxf = os.path.join(tmp, 'sample.dxf')
rows = run_ok([TERRAIN, cmd('backdrop', {"kind": "hdri", "item": ITEM}), cmd('library.icon', {"item": ITEM})],
              "(2) the sample HDRI", save=dxf)
pics = display_pictures(dxf)
if ITEM not in pics or pics[ITEM][:2] != (1024, 512):
    fail(f"(2) the saved drawing keeps the sample HDRI's 1024 x 512 display picture: { {k: v[:2] for k, v in pics.items()} }")
pc = len(set(pics[ITEM][2]))
if pc <= 30:
    fail(f"(2) the sample HDRI's display picture is a picture (more than 30 colours): {pc}")
data, _ = icon_png(rows)
ip = os.path.join(tmp, 'icon.png')
with open(ip, 'wb') as f:
    f.write(data)
w, h, nch, lines = png(ip)
if nch != 4:
    fail(f"(2) the library icon is an RGBA PNG: {nch} channels")
opaque = [tuple(l[x * 4:x * 4 + 3]) for l in lines for x in range(w) if l[x * 4 + 3] == 255]
if len(opaque) < w * h // 4:
    fail(f"(2) the HDRI's icon shows its picture over at least a quarter of the {w} x {h} icon: {len(opaque)} opaque pixels")
ic = len(set(opaque))
if ic <= 30:
    fail(f"(2) the HDRI's library icon is a picture of the sky (more than 30 colours among its opaque pixels): {ic}")
artifact(ip, 'hdri-icon.png')
print(f"ok: (2) the sample HDRI: display picture {pc} colours, library icon {ic} colours over {len(opaque)} opaque pixels")
print("PASS 18")
