# The rebuilt guide: every section passes the picture rules, no picture repeats the one before it, none carries
# leftover state, no gap.
# needs: every p29-guide-sections segment, p29-guide-rules-for-all
import os, re, subprocess, sys, tempfile, shutil
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
folders = sorted(f for f in os.listdir(SECTIONS) if os.path.isfile(os.path.join(SECTIONS, f, 'section.json')))
if len(folders) < 28:
    fail('the guide has 28 sections, found ' + str(len(folders)))
p = subprocess.run(GUIDE_TEST, cwd=ROOT, capture_output=True, text=True, timeout=5000)
if p.returncode != 0:
    fail('the guide test must pass on the real sections:' + chr(10) + (p.stdout + p.stderr)[-3000:])
GONE = {'18-terrain-and-site': ['site-set', 'volumes'], '20-dimensions': ['dims-inspect'], '26-layout-sheets': ['sheet-after'], '10-stairs': ['stair-numbers']}
KEPT = {'23-sun-and-lighting': ['look'], '15-materials-and-finishes': ['wall-inside-painted'], '12-cabinets-and-countertops': ['first-cabinet', 'countertop', 'backsplash']}
PREFIX = re.compile(r'^[A-Za-z0-9][A-Za-z0-9_-]*:\s')
BAD = ('no drawing open', 'invalid parameters', 'unknown command')
for folder in folders:
    sec = json.load(open(os.path.join(SECTIONS, folder, 'section.json')))
    steps, shots = [], []
    for s in sec.get('steps', []):
        if 'gap' in s:
            fail(folder + ' holds a gap step')
        if 'expect' in s:
            continue
        if 'shot' in s:
            if PREFIX.match(s.get('caption', '')):
                fail(folder + ': the caption of ' + s['shot'] + ' starts with a name and a colon: ' + s['caption'][:60])
            shots.append((len(steps), s))
            steps.append({'shot': s['shot'] + '.png'})
            continue
        steps.append({k: v for k, v in s.items() if k not in ('say', 'caption', 'setup')})
    names = [s['shot'] for _, s in shots]
    for g in GONE.get(folder, []):
        if g in names:
            fail(folder + ': the picture ' + g + ' showed nothing new and must be gone or replaced under another name')
    for k in KEPT.get(folder, []):
        if k not in names:
            fail(folder + ': the picture ' + k + ' must stay (checks read it)')
    top = {k: sec[k] for k in ('measurement', 'launch', 'profile', 'host') if k in sec}
    r, out, _ = ui_script(steps, timeout=850, render=True, **top)
    prev = None
    for i, s in shots:
        rep = ok(r, i, folder + ' picture ' + s['shot'])
        if not isinstance(rep, dict) or not rep.get('digest'):
            fail('a shot step must answer a digest: ' + json.dumps(rep)[:200])
        if rep.get('pointer') is not None:
            fail(folder + ': the pointer is in the picture ' + s['shot'])
        if rep.get('prompt') is not None and s.get('prompt') is not True:
            fail(folder + ': the picture ' + s['shot'] + ' is taken while the command ' + str(rep['prompt']) + ' still asks')
        for line in rep.get('history') or []:
            if any(b in line.lower() for b in BAD):
                fail(folder + ': the picture ' + s['shot'] + ' shows an error in the command history: ' + line[:120])
        if prev and prev[1] == rep['digest'] and s.get('same') is not True:
            fail(folder + ': the picture ' + s['shot'] + ' is pixel for pixel the picture before it (' + prev[0] + ')')
        prev = (s['shot'], rep['digest'])
    shutil.rmtree(out, ignore_errors=True)
out = tempfile.mkdtemp()
p = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'guide', 'build_guide.py'), '--out', out, '--no-render'],
                   cwd=ROOT, capture_output=True, text=True, timeout=900)
if p.returncode != 0 or not os.path.isfile(os.path.join(out, 'GAPS.md')):
    fail('build_guide.py --out DIR --no-render must write GAPS.md:' + chr(10) + (p.stdout + p.stderr)[-1500:])
keep_artifact(os.path.join(out, 'GAPS.md'), 'phase-29-GAPS.md')
gaps = len(re.findall(r'^\d+', open(os.path.join(out, 'GAPS.md')).read(), re.MULTILINE))
if gaps != 0:
    fail('the guide has ' + str(gaps) + ' gaps, expected none')
print('PASS')
