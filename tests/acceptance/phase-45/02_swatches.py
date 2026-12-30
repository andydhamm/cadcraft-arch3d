#!/usr/bin/env python3
# A2: material swatches on a sheet, from what a room really shows. A room with an oak floor, painted walls and a tiled
# backsplash gives three swatches and the ceiling's, each once, with the names of the materials. The floor painted with
# something else, its swatch follows. In the PNG of the sheet the middle of each swatch has the average color of the material
# (within 6 of 255 in each channel; a flat color within 2) and not the paper's. A flat color goes by its #rrggbb, a tint makes
# a swatch of its own, and a material whose picture is missing has a colored one. In a DXF for other programs a swatch is a
# solid of that color, and our own file opens with the pictures.
# A stub fails: a list of the drawing's materials whether shown or not, a swatch for each surface, one fixed color, a table
# whose pictures are only in the window.
# needs: a2-swatches
import base64, os, struct, zlib
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p45lib.inc')).read())
TMP = tempfile.TemporaryDirectory()

# The oak: a picture of ours, stripes of two browns, so that the average is known: (150, 100, 50).
A, B = (170, 120, 60), (130, 80, 40)
png_rows = b''.join(b'\0' + b''.join(bytes(A if (x // 4) % 2 else B) for x in range(32)) for _ in range(32))


def chunk(kind, body):
    return struct.pack('>I', len(body)) + kind + body + struct.pack('>I', zlib.crc32(kind + body))


OAK = os.path.join(TMP.name, 'oak.png')
with open(OAK, 'wb') as f:
    f.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', 32, 32, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(png_rows)) + chunk(b'IEND', b''))
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP.name, 'library')

ROOMS = [
    cmd('wall', {"points": [[0, 0], [4, 0], [4, 3], [0, 3]], "closed": True, "thickness": 0.2, "exterior": True, "height": 2.7}),
    cmd('wall', {"points": [[4, 0], [8, 0], [8, 3], [4, 3]], "thickness": 0.2, "exterior": True, "height": 2.7}),
    cmd('roomdetect', {}),
    cmd('material.new', {"name": "Oak boards", "class": "wood", "texture": OAK, "size": [0.4, 0.4]}),
    cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 2.0, "width": 1.0}),
    cmd('backsplash', {"counter": "cb0", "material": "finish:tile"}),
]
setup = st_ok(ROOMS + [cmd('arch.inspect', {"rooms": True})], "the two rooms")
oak = next(r['item'] for r in setup if isinstance(r, dict) and 'item' in r)
rooms = objects_named(setup[-1], 'rooms', 'rooms')
kitchen = next(r['id'] for r in rooms if min(p[0] for p in r['polygon']) < 1)
other = next(r['id'] for r in rooms if r['id'] != kitchen)
PAINT = [
    cmd('paint.material', {"material": oak, "target": f"room/{kitchen}/floor", "scope": "component"}),
    cmd('paint.material', {"material": "#3060a0", "target": "wall/w0/left", "scope": "room"}),
]
LIST = cmd('schedule', {"kind": "material", "room": kitchen, "columns": ["swatch", "name", "where"], "at": [0, -4]})
LOOK = cmd('arch.inspect', {"schedules": True})
HOUSE = ROOMS + PAINT


def table(rr):
    return [(r['cells'][1], r['cells'][2]) for r in objects_named(rr[-1], 'schedules', 'schedules')[0]['rows']]


# 1. What the room shows, once each, by name; nothing of the room next door.
got = table(st_ok(HOUSE + [LIST, LOOK], "the list of the room"))
want = [('Oak boards', 'floor'), ('#3060a0', 'walls'), ('plaster', 'ceiling'), ('tile', 'backsplash')]
if got != want:
    fail(f"the room shows {want}: {got}")
house = [n for n, _ in table(st_ok(HOUSE + [cmd('schedule', {"kind": "material", "columns": ["swatch", "name", "where"]}), LOOK], "the list of the house"))]
if len(house) != len(set(house)) or not set(n for n, _ in want) < set(house):
    fail(f"the house shows each of its materials once: {house}")
print("ok: a swatch for each material the room shows, once, with its name")

# 2. Another floor, another swatch; a tint is a material of its own; undo.
steps = [cmd('paint.material', {"material": "finish:carpet", "target": f"room/{kitchen}/floor", "scope": "component"}), LOOK]
if table(st_ok(HOUSE + [LIST] + steps, "another floor"))[0] != ('carpet', 'floor'):
    fail("the swatch of the floor does not follow its new material")
if table(st_ok(HOUSE + [LIST] + steps + ['undo', LOOK], "undone")) != want:
    fail("undo does not bring the old swatch back")
print("ok: the swatch follows the paint, undo too")


# 3. On a sheet, as a picture: the middle of each swatch against the paper.
SHEET = cmd('sheet', {"name": "M1", "paper": "ISO A3", "views": [{"view": "sc0", "scale": 20}]})
PREVIEW = cmd('preview', {"layout": "M1", "width": 2400})


def swatches(setup, what, **more):
    """The mean color of the middle of each swatch on the sheet, by the row's name."""
    path = os.path.join(TMP.name, 'again.dxf' if more else 'sheet.dxf')
    rr = st_ok(setup + [LOOK, cmd('arch.inspect', {"sheets": True}), PREVIEW], what, save=path, **more)
    sheet = objects_named(rr[-2], 'sheets', 'sheets')[0]
    view, paper = sheet['views'][0], sheet['paperSize']
    png = os.path.join(TMP.name, "sheet.png")
    open(png, 'wb').write(base64.b64decode(rr[-1]['data']))
    w, h, px = st_png(png)
    record = next(c for k, c in st_entities(st_dxf(path)) if k == 'ACAD_TABLE')
    heights, widths = [[float(x) for c, x in record if c == code] for code in (141, 142)]
    k = 1000 / 20
    left, top = view['at'][0] - sum(widths) * k / 2, view['at'][1] + sum(heights) * k / 2  # the table in the middle of its view
    out, y = {}, sum(heights[:2])
    names = [r['cells'][1] for r in objects_named(rr[-3], 'schedules', 'schedules')[0]['rows']]
    for name, height in zip(names, heights[2:]):
        cx = (left + widths[0] / 2 * k) / paper[0] * w
        cy = (paper[1] - (top - (y + height / 2) * k)) / paper[1] * h
        half = int(height * 0.25 * k / paper[0] * w)
        if half < 8:
            fail(f"the swatch is only {half} pixels wide: check the scale")
        cells = [px(int(cx) + i, int(cy) + j) for i in range(-half, half) for j in range(-half, half)]
        out[name] = tuple(sum(c[i] for c in cells) / len(cells) for i in range(3))
        y += height
    return out, path


def near_color(got, want, tolerance, what):
    if any(abs(a - b) > tolerance for a, b in zip(got, want)):
        fail(f"{what}: the swatch is {tuple(round(v) for v in got)}, the material {want}")


seen, saved = swatches(HOUSE + [LIST, SHEET], "the sheet")
near_color(seen['Oak boards'], (150, 100, 50), 6, "oak boards")
near_color(seen['#3060a0'], (0x30, 0x60, 0xa0), 2, "the paint")
if min(seen['tile']) > 250 or min(seen['plaster']) > 253:
    fail(f"a swatch is the color of the paper: {seen}")
print("ok: on the sheet each swatch has its material's color")

# 4. Opened again: the pictures are there; another program finds a solid of the average color in the table's block.
again, _ = swatches([], "the sheet, opened again", file=saved)
for name, color in seen.items():
    near_color(again[name], tuple(round(v) for v in color), 2, f"{name}, opened again")
solids = [int(x) for k, codes in st_entities(st_dxf(saved)) if k == 'SOLID' for c, x in codes if c == 420]
if 0x3060A0 not in solids or not any(abs((s >> 16) - 150) <= 3 and abs((s >> 8 & 255) - 100) <= 3 and abs((s & 255) - 50) <= 3 for s in solids):
    fail(f"the file has a solid of each color for other programs: {[hex(s) for s in solids]}")
print("ok: the swatches are there after saving and opening, and other programs get their colors")

# 5. A material whose picture is lost, and refusals.
st_refused(HOUSE, cmd('schedule', {"kind": "material", "room": "r99"}), "a room that does not exist", say=['r99'])
st_refused(HOUSE, cmd('schedule', {"kind": "door", "room": kitchen}), "a room for a door schedule", say=['materials'])
st_refused([cmd('wall', {"points": [[0, 0], [4, 0]], "exterior": False})], cmd('schedule', {"kind": "material"}), "a drawing that shows no material", say=['no material'])
for bad in (7, "", [], {"a": 1}, True):
    st_refused(HOUSE, cmd('schedule', {"kind": "material", "room": bad}), f"room {bad!r}")
st_refused(HOUSE + [LIST], cmd('schedule.edit', {"id": "sc0", "room": "nowhere"}), "another room that does not exist", say=['nowhere'])
gone = st_ok(HOUSE + [LIST, cmd('room.delete', {"id": kitchen}), LOOK, 'undo', LOOK], "the room deleted")
if table(gone[:-2]) or table(gone) != want:
    fail(f"with its room the list is empty, and undo fills it: {table(gone[:-2])}, {table(gone)}")
print("PASS")
