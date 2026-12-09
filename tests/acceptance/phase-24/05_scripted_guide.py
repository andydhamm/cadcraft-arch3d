# The scripted guide: every planned section exists, all sections replay clean under the README's rules, section 01
# no longer needs a typed command, and the builder turns sections into pages with their pictures and a gap list.
# needs: p24-guide-build, p24-guide-01-by-clicking, p24-guide-02-walls, p24-guide-03-doors, p24-guide-04-windows, p24-guide-05-rooms-and-labels, p24-guide-06-levels, p24-guide-07-foundations, p24-guide-08-roofs, p24-guide-09-ceilings, p24-guide-10-stairs, p24-guide-11-decks-and-railings, p24-guide-12-cabinets-and-countertops, p24-guide-13-fixtures-and-appliances, p24-guide-14-furniture, p24-guide-15-materials-and-finishes, p24-guide-16-electrical, p24-guide-17-framing, p24-guide-18-terrain-and-site, p24-guide-19-plants-and-site-objects, p24-guide-20-dimensions, p24-guide-21-elevations-and-sections, p24-guide-22-cameras-and-3d-views, p24-guide-23-sun-and-lighting, p24-guide-24-schedules, p24-guide-25-plan-views, p24-guide-26-layout-sheets, p24-guide-27-detect-walls-from-linework, p24-guide-28-workspaces-and-panels
import json, os, subprocess, sys, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p24lib.inc')).read())

ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
SECTIONS = os.path.join(ROOT, 'docs', 'arch3d', 'guide', 'sections')
WANT = ["01-first-floor-plan", "02-walls", "03-doors", "04-windows", "05-rooms-and-labels", "06-levels", "07-foundations", "08-roofs", "09-ceilings", "10-stairs", "11-decks-and-railings", "12-cabinets-and-countertops", "13-fixtures-and-appliances", "14-furniture", "15-materials-and-finishes", "16-electrical", "17-framing", "18-terrain-and-site", "19-plants-and-site-objects", "20-dimensions", "21-elevations-and-sections", "22-cameras-and-3d-views", "23-sun-and-lighting", "24-schedules", "25-plan-views", "26-layout-sheets", "27-detect-walls-from-linework", "28-workspaces-and-panels"]
have = sorted(d for d in os.listdir(SECTIONS) if os.path.isfile(os.path.join(SECTIONS, d, 'section.json')))
missing = [w for w in WANT if w not in have]
if missing:
    fail(f"{len(missing)} planned guide section(s) are not written yet: {', '.join(missing)}")
p = subprocess.run(['cargo', 'test', '-q', '-p', 'cadcraft-ui-egui', '--test', 'guide_sections'], cwd=ROOT, capture_output=True, text=True, timeout=700)
if p.returncode != 0:
    fail("the guide test (cargo test -p cadcraft-ui-egui --test guide_sections) fails:\n" + (p.stdout + p.stderr)[-2500:])
first = json.load(open(os.path.join(SECTIONS, '01-first-floor-plan', 'section.json')))
steps = first.get('steps', [])
gaps = [s for s in steps if isinstance(s, dict) and s.get('gap')]
if gaps:
    fail(f"section 01 still has {len(gaps)} gap(s); it closes the walls by clicking and makes the gable roof from the interface: {json.dumps(gaps[0])[:200]}")
labels = [s.get('label') for s in steps if isinstance(s, dict)]
for need in ('Gable End', 'Roof Automatic'):
    if need not in labels:
        fail(f"section 01 must click {need!r} (a label step)")
total_gaps = 0
shots = {}
for d in have:
    sec = json.load(open(os.path.join(SECTIONS, d, 'section.json')))
    total_gaps += sum(1 for s in sec.get('steps', []) if isinstance(s, dict) and s.get('gap'))
    shots[d] = [s['shot'] for s in sec.get('steps', []) if isinstance(s, dict) and 'shot' in s]
out = tempfile.mkdtemp()
ONLY = ['01-first-floor-plan', '02-walls', '03-doors']
tool = os.path.join(ROOT, 'tools', 'guide', 'build_guide.py')
p = subprocess.run([sys.executable, tool, '--out', out, '--only', ','.join(ONLY)], cwd=ROOT, capture_output=True, text=True, timeout=700)
if p.returncode != 0:
    fail("tools/guide/build_guide.py --out DIR --only a,b,c failed:\n" + (p.stdout + p.stderr)[-2000:])
index = os.path.join(out, 'index.html')
if not os.path.isfile(index):
    fail("the builder must write DIR/index.html")
html = open(index, encoding='utf-8').read()
for d in ONLY:
    title = json.load(open(os.path.join(SECTIONS, d, 'section.json')))['title']
    if title not in html:
        fail(f"index.html must show section {d}'s title {title!r}")
    if not os.path.isfile(os.path.join(out, d + '.md')):
        fail(f"the builder must write DIR/{d}.md")
    for s in shots[d]:
        pic = os.path.join(out, 'img', d, s + '.png')
        if not os.path.isfile(pic) or os.path.getsize(pic) < 2000:
            fail(f"the picture img/{d}/{s}.png is missing from the built guide")
        if f"img/{d}/{s}.png" not in html:
            fail(f"index.html must show img/{d}/{s}.png")
gaps_md = os.path.join(out, 'GAPS.md')
if not os.path.isfile(gaps_md):
    fail("the builder must write DIR/GAPS.md (every gap of every section, also of sections it did not render)")
listed = sum(1 for line in open(gaps_md, encoding='utf-8') if line.startswith('- '))
if listed != total_gaps:
    fail(f"GAPS.md must list every gap as one '- ' line: the sections hold {total_gaps}, it lists {listed}")
keep_artifact(index, 'phase-24-guide.html')
keep_artifact(gaps_md, 'phase-24-GAPS.md')
keep_artifact(os.path.join(out, 'img', '01-first-floor-plan', shots['01-first-floor-plan'][-1] + '.png'), 'phase-24-guide-first-plan.png')
print(f"ok: {len(have)} sections replay clean, {total_gaps} gaps listed, pages built for {len(ONLY)} sections")
print("PASS 05")
