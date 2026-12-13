# The guide test refuses faulty pictures (each rule by a faulty sample and the same done right); the driver
# takes the pointer off before a shot and runs quiet steps.
# needs: p29-driver-pictures, p29-guide-picture-rules, p29-guide-rules-for-all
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
    show = {'level': 1, 'keepView': True} if keep else {'level': 1}
    steps = [{'run': 'home.new', 'setup': True}, {'key': 'Escape', 'setup': True}, {'key': 'Escape', 'setup': True},
             {'run': 'wall', 'params': WALLS27, 'setup': True}, {'label': 'Level', 'setup': True}, {'key': 'Enter', 'setup': True},
             {'run': 'level.show', 'params': show, 'setup': True},
             {'shot': 'upper', 'caption': 'The plan shows the empty second level.'}]
    return {'title': 'Levels', 'summary': 'Show the second level of a square house.', 'rules': 29,
            'reference': 'Chief Architect X18 Reference Manual: Multiple Floors (CHIEF-REFERENCE.md)',
            'start': 'An 8 m square house with a second level.', 'measurement': 'metric', 'steps': steps}


cases = {
    '01-good-plan': (sec('Good plan', PLAN), []),
    '02-good-3d': (sec('Good 3D', CUT), []),
    '03-prefix': (sec('Prefix', PLAN, [{'shot': 'named', 'caption': 'cabinet-placed: The base cabinet stands against the north wall.'}]), ['prefix']),
    '04-prompt': (sec('Prompt', PLAN, [CAB, {'shot': 'asking', 'caption': 'The Cabinet tool asks which kind of cabinet to place.'}, {'key': 'Escape'}, {'key': 'Escape'}]), ['prompt']),
    '05-prompt-meant': (sec('Prompt meant', PLAN, [CAB, {'shot': 'asking', 'caption': 'The Cabinet tool asks which kind of cabinet to place.', 'prompt': True}, {'key': 'Escape'}, {'key': 'Escape'}]), []),
    '06-pointer': (sec('Pointer', PLAN, [{'shot': 'hover', 'caption': 'The pointer rests on the plan.', 'keepPointer': True}]), ['pointer']),
    '07-black': (sec('Black', CUT, setup=look(20)), ['black', 'looks the same']),
    '08-white': (sec('White', CUT, setup=look(-10)), ['not drawn']),
    '09-level-tab': (levels(True), ['level tab']),
    '10-level-tab-right': (levels(False), []),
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
