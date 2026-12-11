# Choices by clicks alone, read back from arch.inspect: a 2 by 2 grille from Edit Opening (two numbers, no JSON),
# level 2 shown and then level 1 by clicking their names in Show Level, a base cabinet and a sink, a toilet and a
# range by clicking the kind in the prompt. Nothing typed but the two grille counts.
# needs: p26-plan-ends-above-command-line, p26-grille-by-numbers
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p26lib.inc')).read())

OPEN = {'run': 'arch.inspect', 'params': {'openings': True}}
PLAN = {'run': 'arch.inspect', 'params': {'plan': True}}
CASE = {'run': 'arch.inspect', 'params': {'cabinets': True, 'fixtures': True}}
FIX = [('Sink', [10, 12.7]), ('Toilet', [14.5, 5.3]), ('Range', [15.7, 9])]
steps = house()
base = len(steps)


def add(more):
    steps.extend(more)
    return len(steps) - 1


add([{'run': 'window', 'params': {'wall': 'w0', 'offset': 4, 'width': 0.9}}])
g0 = add([{'plan': [12.2, 5]}] + tool('Edit Opening') + [KW('Grille'), STATE])
g1 = add([{'text': '2'}, {'key': 'Enter'}, STATE])
g2 = add([{'text': '2'}, {'key': 'Enter'}, {'key': 'Enter'}] + idle() + [OPEN])
l0 = add([{'run': 'level', 'params': {'above': 0, 'name': 'Upper'}}, {'run': 'level.show', 'params': {'level': 0}}] + tool('Show Level') + [STATE])
l1 = add([KW('Upper'), PLAN])
l2 = add(tool('Show Level') + [KW(0), PLAN])
add(idle())
add(tool('Cabinet') + [KW('Base'), {'plan': [12, 12.8]}] + idle())
for kw, pt in FIX:
    add(tool('Fixture') + [KW(kw), {'plan': pt}] + idle())
c = add([CASE])
r, out, _ = ui_script(steps, timeout=850)
all_ok(r, steps, base, 'choices by clicks')

s = session(r, g0)
if s.get('running') != 'opening.edit' or '{' in str(s.get('prompt')) or 'across' not in str(s.get('prompt')).lower():
    fail('Edit Opening, a click on Grille: the prompt must ask for the number of bars across (no JSON), it is ' + repr(s.get('prompt')) + ' (running ' + repr(s.get('running')) + ')')
s = session(r, g1)
if s.get('running') != 'opening.edit' or 'down' not in str(s.get('prompt')).lower():
    fail('after the bars across, the Grille prompt must ask for the number of bars down, it is ' + repr(s.get('prompt')))
ops = ok(r, g2, 'arch.inspect').get('openings') or []
gr = ops[0].get('grille') if ops else None
if not isinstance(gr, dict) or gr.get('across') != 2 or gr.get('down') != 2:
    fail('Grille, 2, Enter, 2, Enter must give the window a 2 by 2 grille, arch.inspect reports ' + json.dumps(gr))

s = session(r, l0)
kws = s.get('keywords') or []
if s.get('running') != 'level.show' or 'Upper' not in kws or len(kws) != 2:
    fail('Show Level in a two-level plan must list both levels as keywords, it lists ' + json.dumps(kws) + ' (running ' + repr(s.get('running')) + ')')
shown = [(ok(r, i, 'arch.inspect').get('plan') or {}).get('level') for i in (l1, l2)]
if shown != [1, 0]:
    fail('a click on Upper and then on the first level name must show level 1 and then level 0 (arch.inspect plan.level), got ' + json.dumps(shown))

rep = ok(r, c, 'arch.inspect')
cabs = [str(x.get('kind')).lower() for x in rep.get('cabinets') or []]
fixes = [str(x.get('kind')).lower() for x in rep.get('fixtures') or []]
if cabs != ['base']:
    fail('Cabinet, a click on Base, a click by the north wall must make one base cabinet, arch.inspect lists ' + json.dumps(cabs))
if sorted(fixes) != ['range', 'sink', 'toilet']:
    fail('Fixture with a click on Sink, Toilet and Range must make those three, arch.inspect lists ' + json.dumps(fixes))
print('ok: a 2 by 2 grille, level 2 then level 1 shown, a base cabinet, a sink, a toilet and a range, all by clicks')
print('PASS 01')
