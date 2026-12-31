#!/usr/bin/env python3
# The guide has a phase-35 section, docs/arch3d/guide/sections/40-edit-toolbar/section.json (in the guide test's LATER_SECTIONS), done with
# the interface: outside its setup the reader selects two doors that touch, sets their swing and joins them from the edit toolbar, and centres
# a door in its wall. At least 3 pictures, 3 expects and 5 interface steps; it replays clean and leaves a double door and a door in the
# middle of its wall.
# A stub fails: no section, one that types JSON or hides the work in its setup.
# needs: p35-guide-section
import os, subprocess, shutil
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-29', 'p29lib.inc')).read())

NAME = '40-edit-toolbar'
PATH = os.path.join(SECTIONS, NAME, 'section.json')
if not os.path.isfile(PATH):
    fail(f"the guide has no phase-35 section {NAME}/section.json")
sec = json.load(open(PATH))
steps, shots, expects, ui = [], 0, 0, 0
for s in sec.get('steps', []):
    if not isinstance(s, dict) or 'gap' in s:
        fail(f"{NAME}: no step, or a gap: {s!r}")
    if s.get('run') in ('opening.edit', 'opening.join', 'opening.center', 'arch.each', 'arch.like', 'select'):
        fail(f"{NAME}: {s['run']} is what the reader is to do by mouse, not a step that runs it")
    if 'expect' in s:
        expects += 1
        continue
    if 'shot' in s:
        shots += 1
        continue
    if not s.get('setup') and any(k in s for k in ('label', 'keyword', 'plan', 'click', 'drag', 'text')):
        ui += 1
    steps.append({k: v for k, v in s.items() if k not in ('say', 'caption', 'setup')})
if shots < 3 or expects < 3 or ui < 5:
    fail(f"{NAME}: {shots} pictures, {expects} expects and {ui} interface steps; at least 3, 3 and 5")
p = subprocess.run(GUIDE_TEST + ['--', 'every_guide_section_follows_the_rules_and_replays_clean', '--exact'], cwd=ROOT,
                   capture_output=True, text=True, timeout=850, env={**os.environ, 'CADCRAFT_GUIDE_ONLY': NAME})
if p.returncode != 0:
    fail(f"the guide test must pass for {NAME}:\n" + (p.stdout + p.stderr)[-3000:])
ASK = [{'run': 'arch.inspect', 'params': {'openings': True, 'walls': True}}]
top = {k: sec[k] for k in ('measurement', 'launch', 'profile', 'host') if k in sec}
r, out, _ = ui_script(steps + ASK, timeout=850, **top)
all_ok(r, steps + ASK, 0, NAME)
shutil.rmtree(out, ignore_errors=True)
rep = ok(r, len(steps), NAME + ' arch.inspect')
walls = {w['id']: w for w in rep['walls']}


def middle(o):
    w = walls[o['wall']]
    return abs(o['offset'] - ((w['end'][0] - w['start'][0]) ** 2 + (w['end'][1] - w['start'][1]) ** 2) ** 0.5 / 2) < 1e-3


doors = [o for o in rep['openings'] if o['kind'] == 'door']
if not any(o['leaves'] == 2 for o in doors) or not any(middle(o) for o in doors):
    fail(f"{NAME}: it ends with a double door and a door in the middle of its wall: {[(o['id'], o['leaves'], o['offset']) for o in doors]}")
print("PASS 10")
