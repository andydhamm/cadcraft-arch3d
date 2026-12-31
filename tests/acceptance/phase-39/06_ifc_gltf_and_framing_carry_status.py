#!/usr/bin/env python3
# IFC, glTF and framing carry the status (phase 39, item A6). The IFC says for each wall whether
# it is existing, new or to be demolished; the framing of new walls stands out beside existing
# ones, and demolished walls have none. A stub fails: no Status property, a demolished wall in
# the default file, studs one colour, a room bounded by the demolished wall, or bytes that
# change for a drawing without marks.
import json, os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p39lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p39-a6-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')
os.environ['SOURCE_DATE_EPOCH'] = '1793556000'   # 2026-11-01T18:00:00: exports are byte-stable

# House H without roomdetect, so the rooms are taken after the marks (the After house):
# outer walls w0..w3, the inner wall W = w4 to be demolished, a new wall w5 at x = 3, an
# unmarked window in w5 (it reads new), framing on.
BASE = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
        cmd('wall', {"points": [[6, 0], [6, 8]], "thickness": 0.2})]
# Framing on replaces the wall finishes in the 3D build, so the IFC legs use the house
# without it; the framing legs add it.
IFC_HOUSE = BASE + [cmd('arch.status', {"ids": ["w4"], "status": "demolish"}),
                    cmd('wall', {"points": [[3, 0], [3, 8]], "thickness": 0.2}),
                    cmd('roomdetect', {}),
                    cmd('window', {"wall": "w5", "offset": 2.0, "width": 1.0, "height": 1.2, "sill": 0.9})]
REMODEL = IFC_HOUSE + [cmd('framing', {"enabled": True, "show": "house"})]
UNMARKED = BASE + [cmd('wall', {"points": [[3, 0], [3, 8]], "thickness": 0.2}),
                   cmd('roomdetect', {}),
                   cmd('window', {"wall": "w5", "offset": 2.0, "width": 1.0, "height": 1.2, "sill": 0.9})]
UNMARKED_FRAMED = UNMARKED + [cmd('framing', {"enabled": True, "show": "house"})]


def export(cmds, out, fmt, **extra):
    """Export through the `export` command (typed command and agent both reach it)."""
    st_go(cmds + [cmd('export', {"path": out, "format": fmt, **extra})], f"export {fmt} to {out}")
    if not os.path.exists(out):
        fail(f"export {fmt} wrote no {out}")
    return out


# --- a small STEP (ISO 10303-21) reader, enough for what the writer emits ---------------------

class Ref:
    def __init__(self, n): self.n = n
    def __repr__(self): return f'#{self.n}'


def _tokens(text):
    i, out = 0, []
    while i < len(text):
        c = text[i]
        if c.isspace(): i += 1; continue
        if c in '(),;': out.append(c); i += 1; continue
        if c == "'":
            j, s = i + 1, ''
            while j < len(text):
                if text[j] == "'":
                    if j + 1 < len(text) and text[j + 1] == "'": s += "'"; j += 2; continue
                    j += 1; break
                s += text[j]; j += 1
            out.append(('str', s)); i = j; continue
        if c == '#':
            j = i + 1
            while j < len(text) and text[j].isdigit(): j += 1
            out.append(('ref', int(text[i + 1:j]))); i = j; continue
        if c == '.':
            j = text.index('.', i + 1) + 1
            out.append(('enum', text[i + 1:j - 1])); i = j; continue
        if c == '$': out.append(None); i += 1; continue
        if c == '*': out.append('*'); i += 1; continue
        j = i
        while j < len(text) and not text[j].isspace() and text[j] not in '(),;': j += 1
        word = text[i:j]; i = j
        try: out.append(int(word))
        except ValueError:
            try: out.append(float(word))
            except ValueError: out.append(('name', word))
    return out


def _parse(toks, i):
    tok = toks[i]
    if isinstance(tok, tuple) and tok[0] in ('str', 'enum'):
        return tok[1], i + 1
    if isinstance(tok, tuple) and tok[0] == 'ref':
        return Ref(tok[1]), i + 1
    if isinstance(tok, tuple) and tok[0] == 'name' and toks[i + 1] == '(':
        args, j = _args(toks, i + 2)
        return ('typed', tok[1], args), j
    if tok == '(':
        return _args(toks, i + 1)
    return tok, i + 1


def _args(toks, i):
    out = []
    if toks[i] == ')': return out, i + 1
    while True:
        v, i = _parse(toks, i)
        out.append(v)
        if toks[i] == ',': i += 1; continue
        return out, i + 1


def step_file(path):
    inst = {}
    for line in open(path).read().splitlines():
        if not line.startswith('#') or '=IFC' not in line or '=' not in line:
            continue
        head, rest = line[1:].split('=', 1)
        name, _, args_text = rest.partition('(')
        inst[int(head)] = (name, _args(_tokens(args_text[:-1] + ')'), 0)[0])
    return inst


def refs_of(v):
    if isinstance(v, Ref): return [v.n]
    if isinstance(v, list): return [r for x in v for r in refs_of(x)]
    if isinstance(v, tuple) and v[0] == 'typed': return refs_of(v[2])
    return []


def of_type(inst, name):
    return [(n, a) for n, (e, a) in inst.items() if e == name]


def pset_statuses(inst):
    """{product ref: {property-set name: {property name: status word}}} for every Status property."""
    out = {}
    for _n, args in of_type(inst, 'IFCRELDEFINESBYPROPERTIES'):
        related, pset_ref = args[4], args[5]
        if not isinstance(pset_ref, Ref) or not isinstance(related, list):
            continue
        _e, pa = inst.get(pset_ref.n, (None, []))
        if _e != 'IFCPROPERTYSET' or len(pa) < 5 or not isinstance(pa[4], list):
            continue
        for prop_ref in pa[4]:
            if not isinstance(prop_ref, Ref):
                continue
            pe, va = inst.get(prop_ref.n, (None, []))
            if pe == 'IFCPROPERTYENUMERATEDVALUE' and len(va) >= 3 and va[0] == 'Status' and isinstance(va[2], list) and va[2]:
                word = va[2][0]
                if isinstance(word, tuple) and word[0] == 'typed':
                    word = word[2][0]
                for r in related:
                    if isinstance(r, Ref):
                        out.setdefault(r.n, {}).setdefault(pa[2], {})['Status'] = word
    return out


def product_statuses(inst):
    """{product name: (entity, property-set name, Status word)} for products carrying one."""
    by_ref = {n: a for n, (e, a) in inst.items()}
    out = {}
    for ref, sets in pset_statuses(inst).items():
        a = by_ref.get(ref, [])
        name = a[2] if len(a) > 2 and isinstance(a[2], str) else f'#{ref}'
        for set_name, props in sets.items():
            out[name] = (inst[ref][0], set_name, props['Status'])
    return out


def no_dangling(inst, what):
    missing = sorted({(n, r) for n, (_e, a) in inst.items() for r in refs_of(a) if r not in inst})
    if missing:
        fail(f"{what}: references to instances that are not in the file: {missing[:8]}")
    if not inst or sorted(inst) != list(range(1, len(inst) + 1)):
        fail(f"{what}: instance numbers are not gap-free 1..N")


def space_xs(inst):
    """Every x of every IfcSpace body: a room is bounded by a wall on x = 6 when one of its points is."""
    xs = []
    for _n, args in of_type(inst, 'IFCSPACE'):
        body = args[6] if len(args) > 6 else None
        if not isinstance(body, Ref):
            continue
        seen, queue = set(), [body.n]
        while queue:
            ref = queue.pop()
            if ref in seen or ref not in inst:
                continue
            seen.add(ref)
            e, a = inst[ref]
            if e == 'IFCCARTESIANPOINTLIST3D' and a and isinstance(a[0], list):
                xs.extend(p[0] for p in a[0] if isinstance(p, list) and p)
            queue.extend(refs_of(a))
    return xs


# 1. The default IFC: five walls, EXISTING four times and NEW once, W not in the file.
out = export(IFC_HOUSE, os.path.join(TMP, 'remodel.ifc'), 'ifc')
text = open(out).read()
if "FILE_SCHEMA(('IFC4'));" not in text:
    fail("the export is not IFC4")
inst = step_file(out)
no_dangling(inst, "the default IFC")
walls = {a[2]: n for n, a in of_type(inst, 'IFCWALL')}
if sorted(walls) != ['wall-w0', 'wall-w1', 'wall-w2', 'wall-w3', 'wall-w5']:
    fail(f"five walls, no w4: {sorted(walls)}")
statuses = product_statuses(inst)
if statuses.get('wall-w4'):
    fail(f"the demolished wall is in the file: {statuses}")
got = {name: statuses.get(name, (None, None, None))[2] for name in sorted(walls)}
if got != {'wall-w0': 'EXISTING', 'wall-w1': 'EXISTING', 'wall-w2': 'EXISTING',
           'wall-w3': 'EXISTING', 'wall-w5': 'NEW'}:
    fail(f"every wall's Pset_WallCommon Status, the unmarked ones reading existing: {got}")
if any(statuses.get(name, (None, None, None))[1] != 'Pset_WallCommon' for name in walls):
    fail(f"the Status is in Pset_WallCommon: {statuses}")
print("ok: default IFC has five walls, EXISTING x4 and NEW x1, and no demolished wall")

# 2. The unmarked window in the new wall reads NEW in its own property set.
if statuses.get('window-o0', (None, None, None))[1:] != ('Pset_WindowCommon', 'NEW'):
    fail(f"an unmarked window in a new wall reads NEW: {statuses.get('window-o0')}")
print("ok: an unmarked window in a new wall reads NEW in Pset_WindowCommon")

# 3. With the choice, W is there once with DEMOLISH and no room is bounded by it.
out = export(IFC_HOUSE, os.path.join(TMP, 'remodel-all.ifc'), 'ifc', includeDemolished=True)
inst = step_file(out)
no_dangling(inst, "the IFC with demolished walls")
walls = {a[2]: n for n, a in of_type(inst, 'IFCWALL')}
if sorted(walls) != [f'wall-w{i}' for i in range(6)] or list(walls.values()).count(walls['wall-w4']) != 1:
    fail(f"six walls, W once: {sorted(walls)}")
statuses = product_statuses(inst)
if statuses.get('wall-w4', (None, None, None))[2] != 'DEMOLISH':
    fail(f"W is there with DEMOLISH: {statuses.get('wall-w4')}")
xs = space_xs(inst)
if any(abs(x - 6.0) < 1e-6 for x in xs):
    fail(f"a room is bounded by the demolished wall: x = {sorted(set(round(x, 6) for x in xs if abs(x - 6.0) < 1e-6))}")
if not xs:
    fail("no IfcSpace bodies to check against")
print("ok: includeDemolished writes W once with DEMOLISH and no room is bounded by it")

# 4. A drawing without marks writes the same bytes as before, in IFC and in glTF.
for fmt, ext in (('ifc', 'ifc'), ('glb', 'glb')):
    # The same path twice: the header carries the file's name.
    same = os.path.join(TMP, f'plain.{ext}')
    export(UNMARKED, same, fmt)
    first = open(same, 'rb').read()
    export(UNMARKED, same, fmt)
    if first != open(same, 'rb').read():
        fail(f"an unmarked {fmt} export is not byte-stable")
    if fmt == 'ifc' and 'Status' in first.decode('utf-8', 'replace'):
        fail("an unmarked IFC carries no Status at all")
print("ok: unmarked IFC and glTF are byte-stable and carry no Status")

# 5. Framing colours: new studs differ from existing ones, and the count is unchanged.
def glb_colour(path, node_name):
    j, _binc = glb(path)
    nodes = [nd for nd in j.get('nodes', []) if nd.get('name') == node_name and 'mesh' in nd]
    if len(nodes) != 1:
        fail(f"one node {node_name}: {[nd.get('name') for nd in j.get('nodes', []) if '-frame-' in nd.get('name', '')][:12]}")
    prim = j['meshes'][nodes[0]['mesh']]['primitives'][0]
    return tuple(j['materials'][prim['material']]['pbrMetallicRoughness']['baseColorFactor'])


def frame_nodes(path):
    j, _binc = glb(path)
    return [nd['name'] for nd in j.get('nodes', []) if '-frame-' in nd.get('name', '')]


marked_glb = export(REMODEL, os.path.join(TMP, 'remodel.glb'), 'glb')
plain_glb = export(UNMARKED_FRAMED, os.path.join(TMP, 'plain.glb'), 'glb')
if glb_colour(marked_glb, 'wall-w5-frame-stud') == glb_colour(marked_glb, 'wall-w0-frame-stud'):
    fail(f"new and existing studs are one colour in glTF: {glb_colour(marked_glb, 'wall-w5-frame-stud')}")
if glb_colour(plain_glb, 'wall-w5-frame-stud') != glb_colour(plain_glb, 'wall-w0-frame-stud'):
    fail("an unmarked drawing's studs are one colour")
marked_nodes, plain_nodes = set(frame_nodes(marked_glb)), set(frame_nodes(plain_glb))
if not marked_nodes <= plain_nodes:
    fail(f"colouring adds frame nodes: {sorted(marked_nodes - plain_nodes)[:8]}")
if not any(n.startswith('wall-w4-') for n in plain_nodes - marked_nodes) or any(n.startswith('wall-w4-') for n in marked_nodes):
    fail("the demolished wall's frame nodes are gone, the others stay: "
         f"missing {sorted(n for n in plain_nodes - marked_nodes if n.startswith('wall-w4-'))[:4]}")
print("ok: new studs differ from existing ones in glTF, with the same frame nodes")

# 6. The framing plan: studs of new walls carry the status, demolished walls have none,
#    and the count is the unmarked one less the demolished wall.
def plan_fills(setup, what):
    rr = st_go(setup + [cmd('framing.plan', {}), cmd('arch.inspect', {"plan": True})], what)
    plan = reply_with(rr, 'plan', what=what)['plan']
    by_handle = {}
    for f in plan['fills']:
        by_handle.setdefault(f['handle'], []).append(f)
    return by_handle


marked = plan_fills(REMODEL, "the framing plan of the remodel")
plain = plan_fills(UNMARKED_FRAMED, "the framing plan without marks")
for n in range(4):
    if len(marked.get(f'a{n:07x}', [])) != len(plain.get(f'a{n:07x}', [])):
        fail(f"wall w{n} has the same stud fills with and without marks")
    if any(f.get('status') != 'existing' for f in marked.get(f'a{n:07x}', [])):
        fail(f"the existing wall w{n} reads existing in the framing plan: {marked.get(f'a{n:07x}', [])[:2]}")
if not marked.get('a0000005') or any(f.get('status') != 'new' for f in marked['a0000005']):
    fail(f"the new wall's studs read new in the framing plan: {marked.get('a0000005', [])[:2]}")
if 'a0000004' in marked:
    fail("the demolished wall has framing in the plan")
if 'a0000004' not in plain or len(plain['a0000004']) < 5:
    fail(f"the unmarked house frames w4: {len(plain.get('a0000004', []))}")
print("ok: the framing plan marks new and existing studs and leaves the demolished wall unframed")

# 7. Hostile: everything demolished still writes a valid IFC file.
ALL_DEMOLISHED = BASE + [cmd('arch.status', {"ids": "all", "status": "demolish"})]
out = export(ALL_DEMOLISHED, os.path.join(TMP, 'all-demolished.ifc'), 'ifc')
inst = step_file(out)
no_dangling(inst, "the all-demolished IFC")
if of_type(inst, 'IFCWALL'):
    fail(f"nothing stands: {of_type(inst, 'IFCWALL')}")
if not of_type(inst, 'IFCPROJECT'):
    fail("the all-demolished file has no project")
out = export(ALL_DEMOLISHED, os.path.join(TMP, 'all-demolished-all.ifc'), 'ifc', includeDemolished=True)
inst = step_file(out)
no_dangling(inst, "the all-demolished IFC with demolished walls")
statuses = product_statuses(inst)
if [statuses.get(f'wall-w{i}', (None, None, None))[2] for i in range(5)] != ['DEMOLISH'] * 5:
    fail(f"every wall is DEMOLISH with the choice: {statuses}")
print("ok: a drawing where everything is demolished still writes a valid IFC")

# 8. The export does not depend on the open stage view: Demolition open or not, same bytes.
same = os.path.join(TMP, 'stage.ifc')   # one path: the header carries the file's name
export(IFC_HOUSE, same, 'ifc')
closed = open(same, 'rb').read()
export(IFC_HOUSE + [cmd('planview.stages', {}), cmd('planview.open', {"name": "Demolition"})], same, 'ifc')
if open(same, 'rb').read() != closed:
    fail("opening the Demolition view changes the IFC export")
print("ok: the IFC export is the same with a stage view open")
print("PASS 06")
