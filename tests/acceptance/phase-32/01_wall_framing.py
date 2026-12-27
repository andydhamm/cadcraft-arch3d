#!/usr/bin/env python3
# The studs of the walls. A house with an outside wall round it, an inside wall that ends on it, a garage door, a door
# inside and a window near a corner: `framing {"enabled": true}` gives real sizes (2x6 outside, 2x4 inside, 16 in
# apart), headers by the width of the opening, trimmers and studs of full height beside it, three studs in a corner;
# `wall.framing` and `opening.framing` change one wall or one opening and read back what they were given; a cast
# wall has none and says why; what does not fit gives way with a note; the pieces reach glTF and IFC; a gable has studs
# of many lengths; the walls of two storeys keep their frames where the lower ones are drawn too high; a drawing without
# framing stays without. A stub fails: studs as deep as the wall, one solid header,
# settings that are stored but change no piece, a wall left out without a word.
# needs: framing-walls
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')).read())

HOUSE = [
    cmd('wall', {"points": [[0, 0], [11, 0], [11, 8], [0, 8]], "closed": True, "thickness": 0.2, "exterior": True, "height": 2.7}),
    cmd('wall', {"points": [[0, 5], [11, 5]], "thickness": 0.1, "exterior": False, "height": 2.7}),     # w4 ends on w3 and w1
    cmd('garagedoor', {"wall": "w0", "offset": 3.2, "width": 4.9, "height": 2.13}),                     # o0
    cmd('window', {"wall": "w0", "offset": 9.8, "width": 1.8, "height": 1.2, "sill": 0.9}),             # o1, near the corner
    cmd('door', {"wall": "w4", "offset": 2.0, "width": 0.9, "height": 2.05}),                           # o2
]
ON = cmd('framing', {"enabled": True})
LIST = cmd('arch.inspect', {"framing": True, "members": True})
MM = 0.0015


def framing_of(cmds, what):
    rc, rr, so, se = run(cmds, expect_ok=False)
    if rc != 0 or errors(se):
        fail(f"{what}: refused: {' | '.join(errors(se)[:3]) or se[-400:]}")
    f = reply_with(rr, 'framing', what=what)['framing']
    if f.get('truncated'):
        fail(f"{what}: a small house's list of pieces is whole")
    return f, rr


def pieces(f, start, role=None):
    return [m for m in f['memberList'] if m['id'].startswith(start) and (role is None or m['role'] == role)]


# 1. Sizes, distances, headers.
f, rr = framing_of(HOUSE + [ON, LIST], "a framed house")
if (f['exteriorStudSize'], f['interiorStudSize'], f['standard']) != ('2x6', '2x4', 'northAmerican') or abs(f['studSpacing'] - 0.4064) > 1e-6:
    fail(f"a new drawing starts with 2x6 outside, 2x4 inside, 16 in apart: {f['exteriorStudSize']} {f['interiorStudSize']} {f['studSpacing']}")
for start, size in (('w0/', '2x6'), ('w4/', '2x4')):
    odd = [m for m in pieces(f, start) if m['size'] != size and m['role'] not in ('header', 'filler')]
    if odd or len(pieces(f, start, 'stud')) < 8:
        fail(f"every stud and plate of {start} is a {size}: {odd[:3]}")
places = sorted(float(m['id'].split('@')[1].split('#')[0]) for m in pieces(f, 'w2/', 'stud'))
gaps = [round(b - a, 3) for a, b in zip(places, places[1:])]
if len(places) < 20 or any(g > 0.4064 + 0.05 for g in gaps) or sum(abs(g - 0.4064) < MM for g in gaps) < len(gaps) - 4:
    fail(f"the studs of a plain wall are 0.4064 apart: {gaps}")
big, small, flat = (pieces(f, h) for h in ('w0/header@o0', 'w0/header@o1', 'w4/header@o2'))
if [m['size'] for m in big] != ['LVL 1-3/4x11-7/8'] * 3 or [m['size'] for m in small] != ['2x10'] * 2 or [m['size'] for m in flat] != ['2x4']:
    fail(f"three LVL over the garage door, two 2x10 over the window, one flat 2x4 inside: {big} {small} {flat}")
if not all(4.9 < m['length'] < 5.2 for m in big):
    fail(f"the header is as long as the opening with its trimmers: {big}")
if len(pieces(f, 'w0/trimmer@o0')) != 4 or len(pieces(f, 'w0/trimmer@o1')) != 2 or f['members'].get('king', 0) < 4 or f['members'].get('corner') != 12:
    fail(f"two trimmers a side at the garage door and one at the window, studs of full height, three studs in each of four corners: {f['members']}")
print("ok: real sizes, 16 in apart, headers by the width of the opening, three studs in a corner")

# 2. One wall, one opening; what is set is read back and changes the pieces.
own = {"studSize": "2x8", "studSpacing": 0.6, "topPlates": 1, "cornerLayout": "twoAndClips", "junctionLayout": "ladder", "blocking": True, "bearing": True}
f2, rr = framing_of(HOUSE + [ON, cmd('wall.framing', {"ids": ["w4"], **{k: own[k] for k in ('studSpacing', 'topPlates', 'blocking', 'bearing')}}),
                            cmd('wall.framing', {"ids": ["w3"], "junctionLayout": "ladder", "cornerLayout": "twoAndClips"}),
                            cmd('opening.framing', {"ids": ["o0"], "headerSize": "2x12", "headerPlies": 2, "headerSide": "inside", "trimmers": 2, "kingStuds": 2}),
                            LIST], "one wall and one opening of their own")
w4 = by_id(f2['wallFraming'], 'w4', 'the walls with framing of their own')
if (w4['studSpacing'], w4['topPlates'], w4['blocking'], w4['bearing']) != (0.6, 1, True, True):
    fail(f"w4 reads back what it was given: {w4}")
o0 = by_id(f2['openingFraming'], 'o0', 'the openings with framing of their own')
if (o0['headerSize'], o0['headerPlies'], o0['headerSide'], o0['trimmers'], o0['kingStuds']) != ('2x12', 2, 'inside', 2, 2):
    fail(f"o0 reads back what it was given: {o0}")
if len(pieces(f2, 'w4/', 'stud')) >= len(pieces(f, 'w4/', 'stud')) or not pieces(f2, 'w4/', 'blocking') or pieces(f, 'w4/', 'blocking'):
    fail("studs 0.6 apart are fewer, and blocking is there when asked for only")
if [m['size'] for m in pieces(f2, 'w4/header@o2')] != ['2x8'] * 2:
    fail(f"over a door in a bearing wall the header is two 2x8 on edge: {pieces(f2, 'w4/header@o2')}")
if len(pieces(f2, 'w0/trimmer@o0')) != 4 or [m['size'] for m in pieces(f2, 'w0/header@o0')] != ['2x12'] * 2:
    fail(f"two trimmers a side and two 2x12 over the garage door: {pieces(f2, 'w0/trimmer@o0')}")
if len(pieces(f2, 'w3/', 'blocking')) < 3 or f2['members']['corner'] != f['members']['corner'] - 2:
    fail(f"a ladder behind the inside wall, and both its corners with a stud less: {f2['members']}")
# w4 ends on w1: with a single top plate it has none to lap over w1, whose upper one is whole again.
if [m for m in pieces(f2, 'w1/') if m['role'] != 'plate'] != [m for m in pieces(f, 'w1/') if m['role'] != 'plate']:
    fail("a wall that is not named keeps its studs")
if (len(pieces(f, 'w1/', 'plate')), len(pieces(f2, 'w1/', 'plate'))) != (4, 3):
    fail(f"the upper plate of w1 is open where that of w4 laps over it, and only there: {pieces(f, 'w1/', 'plate')} {pieces(f2, 'w1/', 'plate')}")
back, rr = framing_of(HOUSE + [ON, cmd('wall.framing', {"ids": "all", **own, "studSize": None}), cmd('wall.framing', {"ids": "all", **{k: None for k in own}}),
                              LIST], "null takes it back")
if back['memberList'] != f['memberList'] or back['wallFraming']:
    fail("null gives every wall the house's framing again")
print("ok: wall.framing and opening.framing change what they name and read it back; null takes it back")

# 3. What does not fit, what has no studs, what is refused.
tight, rr = framing_of(HOUSE + [cmd("wall.edit", {"id": "w3", "type": "Glass"}), cmd('wall.cast', {"walls": ["w1"], "style": "smooth"}), ON,
                               cmd('opening.framing', {"ids": ["o1"], "headerSize": "38x900"}), LIST], "a house with a glass and a cast wall")
if {(w['id'], w['reason']) for w in tight['notFramed']} != {("w3", "glass"), ('w1', 'cast')} or pieces(tight, 'w3/') or pieces(tight, 'w1/'):
    fail(f"glass and cast walls have no studs and are named: {tight['notFramed']}")
if not any(n['id'] == 'o1' and '38x900 does not fit' in n['note'] for n in tight['notes']):
    fail(f"a header too deep is said: {tight['notes']}")
for bad_cmd, says in ((cmd('wall.framing', {"studSize": "2x6"}), 'ids'), (cmd('wall.framing', {"ids": ["w0"], "studSize": "2x7"}), '2x6'),
                      (cmd('opening.framing', {"ids": ["o9"], "trimmers": 2}), 'o9'), (cmd('framing', dict(stock=0.04)), 'exteriorStudSize')):
    rc, rr, so, se = run(HOUSE + [ON, bad_cmd], expect_ok=False)
    if not was_refused(rc, se) or says not in se:
        fail(f"{bad_cmd} is refused and the message says {says}: {se[-300:]}")
print("ok: walls without studs are named with the reason, a size that does not fit gives way with a note")

# 3b. Two storeys, the lower walls drawn higher than the floor over them: every wall keeps its frame. A stub too low for
# studs is named. In a wall 2.4 high the header over a window stands tight under the plates.
STOREYS = [
    cmd('wall', {"points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": True, "thickness": 0.2, "exterior": True, "height": 3.0}),
    cmd('level', {"above": 0, "name": "Upper"}),
    cmd('wall', {"points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": True, "thickness": 0.2, "exterior": True, "height": 2.7, "level": "Upper"}),
    cmd('wall', {"points": [[2, 2], [4, 2]], "thickness": 0.1, "exterior": False, "height": 0.12, "level": 0}),
]
two, rr = framing_of(STOREYS + [ON, LIST], "two storeys")
bare = [k for k in range(8) if len(pieces(two, f'w{k}/', 'stud')) < 10]
if bare or two['framedWalls'] != 8 or two['notFramed'] != [{"id": "w8", "reason": "low"}]:
    fail(f"eight walls with studs and a low one that is named: {bare} {two['framedWalls']} {two['notFramed']}")
LOW = [cmd('wall', {"points": [[0, 0], [9, 0], [9, 6], [0, 6]], "closed": True, "thickness": 0.2, "exterior": True, "height": 2.4}),
       cmd('window', {"wall": "w0", "offset": 3, "width": 1.5, "height": 1.2, "sill": 0.9})]
f3, rr = framing_of(LOW + [ON, LIST], "a house with walls 2.4 high")
if [m['size'] for m in pieces(f3, 'w0/header@o0')] != ['2x8'] * 2 or [m for m in f3['memberList'] if m['length'] < 0.05]:
    fail(f"two 2x8 over the window and no slivers: {pieces(f3, 'w0/header@o0')}")
print("ok: both storeys keep their walls, a low wall is named, a low house has real headers")

# 4. A gable, and the pieces in glTF and IFC. A finished house has none of them.
GABLE = [cmd('roomdetect', {}), cmd('roofauto', {"style": "gable", "pitchRise": 6, "walls": [{"wall": "w1", "directive": "gable"}, {"wall": "w3", "directive": "gable"}]})]
with tempfile.TemporaryDirectory() as tmp:
    gltf, ifc = os.path.join(tmp, 'frame.glb'), os.path.join(tmp, 'frame.ifc')
    g, rr = framing_of(HOUSE + GABLE + [cmd('framing', {"show": "house"}), LIST, cmd('export', {"path": gltf}), cmd('export', {"path": ifc})], "a gabled house")
    lengths = {round(m['length'], 2) for m in pieces(g, 'w1/') if m['role'] in ('stud', 'king', 'backing')}
    if len(lengths) < 6 or max(lengths) - min(lengths) < 1.0:
        fail(f"the studs of a gable are cut to the slope: {sorted(lengths)}")
    names = node_names(glb(gltf)[0])
    for want in ('wall-w0-frame-stud', 'wall-w0-frame-header', 'wall-w0-frame-king', 'wall-w0-frame-corner', 'wall-w3-frame-backing'):
        if want not in names:
            fail(f"{want} in the glTF: {[n for n in names if 'frame' in n][:20]}")
    if 'IFCMEMBER(' not in open(ifc).read().replace(' ', ''):
        fail("the studs are members in the IFC file")
    plain = os.path.join(tmp, 'plain.glb')
    run(HOUSE + GABLE + [ON, cmd('export', {"path": plain})])
    if any('-frame-' in n and n.startswith('wall-') and 'o' not in n.split('-')[2] for n in node_names(glb(plain)[0])):
        fail("a frame that is on but not shown leaves the finished walls")
print("ok: a gable's studs follow the slope; the pieces are in glTF and IFC, and only when the frame shows")

# 5. It is a drawing aid: no reply says that a size is calculated or safe.
said = json.dumps([f, f2, tight, g, two, f3]).lower()
for word in ('safe', 'strong', 'calculated', 'engineered', 'passes'):
    if word in said:
        fail(f"a reply says {word!r}")
print("PASS")
