#!/usr/bin/env python3
# The guide has a section on wall types, docs/arch3d/guide/sections/38-wall-types, done with the mouse: outside its setup the
# reader makes a type in the window, gives it to the four walls of a house and inserts a layer, and the walls follow. Its setup
# makes no type. It has at least 3 pictures, 3 interface steps and 3 expects and replays clean under the guide test (the
# picture rules included).
# A stub fails: no section, a type made in setup or by a typed command.
import os, subprocess
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-29', 'p29lib.inc')).read())

NAME = '38-wall-types'
PATH = os.path.join(SECTIONS, NAME, 'section.json')
if not os.path.isfile(PATH):
    fail(f"the guide has no section {NAME}")
steps = json.load(open(PATH))['steps']
if any(str(s.get('run', '')).startswith('walltype') for s in steps) or any('gap' in s for s in steps):
    fail("the types are made in the window and by no command")
count = lambda *keys: sum(1 for s in steps if not s.get('setup') and any(k in s for k in keys))
if count('shot') < 3 or count('expect') < 3 or count('label', 'plan', 'keyword') < 3:
    fail(f"{count('shot')} pictures, {count('expect')} expects, {count('label', 'plan', 'keyword')} interface steps: at least 3 of each")
for label in ('New', 'Give It to the Selected Walls', 'Insert After'):
    if not any(s.get('label') == label for s in steps):
        fail(f"the reader presses {label}")
p = subprocess.run(GUIDE_TEST + ['--', 'every_guide_section_follows_the_rules_and_replays_clean', '--exact'], cwd=ROOT,
                   capture_output=True, text=True, timeout=1400, env={**os.environ, 'CADCRAFT_GUIDE_ONLY': NAME})
if p.returncode != 0 or 'test result: ok. 1 passed' not in p.stdout + p.stderr:
    fail(f"the guide test must pass for {NAME}:\n" + (p.stdout + p.stderr)[-3000:])
print("PASS 11")
