#!/usr/bin/env python3
# The 3D model shows the outer layers and the IFC file holds them all. A wall of brick outside and a colour inside has one
# face of each, as wide apart as its layers together; its body between them is there too, in both files. A layer whose
# material is only a word shows as a plain wall. A library material comes into the drawing with its pictures. The IFC file
# has one layer set for the type, its six layers in order with their thicknesses, on all four walls; a wall with another
# type below has the layers of both. The probe tells the layer at a point. A DXF for other programs has the lines between
# the layers, and opening it again leaves them out of the drawing. A painted side shows its paint.
# A stub fails: a wall of one material, a face that is missing in one of the files, layers in the wrong order, a set per wall.
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p38-3d-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = tempfile.mkdtemp(prefix='cc-lib-')
V = [dict(WT_VENEER[0], material="brick")] + WT_VENEER[1:5] + [dict(WT_VENEER[5], material="#f0e0d0")]
RING = cmd('wall', {"points": WT_RING, "closed": True, "type": "V", "exterior": True, "height": 2.4})
HOUSE = [cmd('walltype', {"name": "V", "layers": V}), RING]


def files(cmds, what):
    g, i, d = (os.path.join(TMP, 'a.' + k) for k in ('glb', 'ifc', 'dxf'))
    rr = wt_go(cmds + [cmd('export', {"path": g}), cmd('export', {"path": i}), cmd('arch.inspect', {"walls": True, "surfaces": True, "materials": True})], what, save=d)
    return rr, glb(g), step_file(i)[1], d


def nodes(j, wall):
    """{node name: (its material, box)} of the wall's nodes."""
    out = {}
    for n in j['nodes']:
        if 'mesh' in n and n['name'].split('-')[:2] == ['wall', wall]:
            out[n['name']] = (j['materials'][j['meshes'][n['mesh']]['primitives'][0]['material']]['name'], node_box(j, n['name']))
    return out


rr, (j, _), inst, dxf = files(HOUSE, "a house of brick")
south = nodes(j, 'w0')
if sorted(m for m, _ in south.values()) != ['wall', 'wall-face:colour:#f0e0d0', 'wall-face:finish:brick']:
    fail(f"a brick face, a coloured one and the body between: {south}")
for m, (lo, hi) in south.values():
    if 'brick' in m:
        near(lo[1], -0.159, 1e-5, "the brick face"), near(hi[1], -0.159, 1e-5, "the brick face")
    if 'f0e0d0' in m:
        near(lo[1], 0.159, 1e-5, "the inside face"), near(hi[1], 0.159, 1e-5, "the inside face")
keys = {s['surface']: s['material'] for s in reply_with(rr, 'surfaces')['surfaces']}
if (keys['wall/w0/right'], keys['wall/w0/left']) != ('finish:brick', 'colour:#f0e0d0'):
    fail(f"the faces of w0 as arch.inspect tells them: {keys['wall/w0/right']} {keys['wall/w0/left']}")
print("ok: the outer layers in 3D")

args = lambda n: inst[int(str(n).lstrip('#'))][1]
ents = lambda e: [(n, a) for n, (x, a) in inst.items() if x == e]
sets = ents('IFCMATERIALLAYERSET')
if len(sets) != 1 or sets[0][1][1] != 'V':
    fail(f"one layer set, named as the type: {sets}")
layers = [args(l) for l in sets[0][1][0]]
got = [(args(l[0])[0], round(float(l[1]), 6)) for l in layers]
if got != [(l['material'], l['thickness']) for l in V]:
    fail(f"six layers from outside to inside: {got}")
rel = [a for _, a in ents('IFCRELASSOCIATESMATERIAL') if str(a[5]).lstrip('#') == str(sets[0][0])]
walls = {n for n, _ in ents('IFCWALL')}
if len(rel) != 1 or {int(str(x).lstrip('#')) for x in rel[0][4]} != walls or len(walls) != 4:
    fail(f"the set is on all four walls: {rel} {walls}")
print("ok: one layer set of six layers for four walls")

for w, (n, _) in zip(('w0',), ents('IFCWALL')):
    pts = [p for m, p in south.values()]
    lo, hi = min(p[0][1] for p in pts), max(p[1][1] for p in pts)
    near(hi - lo, WT_SUM, 1e-5, "the wall is as thick as its layers in the 3D model")
text = open(os.path.join(TMP, 'a.ifc')).read()
import re
ys = [float(p) for p in re.findall(r"\(-?[\d.E-]+,(-?[\d.E-]+),-?[\d.E-]*\)", text)]
if not any(abs(y + 0.159) < 1e-5 for y in ys) or not any(abs(y - 0.159) < 1e-5 for y in ys):
    fail("both faces of the wall are in the body of the IFC wall")

got = ty_probe([[3, -0.1, 1], [3, -0.06, 1], [3, 0, 1], [3, 0.15, 1], [3, 0.2, 1]], HOUSE, "the layers at five points")
if [(g['type'], g['layer']) if g else None for g in got] != [('V', 1), ('V', 2), ('V', 4), ('V', 6), None]:
    fail(f"the probe tells the layer: {got}")
marked = open(dxf).read().count('ARCHWALL')
if marked != 4 + 4 * 5:
    fail(f"four outlines and five lines between the layers of each wall, for other programs: {marked}")
rr = wt_go([cmd('drawing.inspect', {"entities": True}), WT_LOOK], "opened again", file=dxf)
if len(wt_type(rr, 'V')['layers']) != 6 or any(e.get('kind', e.get('type')) == 'LWPOLYLINE' for e in reply_with(rr, 'entities')['entities']):
    fail("opened again it has its layers and no lines of the export")
print("ok: the probe, and the lines for other programs")

# Two parts; a word; a paint; a library material.
LOW = [{"material": "stone", "thickness": 0.12, "function": "finish"}, {"material": "concrete", "thickness": 0.2, "function": "structure"}]
rr, (j, _), inst, _ = files([cmd('walltype', {"name": "Low", "layers": LOW}), cmd('walltype', {"name": "V", "layers": V, "below": {"type": "Low", "height": 0.9}}), RING], "a wall with another below")
con = [a for _, (x, a) in inst.items() if x == 'IFCMATERIALCONSTITUENTSET']
if len(con) != 1 or len(con[0][2]) != 8 or len(ents('IFCMATERIALLAYERSET')) != 0:
    fail(f"the layers of both parts, on a wall that can have one set only: {con}")
face = {m: box for m, box in nodes(j, 'w0').values() if m.endswith(('finish:concrete', 'finish:brick'))}
if 'wall-face:finish:brick' not in face or abs(face['wall-face:finish:brick'][0][2] - 0.9) > 1e-5 or abs(face['wall-face:finish:concrete'][1][2] - 0.9) > 1e-5:
    fail(f"brick over 0.9 m and concrete inside below it: {face}")
word = [cmd('walltype', {"name": "V", "layers": WT_PARTITION[:1] + WT_PARTITION[1:2] + [dict(WT_PARTITION[2], material="plaster on lath")]}), RING]
rr, (j, _), _, _ = files(word, "a layer that is only a word")
if any('plaster' in m for m, _ in nodes(j, 'w0').values()) or not nodes(j, 'w0'):
    fail(f"a word nobody knows shows as a plain wall: {nodes(j, 'w0')}")
rr, (j, _), _, _ = files(HOUSE + [cmd('paint.material', {"material": "siding", "target": "wall/w0/right", "scope": "component"})], "a painted side")
if any(m == 'wall-face:finish:brick' for m, _ in nodes(j, 'w0').values()):
    fail("a painted side shows its paint and not the layer")
STONE = "material:stone-granite"
rr, (j, _), _, _ = files([cmd('walltype', {"name": "V", "layers": [dict(V[0], material=STONE)] + V[1:]}), RING], "a library material")
if not any(m == 'wall-face:item:' + STONE for m, _ in nodes(j, 'w0').values()) or not any(STONE in json.dumps(m) for m in reply_with(rr, 'materials')['materials']):
    fail(f"the library material is on the wall and in the drawing: {[m for m, _ in nodes(j, 'w0').values()]}")
wt_refused([], cmd('walltype', {"name": "V", "layers": [dict(V[0], material="item:user:none")] + V[1:]}), ['user:none'], "a library material that isn't there")
print("PASS 09")
