# One guide section per area, done with the interface: each replays clean under the guide test (phase 29's picture rules
# included) and really makes what it teaches, outside its setup.
# needs: p30-guide-29-material-library, p30-guide-30-electrical-plates, p30-guide-31-hardware, p30-guide-32-light-fixtures, p30-guide-33-plumbing-mechanical, p30-guide-34-your-own-items, p30-guide-require-sections, p30-driver-library-dir
import os, subprocess, shutil
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-29', 'p29lib.inc')).read())
NEW = ['29-material-library', '30-electrical-plates', '31-door-and-cabinet-hardware', '32-light-fixtures', '33-plumbing-and-mechanical', '34-your-own-items']
FEATURE = {'outlet', 'switch', 'electrical.edit', 'material.new', 'library.edit', 'library.copy', 'library.add', 'paint.material', 'paint.object', 'schedule',
           'fixture', 'lightfixture', 'library.place', 'opening.edit', 'cabinet.edit', 'library.local', 'library.install'}
KEYS = {'walls': True, 'levels': True, 'openings': True, 'cabinets': True, 'fixtures': True, 'furnishings': True, 'surfaces': True, 'electrical': True,
        'lights': True, 'schedules': True, 'materials': True}
MECH = ('water-heater', 'water-heater-tankless', 'furnace', 'air-handler', 'heat-pump', 'water-softener', 'sump-pump', 'electrical-panel')
PLUMB = ('utility-sink', 'laundry-sink', 'faucet-bath', 'faucet-kitchen', 'faucet-bar', 'shower-valve', 'tub-filler')
for f in NEW:
    if not os.path.isfile(os.path.join(SECTIONS, f, 'section.json')):
        fail('the guide section ' + f + ' is missing')
p = subprocess.run(GUIDE_TEST, cwd=ROOT, capture_output=True, text=True, timeout=6000)
if p.returncode != 0:
    fail('the guide test must pass with the six new sections:' + chr(10) + (p.stdout + p.stderr)[-3000:])
print('ok: the guide test passes with ' + str(len(os.listdir(SECTIONS))) + ' sections')
state = {}
for f in NEW:
    sec = json.load(open(os.path.join(SECTIONS, f, 'section.json')))
    steps, shots, mouse = [], 0, 0
    for s in sec.get('steps', []):
        if 'gap' in s:
            fail(f + ' holds a gap step')
        if s.get('setup') and 'run' in s:
            prm = s.get('params') or {}
            # No 'style' here: a door's style (hinged, sliding, ..) is phase 2's, and a plate's style only comes with
            # outlet / switch / electrical.edit, which FEATURE already refuses in setup (decision 157).
            if s['run'] in FEATURE or any(k in prm for k in ('hardware', 'pull', 'hinge', 'latch', 'hardwareFinish', 'gangs', 'ports')):
                fail(f + ': the setup runs ' + s['run'] + ' ' + json.dumps(prm)[:120] + ': what the section teaches is done with the mouse, not hidden in setup')
        if 'expect' in s:
            continue
        if 'shot' in s:
            shots += 1
            continue
        if not s.get('setup') and any(k in s for k in ('label', 'keyword', 'plan', 'click', 'drag')):
            mouse += 1
        steps.append({k: v for k, v in s.items() if k not in ('say', 'caption', 'setup')})
    if shots < 3 or mouse < 6:
        fail(f + ': %d pictures and %d mouse steps; a section of this phase has at least 3 and 6' % (shots, mouse))
    steps += [{'run': 'arch.inspect', 'params': KEYS}, {'run': 'library', 'params': {}}]
    top = {k: sec[k] for k in ('measurement', 'launch', 'profile', 'host') if k in sec}
    r, out, _ = ui_script(steps, timeout=850, **top)
    all_ok(r, steps, 0, f)
    state[f] = (ok(r, len(steps) - 2, f + ' arch.inspect'), ok(r, len(steps) - 1, f + ' library'))
    shutil.rmtree(out, ignore_errors=True)


def rows(f, key):
    v = state[f][0].get(key)
    return [x for x in v if isinstance(x, dict)] if isinstance(v, list) else []


def user_items(f):
    return [i for i in (state[f][1].get('items') or []) if isinstance(i, dict) and i.get('catalog') == 'user']


def need(f, cond, what):
    if not cond:
        fail(f + ': after its steps ' + what)


f = NEW[0]
mats = [str(s.get('material')) for s in rows(f, 'surfaces')]
need(f, any(m.startswith('item:user:') for m in mats), 'a surface is painted with a material made in the editor; surfaces have ' + str(sorted(set(mats)))[:300])
need(f, any(m.startswith('item:material:') for m in mats), 'a surface is painted with a built-in material variant')
need(f, len(rows(f, 'materials')) >= 2, 'the drawing holds the materials it was painted with')
f = NEW[1]
el = rows(f, 'electrical')
need(f, any(d.get('style') == 'decorator' for d in el), 'there is a decorator plate')
need(f, any((d.get('gangs') or 1) >= 2 for d in el), 'there is a plate of two or more gangs')
need(f, any(d.get('kind') in ('data', 'phone', 'coax', 'hdmi', 'usb') for d in el), 'there is a low-voltage outlet')
need(f, any(d.get('kind') == 'combo' and len(d.get('ports') or []) >= 2 for d in el), 'there is a combination plate with two or more ports')
need(f, any(s.get('kind') == 'electrical' for s in rows(f, 'schedules')), 'there is an electrical schedule')
f = NEW[2]
need(f, any(isinstance(o.get('hardware'), dict) for o in rows(f, 'openings')), 'a door has hardware')
need(f, any(str(c.get('pull') or '').startswith('hardware:') or c.get('hinge') for c in rows(f, 'cabinets')), 'a cabinet has hardware from the library')
need(f, any(s.get('kind') == 'door' and 'hardware' in (s.get('columns') or []) for s in rows(f, 'schedules')), 'there is a door schedule with the hardware column')
f = NEW[3]
need(f, any(isinstance(i.get('light'), dict) for i in user_items(f)), 'the user catalog holds a fixture with light settings')
need(f, len(rows(f, 'lights')) >= 1 or any(isinstance(x.get('light'), dict) for x in rows(f, 'furnishings')), 'a fixture from the library lights the room')
f = NEW[4]
kinds = [x.get('kind') for x in rows(f, 'fixtures')]
need(f, len([k for k in kinds if k in MECH]) >= 2, 'two pieces of mechanical equipment are placed; fixtures are ' + str(kinds))
need(f, any(k in PLUMB for k in kinds), 'one of the new plumbing fixtures is placed; fixtures are ' + str(kinds))
need(f, any(s.get('kind') == 'fixture' for s in rows(f, 'schedules')), 'there is a fixture schedule')
f = NEW[5]
ui = user_items(f)
need(f, len(ui) >= 3, 'the user catalog holds three items; it holds ' + str([i.get('id') for i in ui]))
need(f, any(isinstance(i.get('material'), dict) for i in ui), 'one user item is a material')
need(f, any(isinstance(i.get('device'), dict) or isinstance(i.get('hardware'), dict) for i in ui), 'one user item is a device or a piece of hardware')
used = [str(s.get('material')) for s in rows(f, 'surfaces')] + [str(c.get('pull')) for c in rows(f, 'cabinets')]
need(f, any('user:' in u for u in used) or any((d.get('gangs') or 1) >= 2 or d.get('style') == 'decorator' for d in rows(f, 'electrical')), 'one of the user items is used in the drawing')
print('PASS')
