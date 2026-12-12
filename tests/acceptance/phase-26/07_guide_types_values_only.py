# The guide after this phase: no section types a choice (a keyword, a level number at Show Level, a library id, a
# surface id, JSON); the three pictures that showed nothing follow a see step; every section replays clean; the
# guide test itself refuses a typed keyword, typed JSON, a typed surface id, a typed library id and a see step
# on something hidden, and passes the same section done by clicks; GAPS.md holds only left-out entries.
# needs: p26-guide-text-rule
import json, os, re, subprocess, sys, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p26lib.inc')).read())

ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
SECTIONS = os.path.join(ROOT, 'docs', 'arch3d', 'guide', 'sections')
have = sorted(d for d in os.listdir(SECTIONS) if os.path.isfile(os.path.join(SECTIONS, d, 'section.json')))
if len(have) < 28:
    fail('the guide has 28 sections, ' + str(len(have)) + ' are present')
cat = json.load(open(os.path.join(ROOT, 'assets', 'library', 'sample', 'catalog.json')))
items = cat if isinstance(cat, list) else cat.get('items', [])
IDS = set(str(i.get('id')) for i in items if isinstance(i, dict))
if 'material-oak' not in IDS:
    fail('the sample catalog must list material-oak')
DENY = {'04-windows': ['grille'], '12-cabinets-and-countertops': ['base', 'wall', 'tall'],
        '13-fixtures-and-appliances': ['sink', 'lavatory', 'toilet', 'bathtub', 'shower', 'range', 'refrigerator', 'dishwasher'],
        '15-materials-and-finishes': ['component', 'object', 'room', 'floor', 'plan', 'material'],
        '23-sun-and-lighting': ['save', 'lights', 'backdrop', 'date', 'time', 'now', 'noon', 'sun', 'sky', 'exposure']}
SURFACE = re.compile(r'[a-z]+/[a-z]+[0-9]+(/[a-z0-9-]+)?')
OBJECT = re.compile(r'(w|o|r|rf|st|rl|cb|fx|f|tr|sf|fd|ct|bs|ml|lf|e|v)[0-9]+')


def steps_of(d):
    return [s for s in json.load(open(os.path.join(SECTIONS, d, 'section.json'))).get('steps', []) if isinstance(s, dict)]


def tool_before(steps, i):
    for s in reversed(steps[:i]):
        if 'label' in s or 'keyword' in s or 'plan' in s:
            return str(s.get('label', s.get('keyword', '')))
    return ''


bad, texts = [], 0
for d in have:
    steps = steps_of(d)
    for i, s in enumerate(steps):
        if 'text' not in s:
            continue
        texts += 1
        t = str(s['text']).strip()
        try:
            parsed = json.loads(t)
        except ValueError:
            parsed = None
        if isinstance(parsed, (dict, list, str)):
            bad.append(d + ' step ' + str(i) + ' types JSON: ' + t)
        elif t in IDS or t.startswith('item:') or t.startswith('finish:'):
            bad.append(d + ' step ' + str(i) + ' types a library id: ' + t)
        elif SURFACE.fullmatch(t) or OBJECT.fullmatch(t):
            bad.append(d + ' step ' + str(i) + ' types an object or surface id: ' + t)
        elif t.lower() in DENY.get(d, []):
            bad.append(d + ' step ' + str(i) + ' types the choice ' + t + ' instead of clicking it')
        elif d == '06-levels' and tool_before(steps, i) == 'Show Level':
            bad.append(d + ' step ' + str(i) + ' types ' + t + ' at Show Level instead of clicking the level name')
if bad:
    fail(str(len(bad)) + ' text step(s) type a choice, not a value: ' + '; '.join(bad[:6]))


def shot_follows_see(d, name, prefix):
    steps = steps_of(d)
    idx = [i for i, s in enumerate(steps) if s.get('shot') == name]
    if len(idx) != 1:
        fail(d + ' must keep its picture ' + repr(name))
    i = idx[0] - 1
    while i >= 0 and ('expect' in steps[i] or 'inspect' in steps[i] or str(steps[i].get('run', '')).endswith('.inspect')):
        i -= 1
    if i < 0 or 'see' not in steps[i] or not str(steps[i]['see']).startswith(prefix):
        fail(d + ': the picture ' + repr(name) + ' must follow a see step naming its subject (a target starting with ' + repr(prefix)
             + '), the step before it is ' + json.dumps(steps[i] if i >= 0 else None)[:200])


shot_follows_see('09-ceilings', 'tray', 'tr')
shot_follows_see('15-materials-and-finishes', 'wall-painted', 'wall/')
shot_follows_see('15-materials-and-finishes', 'floor-finish', 'room/')
s15 = steps_of('15-materials-and-finishes')
if any(s.get('label') == 'Room' for s in s15):
    fail('section 15 must drop its Room click and Escape, which do nothing for the reader')
if sum(1 for s in s15 if isinstance(s.get('expect'), dict) and 'material-oak' in str(s['expect'].get('equals', s['expect'].get('contains', '')))) < 2:
    fail('section 15 must expect the oak on the painted wall face and on the room floor (two expect steps naming material-oak)')
if not any('Oak' == s.get('label') for s in s15):
    fail('section 15 must take the oak by a click on the Oak tile of the Library')

TEST = ['cargo', 'test', '-q', '-p', 'cadcraft-ui-egui', '--test', 'guide_sections']
p = subprocess.run(TEST, cwd=ROOT, capture_output=True, text=True, timeout=800)
if p.returncode != 0:
    fail('the guide test (cargo test -p cadcraft-ui-egui --test guide_sections) fails:' + chr(10) + (p.stdout + p.stderr)[-2500:])

# the rules can fail: the same small section done by clicks, and five ways of doing it wrong
WALLS26 = {'points': [[8, 5], [16, 5], [16, 13], [8, 13]], 'closed': True, 'thickness': 0.2, 'exterior': True}


def section(title, middle, extra=None):
    steps = [
        {'run': 'home.new', 'setup': True}, {'key': 'Escape', 'setup': True}, {'key': 'Escape', 'setup': True},
        {'run': 'wall', 'params': WALLS26, 'setup': True}, {'run': 'roomdetect', 'params': {}, 'setup': True},
        {'shot': 'start', 'caption': 'The square house before the cabinet is placed.'},
        {'label': 'Cabinet', 'say': 'In the Kitchen and Bath group, click **Cabinet**.'},
        {'inspect': True},
        {'expect': {'at': '/reply/session/running', 'equals': 'cabinet'}},
    ] + middle + [
        {'plan': [12, 12.8], 'say': 'Click against the north wall to place the cabinet.'},
        {'run': 'arch.inspect', 'params': {'cabinets': True}},
        {'expect': {'at': '/reply/cabinets', 'minLen': 1}},
    ] + (extra or []) + [
        # phase 27 (contract 9a): a shot after a model change needs a see of a changed object since the previous shot
        {'see': 'cb0', 'in': 'plan'},
        {'shot': 'placed', 'caption': 'The base cabinet stands against the north wall.'},
        {'run': 'arch.inspect', 'params': {'walls': True}},
        {'expect': {'at': '/reply/walls', 'len': 4}},
        {'shot': 'walls', 'caption': 'The four walls of the house are unchanged.'},
    ]
    return {'title': title, 'summary': 'Place one base cabinet against the north wall of a square house, choosing its kind in the command line.',
            'reference': 'Chief Architect X18 Reference Manual: Cabinets (CHIEF-REFERENCE.md section 6)',
            'start': 'An 8 m square house with one detected room.', 'measurement': 'metric', 'steps': steps}


CLICK = [{'keyword': 'Base', 'say': 'Click **Base** in the command line.'}]


def typed(t):
    return [{'text': t, 'say': 'Type the answer, then press Enter.'}, {'key': 'Enter'}]


CASES = [('01-by-clicks', section('By clicks', CLICK), None),
         ('02-typed-choice', section('A typed choice', typed('Base')), ['keyword']),
         ('03-typed-braces', section('Typed braces', typed(json.dumps({'kind': 'base'}))), ['json']),
         ('04-typed-surface', section('A typed surface', typed('room/r0/floor')), ['object or surface id']),
         ('05-typed-item', section('A typed item', typed('material-oak')), ['library']),
         ('06-hidden-floor', section('A hidden floor', CLICK, [{'see': 'room/r0/floor'}]), ['not visible'])]
tmp = tempfile.mkdtemp()
for folder, sec, _ in CASES:
    os.makedirs(os.path.join(tmp, folder))
    json.dump(sec, open(os.path.join(tmp, folder, 'section.json'), 'w'), indent=1)
p = subprocess.run(TEST + ['--', 'every_guide_section_follows_the_rules_and_replays_clean', '--exact', '--nocapture'], cwd=ROOT, capture_output=True,
                   text=True, timeout=800, env=dict(os.environ, CADCRAFT_GUIDE_SECTIONS=tmp))
text = p.stdout + p.stderr
lines = [l.strip() for l in text.splitlines()]
if p.returncode == 0:
    fail('with CADCRAFT_GUIDE_SECTIONS set to a folder of five faulty sections the guide test must fail, it passed:' + chr(10) + text[-1200:])
for folder, _, words in CASES:
    mine = [l for l in lines if l.startswith(folder + ':')]
    if words is None:
        if mine:
            fail('the section done by clicks (a keyword step for Base) must replay clean under CADCRAFT_GUIDE_SECTIONS, the test reports: ' + ' | '.join(mine)[:900])
    elif not any(w in l.lower() for l in mine for w in words):
        fail('the guide test must refuse the section ' + folder + ' with a problem that says ' + repr(words[0]) + ', it reports: '
             + (' | '.join(mine)[:900] or 'nothing for that folder'))

LEFT_OUT = ('file dialog', 'final render', 'below ground')
gaps = [(d, str(s['gap'])) for d in have for s in steps_of(d) if s.get('gap')]
off = [(d, g) for d, g in gaps if not any(k in g.lower() for k in LEFT_OUT)]
if off:
    fail(str(len(off)) + ' gap(s) are not on the left-out list, first: ' + off[0][0] + ': ' + off[0][1][:200])
if len(gaps) > 6:
    fail('at most 6 left-out gaps may remain in the whole guide, there are ' + str(len(gaps)))
out = tempfile.mkdtemp()
p = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'guide', 'build_guide.py'), '--out', out, '--no-render'], cwd=ROOT,
                   capture_output=True, text=True, timeout=300)
if p.returncode != 0 or not os.path.isfile(os.path.join(out, 'GAPS.md')):
    fail('tools/guide/build_guide.py --out DIR --no-render must write GAPS.md:' + chr(10) + (p.stdout + p.stderr)[-1500:])
keep_artifact(os.path.join(out, 'GAPS.md'), 'phase-26-GAPS.md')
print('ok: ' + str(len(have)) + ' sections replay clean, ' + str(texts) + ' text steps all type values, three pictures follow a see step, the rules refuse five faulty sections, '
      + str(len(gaps)) + ' left-out gap(s)')
print('PASS 07')
