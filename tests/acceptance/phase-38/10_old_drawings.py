#!/usr/bin/env python3
# Houses that use none of this come out as before, to the byte: the drawing, the plan as SVG, the 3D model and the IFC of the
# sample houses, the showcase houses and one house made here that has every kind of wall there was (split, glass, curved, of
# another height, with a finish, trim and cast face, two storeys, foundation, frame, dimensions, a section and an
# elevation). A drawing that the version before saved opens and is saved again the same. The digests in
# tests/fixtures/phase-38/old-drawings.json were written by the version before the phase (see its README).
# A stub fails: a field that every wall type now writes, a plan drawn in another order, a digest made by this version.
# To write them again: CADCRAFT_CLI=<the version before> python3 10_old_drawings.py --write
import hashlib, os, re, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

FIX = os.path.join(ROOT, 'tests', 'fixtures', 'phase-38', 'old-drawings.json')
TMP = tempfile.mkdtemp(prefix='p38-old-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')
SAMPLES, SHOW = (os.path.join(ROOT, 'docs', 'arch3d', d) for d in ('samples', 'showcase'))
HOUSES = {'kitchen': ['kitchen/kitchen'], 'modern': ['modern/house', 'modern/day'], 'craftsman': ['craftsman/house', 'craftsman/dusk']}
FILES = {k: [os.path.join(SAMPLES, f + '.json') for f in v] for k, v in HOUSES.items()}
FILES.update({n: [os.path.join(SHOW, n + '.json')] for n in ('phase-16-demo', 'phase-18-demo')})
FILES['showcase'] = [os.path.join(SHOW, n + '.json') for n in ('bilevel', 'phase-20-showcase', 'phase-21-showcase', 'phase-22-showcase')]
EVERY = [
    cmd('wall', {"points": WT_RING, "closed": True, "thickness": 0.25, "exterior": True, "height": 2.6}),
    cmd('wall', {"points": [[3, 0], [3, 4]], "type": "interior", "height": 2.6}),
    cmd('wall', {"points": [[6, 1], [9, 1]], "type": "glass", "height": 2.6}),
    cmd('wall', {"points": [[6, 3], [9, 3]], "type": "knee", "height": 1.0}),
    cmd('wall', {"points": [[9, 1], [9, 3]], "arc": {"through": [10, 2]}, "thickness": 0.2, "exterior": True, "height": 2.6}),
    cmd('wall.split', {"id": "w0", "height": 1.0, "upperThickness": 0.1}),
    cmd('wall.trim', {"ids": ["w1"], "style": "craftsman"}), cmd('wall.cast', {"ids": ["w2"], "style": "boards"}),
    cmd('door', {"wall": "w0", "offset": 1.5, "width": 0.9, "height": 2.05}), cmd('window', {"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9}),
    cmd('window', {"wall": "w2", "offset": 1.5, "width": 1.2, "height": 1.2, "sill": 0.9}), cmd('door', {"wall": "w4", "offset": 2.0, "width": 0.8, "height": 2.05}),
    cmd('roomdetect', {}), cmd('level', {"above": 0}),
    cmd('wall', {"points": WT_RING, "closed": True, "thickness": 0.2, "exterior": True, "height": 2.4, "level": 1}),
    cmd('roomdetect', {"level": 1}), cmd('foundation', {"kind": "stem"}), cmd('roofauto', {"pitch": 6}), cmd('framing', {"enabled": True}),
    cmd('dimauto', {"level": 0}), cmd('section', {"from": [1, -2], "to": [1, 6], "look": [1, 0], "at": [15, 0]}),
    cmd('elevation', {"side": "south", "at": [15, 10]}),
]


def digest(path):
    data = open(path, 'rb').read()
    if path.endswith('.ifc'):
        # The time it was written is in its head.
        data = re.sub(rb"(?m)^FILE_NAME\([^\n]*$", b"", data, count=1)
    return hashlib.sha256(data).hexdigest()


def one(name):
    out = {k: os.path.join(TMP, f'{name}.{k}') for k in ('glb', 'ifc', 'svg', 'dxf')}
    steps = [a for f in FILES.get(name, []) for a in ('--cmd-file', f)] + [a for c in (EVERY if name == 'every-wall' else []) for a in ('--cmd', c)]
    steps += [a for k in ('glb', 'ifc', 'svg') for a in ('--cmd', cmd('export', {"path": out[k]}))]
    p = subprocess.run(cli_args('run') + ['--metric'] + steps + ['--save', out['dxf']], capture_output=True, text=True, timeout=600)
    # The samples name a catalog that is not here: what they place of it, and what they say of that, is left out in both.
    odd = [l for l in p.stderr.splitlines() if l.startswith('error: ') and name == 'every-wall']
    if 'panicked' in p.stderr or odd or not all(os.path.exists(o) for o in out.values()):
        fail(f"{name}: {odd[:4] or p.stderr[-500:]}")
    again = os.path.join(TMP, f'{name}-again.dxf')
    run([cmd('arch.inspect', {"walls": True})], file=out['dxf'], save=again)
    return name, {**{k: digest(v) for k, v in out.items()}, 'again': digest(again)}


with ThreadPoolExecutor(3) as pool:
    got = dict(pool.map(one, [*FILES, 'every-wall']))
if '--write' in sys.argv:
    rc, _, _, se = run([cmd('walltype.list', {})], expect_ok=False)
    if not was_refused(rc, se):
        fail("this version knows wall types: the digests come from the version before")
    with open(FIX, 'w') as f:
        json.dump(got, f, indent=1, sort_keys=True)
        f.write('\n')
    print(f"wrote {len(got)} houses")
    sys.exit(0)
want = json.load(open(FIX))
if set(want) != set(got):
    fail(f"the houses of the fixture: {sorted(want)}")
odd = [f"{n}.{k}" for n in want for k in want[n] if got[n].get(k) != want[n][k]]
if odd:
    fail(f"not as the version before made them: {odd}")
print(f"ok: {len(got)} houses, each as a drawing, opened and saved again, a plan, a 3D model and an IFC file")
print("PASS 10")
