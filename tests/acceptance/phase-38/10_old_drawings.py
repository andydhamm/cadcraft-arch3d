#!/usr/bin/env python3
# Houses that use none of this come out as before, to the byte (the real numbers in a drawing file to 6 decimals): the drawing, the plan as SVG, the 3D model and the IFC of the
# sample houses, the showcase houses and one house made here that has every kind of wall there was (split, glass, curved, of
# another height, with a finish, trim and cast face, two storeys, foundation, frame, dimensions, a section and an
# elevation). A drawing that the version before saved opens and is saved again the same. The digests in
# tests/fixtures/phase-38/old-drawings.json were written by the version before the phase (see its README).
# A stub fails: a field that every wall type now writes, a plan drawn in another order, a digest made by this version.
# To write them again: CADCRAFT_CLI=<the version before> python3 10_old_drawings.py --write
import hashlib, os, re, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from decimal import ROUND_HALF_EVEN, ROUND_HALF_UP, Decimal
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


def rounded(m):
    # First to 10 decimals, so that a value that is half of the last one goes the same way whatever its last digits are.
    v = Decimal(m.group().decode()).quantize(Decimal('1e-10'), ROUND_HALF_EVEN).quantize(Decimal('1e-6'), ROUND_HALF_UP)
    return b'%.6f' % abs(v) if v == 0 else str(v).encode()


REAL = re.compile(rb'-?\d+(?:\.\d+(?:[eE][-+]?\d+)?|[eE][-+]?\d+)')
TOLD = re.compile(rb'"(?:\\.|[^"\\])*"|' + REAL.pattern)
# The group codes of a DXF file whose value is a real number.
REALS = {*range(10, 60), *range(110, 150), *range(210, 240), *range(460, 470), *range(1010, 1060)}


def steady(data):
    """A drawing file with every real number rounded to 6 decimals: the last digits of a sine or a power can depend on the machine.
    Everything else stays as it is: names, handles, layers, order, whole numbers and text, also text with numbers in it.
    The house is JSON in lines cut to length, and where they are cut goes by the digits, so they are put together first."""
    lines, out, house = data.split(b'\r\n'), [], None
    for code, value in zip(lines[::2], lines[1::2]):
        n = int(code)
        if house is not None and n == 1:
            house.append(value)
            continue
        if house is not None:
            out.append(TOLD.sub(lambda m: m.group() if m.group().startswith(b'"') else rounded(m), b''.join(house)))
            house = None
        if n == 1 and value.startswith(b'{"version":'):
            out.append(code)
            house = [value]
            continue
        out += [code, REAL.sub(rounded, value) if n in REALS else value]
    if house is not None or len(lines) % 2 != 1 or lines[-1]:
        fail('a drawing file that does not end as one')
    return b'\r\n'.join(out)


def digest(path):
    data = open(path, 'rb').read()
    if path.endswith('.dxf'):
        data = steady(data)
    if path.endswith('.ifc'):
        # The time it was written is in its head.
        data = re.sub(rb"(?m)^FILE_NAME\([^\n]*$", b"", data, count=1)
    return hashlib.sha256(data).hexdigest()


def strokes(path):
    """A plan as its strokes: what each is, its look and its number of points, not where it stands. Phase 33 moves room labels that
    lay on each other, and a label is strokes like all else. Where walls and openings stand is held by the drawing, the model and the IFC file."""
    text = open(path, encoding='utf-8').read()
    found = re.findall(r'<(\w+)([^>]*?)(?: points="([^"]*)"| d="([^"]*)")[^>]*>', text)
    return hashlib.sha256('\n'.join(sorted(f"{tag}{look} {len((a or b).split())}" for tag, look, a, b in found)).encode()).hexdigest()


def one(name):
    out = {k: os.path.join(TMP, f'{name}.{k}') for k in ('glb', 'ifc', 'svg', 'dxf')}
    steps = [a for f in FILES.get(name, []) for a in ('--cmd-file', f)] + [a for c in (EVERY if name == 'every-wall' else []) for a in ('--cmd', c)]
    steps += [a for k in ('glb', 'ifc', 'svg') for a in ('--cmd', cmd('export', {"path": out[k]}))]
    # The showcase holds a picture of its own sheet: another graphics card makes other pixels, the software renderer the same.
    env = {**os.environ, 'CADCRAFT_RENDER_ADAPTER': 'fallback'}
    p = subprocess.run(cli_args('run') + ['--metric'] + steps + ['--save', out['dxf']], capture_output=True, text=True, timeout=600, env=env)
    # The samples name a catalog that is not here: what they place of it, and what they say of that, is left out in both.
    odd = [l for l in p.stderr.splitlines() if l.startswith('error: ') and name == 'every-wall']
    if 'panicked' in p.stderr or odd or not all(os.path.exists(o) for o in out.values()):
        fail(f"{name}: {odd[:4] or p.stderr[-500:]}")
    again = os.path.join(TMP, f'{name}-again.dxf')
    run([cmd('arch.inspect', {"walls": True})], file=out['dxf'], save=again)
    return name, {**{k: digest(v) for k, v in out.items()}, 'again': digest(again), **({'svg': strokes(out['svg'])} if name == 'showcase' else {})}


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
