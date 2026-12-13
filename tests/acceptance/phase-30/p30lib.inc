# Phase-30 check helpers (the catalogs: real pictures, real choices, your own items). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
# Builds on the phase-14 library (run, cmd, fail, near, num, errors, was_refused, ROOM, room_cmds, lib_reply, export_glb,
# node_box, node_positions, same_geometry, material_of_node, glb_images, icon_png, png, probes, part, inspected, ...).
# NOT RUN by the planner: written from the code. A set-up that stops before a phase-30 feature is a check defect.
#
# THE CONTRACT (lengths in metres; the nine library categories and the nine `finish` items do not change):
#  1. library.icon reply gains 'drawn': 'mesh' | 'material' | 'image'. Items of kind door, window, plant, lightFixture,
#     cabinet, fixture, frontStyle, faceAppliance, molding, device, hardware and user groups are drawn from their own
#     mesh. Materials and finishes are a sphere standing on a checker tile ('material'). No icon is the old placeholder
#     (a bare disc 90 % of the square).
#  2. Library records gain, where they apply: 'material': {class, colour '#rrggbb', texture: null | name, size [w, h],
#     roughness, metalness, transparency, pattern: null | {..}}, 'device': {style, gangs, ports}, 'hardware': {finish,
#     size}, 'light': {kind 'point'|'spot', lumens, kelvin, cone?, falloff?, ies?}, 'redistributable': bool, and for a
#     user copy 'of': the kind it copies. New kinds 'device' and 'hardware'.
#     Built-in materials: ids material:<class>-<name>, kind 'material'; classes tile, carpet, siding, wood, laminate,
#     concrete, stone, glass, metal (and brick, plaster, fabric, other). paint.material takes a class word (stone, glass,
#     metal, ...) for the first built-in material of that class.
#  3. material.new {name, class?, colour?, texture?: file path | item id, size?, roughness?, metalness?, transparency?,
#        pattern?: {shape: square|rectangle|hexagon|plank, layout: grid|brick|third|herringbone, tile: [w, h],
#        colours: ['#..', ..] (1..4), grout?: {width, colour}}} -> {item: 'user:<slug>', material: {..}}
#     library.edit {item, material? | device? | hardware? | light? | size? ...} -> {item, ..}. Ranges: roughness and
#     metalness 0..1, transparency 0..0.95, size 0.01..100, tile 0.01..10, grout width 0..0.05.
#     Repeat: grid [n*w, n*h] for n colours; brick [n*w, 2*h].
#     Painting with a library material stores its spec (and image) in the drawing: arch.inspect {materials: true} ->
#     materials [{id, name, class, colour, texture, size, roughness, metalness, transparency, pattern}]. The drawing
#     then needs no catalog. GLB: baseColorFactor alpha = 1 - transparency (alphaMode BLEND when > 0), metallicFactor,
#     roughnessFactor; an untextured material's base colour is its colour.
#  4. outlet {kind: duplex|gfci|240v|data|phone|coax|hdmi|usb|combo, style?: toggle|decorator, gangs?: 1..4,
#        ports?: [data|phone|coax|hdmi|usb] (combo only, 1..6), wall, offset, side, ...}; switch {.., style?, gangs?};
#     electrical.edit takes style, gangs, ports. arch.inspect electrical rows gain style, gangs, ports, plate [w, h]
#     (w = 0.07 + 0.046 * (gangs - 1), h = 0.115), symbol (a code, one per kind). Layers: outlets E-POWR, switches
#     E-LITE, data/phone/coax/hdmi/usb/combo E-COMM. Surface key electrical/el<n> paints the plate.
#     schedule {kind: 'electrical'}: numbers E01.., columns number, count, kind, style, gangs, ports, height, level
#     (default number, count, kind, style, gangs, height). schedule {kind: 'fixture'}: numbers F01.., columns number,
#     count, kind, width, depth, height, level. Door schedules gain the column 'hardware'.
#  5. door {.., hardware?: null | '<hardware item id>' | {handle: knob|lever|handleset|none, function:
#        passage|privacy|entry|dummy, deadbolt?, hinges?: 2..5 (3), finish?: satin-nickel|chrome|brass|bronze|black}};
#     opening.edit {id, hardware}. Hinged doors only. No hardware unless asked. arch.inspect openings rows gain
#     hardware: null | {handle, function, deadbolt, hinges, finish, handleAt [x,y,z], deadboltAt | null, hingesAt}:
#     points inside the built parts (build3d probe there answers part 'hardware'). Handle 0.914 above the door's
#     bottom, 0.06 from the latch edge; deadbolt at 1.067. Items hardware:door-{passage,privacy,entry}-{knob,lever},
#     hardware:door-entry-handleset; library.place of one over a door -> {swapped: {opening, part: 'hardware'}}.
#     Cabinet hardware items (kind hardware, Cabinet parts, folders Pulls, Knobs, Hinges, Latches): hardware:pull-bar-96,
#     -128, -160, hardware:pull-cup, hardware:knob-round, -square, -t, hardware:hinge-concealed, -butt,
#     hardware:latch-magnetic, -roller. cabinet / cabinet.edit {pull?, hinge?, latch?, hardwareFinish?}; rows gain hinge,
#     latch, hardwareFinish, hinges, latches (2 hinges and 1 latch per door leaf, 3 hinges above 1.0 m; one mesh each,
#     parts 'hinge' and 'latch').
#  6. Light settings travel with the item: built-in lightfixture:* records carry 'light'; a user copy keeps it and
#     library.edit {light} changes it; placing the copy makes a fixture with those settings. A symbol whose record
#     has 'light' emits where it stands (arch.inspect furnishings rows 'light': {kind, lumens, kelvin, at [x,y,z]});
#     its own mesh does not shadow it. A symbol without 'light' emits nothing, as before.
#  7. fixture kinds gain utility-sink, laundry-sink, faucet-bath, faucet-kitchen, faucet-bar, shower-valve, tub-filler,
#     water-heater, water-heater-tankless, furnace, air-handler, heat-pump, water-softener, sump-pump,
#     electrical-panel. arch.inspect fixtures rows gain symbol (WH, TWH, F, AH, HP, WS, SP, EP for the mechanical
#     ones). Mechanical kinds are on M-EQPM, the panel on E-POWR-PANL. Library items fixture:<kind>, the mechanical
#     ones in the folder Mechanical.
#  8. library.local {path, licence, category?, folder?, symbolType?, placement?, dedupe?, noRedistribution?}: any of the
#     eight stock categories; each call adds a catalog. dedupe keeps one of byte-identical files (the rest skipped with
#     a reason saying 'duplicate'). library.install reads a package whose catalog.json has top-level name, version,
#     source and licence defaults; the reply gains licences {licence: n}. library {} gains catalogs [{name, items,
#     licences}].
#  9. Device items device:<kind>; library.place of one within 0.3 m of a wall face places it there.
import os, struct, zlib, shutil, subprocess, sys, tempfile, glob
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-14', 'p14lib.inc')).read())

INSPECT30 = cmd('arch.inspect', {'walls': True, 'levels': True, 'rooms': True, 'openings': True, 'cabinets': True, 'fixtures': True,
                                 'furnishings': True, 'surfaces': True, 'electrical': True, 'lights': True, 'materials': True})
SAMPLE_DIR = os.path.join(ROOT, 'assets', 'library', 'sample')
LOW = ('data', 'phone', 'coax', 'hdmi', 'usb')
MECH = {'water-heater': ([0.56, 0.56, 1.50], 0.0, 'WH'), 'water-heater-tankless': ([0.36, 0.23, 0.70], 1.20, 'TWH'),
        'furnace': ([0.45, 0.72, 1.20], 0.0, 'F'), 'air-handler': ([0.55, 0.55, 1.30], 0.0, 'AH'),
        'heat-pump': ([0.90, 0.90, 0.90], 0.0, 'HP'), 'water-softener': ([0.35, 0.50, 1.10], 0.0, 'WS'),
        'sump-pump': ([0.45, 0.45, 0.15], 0.0, 'SP'), 'electrical-panel': ([0.37, 0.10, 0.76], 1.10, 'EP')}
PLUMB = ('utility-sink', 'laundry-sink', 'faucet-bath', 'faucet-kitchen', 'faucet-bar', 'shower-valve', 'tub-filler')


def fresh_user_dir():
    d = tempfile.mkdtemp(prefix='cc-lib30-')
    os.environ['CADCRAFT_LIBRARY_USER_DIR'] = d
    return d


def go(cmds, what, file=None, save=None):
    rc, rr, so, se = run(cmds, file=file, save=save, expect_ok=False)
    bad = errors(se)
    if rc != 0 or bad:
        fail(what + ': ' + (' | '.join(bad) or se[-600:]))
    return rr


def refused(setup, bad, what):
    rc, rr, so, se = run(setup + [bad], expect_ok=False)
    if not was_refused(rc, se):
        fail(what + ' must be refused: ' + bad)
    return se


def lib_items(rows, nth=-1):
    return {i.get('id'): i for i in lib_reply(rows, nth)['items'] if isinstance(i, dict)}


def records(rows):
    return [r['item'] for r in rows if isinstance(r, dict) and isinstance(r.get('item'), dict)]


def made(rows):
    return [r['item'] for r in rows if isinstance(r, dict) and isinstance(r.get('item'), str) and r['item'].startswith('user:') and 'png' not in r]


def rows_of(insp, key):
    return {o.get('id'): o for o in objects_named(insp, key, key)}


def disc_iou(img):
    w, h, nch, rows = img
    if nch < 4:
        fail('an icon must have an alpha channel')
    inter = union = 0
    cx, cy, r2 = (w - 1) / 2.0, (h - 1) / 2.0, (0.45 * w) ** 2
    for y in range(h):
        row = rows[y]
        for x in range(w):
            a = row[x * nch + 3] > 127
            d = (x - cx) ** 2 + (y - cy) ** 2 <= r2
            inter += 1 if (a and d) else 0
            union += 1 if (a or d) else 0
    return inter / float(union or 1)


def opaque_colours(img):
    w, h, nch, rows = img
    out = set()
    n = 0
    for y in range(h):
        row = rows[y]
        for x in range(w):
            if row[x * nch + 3] > 127:
                n += 1
                out.add(bytes(row[x * nch:x * nch + 3]))
    return n, len(out)


def write_png(path, w, h, px):
    raw = b''.join(bytes([0]) + bytes(c for x in range(w) for c in px(x, y)) for y in range(h))
    def chunk(t, d):
        return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
    open(path, 'wb').write(bytes([137, 80, 78, 71, 13, 10, 26, 10]) + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0))
                           + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b''))


def srgb_lin(v):
    c = v / 255.0
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def hexrgb(s):
    return [int(s[i:i + 2], 16) for i in (1, 3, 5)]


def pbr(j, node):
    mat, prim = material_of_node(j, node)
    return mat, mat.get('pbrMetallicRoughness', {}), prim


def image_fractions(j, binc, tmp, tests):
    """For each GLB image, the fraction of its pixels passing each test in `tests` ({name: fn(r, g, b)})."""
    out = {}
    for k, (name, data) in enumerate(sorted(glb_images(j, binc).items())):
        p = os.path.join(tmp, 'img%d.png' % k)
        open(p, 'wb').write(data)
        w, h, nch, rows = png(p)
        cnt = {t: 0 for t in tests}
        for y in range(h):
            row = rows[y]
            for x in range(w):
                r, g, b = row[x * nch], row[x * nch + 1], row[x * nch + 2]
                for t, fn in tests.items():
                    if fn(r, g, b):
                        cnt[t] += 1
        out[name] = {t: cnt[t] / float(w * h) for t in tests}
    return out
