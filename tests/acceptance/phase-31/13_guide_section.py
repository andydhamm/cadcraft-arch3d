#!/usr/bin/env python3
# The guide has a phase-31 section, docs/arch3d/guide/sections/35-types-and-marks/section.json (listed in the guide
# test's phase-31 sections), done with the interface: outside its setup the reader places a door or window by type
# (a mark typed in the tool or a type picked in the tool or the Library), makes a door or window schedule grouped by
# type, and turns on mark tags in the Floor Plan. It has >= 3 interface steps, >= 3 pictures and >= 3 expects; its
# setup does none of what it teaches (no type params, no grouped schedule, no mark tags); it replays clean under the
# guide test (phase 29's picture rules included); and replayed through the UI driver it really leaves a typed
# opening, a schedule whose rows are numbered by marks, and typeMark labels in the Floor Plan.
# A stub fails: no section, a section that types JSON or hides the work in setup, a schedule numbered D01, no tags.
# needs: p31-guide-section, p31-ui-types, p31-library-types, p31-cmd-type-params, p31-inspect-types, p31-schedule-type, p31-plan-tag-mark
import os, re, subprocess, shutil
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-29', 'p29lib.inc')).read())

NAME = '35-types-and-marks'
PATH = os.path.join(SECTIONS, NAME, 'section.json')
TYPE_PARAMS = ('mark', 'operation', 'leaves', 'leaf', 'projection', 'sashes', 'styleNumber', 'projectionDepth', 'sideAngle')
OPENING_CMDS = ('door', 'window', 'garagedoor', 'opening.edit')
MARK = re.compile(r'^(D\d{6}|W\d{5})$')
if not os.path.isfile(PATH):
    fail(f"the guide has no phase-31 section {NAME}/section.json (placing by type, the grouped schedule, mark tags)")
sec = json.load(open(PATH))

# 1. The section's own shape and setup.
steps, shots, expects, ui, placed_in_setup = [], 0, 0, 0, 0
for s in sec.get('steps', []):
    if not isinstance(s, dict):
        fail(f"{NAME}: a step is not an object: {s!r}")
    if 'gap' in s:
        fail(f"{NAME} holds a gap step")
    prm = s.get('params') if isinstance(s.get('params'), dict) else {}
    if s.get('setup') and 'run' in s:
        r = s['run']
        if r in OPENING_CMDS and any(k in prm for k in TYPE_PARAMS):
            fail(f"{NAME}: the setup runs {r} {json.dumps(prm)[:120]}: placing by type is what the section teaches")
        if r in ('schedule', 'schedule.edit') and 'group' in prm:
            fail(f"{NAME}: the setup groups a schedule by type, which the reader is to do")
        if r in ('planview', 'planview.edit') and isinstance(prm.get('labels'), dict) and 'marks' in prm['labels']:
            fail(f"{NAME}: the setup turns on mark tags, which the reader is to do")
        if r in ('door', 'window', 'garagedoor'):
            placed_in_setup += 1
    if 'expect' in s:
        expects += 1
        continue
    if 'shot' in s:
        shots += 1
        continue
    if not s.get('setup') and any(k in s for k in ('label', 'keyword', 'plan', 'click', 'drag', 'text')):
        ui += 1
    steps.append({k: v for k, v in s.items() if k not in ('say', 'caption', 'setup')})
if shots < 3 or expects < 3 or ui < 3:
    fail(f"{NAME}: {shots} pictures, {expects} expects and {ui} interface steps; the section has at least 3 of each")
print(f"ok: {NAME} has {shots} pictures, {expects} expects, {ui} interface steps; its setup teaches nothing")

# 2. The guide test replays it clean, picture rules included.
p = subprocess.run(GUIDE_TEST + ['--', 'every_guide_section_follows_the_rules_and_replays_clean', '--exact'], cwd=ROOT,
                   capture_output=True, text=True, timeout=850, env={**os.environ, 'CADCRAFT_GUIDE_ONLY': NAME})
if p.returncode != 0:
    fail(f"the guide test must pass for {NAME}:\n" + (p.stdout + p.stderr)[-3000:])
print(f"ok: the guide test replays {NAME} clean")

# 3. Replayed through the UI driver, it makes what it teaches.
steps += [{'run': 'arch.inspect', 'params': {'walls': True, 'levels': True, 'openings': True, 'cabinets': True, 'schedules': True}},
          {'run': 'arch.inspect', 'params': {'plan': 'Floor Plan'}}]
top = {k: sec[k] for k in ('measurement', 'launch', 'profile', 'host') if k in sec}
r, out, _ = ui_script(steps, timeout=850, **top)
all_ok(r, steps, 0, NAME)
insp, plan = ok(r, len(steps) - 2, NAME + ' arch.inspect'), ok(r, len(steps) - 1, NAME + ' plan')
shutil.rmtree(out, ignore_errors=True)
ops = [o for o in (insp.get('openings') or []) if isinstance(o, dict)]
new = [o for o in ops if int(str(o.get('id', 'o-1'))[1:] or -1) >= placed_in_setup]
DEFAULTS = {'D011101', 'D111101', 'D012101', 'D112101', 'W30201'}      # what a plain door or window tool click makes
typed = [o for o in new if MARK.match(str(o.get('mark') or '')) and o.get('mark') not in DEFAULTS]
if not typed:
    fail(f"{NAME}: the reader places a door or window of a chosen type; openings placed outside the setup: "
         f"{[(o.get('id'), o.get('style'), o.get('mark')) for o in new]}")
grouped = [s for s in (insp.get('schedules') or []) if isinstance(s, dict) and s.get('kind') in ('door', 'window')
           and s.get('rows') and all(isinstance(x, dict) and MARK.match(str(x.get('number') or '')) for x in s['rows'])]
if not grouped:
    fail(f"{NAME}: a door or window schedule grouped by type (rows numbered by marks): "
         f"{[(s.get('kind'), [x.get('number') for x in s.get('rows') or []]) for s in insp.get('schedules') or []]}")
labels = [l for l in ((plan or {}).get('plan') or {}).get('labels') or [] if isinstance(l, dict) and l.get('kind') == 'typeMark']
if not labels:
    fail(f"{NAME}: the Floor Plan shows typeMark labels after the section")
print(f"ok: {NAME} leaves {typed[0].get('mark')}, a schedule grouped by type and {len(labels)} mark tags")
print("PASS 13")
