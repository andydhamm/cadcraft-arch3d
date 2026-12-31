#!/usr/bin/env python3
# The guide has a phase-36 section, docs/arch3d/guide/sections/41-project-browser-and-toolbars/section.json (in the guide test's
# LATER_SECTIONS), done with the interface: outside its setup the reader opens the Project Browser, opens a view from it, renames one, pins one,
# drags an elevation onto the open sheet, and makes a bar of tools in Customize Toolbars. At least 4 pictures, 4 expects and 8 interface steps;
# it replays clean, and at the end something is pinned, a sheet has a view more than its setup gave it, and an own bar with at least two buttons shows.
# A stub fails: no section, one that types the commands, one that hides the work in its setup.
# needs: p36-guide-section
import os, subprocess, shutil
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36ui.inc')).read())

NAME = '41-project-browser-and-toolbars'
PATH = os.path.join(SECTIONS, NAME, 'section.json')
if not os.path.isfile(PATH):
    fail(f"the guide has no phase-36 section {NAME}/section.json")
sec = json.load(open(PATH))
steps, shots, expects, ui, made_ready = [], 0, 0, 0, 0
for s in sec.get('steps', []):
    if not isinstance(s, dict) or 'gap' in s:
        fail(f"{NAME}: no step, or a gap: {s!r}")
    if not s.get('setup') and (str(s.get('run', '')).startswith(('project.', 'ui.toolbars', 'planview', 'view.edit', 'sheet.edit'))):
        fail(f"{NAME}: {s['run']} is what the reader is to do by mouse, not a step that runs it")
    if 'expect' in s:
        expects += 1
        continue
    if 'shot' in s:
        shots += 1
        continue
    if not s.get('setup') and any(k in s for k in ('label', 'keyword', 'plan', 'click', 'drag', 'text', 'key')):
        ui += 1
    steps.append({k: v for k, v in s.items() if k not in ('say', 'caption', 'setup')})
    if s.get('setup'):
        made_ready = len(steps)
if shots < 4 or expects < 4 or ui < 8:
    fail(f"{NAME}: {shots} pictures, {expects} expects and {ui} interface steps; at least 4, 4 and 8")
p = subprocess.run(GUIDE_TEST + ['--', 'every_guide_section_follows_the_rules_and_replays_clean', '--exact'], cwd=ROOT,
                   capture_output=True, text=True, timeout=850, env={**os.environ, 'CADCRAFT_GUIDE_ONLY': NAME})
if p.returncode != 0:
    fail(f"the guide test must pass for {NAME}:\n" + (p.stdout + p.stderr)[-3000:])
ASK = [PB_LIST, R('arch.inspect', sheets=True), INSPECT]
top = {k: sec[k] for k in ('measurement', 'launch', 'profile', 'host') if k in sec}
steps[made_ready:made_ready] = ASK
r, out, _ = ui_script(steps + ASK, timeout=850, **top)
all_ok(r, steps + ASK, 0, NAME)
shutil.rmtree(out, ignore_errors=True)


def on_sheets(i):
    return sum(len(x['views']) for x in ok(r, i, NAME)['sheets'])


n = len(steps)
if on_sheets(n + 1) <= on_sheets(made_ready + 1):
    fail(f"{NAME}: a view was put on a sheet by the reader")
was, now = ({x['item']: x for x in ok(r, i, NAME)['items']} for i in (made_ready, n))
if not any(x['pinned'] for x in now.values()) or not [k for k in now if k in was and now[k]['name'] != was[k]['name']] + [k for k in now if k not in was]:
    fail(f"{NAME}: something is pinned and something has another name at the end")
bars = ok(r, n + 2, NAME).get('toolbars') or []
if not any(not b['program'] and len(b['buttons']) >= 2 for b in bars):
    fail(f"{NAME}: an own bar with two buttons shows at the end")
print("PASS 10")
