#!/usr/bin/env python3
# The guide has a phase-34 section, docs/arch3d/guide/sections/39-roof-trusses/section.json (in the guide test's LATER_SECTIONS), done
# with the interface: outside its setup the reader turns the trusses of a roof on by picking it, looks at them in 3D and in the
# framing plan, and takes one out. At least 3 pictures, 3 expects and 3 interface steps; it replays clean and leaves trusses, one fewer
# than were laid out.
# A stub fails: no section, one that types JSON or hides the work in its setup.
# needs: p34-guide-section
import os, subprocess, shutil
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-29', 'p29lib.inc')).read())

NAME = '39-roof-trusses'
PATH = os.path.join(SECTIONS, NAME, 'section.json')
if not os.path.isfile(PATH):
    fail(f"the guide has no phase-34 section {NAME}/section.json")
sec = json.load(open(PATH))
steps, shots, expects, ui = [], 0, 0, 0
for s in sec.get('steps', []):
    if not isinstance(s, dict) or 'gap' in s:
        fail(f"{NAME}: no step, or a gap: {s!r}")
    if s.get('run') in ('roof.framing', 'member', 'member.edit', 'member.delete', 'framing.reset'):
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
p = subprocess.run(GUIDE_TEST + ['--', 'every_guide_section_follows_the_rules_and_replays_clean', '--exact'], cwd=ROOT,
                   capture_output=True, text=True, timeout=850, env={**os.environ, 'CADCRAFT_GUIDE_ONLY': NAME})
if p.returncode != 0:
    fail(f"the guide test must pass for {NAME}:\n" + (p.stdout + p.stderr)[-3000:])
ASK = [{'run': 'arch.inspect', 'params': {'framing': True, 'members': True}}]
top = {k: sec[k] for k in ('measurement', 'launch', 'profile', 'host') if k in sec}
r, out, _ = ui_script(steps + ASK, timeout=850, **top)
all_ok(r, steps + ASK, 0, NAME)
shutil.rmtree(out, ignore_errors=True)
f = ok(r, len(steps), NAME + ' arch.inspect')['framing']
at = sorted(t['at'][0] for t in f.get('trusses') or [])
gaps = [b - a for a, b in zip(at, at[1:])]
if len(at) < 5 or max(gaps) < 1.8 * min(gaps):
    fail(f"{NAME}: it ends with trusses and one of them taken out: {at}")
print("PASS 08")
