# The guide drags: sections 02, 03, 07 and 14 hold a drag step, no section holds a gap, a section that still marks
# the below-ground camera as a gap is refused, and all the sections replay clean.
# needs: p28-guide-02-walls, p28-guide-03-doors, p28-guide-07-foundations, p28-guide-14-furniture, p28-guide-no-gaps
import os, subprocess
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p28lib.inc')).read())

folders = sorted(f for f in os.listdir(SECTIONS) if os.path.isfile(os.path.join(SECTIONS, f, 'section.json')))
if len(folders) < 28:
    fail('the guide has 28 sections, found ' + str(len(folders)))
secs = {f: json.load(open(os.path.join(SECTIONS, f, 'section.json'))) for f in folders}
gaps = [f + ': ' + str(st.get('gap'))[:120] for f in folders for st in secs[f].get('steps', []) if isinstance(st, dict) and 'gap' in st]
if gaps:
    fail('GAPS.md must be empty, these steps are still gaps:\n' + '\n'.join(gaps))
for prefix in ('02-', '03-', '07-', '14-'):
    f = [x for x in folders if x.startswith(prefix)]
    if len(f) != 1:
        fail('one section folder must start with ' + prefix)
    steps = [st for st in secs[f[0]].get('steps', []) if isinstance(st, dict)]
    drags = [st for st in steps if 'drag' in st and not st.get('setup')]
    if not drags or not all(st.get('say') for st in drags):
        fail(f[0] + ' must move its object with a drag step that has words for the reader')
    if prefix == '07-' and [st for st in steps if str(st.get('run')).split('.')[0] == 'camera' and not st.get('setup')]:
        fail(f[0] + ' must set the below-ground camera by dragging, not by a camera command')
    if prefix == '07-' and not [st for st in drags if isinstance(st.get('drag'), dict) and st['drag'].get('handle') == 'height']:
        fail(f[0] + ' must drag the camera height handle')
twin = small_section('A camera gap', [{'see': 'cb0', 'in': 'plan'}], tail=[
    {'run': 'camera', 'params': {'name': 'under', 'kind': 'orbit', 'azimuth': 35, 'elevation': -20, 'distance': 22, 'target': [12, 9, 0]},
     'say': 'Type this camera command.', 'gap': 'Left out: setting a camera below ground.'}])
passed, problems, log = guide_problems({'90-camera-gap': twin})
if passed or not problems.get('90-camera-gap'):
    fail('a section whose gap is the below-ground camera must now be refused by the guide test; its output was:\n' + log[-1500:])
p = subprocess.run(GUIDE_TEST, cwd=ROOT, capture_output=True, text=True, timeout=3000)
if p.returncode != 0:
    fail('the guide test must pass on the real sections:\n' + (p.stdout + p.stderr)[-3000:])
print('PASS')
