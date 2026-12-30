#!/usr/bin/env python3
# The guide has a phase-33 section, docs/arch3d/guide/sections/38-framing-count-and-changes/section.json (in the guide test's
# LATER_SECTIONS), done with the interface: outside its setup the reader places the framing table, moves a stud by picking it, and takes
# the change back. At least 3 pictures, 3 expects and 3 interface steps; the setup does none of what it teaches; it replays
# clean; and replayed without its last reset it leaves a framing table and one changed stud.
# A stub fails: no section, one that types JSON or hides the work in its setup.
# needs: p33-guide-section
import os, re, subprocess, shutil
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-29', 'p29lib.inc')).read())

NAME = '38-framing-count-and-changes'
PATH = os.path.join(SECTIONS, NAME, 'section.json')
TAUGHT = ('schedule', 'member', 'member.edit', 'member.delete', 'framing.reset')
if not os.path.isfile(PATH):
    fail(f"the guide has no phase-33 section {NAME}/section.json")
sec = json.load(open(PATH))
steps, shots, expects, ui = [], 0, 0, 0
for s in sec.get('steps', []):
    if not isinstance(s, dict) or 'gap' in s:
        fail(f"{NAME}: no step, or a gap: {s!r}")
    if s.get('run') in TAUGHT:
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
if shots < 3 or expects < 3 or ui < 3:
    fail(f"{NAME}: {shots} pictures, {expects} expects and {ui} interface steps; at least 3 of each")
print(f"ok: {NAME} has {shots} pictures, {expects} expects, {ui} interface steps")

# 2. The guide test replays it clean, picture rules included.
p = subprocess.run(GUIDE_TEST + ['--', 'every_guide_section_follows_the_rules_and_replays_clean', '--exact'], cwd=ROOT,
                   capture_output=True, text=True, timeout=850, env={**os.environ, 'CADCRAFT_GUIDE_ONLY': NAME})
if p.returncode != 0:
    fail(f"the guide test must pass for {NAME}:\n" + (p.stdout + p.stderr)[-3000:])
print(f"ok: the guide test replays {NAME} clean")

# 3. Up to the reset it leaves what it teaches; the whole of it leaves the frame as laid out.
ASK = [{'run': 'arch.inspect', 'params': {'framing': True, 'members': True, 'schedules': True}}]
resets = [i for i, s in enumerate(steps) if str(s.get('keyword', '')).lower() == 'reset']
if not resets:
    fail(f"{NAME}: the reader clicks Reset in the command line")
top = {k: sec[k] for k in ('measurement', 'launch', 'profile', 'host') if k in sec}


def after(part):
    r, out, _ = ui_script(part + ASK, timeout=850, **top)
    all_ok(r, part + ASK, 0, NAME)
    shutil.rmtree(out, ignore_errors=True)
    return ok(r, len(part), NAME + ' arch.inspect')


def changed(insp):
    return [m for m in insp['framing']['memberList'] if m.get('edited')]


before, end = after(steps[:resets[0]]), after(steps)
if len(changed(before)) != 1 or changed(before)[0]['role'] != 'stud':
    fail(f"{NAME}: before the reset one stud is changed: {changed(before)}")
if changed(end):
    fail(f"{NAME}: after it none is: {changed(end)}")
if not [s for s in end.get('schedules') or [] if s.get('kind') == 'framing' and s.get('rows')]:
    fail(f"{NAME}: the drawing has a framing table")
print("PASS 10")
