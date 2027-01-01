#!/usr/bin/env python3
# The sample houses, the tools and the guide (phase 40, item B7). The modern house has its two
# ground-floor windows joined at the corner [14, 0]; the craftsman house has a window box under
# each of its two w0 windows; in all three samples no shutter or box overlaps a neighbour, by
# the boxes of the meshes in the exported glTF. Every detail is reachable: a menu entry, fields
# in Properties (Rust tests of detail_fields) and an edit-bar row. One guide section makes each
# detail once and its steps run in the guide test. A new tool cancelled half way leaves the
# drawing as it was.
# A stub fails: a sample without its corner or its boxes, a box that reaches into a neighbour,
# a detail with no menu entry or no row, a guide section whose steps do not run.
import json, os, subprocess, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p40lib.inc')).read())
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-35', 'p35ui.inc')).read())

TMP = tempfile.mkdtemp(prefix='p40-b7-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')
os.environ['SOURCE_DATE_EPOCH'] = '1793556000'   # 2026-11-01T18:00:00: exports are byte-stable
SAMPLES = os.path.join(ROOT, 'docs', 'arch3d', 'samples')

# The modern house's room areas before the corner window (measured on the script as it stood at
# the end of B6): a corner window opens the wall band only, so the rooms keep these areas.
MODERN_AREAS = {'r0': 105.49, 'r1': 83.43}


def load(path, extra=(), what='sample'):
    """Run a sample script file, then `extra` commands; return (replies, stderr)."""
    args = cli_args('run') + ['--metric', '--cmd-file', path]
    for c in extra:
        args += ['--cmd', c]
    p = subprocess.run(args, capture_output=True, text=True, timeout=900)
    if 'panicked' in p.stderr or 'panicked' in p.stdout:
        fail(f"{what}: panic: {(p.stderr + p.stdout)[-600:]}")
    if p.returncode != 0:
        fail(f"{what}: exited {p.returncode}: {p.stderr[-600:]}")
    return parse_rows(p.stdout), p.stderr


def clean(replies, stderr, what, warnings_ok=()):
    """No refused step and no warning but `warnings_ok`; the samples' missing catalog items are
    the only errors. The craftsman's two roof warnings pre-date B7 (its roofauto asks for
    neither fascia nor soffit); the modern house builds warning-free."""
    for r in replies:
        if isinstance(r, dict) and r.get('ok') is False:
            fail(f"{what}: a step was refused: {json.dumps(r)[:400]}")
        if isinstance(r, dict) and r.get('warnings'):
            extra = [w for w in r['warnings'] if w not in warnings_ok]
            if extra:
                fail(f"{what}: warnings: {extra}")
    # The catalog is not in this repository: every step that names an item of it fails here,
    # and the furnishing edits that follow fail with it. Those, and only those, are allowed.
    odd = [l for l in stderr.splitlines()
           if l.startswith('error: ') and 'no library item' not in l and 'unknown furnishing' not in l]
    if odd:
        fail(f"{what}: errors: {odd[:4]}")


def last(rows, key):
    found = [r for r in rows if isinstance(r, dict) and key in r]
    if not found:
        fail(f"no reply with {key!r}: {[type(r).__name__ for r in rows]}")
    return found[-1][key]


def by_id(rows, key):
    return {row['id']: row for row in last(rows, key)}


def close(value, want, tol=1e-9):
    """Whether `value` is within `tol` of `want` (near() fails instead of answering)."""
    return isinstance(value, (int, float)) and abs(value - want) <= tol


# 1. The modern house: the windows in w0 (offset 11.4, width 4.2) and w1 (offset 4, width 4.2)
#    stand on both sides of the corner [14, 0]; joined, they reach it. No error or warning, and
#    the rooms keep their areas.
rr, se = load(os.path.join(SAMPLES, 'modern', 'house.json'),
              [cmd('arch.inspect', {"openings": True, "rooms": True})], 'modern')
clean(rr, se, 'modern')
op = by_id(rr, 'openings')
a, b = op['o1'], op['o3']
if not (a['wall'] == 'w0' and close(a['offset'], 11.9) and close(a['width'], 4.2)
        and b['wall'] == 'w1' and close(b['offset'], 2.1) and close(b['width'], 4.2)):
    fail(f"the corner pair is not at the corner: {a} / {b}")
if not (a['corner'] and a['corner']['other'] == 'o3' and a['corner']['end'] == 'end'
        and b['corner'] and b['corner']['other'] == 'o1' and b['corner']['end'] == 'start'
        and close(a['corner']['post'], 0.0) and close(b['corner']['post'], 0.0)):
    fail(f"the windows are not joined at [14, 0]: {a['corner']} / {b['corner']}")
for room in last(rr, 'rooms'):
    if not close(room['interiorArea'], MODERN_AREAS[room['id']], 0.01):
        fail(f"room {room['id']} changed area: {room['interiorArea']} (was {MODERN_AREAS[room['id']]})")
print("ok: modern ground floor, w0 and w1 joined at [14, 0], no warning, room areas unchanged")

# 1b. The join itself, on exactly the first eight commands of the modern script: joining moves
#     each window to the corner and keeps its width.
entries = [json.loads(line.rstrip().rstrip(',')) for line in open(os.path.join(SAMPLES, 'modern', 'house.json'))
           if line.strip() not in ('[', ']') and line.strip().startswith('{')]
head = [f"{e['cmd']} {json.dumps(e['params'])}" for e in entries[:8]]
args = cli_args('run') + ['--metric']
for c in head + [cmd('opening.corner', {"ids": ["o1", "o3"]}), cmd('arch.inspect', {"openings": True})]:
    args += ['--cmd', c]
p = subprocess.run(args, capture_output=True, text=True, timeout=600)
if 'panicked' in p.stderr or p.returncode != 0:
    fail(f"joining the modern pair: {p.stderr[-400:]}")
op = by_id(parse_rows(p.stdout), 'openings')
if not (close(op['o1']['offset'], 11.9) and close(op['o3']['offset'], 2.1)
        and op['o1']['corner'] and op['o3']['corner']):
    fail(f"opening.corner did not move the pair to the corner: {op['o1']} / {op['o3']}")
print("ok: opening.corner moves the modern pair to [14, 0] and keeps the widths")

# 2. The craftsman house: a box under each of the two w0 windows (offsets 2.3 and 9.2, 2.1 wide).
rr, se = load(os.path.join(SAMPLES, 'craftsman', 'house.json'),
              [cmd('arch.inspect', {"openings": True})], 'craftsman')
clean(rr, se, 'craftsman', warnings_ok=(
    'no soffit was built: rafter tails show under open eaves',
    'no fascia was built over the ends of the rafter tails: ask for one with `"fascia": true` in roof.edit'))
op = by_id(rr, 'openings')
for oid, offset in (('o1', 2.3), ('o2', 9.2)):
    row = op[oid]
    if not (row['wall'] == 'w0' and close(row['offset'], offset) and close(row['width'], 2.1)):
        fail(f"craftsman {oid} is not the w0 window at {offset}: {row}")
    if not row['windowBox']:
        fail(f"craftsman {oid} has no window box: {row['windowBox']}")
    # The box's sizes are derived from the window, not stored: the glTF check in section 3
    # measures what was built.
print("ok: craftsman w0 windows o1 and o2 each carry a window box")

# 3. In all three samples no shutter or box overlaps a neighbour, by the mesh boxes in the glTF.
def detail_boxes(path, what):
    """Union AABB per opening, for shutter meshes and for window-box meshes."""
    out = os.path.join(TMP, what + '.glb')
    args = cli_args('run') + ['--metric', '--cmd-file', path, '--cmd', cmd('export', {"path": out, "format": "glb"})]
    p = subprocess.run(args, capture_output=True, text=True, timeout=900)
    if p.returncode != 0 or not os.path.exists(out):
        fail(f"{what}: glb export: {p.stderr[-400:]}")
    j, _ = glb(out)
    groups = {}
    for nd in j.get('nodes', []):
        name, mesh = nd.get('name', ''), nd.get('mesh')
        if mesh is None or not ('shutter' in name or name.startswith('window-box')):
            continue
        oid = name.rsplit('-o', 1)[-1]
        if not oid.isdigit():
            fail(f"{what}: a detail node without its opening: {name}")
        acc = j['accessors'][j['meshes'][mesh]['primitives'][0]['attributes']['POSITION']]
        if 'min' not in acc or 'max' not in acc:
            fail(f"{what}: node {name} has no min/max")
        groups.setdefault(f"{'shutter' if 'shutter' in name else 'box'}-o{oid}", []).append((acc['min'], acc['max']))
    return {k: (tuple(min(v[0][i] for v in vs) for i in range(3)),
                tuple(max(v[1][i] for v in vs) for i in range(3))) for k, vs in groups.items()}


def overlaps(a, b):
    return all(a[0][i] < b[1][i] - 1e-9 and b[0][i] < a[1][i] - 1e-9 for i in range(3))


for name, rel in (('modern', 'modern/house.json'), ('craftsman', 'craftsman/house.json'), ('kitchen', 'kitchen/kitchen.json')):
    boxes = detail_boxes(os.path.join(SAMPLES, rel), name)
    for k1, k2 in ((k1, k2) for i, k1 in enumerate(sorted(boxes)) for k2 in sorted(boxes)[i + 1:]):
        if k1.rsplit('-o', 1)[1] == k2.rsplit('-o', 1)[1]:
            continue
        if overlaps(boxes[k1], boxes[k2]):
            fail(f"{name}: {k1} {boxes[k1]} overlaps {k2} {boxes[k2]}")
    print(f"ok: {name}: {len(boxes)} shutter/box groups, no neighbour overlap")

# 4. Every detail has a menu entry. The catalog (a UI command) carries the whole Architecture
#    menu; drive the window to read it.
r, _, _ = ui_script([R('workspace.catalog')], timeout=850)
cat = ok(r, 0, 'workspace.catalog')
labels = []

def walk(items):
    for it in items or []:
        if isinstance(it, dict):
            if it.get('label'):
                labels.append(it['label'])
            walk(it.get('items'))

walk(cat.get('menu', {}).get('items') if isinstance(cat.get('menu'), dict) else None)
for want in ('Join Windows at a Corner', 'Take Corner Windows Apart', 'Dormer', 'Skylight',
             'Edit Dormer', 'Delete Dormer', 'Edit Opening', 'Edit'):
    if want not in labels:
        fail(f"the menu has no {want!r}: {sorted(set(labels))[:20]} ...")
for want in ('opening.corner', 'opening.uncorner', 'dormer', 'skylight', 'dormer.edit',
             'dormer.delete', 'opening.edit', 'roof.edit'):
    if want not in (cat.get('architectureCommands') or []):
        fail(f"the Architecture commands have no {want}")
print("ok: menu entries and Architecture commands for every detail")

# 4b. The selection menu (the edit table) offers a row for each detail where one acts on a
#     selection, and a press does the work: shutters on a window, a corner join on a window.
#     (The edit bar itself still draws its own fixed buttons in this copy; the table is what
#     the menu reads, and the roof/dormer rows are asserted in the edit_actions Rust tests.)
steps = eb_house() + [CLEAR, P(9, 2), {'plan': [9, 2], 'button': 'secondary'},
                      {'label': 'Shutters'}, {'label': 'Louvred shutters'},
                      R('arch.inspect', openings=True)]
r, _, _ = ui_script(steps, timeout=850)
sh = ok(r, len(steps) - 1, 'inspect after the shutters row')
row = {o['id']: o for o in sh['openings']}['o1']
if not row.get('shutters') or row['shutters'].get('kind') != 'louvred':
    fail(f"the Shutters row did not dress o1: {row.get('shutters')}")
steps = eb_house() + [R('window', wall='w1', offset=1.2, width=1.2),
                      CLEAR, P(9, 2), {'plan': [9, 2], 'button': 'secondary'},
                      {'label': 'Join at a Corner'}, P(9, 2), P(12, 3.2), ENTER,
                      R('arch.inspect', openings=True)]
r, _, _ = ui_script(steps, timeout=850)
joined = {o['id']: o for o in ok(r, len(steps) - 1, 'inspect after the corner row')['openings']}
if not (joined['o1'].get('corner') and joined['o1']['corner']['other'] == 'o2'
        and joined['o2'].get('corner') and joined['o2']['corner']['other'] == 'o1'):
    fail(f"the Join at a Corner row did not join o1 and o2: {joined['o1'].get('corner')} / {joined['o2'].get('corner')}")
print("ok: selection-menu rows for shutters and the corner join do their work")

# 5. Hostile: a new tool cancelled half way leaves the drawing as it was. A dormer or skylight
#    cancelled before its click places nothing (a click places at once, so the cancel comes
#    first); a corner join cancelled after the first window links nothing. Same digest as
#    before the tools started.
house = eb_house() + [R('roofauto', style='gable', pitch=6)]
steps = house + [R('build3d', digest=True)]
before_at = len(steps) - 1
steps += [R('dormer'), ESC, ESC,
          R('skylight'), ESC, ESC,
          R('opening.corner'), P(9, 2), ESC, ESC,
          R('build3d', digest=True), R('arch.inspect', openings=True, dormers=True)]
r, _, _ = ui_script(steps, timeout=850)
before = ok(r, before_at, 'digest before the tools')
after = ok(r, len(steps) - 2, 'digest after the cancels')
if before.get('digest') != after.get('digest'):
    fail(f"a cancelled tool changed the drawing: {before.get('digest')} -> {after.get('digest')}")
insp = ok(r, len(steps) - 1, 'inspect after the cancels')
if insp.get('dormers'):
    fail(f"a cancelled dormer or skylight left one: {insp['dormers']}")
for o in insp.get('openings', []):
    if o.get('corner'):
        fail(f"a cancelled corner join left a link on {o['id']}: {o['corner']}")
print("ok: dormer, skylight and corner join cancelled half way leave the drawing as it was")

# 5b. The same, from the command line: joining a window to itself is refused, nothing applied.
CLI_HOUSE = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2, "exterior": True}),
             cmd('window', {"wall": "w0", "offset": 5.0, "width": 1.2, "height": 1.2, "sill": 0.9})]
rc, rr, so, se = run(CLI_HOUSE + [cmd('opening.corner', {"ids": ["o0", "o0"]})], expect_ok=False)
if not errors(se):
    fail("joining a window to itself was not refused")
rc2, rr2, so2, se2 = run(CLI_HOUSE + [cmd('arch.inspect', {"openings": True})], expect_ok=False)
if any(o.get('corner') for o in last(rr2, 'openings')):
    fail("a refused corner join left a link")
print("ok: a window joined to itself is refused")

# 6. The guide section: one section, each detail once, steps that run in the guide test.
NAME = '48-house-details'
PATH = os.path.join(ROOT, 'docs', 'arch3d', 'guide', 'sections', NAME, 'section.json')
if not os.path.isfile(PATH):
    fail(f"the guide has no section {NAME}")
steps = json.load(open(PATH))['steps']
count = lambda *keys: sum(1 for s in steps if not s.get('setup') and any(k in s for k in keys))
if count('shot') < 6 or count('expect') < 3 or count('label', 'plan', 'keyword') < 3:
    fail(f"{count('shot')} pictures, {count('expect')} expects, {count('label', 'plan', 'keyword')} interface steps: "
         "at least 6 pictures (one per detail), 3 expects and 3 interface steps")
text = open(PATH).read().lower()
for word in ('shutter', 'window box', 'gutter', 'dormer', 'corner'):
    if word not in text:
        fail(f"the guide section never makes {word}")
p = subprocess.run(GUIDE_TEST + ['--', 'every_guide_section_follows_the_rules_and_replays_clean', '--exact'],
                   cwd=ROOT, capture_output=True, text=True, timeout=1400,
                   env={**os.environ, 'CADCRAFT_GUIDE_ONLY': NAME})
if p.returncode != 0 or 'test result: ok. 1 passed' not in p.stdout + p.stderr:
    fail(f"the guide test must pass for {NAME}:\n" + (p.stdout + p.stderr)[-3000:])
print(f"ok: guide section {NAME} runs")
print("PASS 07")
