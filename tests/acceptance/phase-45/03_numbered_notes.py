#!/usr/bin/env python3
# A3: numbered notes on a camera picture on a sheet, with their list. Three notes give the numbers 1, 2, 3 and a list of three
# lines; without the second the others are 1 and 2 in the same order. Made again in another size, each number is on the same
# place of the subject, to 1 % of the width; made again with the camera somewhere else, too. A note on an object goes with it
# when the picture is made again, and is marked, not lost, when the object is deleted. Moving a number by hand moves its note,
# deleting it deletes the note. Undo, redo, saving and a copy of the sheet keep all of it.
# Where the numbers and the list are is read from the saved DXF, not from what the program says; where they belong is worked
# out here from the camera.
# A stub fails: numbers typed once, notes at the same part of a wider picture, a list of its own order, notes on an object that
# stay where they were.
# needs: a3-notes
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p45lib.inc')).read())
TMP = tempfile.TemporaryDirectory()
EYE, TARGET, FOV = (3.0, 0.6, 1.5), (3.2, 4.0, 1.1), 50.0
CAMERA = {"name": "Kitchen", "kind": "full", "eye": list(EYE[:2]), "eyeHeight": EYE[2], "target": list(TARGET), "fov": FOV}
ROOM = [
    cmd('wall', {"points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": True, "thickness": 0.2, "exterior": True, "height": 2.7}),
    cmd('roomdetect', {}),
    cmd('cabinet', {"kind": "base", "at": [2.0, 3.0], "rotation": 0, "width": 0.6}),
    cmd('cabinet', {"kind": "base", "at": [4.2, 3.0], "rotation": 0, "width": 0.6}),
    cmd('camera', CAMERA),
    cmd('sheet', {"name": "P1", "paper": "ISO A3", "views": [{"camera": "Kitchen", "width": 150, "pixels": [600, 400], "at": [110, 200]}]}),
]
A, B, C = [cmd('view.note', {"sheet": "P1", "text": t, "at": at}) for t, at in
           (("Oak {solid} \\ oiled", [0.2, 0.3]), ("Tiles", [0.5, 0.8]), ("Steel", [0.9, 0.55]))]
LOOK = cmd('arch.inspect', {"sheets": True})


def layout(path):
    """The pictures of the file with their numbers {number: [u, v]} and lists. A number belongs to the picture it is on."""
    es = st_entities(st_dxf(path))
    images, lists, numbers, last = [], [], [], None
    for kind, codes in es:
        one = {}
        for c, x in codes:
            one.setdefault(c, x)
        if kind == 'IMAGE':
            f = {c: float(one[c]) for c in (10, 20, 11, 21, 12, 22, 13, 23)}
            images.append((f[10], f[20], f[11] * f[13], f[22] * f[23], one.get(330)))
        elif kind == 'INSERT' and one.get(2) == 'CADCRAFT_PICTURE_NOTE':
            last = (float(one[10]), float(one[20]), one.get(330), one.get(62))
        elif kind == 'ATTRIB' and last and one.get(2) == 'NUMBER':
            numbers.append((int(one[1]),) + last)
            last = None
        elif kind == 'MTEXT':
            text = ''.join(x for c, x in codes if c == 3) + ''.join(x for c, x in codes if c == 1)
            if text.startswith('1  '):
                lists.append((text.split('\\P'), one.get(330)))
    out = []
    for x, y, w, h, owner in images:
        mine = {n: [(a - x) / w, (b - y) / h] for n, a, b, o, _ in numbers if o == owner}
        marked = sorted(n for n, a, b, o, color in numbers if o == owner and color == '1')
        out.append({"numbers": mine, "marked": marked, "aspect": w / h, "width": w, "list": [l for l, o in lists if o == owner]})
    return out


def made(steps, what, file=None):
    path = os.path.join(TMP.name, 'out.dxf')
    rr = st_ok((ROOM if file is None else []) + steps + [LOOK], what, save=path, **({"file": file} if file else {}))
    views = objects_named(rr[-1], 'sheets', 'sheets')[0]['views']
    return layout(path), views[0].get('notes', []), rr


def place(p, aspect, eye=EYE, target=TARGET):
    """Where a point is in a picture of these proportions."""
    f = [b - a for a, b in zip(eye, target)]
    n = math.sqrt(sum(x * x for x in f))
    f = [x / n for x in f]
    n = math.hypot(f[0], f[1])
    r = [f[1] / n, -f[0] / n, 0.0]
    u = [r[1] * f[2], -r[0] * f[2], r[0] * f[1] - r[1] * f[0]]
    q = [b - a for a, b in zip(eye, p)]
    x, y, z = [sum(a * b for a, b in zip(axis, q)) for axis in (r, u, f)]
    t = math.tan(math.radians(FOV) / 2)
    return [0.5 + x / z / t / aspect / 2, 0.5 + y / z / t / 2]


def ray(at, aspect, eye=EYE, target=TARGET, far=3.0):
    """A point on the ray through a place."""
    f = [b - a for a, b in zip(eye, target)]
    n = math.sqrt(sum(x * x for x in f))
    f = [x / n for x in f]
    n = math.hypot(f[0], f[1])
    r = [f[1] / n, -f[0] / n, 0.0]
    u = [r[1] * f[2], -r[0] * f[2], r[0] * f[1] - r[1] * f[0]]
    t = math.tan(math.radians(FOV) / 2)
    a, b = (at[0] - 0.5) * 2 * t * aspect, (at[1] - 0.5) * 2 * t
    return [e + far * (z + a * x + b * y) for e, x, y, z in zip(eye, r, u, f)]


def same(got, want, tolerance, what):
    if set(got) != set(want) or any(abs(a - b) > tolerance for n in want for a, b in zip(got[n], want[n])):
        fail(f"{what}: {want} expected, got {got}")


# 1. Three notes: numbers and list.
[one], notes, _ = made([A, B, C], "three notes")
same(one['numbers'], {1: [0.2, 0.3], 2: [0.5, 0.8], 3: [0.9, 0.55]}, 1e-6, "three notes")
if one['list'] != [['1  Oak \\{solid\\} \\\\ oiled', '2  Tiles', '3  Steel']]:
    fail(f"the list has a line for each note: {one['list']}")
print("ok: three notes, three numbers and a list of three lines")

# 2. The second goes: 1 and 2, in the same order. Undo and redo.
DEL = cmd('view.note.delete', {"sheet": "P1", "picture": 1, "id": "n1"})
two = {1: [0.2, 0.3], 2: [0.9, 0.55]}
[p], notes, _ = made([A, B, C, DEL], "the second deleted")
same(p['numbers'], two, 1e-6, "the second deleted")
if p['list'] != [['1  Oak \\{solid\\} \\\\ oiled', '2  Steel']] or [(n['number'], n['text']) for n in notes] != [(1, 'Oak {solid} \\ oiled'), (2, 'Steel')]:
    fail(f"numbers without a gap, in the same order: {p['list']}, {notes}")
[p], notes, _ = made([A, B, C, DEL, 'undo'], "undone")
if p != one:
    fail(f"undo brings the second note back: {p} {one}")
[p], notes, _ = made([A, B, C, DEL, 'undo', 'redo'], "redone")
same(p['numbers'], two, 1e-6, "redone")
[p], notes, _ = made([A, 'undo'], "the only note undone")
if p['numbers'] or p['list'] or notes:
    fail(f"undo of the only note takes the list along: {p}")
print("ok: numbers without a gap after a deletion, undo and redo")

# 3. Made again, wider: the same subject.
WIDE = cmd('sheet.picture', {"sheet": "P1", "width": 180, "pixels": [900, 400]})
places = {1: [0.2, 0.3], 2: [0.5, 0.8], 3: [0.9, 0.55]}
wide = {n: place(ray(at, 1.5), 2.25) for n, at in places.items()}
if abs(wide[1][0] - 0.2) < 0.05:
    fail("the check needs a picture in which places move")
[p], notes, _ = made([A, B, C, WIDE], "a wider picture")
if abs(p['aspect'] - 2.25) > 0.01:
    fail(f"the picture has its new proportions: {p['aspect']}")
same(p['numbers'], wide, 0.01, "a wider picture")
# Made again from another place: the notes stay on what they were about. The back wall's face is at y = 3.9.
other = dict(CAMERA, eye=[3.6, 0.9], target=[3.2, 4.0, 1.2])
hits = {}
for n, at in {1: [0.3, 0.8], 2: [0.5, 0.85]}.items():
    q = ray(at, 1.5)
    k = (3.9 - EYE[1]) / (q[1] - EYE[1])
    hits[n] = [e + k * (b - e) for e, b in zip(EYE, q)]
    if not (0.2 < hits[n][0] < 5.8 and 1.2 < hits[n][2] < 2.6):
        fail(f"the check needs a place on the back wall: {hits[n]}")
want = {n: place(h, 1.5, (3.6, 0.9, 1.5), (3.2, 4.0, 1.2)) for n, h in hits.items()}
steps = [cmd('view.note', {"sheet": "P1", "text": "wall", "at": at}) for at in ([0.3, 0.8], [0.5, 0.85])]
[p], notes, _ = made(steps + [cmd('camera.edit', {k: v for k, v in other.items() if k != 'kind'}), cmd('sheet.picture', {"sheet": "P1"})], "from another place")
same(p['numbers'], want, 0.01, "from another place")
print("ok: made again, wider or from another place, each number is on the same subject")

# 4. On an object: the note goes with it, and is marked when it is gone.
ON = cmd('view.note', {"sheet": "P1", "text": "drawers", "attach": {"object": "cb0", "corner": "center"}})
moved = cmd('cabinet.edit', {"id": "cb0", "at": [2.8, 3.0]})
AGAIN = cmd('sheet.picture', {"sheet": "P1"})
[p0], n0, _ = made([ON], "a note on a cabinet")
[p1], n1, _ = made([ON, moved], "the cabinet moved, the picture not made again")
[p2], n2, _ = made([ON, moved, AGAIN], "the picture made again")
same(p1['numbers'], p0['numbers'], 1e-6, "the old picture still shows the cabinet where it was")
step = place([2.8, 3.0, 0.45], 1.5)[0] - place([2.0, 3.0, 0.45], 1.5)[0]
if not 0.6 * step < p2['numbers'][1][0] - p0['numbers'][1][0] < 1.4 * step:
    fail(f"the note goes along with the cabinet by about {step:.3f}: {p0['numbers']} {p2['numbers']}")
corners = {}
for corner in ('topLeft', 'topRight', 'bottomLeft', 'bottomRight'):
    [q], _, _ = made([cmd('view.note', {"sheet": "P1", "text": "c", "attach": {"object": "cb0", "corner": corner}})], corner)
    corners[corner] = q['numbers'][1]
if not (corners['topLeft'][0] < p0['numbers'][1][0] < corners['topRight'][0] and corners['bottomLeft'][1] < p0['numbers'][1][1] < corners['topLeft'][1]):
    fail(f"the corners are around the middle: {corners} {p0['numbers']}")
gone = cmd('cabinet.delete', {"id": "cb0"})
for steps in ([ON, gone], [ON, gone, AGAIN]):
    [p], notes, _ = made(steps, "the cabinet deleted")
    if p['marked'] != [1] or len(notes) != 1 or not notes[0]['lost'] or 'no longer' not in p['list'][0][0]:
        fail(f"the note is marked, not lost: {p}, {notes}")
    same(p['numbers'], p0['numbers'], 1e-6, "a marked note keeps its place")
[p], notes, _ = made([ON, gone, 'undo'], "the cabinet is back")
if p['marked'] or notes[0]['lost']:
    fail(f"with the cabinet back the note isn't marked: {p}")
print("ok: a note on an object goes with it, and is marked when the object is gone")

# 5. By hand: a number moved, a number deleted; saved, opened and changed again.
path = os.path.join(TMP.name, 'saved.dxf')
rr = st_ok(ROOM + [A, B, C, LOOK], "saved", save=path)
[p] = layout(path)
if p != one:
    fail(f"the saved sheet is as before: {p}")
[p], notes, _ = made([cmd('view.note', {"sheet": "P1", "text": "Fourth", "at": [0.1, 0.1]}), cmd('view.note.delete', {"sheet": "P1", "id": "n0"})],
                     "opened and changed", file=path)
same(p['numbers'], {1: [0.5, 0.8], 2: [0.9, 0.55], 3: [0.1, 0.1]}, 1e-6, "opened and changed")
if p['list'] != [['1  Tiles', '2  Steel', '3  Fourth']] or [n['id'] for n in notes] != ['n1', 'n2', 'n3']:
    fail(f"opened again the notes go on: {p['list']} {notes}")
handles = [dict(reversed(c))[5] for k, c in st_entities(st_dxf(path)) if k == 'INSERT' and (2, 'CADCRAFT_PICTURE_NOTE') in c]
[p], notes, _ = made([cmd('move', {"handles": [handles[0]], "delta": [15, 0]}), cmd('erase', {"handles": [handles[1]]})], "by hand", file=path)
same(p['numbers'], {1: [0.3, 0.3], 2: [0.9, 0.55]}, 1e-6, "a number moved by 15 mm and one deleted")
if abs(notes[0]['at'][0] - 0.3) > 1e-6 or p['list'][0][1] != '2  Steel':
    fail(f"what is done to a number is done to its note: {notes} {p['list']}")
print("ok: numbers moved and deleted by hand take their notes along, in a file opened again too")

# 6. A copy of the sheet has notes of its own.
COPY = cmd('layout.copy', {"from": "P1", "to": "P2"})
steps = [A, B, C, COPY, cmd('view.note.delete', {"sheet": "P2", "id": "n0"}), cmd('sheet.picture', {"sheet": "P2", "width": 100})]
pages, _, rr = made(steps, "a copy")
if sorted(len(q['numbers']) for q in pages) != [2, 3] or [len(q['list'][0]) for q in sorted(pages, key=lambda q: len(q['numbers']))] != [2, 3]:
    fail(f"the copy has notes of its own: {pages}")
names = [s['name'] for s in objects_named(rr[-1], 'sheets', 'sheets')]
if names != ['P1', 'P2']:
    fail(f"the copy is a sheet: {names}")
print("ok: a copy of the sheet carries the notes and goes its own way")

# 7. Refusals.
st_refused(ROOM, cmd('view.note', {"sheet": "P1", "text": "x", "at": [1.2, 0.5]}), "a place outside", say=['outside'])
st_refused(ROOM, cmd('view.note', {"sheet": "P1", "text": "", "at": [0.2, 0.5]}), "no text", say=['text'])
st_refused(ROOM, cmd('view.note', {"sheet": "P1", "text": "x" * 257, "at": [0.2, 0.5]}), "a text too long", say=['256'])
PLAN = ROOM + [cmd('sheet', {"name": "P9", "paper": "ISO A3", "views": [{"view": "Floor Plan", "scale": 100}]})]
st_refused(PLAN, cmd('view.note', {"sheet": "P9", "text": "x", "at": [0.2, 0.5]}), "a sheet without a picture", say=['P9', 'no picture'])
st_refused(ROOM, cmd('view.note', {"sheet": "nope", "text": "x", "at": [0.2, 0.5]}), "no such sheet", say=['nope'])
st_refused(ROOM, cmd('view.note', {"sheet": "P1", "picture": 7, "text": "x", "at": [0.2, 0.5]}), "no such picture", say=['7'])
st_refused(ROOM, cmd('view.note', {"sheet": "P1", "text": "x", "attach": {"object": "w0", "corner": "center"}}), "a wall behind the camera", say=['w0'])
st_refused(ROOM, cmd('view.note', {"sheet": "P1", "view": "v0", "text": "x", "at": [0.2, 0.5]}), "both a view and a sheet", say=['not both'])
st_refused(ROOM + [A], cmd('view.note.delete', {"sheet": "P1", "id": "n5"}), "no such note", say=['n5'])
st_refused(ROOM + [A], cmd('sheet.picture', {"sheet": "P1", "width": 900}), "a picture larger than the paper", say=['fit'])
for bad in ("x", [1], [0.5, None], {"a": 1}, [0.1, 0.2, 0.3]):
    st_refused(ROOM, cmd('view.note', {"sheet": "P1", "text": "x", "at": bad}), f"at {bad!r}")
for bad in ([10, 10], [600], "big", [600.5, 400], [100000, 400]):
    st_refused(ROOM, cmd('sheet.picture', {"sheet": "P1", "pixels": bad}), f"pixels {bad!r}")
print("PASS")
