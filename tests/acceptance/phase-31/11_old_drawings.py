#!/usr/bin/env python3
# Drawings saved at the end of phase 30 (tests/fixtures/phase-30, see its README) open, and their doors and windows
# take their types from the one exact style table: every door, garage door and window of phase-30-every-style.dxf (22
# openings, every phase-30 style and the appended "hinged double", "pocket double", "bifold double") and of the bilevel
# showcase (phase-30-showcase.dxf.gz: hinged and shower doors, slider windows) reports the table's operation, leaves or
# projection and sashes, leaf, styleNumber 1 and the mark, its location digit from the host wall's exterior flag. They
# are drawn as their types say: the old slider has two panes, the old bay window stands out from the exterior face.
# A copy of every-style with one door's saved style renamed "portal" (in the CADCRAFT_ARCH record, same length) opens
# too: that door keeps "portal" as its label, takes the door default (style "hinged", swing, 1 slab leaf, 01), and the
# drawing's read notes name "portal" and the door.
# A stub fails: an old drawing refused, fields guessed from words (a "hinged double" with one leaf, a bay with no
# projection), a slider drawn as one pane, the unknown name kept as the style or dropped silently.
# needs: p31-opening-types, p31-style-table, p31-marks, p31-load-migration, p31-inspect-types, p31-window-sashes, p31-projecting-3d
import os, gzip, shutil, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

FIX = os.path.join(ROOT, 'tests', 'fixtures', 'phase-30')
EVERY = os.path.join(FIX, 'phase-30-every-style.dxf')
TMP = tempfile.mkdtemp(prefix='p31-old-')
SHOW = os.path.join(TMP, 'phase-30-showcase.dxf')
with gzip.open(os.path.join(FIX, 'phase-30-showcase.dxf.gz'), 'rb') as src, open(SHOW, 'wb') as dst:
    shutil.copyfileobj(src, dst)
NOTES = cmd('drawing.inspect', {"entities": False})

# A copy of every-style with the first door saved as "hinged" renamed "portal", inside one line of the arch record.
text = open(EVERY, encoding='utf-8', errors='strict').read().split('\n')
arch_at = next((i for i, l in enumerate(text) if l.strip() == 'CADCRAFT_ARCH'), None)
if arch_at is None:
    fail("the every-style fixture has no CADCRAFT_ARCH record")
hit = next((i for i in range(arch_at, len(text)) if '"style":"hinged"' in text[i]), None)
if hit is None:
    fail('no line of the arch record holds "style":"hinged" whole')
text[hit] = text[hit].replace('"style":"hinged"', '"style":"portal"', 1)
PORTAL = os.path.join(TMP, 'portal.dxf')
open(PORTAL, 'w', encoding='utf-8').write('\n'.join(text))


def _saved_styles(path):
    """Opening id ("o3") -> the style SAVED in the file's CADCRAFT_ARCH record. Opening migrates the appended names
    ("hinged double") to the base name with the count in the leaves, so the table is read by the saved name."""
    import re
    # The record's JSON is split into DXF group-code 1 chunks: rejoin them by dropping each "\n  1\n" break.
    blob = re.sub(r'\n *1\n', '', open(path, encoding='utf-8', errors='strict').read())
    return {'o%s' % m.group(1): m.group(2) for m in re.finditer(r'\{"id":(\d+),"host":\d+,[^{}]*?"style":"([^"]+)"', blob)}


SAVED_EVERY = _saved_styles(EVERY)


def _open(path, what):
    rc, rr, so, se = run([TY_INSPECT, NOTES], file=path, expect_ok=False)
    bad = errors(se)
    if rc != 0 or bad:
        fail(f"{what} opens: exit {rc}, {' | '.join(bad[:3]) or se[-400:]}")
    insp = inspected(rr)
    walls = {}
    for w in objects_named(insp, 'walls', 'walls'):          # wall ids may be reported as 4 or "w4"
        i = str(w.get('id'))
        walls[i if i.startswith('w') else 'w' + i] = w
    ops = {o.get('id'): o for o in objects_named(insp, 'openings', 'openings')}
    notes = [r for r in rr if isinstance(r, dict) and 'readNotes' in r]
    return walls, ops, (notes[-1]['readNotes'] if notes else None)


# 0. The three drawings open (true today) and hold what the README says.
EW, EO, _ = _open(EVERY, "phase-30-every-style.dxf")
if len(EO) != 22 or len(SAVED_EVERY) != 22 or sorted(set(SAVED_EVERY.values())) != sorted(
        ['hinged', 'hinged double', 'sliding', 'pocket', 'pocket double', 'bifold', 'bifold double', 'fixed', 'sectional',
         'one-piece', 'single-hung', 'double-hung', 'slider', 'casement', 'picture', 'bay', 'box', 'bow', 'awning']):
    fail(f"every-style holds 22 openings of the phase-30 styles (saved names): {sorted(SAVED_EVERY.items())}; opened {sorted((i, o.get('style')) for i, o in EO.items())}")
SW, SO, _ = _open(SHOW, "phase-30-showcase.dxf")
if not any(o.get('kind') == 'door' for o in SO.values()) or not any(o.get('kind') == 'window' for o in SO.values()):
    fail(f"the showcase holds doors and windows: {sorted({(o.get('kind'), o.get('style')) for o in SO.values()})}")
PW, PO, PN = _open(PORTAL, "every-style with a door saved as 'portal'")
if len(PO) != 22:
    fail(f"the 'portal' copy still holds 22 openings: {len(PO)}")
print(f"ok: set-up, every-style ({len(EO)} openings), the showcase ({len(SO)}) and the 'portal' copy open")


def _expected(o, walls, saved=None):
    """(fields, mark) the table gives a saved opening (by its saved style name), or None for a niche."""
    k, s, w = o.get('kind'), (saved or {}).get(o.get('id'), o.get('style')), num(o.get('width'), 'width')
    if k == 'niche':
        return None
    if k == 'window':
        if s not in TY_WINDOW_TABLE:
            fail(f"{o.get('id')}: the saved window style {s!r} is not in the table")
        op, proj, sashes = TY_WINDOW_TABLE[s]
        return (op, proj, sashes, 1), ty_window_mark(op, proj, sashes)
    wall = walls.get(o.get('host'))
    if wall is None:
        fail(f"{o.get('id')}: no host wall {o.get('host')!r}")
    ext = wall.get('exterior') is not False
    if k == 'cased':
        op, leaves, leaf = 'none', 0, 'none'
    elif s in TY_GARAGE_TABLE:
        op, leaves, leaf = TY_GARAGE_TABLE[s]
    elif s in TY_DOOR_TABLE:
        op, leaves, leaf = TY_DOOR_TABLE[s]
    else:
        fail(f"{o.get('id')}: the saved door style {s!r} is not in the table")
    if leaves == 'w':
        leaves = ty_leaves_by_width(op, w)
    return (op, leaves, leaf, 1), ty_door_mark(ext, op, leaves, leaf)


def _same(name, walls, ops, saved=None):
    n = 0
    for oid, o in sorted(ops.items()):
        want = _expected(o, walls, saved)
        if want is None:
            continue
        fields, mark = want
        got = ty_fields(o, f"{name} {oid} ({o.get('kind')} {o.get('style')!r}, width {o.get('width')})")
        if got != fields or o.get('mark') != mark:
            fail(f"{name} {oid} ({o.get('kind')} {o.get('style')!r}, width {o.get('width')}, host {o.get('host')}): "
                 f"the table gives {fields} {mark}, got {got} {o.get('mark')!r}")
        host = walls.get(o.get('host'))
        if o.get('kind') != 'window' and o.get('exterior') is not (host.get('exterior') is not False):
            fail(f"{name} {oid}: exterior follows the host wall {o.get('host')} ({host.get('exterior')}): {o.get('exterior')!r}")
        n += 1
    return n


# 1. Every opening of every-style takes the table's type.
n = _same("every-style", EW, EO, SAVED_EVERY)
print(f"ok: every-style, {n} doors, garage doors and windows typed by the table")

# 2. They are drawn as their types say: the old slider has two panes, the old bay window projects.
for oid in [i for i, o in EO.items() if o.get('style') == 'slider']:
    ty_need(EO[oid], ['panes'], f"every-style slider {oid}")
    if not isinstance(EO[oid]['panes'], list) or len(EO[oid]['panes']) != 2:
        fail(f"the saved slider {oid} is drawn with two panes: {json.dumps(EO[oid]['panes'])[:300]}")
bay = next(i for i, o in EO.items() if o.get('style') == 'bay')
wall = EW[EO[bay]['host']]
(sx, sy), (ex, ey), t = wall['start'], wall['end'], num(wall['thickness'], 'thickness')
L = math.hypot(ex - sx, ey - sy)
nx, ny = (ey - sy) / L, -(ex - sx) / L          # the exterior side: right of start -> end
ty_need(EO[bay], ['panes'], f"every-style bay {bay}")
out = [(ty_vec(p.get('centre'), 'pane centre')[0] - sx) * nx + (p['centre'][1] - sy) * ny - t / 2
       for p in EO[bay]['panes'] if isinstance(p, dict)]
if len(out) != 3 or max(out) < 0.6 - 0.05:
    fail(f"the saved bay window {bay} has three panes, the centre one 0.6 m out from the exterior face: {out}")
print("ok: the old sliders have two panes, the old bay window stands 0.6 m out")

# 3. The showcase.
n = _same("showcase", SW, SO)
print(f"ok: the showcase, {n} doors and windows typed by the table")

# 4. The unknown name: kept as the label, the door default, reported.
port = [o for o in PO.values() if o.get('label') == 'portal']
if len(port) != 1:
    fail(f"one opening carries the label 'portal': {[(i, o.get('style'), o.get('label')) for i, o in sorted(PO.items())][:6]}")
p = port[0]
if p.get('style') != 'hinged' or EO.get(p.get('id'), {}).get('style') != 'hinged':
    fail(f"the 'portal' door ({p.get('id')}) takes the door default style 'hinged' (it was saved as 'hinged'): {p.get('style')!r}")
if ty_fields(p, "the 'portal' door") != ('swing', 1, 'slab', 1):
    fail(f"the 'portal' door takes the door default type swing, 1 slab leaf, 01: {ty_fields(p, 'portal')}")
if not isinstance(PN, list) or not any('portal' in str(x) and p.get('id') in str(x) for x in PN):
    fail(f"opening the drawing reports the unknown style 'portal' and the door {p.get('id')}: readNotes {PN!r}")
others = [i for i, o in PO.items() if o.get('label') not in (None, '') and i != p.get('id')]
if others:
    fail(f"no other opening gains a label: {others}")
print("PASS 11")
