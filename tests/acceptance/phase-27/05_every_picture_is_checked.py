# Every picture is checked: all 28 sections replay clean under the new rules (a shot after a model change follows a
# see naming a changed object, or for a new view or sheet an expect that it is the open tab; no shot while a menu is
# open unless it says so); the 25 pictures the phase 26 guide got wrong are each shot after that proof; section 01
# expects its auto dimensions, section 15 paints a wall face by a click in the 3D view, 21 and 26 show their new views
# and sheet in the open layout tab; the guide test refuses a shot with no see, a see on an unchanged object and a shot
# with a menu open, and passes the same section done right; GAPS.md holds only left-out entries.
# needs: p27-guide-shot-rules, p27-see-plan-form, p27-guide-01-07-28, p27-guide-06-levels, p27-guide-15-materials, p27-guide-12-14-17, p27-guide-18-21-26, p27-guide-22-23
import os, subprocess, sys, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p27lib.inc')).read())

have = sorted(d for d in os.listdir(SECTIONS) if os.path.isfile(os.path.join(SECTIONS, d, 'section.json')))
if len(have) < 28:
    fail('the guide has 28 sections, ' + str(len(have)) + ' are present')


def steps_of(d):
    return [s for s in json.load(open(os.path.join(SECTIONS, d, 'section.json'))).get('steps', []) if isinstance(s, dict)]


def named(_, prefix):
    m = [x for x in have if x.startswith(prefix)]
    if len(m) != 1:
        fail('no single section folder starts with ' + prefix)
    return m[0]


RESHOT = {'01': ['window', 'finished-house'], '06': ['level-one-walls', 'back-to-ground'], '07': ['from-below', 'slab-foundation'],
          '12': ['first-cabinet', 'countertop', 'backsplash'], '14': ['bed-placed', 'bed-and-chair'], '15': ['floor-finish', 'moldings'],
          '17': ['deck-framed'], '18': ['contours'], '21': ['south-elevation', 'section-cut'], '22': ['front-camera', 'camera-reset', 'floor-overview'],
          '23': ['look', 'done'], '26': ['sheet-made'], '28': ['library-tab']}
# Operator 12-14: phase 29 (p29-guide-sections-j) removes 26's 'sheet-after' on purpose: no visible step preceded it.
LAYOUT = ('21', '26')
problems = []


def proof_before(steps, i):
    """The steps between the shot at i and the step that last changed the model before it (a label, plan, keyword, click,
    run, key or text step): what the section did to show its subject."""
    j = i - 1
    while j >= 0 and ('see' in steps[j] or 'expect' in steps[j] or 'inspect' in steps[j] or 'shot' in steps[j]
                      or str(steps[j].get('run', '')).endswith('.inspect') or 'scroll' in steps[j]):
        j -= 1
    return steps[j + 1:i]


for pre, shots in RESHOT.items():
    d = named(None, pre + '-')
    st = steps_of(d)
    for name in shots:
        idx = [i for i, s in enumerate(st) if s.get('shot') == name]
        if len(idx) != 1:
            problems.append(d + ' must keep its picture ' + repr(name))
            continue
        between = proof_before(st, idx[0])
        if pre in LAYOUT:
            if not any(isinstance(s.get('expect'), dict) and str(s['expect'].get('at', '')).startswith('/reply/layout') for s in between):
                problems.append(d + ': the picture ' + repr(name) + ' must follow an expect on ui.inspect /reply/layout (its view or sheet is the open tab)')
        elif pre == '28':
            if not any(isinstance(s.get('expect'), dict) for s in between):
                problems.append(d + ': the picture ' + repr(name) + ' must follow an expect on ui.inspect that the Library tab is shown')
        elif not any('see' in s for s in between):
            problems.append(d + ': the picture ' + repr(name) + ' must follow a see step naming its subject')
s01 = steps_of(named(None, '01-'))
if not any(isinstance(s.get('expect'), dict) and str(s['expect'].get('at', '')).startswith('/reply/autoDims') for s in s01):
    problems.append('01: the section must expect the auto dimensions it makes (an expect at /reply/autoDims)')
s15 = steps_of(named(None, '15-'))
clicks = [i for i, s in enumerate(s15) if s.get('click') is True and str(s.get('see', '')).startswith('wall/')]
if not clicks:
    problems.append('15: the section must paint a wall face by clicking it in the 3D view (a see step on a wall/ surface with "click": true)')
elif not any(isinstance(s.get('expect'), dict) and 'material' in json.dumps(s['expect']) for s in s15[clicks[0] + 1:]):
    problems.append('15: after the 3D click, an expect must name the material on that wall face')
if problems:
    fail(str(len(problems)) + ' re-shot picture problem(s): ' + '; '.join(problems[:8]))

p = subprocess.run(GUIDE_TEST, cwd=ROOT, capture_output=True, text=True, timeout=850)
if p.returncode != 0:
    fail('the guide test (cargo test -p cadcraft-ui-egui --test guide_sections) fails:' + chr(10) + (p.stdout + p.stderr)[-2500:])

SEE = [{'see': 'cb0', 'in': 'plan'}]
MENU = [{'label': 'Architecture', 'in': 'menu', 'say': 'Open the **Architecture** menu.'}]
cases = {'01-done-right': (small_section('Done right', SEE), None),
         '04-no-see': (small_section('No see', []), 'see'),
         '05-see-on-an-unchanged-wall': (small_section('An unchanged wall', [{'see': 'w0', 'in': 'plan'}]), 'see'),
         '06-menu-open': (small_section('A menu open', SEE, MENU + [{'shot': 'menu-open', 'caption': 'The Architecture menu is open.'}, {'key': 'Escape'}]), 'menu'),
         '08-menu-shown': (small_section('A menu shown', SEE, MENU + [{'shot': 'menu-shown', 'caption': 'The Architecture menu lists its tools.', 'menu': True},
                                                                      {'key': 'Escape'}]), None)}
passed, mine, text = guide_problems({f: s for f, (s, _) in cases.items()})
if passed:
    fail('with CADCRAFT_GUIDE_SECTIONS set to a folder holding faulty sections the guide test must fail, it passed:' + chr(10) + text[-1200:])
for folder, (_, word) in cases.items():
    if word is None and mine[folder]:
        fail('the section ' + folder + ' must replay clean, the guide test reports: ' + ' | '.join(mine[folder])[:900])
    if word is not None and not any(word in l.lower() for l in mine[folder]):
        fail('the guide test must refuse ' + folder + ' with a problem that says ' + repr(word) + ', it reports: ' + (' | '.join(mine[folder])[:900] or 'nothing for that folder'))

LEFT_OUT = ('file dialog', 'final render', 'below ground')
gaps = [(d, str(s['gap'])) for d in have for s in steps_of(d) if s.get('gap')]
off = [(d, g) for d, g in gaps if not any(k in g.lower() for k in LEFT_OUT)]
if off:
    fail(str(len(off)) + ' gap(s) are not on the left-out list, first: ' + off[0][0] + ': ' + off[0][1][:200])
out = tempfile.mkdtemp()
p = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'guide', 'build_guide.py'), '--out', out, '--no-render'], cwd=ROOT,
                   capture_output=True, text=True, timeout=600)
if p.returncode != 0 or not os.path.isfile(os.path.join(out, 'GAPS.md')):
    fail('tools/guide/build_guide.py --out DIR --no-render must write GAPS.md:' + chr(10) + (p.stdout + p.stderr)[-1500:])
keep_artifact(os.path.join(out, 'GAPS.md'), 'phase-27-GAPS.md')
print('ok: ' + str(len(have)) + ' sections replay clean under the picture rules, ' + str(sum(len(v) for v in RESHOT.values()))
      + ' re-shot pictures follow their proof, the rules refuse three faulty sections, ' + str(len(gaps)) + ' left-out gap(s)')
print('PASS 05')
