# The guide after this phase: every section replays clean and the only steps still typed as a command are the ones
# on the short "left out" list in the guide's README.
# needs: p25-guide-gap-rule
import json, os, subprocess, sys, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p25lib.inc')).read())

ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
SECTIONS = os.path.join(ROOT, 'docs', 'arch3d', 'guide', 'sections')
have = sorted(d for d in os.listdir(SECTIONS) if os.path.isfile(os.path.join(SECTIONS, d, 'section.json')))
if len(have) < 28:
    fail(f"the guide has 28 sections, {len(have)} are present")
p = subprocess.run(['cargo', 'test', '-q', '-p', 'cadcraft-ui-egui', '--test', 'guide_sections'], cwd=ROOT, capture_output=True, text=True, timeout=800)
if p.returncode != 0:
    fail("the guide test (cargo test -p cadcraft-ui-egui --test guide_sections) fails:\n" + (p.stdout + p.stderr)[-2500:])
LEFT_OUT = ('file dialog', 'final render', 'below ground')
gaps = []
for d in have:
    for s in json.load(open(os.path.join(SECTIONS, d, 'section.json'))).get('steps', []):
        if isinstance(s, dict) and s.get('gap'):
            gaps.append((d, str(s['gap'])))
bad = [(d, g) for d, g in gaps if not any(k in g.lower() for k in LEFT_OUT)]
if bad:
    fail(f"{len(bad)} step(s) are still typed as a command for a reason that is not on the left-out list "
         f"(a file dialog, a final render, a camera below ground), first: {bad[0][0]}: {bad[0][1][:200]}")
if len(gaps) > 6:
    fail(f"at most 6 left-out gaps may remain in the whole guide, there are {len(gaps)}")
out = tempfile.mkdtemp()
p = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'guide', 'build_guide.py'), '--out', out, '--no-render'], cwd=ROOT,
                   capture_output=True, text=True, timeout=300)
if p.returncode != 0 or not os.path.isfile(os.path.join(out, 'GAPS.md')):
    fail("tools/guide/build_guide.py --out DIR --no-render must write GAPS.md:\n" + (p.stdout + p.stderr)[-1500:])
keep_artifact(os.path.join(out, 'GAPS.md'), 'phase-25-GAPS.md')
print(f"ok: {len(have)} sections replay clean; {len(gaps)} left-out gap(s) remain")
print("PASS 07")
