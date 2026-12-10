# A refusal reads as a sentence: a Tray Ceiling click in a room with no roof above it says why in the history,
# without the lead 'invalid parameters', makes no tray and leaves the tool running; the same command run directly
# is still refused. The three tools with no click mode never show the lead either.
# needs: p26-refusal-sentence
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p26lib.inc')).read())

TRAYS = {'run': 'arch.inspect', 'params': {'trays': True}}
steps = house()


def add(more):
    steps.extend(more)
    return len(steps) - 1


d = add([{'run': 'tray', 'params': {'room': 'r0', 'inset': 0.6, 'depth': 0.3}}])
a = add(tool('Tray Ceiling') + [STATE])
b = add([{'plan': [12, 9]}, STATE])
t = add([TRAYS])
add(idle())
others = []
for label in ('Walkthrough', 'Sun Study', 'Realism Ladder'):
    i = add([STATE])
    j = add(tool(label, True) + [STATE])
    add(idle())
    others.append((label, i, j))
r, out, _ = ui_script(steps, timeout=850)
msg = refused(r, d, 'the command tray, run directly in a house with no roof')
if 'roof' not in msg.lower():
    fail('the direct command must still say why it is refused (no roof above the tray), it says ' + repr(msg))
before, after = session(r, a), session(r, b)
if before.get('running') != 'tray':
    fail('a click on Tray Ceiling must start the tool, running is ' + repr(before.get('running')))
if not isinstance(r[b - 1], dict) or r[b - 1].get('ok') is not True:
    fail('the click in the room failed: ' + json.dumps(r[b - 1])[:300])
lines = new_lines(before, after)
if not lines:
    fail('a refused tray click must say why in the history, nothing was added: ' + json.dumps(after['history'][-3:]))
if any('invalid parameters' in str(l).lower() for l in after['history']):
    fail('the history must never show the lead invalid parameters: ' + json.dumps([l for l in after['history'] if 'invalid parameters' in str(l).lower()]))
if not any('roof' in str(l).lower() for l in lines):
    fail('the refusal must say why (there is no roof above the tray), it says ' + json.dumps(lines))
if after.get('running') != 'tray':
    fail('after a refusal the tool keeps running for another try, running is ' + repr(after.get('running')))
if ok(r, t, 'arch.inspect').get('trays'):
    fail('a refused tray must make nothing: ' + json.dumps(ok(r, t, 'arch.inspect').get('trays'))[:200])
for label, i, j in others:
    if not isinstance(r[j - 1], dict) or r[j - 1].get('ok') is not True:
        fail('the tool ' + repr(label) + ' was not found in the tool set: ' + json.dumps(r[j - 1])[:300])
    s0, s1 = session(r, i), session(r, j)
    lines = new_lines(s0, s1)
    if any('invalid parameters' in str(l).lower() for l in lines):
        fail('a click on ' + label + ' still shows the lead invalid parameters: ' + json.dumps(lines))
    if not lines and s1.get('running') is None:
        fail('a click on ' + label + ' must start it or say in the history why it cannot: nothing happened')
print('ok: the refused tray says ' + repr(str([l for l in new_lines(before, after)][-1])[:80]) + ' and keeps running; no tool click shows the lead')
print('PASS 05')
