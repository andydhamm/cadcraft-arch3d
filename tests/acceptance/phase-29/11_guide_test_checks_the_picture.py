# The guide test refuses faulty pictures (each rule by a faulty sample and the same done right); the driver
# takes the pointer off before a shot and runs quiet steps.
# needs: p29-driver-pictures, p29-guide-picture-rules, p29-guide-rules-for-all, p29-fix-shot-panel-rects
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
PLAN = [{'see': 'cb0', 'in': 'plan'}]
CUT = [{'label': 'Cutaway', 'say': 'Tick **Cutaway** above the 3D view.'}, {'see': 'cb0'}]
CAB = {'label': 'Cabinet', 'say': 'Click **Cabinet** again.'}


def sec(title, middle, tail=None, setup=None):
    s = small_section(title, middle, tail)
    s['rules'] = 29
    if setup:
        s['steps'] = s['steps'][:5] + setup + s['steps'][5:]
    return s


def look(ev):
    return [{'run': 'look', 'params': {'exposure': {'ev100': ev}}, 'setup': True}]


def levels(keep):
    """A sound two-level section: the second level shown (keepView: the plan view stays on level 1, the level tab
    must then say so), its four walls drawn by clicks, then level 1 shown again. Rules 29 judge every picture."""
    show = {'level': 1, 'keepView': True} if keep else {'level': 1}
    corners = [[9, 6], [15, 6], [15, 12], [9, 12], [9, 6]]
    say = ['Click the south-west corner.', 'Click the south-east corner.', 'Click the north-east corner.',
           'Click the north-west corner.', 'Click the first corner again to close the walls.']
    steps = [{'run': 'home.new', 'setup': True}, {'key': 'Escape', 'setup': True}, {'key': 'Escape', 'setup': True},
             {'run': 'wall', 'params': WALLS27, 'setup': True}, {'label': 'Level', 'setup': True}, {'key': 'Enter', 'setup': True},
             {'run': 'level.show', 'params': show, 'setup': True},
             {'shot': 'upper', 'caption': 'The plan shows the empty second level.'},
             {'label': 'Wall', 'say': 'Click **Wall** to draw the walls of the second level.'}]
    steps += [{'plan': c, 'say': t} for c, t in zip(corners, say)]
    steps += [{'key': 'Escape'}, {'key': 'Escape'},
              {'run': 'arch.inspect', 'params': {'walls': True}},
              {'expect': {'at': '/reply/walls', 'len': 8}},
              {'see': 'w4', 'in': 'plan'},
              {'shot': 'walls', 'caption': 'The second level has its own four walls, inside the ground floor ones.'},
              {'label': 'Show Level', 'say': 'Click **Show Level**.'},
              {'keyword': 'Level 1', 'say': 'Click **Level 1** in the command line to show the ground level again.'},
              {'run': 'arch.inspect', 'params': {'plan': True}},
              {'expect': {'at': '/reply/plan/level', 'equals': 0}},
              {'inspect': True},
              {'expect': {'at': '/reply/workspaceView/planLevel', 'equals': 0}},
              {'see': 'w0', 'in': 'plan'},
              {'shot': 'ground', 'caption': 'The plan shows the ground level again.'}]
    return {'title': 'Levels kept view' if keep else 'Levels', 'summary': 'Show the second level of a square house and draw a smaller room on it.',
            'rules': 29, 'reference': 'Chief Architect X18 Reference Manual: Multiple Floors (CHIEF-REFERENCE.md)',
            'start': 'An 8 m square house with a second level.', 'measurement': 'metric', 'steps': steps}


def sec3d(title, middle, setup=None):
    """A sound section seen in 3D: the cabinet at the spot guide section 12 uses, flush with the north wall's inside
    face, so the 3D see after Cutaway lands on it (placed at [12, 12.8] the pick strikes the room r0 instead)."""
    s = sec(title, middle, setup=setup)
    for st in s['steps']:
        if st.get('plan') == [12, 12.8]:
            st['plan'] = [9, 12.275]
    return s


# Folder names stay off 02-, 03-, 07- and 14-: the guide test asks those guide sections for a drag step.
# 'looks the same' and 'not drawn' are not asked of a sample here: no allowed exposure (ev100 -10 to 24) makes the
# cabinet's picture identical to the one before it or to what lies behind it; the guide test's own tests cover both.
cases = {
    '01-good-plan': (sec('Good plan', PLAN), []),
    '05-good-3d': (sec3d('Good 3D', CUT), []),
    '06-prefix': (sec('Prefix', PLAN, [{'shot': 'named', 'caption': 'cabinet-placed: The base cabinet stands against the north wall.'}]), ['prefix']),
    '08-prompt': (sec('Prompt', PLAN, [CAB, {'shot': 'asking', 'caption': 'The Cabinet tool asks which kind of cabinet to place.'}, {'key': 'Escape'}, {'key': 'Escape'}]), ['prompt']),
    '09-prompt-meant': (sec('Prompt meant', PLAN, [CAB, {'shot': 'asking', 'caption': 'The Cabinet tool asks which kind of cabinet to place.', 'prompt': True}, {'key': 'Escape'}, {'key': 'Escape'}]), []),
    '10-pointer': (sec('Pointer', PLAN, [{'shot': 'hover', 'caption': 'The pointer rests on the plan.', 'keepPointer': True}]), ['pointer']),
    '11-black': (sec3d('Black', CUT, setup=look(24)), ['black']),
    '12-level-tab': (levels(True), ['level tab']),
    '13-level-tab-right': (levels(False), []),
}
passed, mine, text = guide_problems({f: s for f, (s, _) in cases.items()})
if passed:
    fail('with faulty sections the guide test must fail, it passed:' + chr(10) + text[-1200:])
for folder, (_, words) in sorted(cases.items()):
    got = ' | '.join(mine[folder])
    if not words and mine[folder]:
        fail('the sound section ' + folder + ' must replay clean, the guide test reports: ' + got[:900])
    for w in words:
        if w not in got.lower():
            fail('the guide test must refuse ' + folder + ' with a problem that says ' + repr(w) + '; it reports: ' + (got[:900] or 'nothing'))
s = house() + [P(10, 9), ESC, {'shot': 'a.png'}, P(14, 7), ESC, {'shot': 'b.png'}, STATE,
               {'run': 'arch.inspect', 'params': {'walls': True}, 'quiet': True}, {'run': 'no.such.command', 'params': {}, 'quiet': True}, STATE]
r, out, _ = ui_script(s, timeout=850, render=True)
n = len(s)
a, b = ok(r, n - 8, 'shot a'), ok(r, n - 5, 'shot b')
for rep in (a, b):
    if not isinstance(rep, dict) or 'pointer' not in rep or rep['pointer'] is not None or rep.get('prompt') is not None or not isinstance(rep.get('history'), list):
        fail('a shot must answer pointer null (the pointer leaves the window first), prompt and history: ' + json.dumps(rep)[:300])
ca, cb = (a.get('panels') or {}).get('canvas') or {}, (b.get('panels') or {}).get('canvas') or {}
if not ca.get('digest') or ca.get('digest') != cb.get('digest') or not a.get('digest'):
    fail('two pictures of the same plan, taken after clicks at different points, must have the same canvas digest: ' + json.dumps([ca, cb])[:300])
if diff_count(shot_img(out, 'a'), shot_img(out, 'b'), ca.get('rect') or [0, 0, 0, 0], 4) != 0:
    fail('the pointer left a mark in the plan picture')
if r[n - 2].get('ok') is not False:
    fail('an unknown command run quiet must still be refused')
more = new_lines(session(r, n - 4), session(r, n - 1))
if more:
    fail('quiet run steps must add nothing to the command history: ' + json.dumps(more)[:300])
print('PASS')
