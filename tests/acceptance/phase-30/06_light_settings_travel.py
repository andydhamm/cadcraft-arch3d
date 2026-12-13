#!/usr/bin/env python3
# E. A fixture copied to the user catalog keeps its light settings and they can be changed there; a lamp model with
# light settings lights the room.
# needs: p30-item-records, p30-library-copy-edit, p30-light-item-settings, p30-furnishing-lights
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
fresh_user_dir()
POT = 'lightfixture:Recessed pot light'
rr = go([cmd('library.item', {'id': POT}), cmd('library.copy', {'item': POT}), cmd('library.copy', {'item': 'light-pendant'})], 'copying lights')
lt = records(rr)[0].get('light') or {}
if lt.get('kind') != 'spot' or lt.get('lumens') != 800 or lt.get('kelvin') != 3000 or lt.get('cone') != 60:
    fail('the pot light item carries its light settings (spot, 800 lm, 3000 K, 60 degrees): ' + json.dumps(lt))
u_pot, u_lamp = made(rr)[0], made(rr)[1]
rr = go([cmd('library.item', {'id': u_pot}), cmd('library.edit', {'item': u_pot, 'light': {'lumens': 1600}}), cmd('library.item', {'id': u_pot}),
         cmd('library.edit', {'item': u_lamp, 'light': {'kind': 'point', 'lumens': 1200, 'kelvin': 2700}}), cmd('library.item', {'id': u_lamp})], 'editing light settings')
r = records(rr)
if (r[0].get('light') or {}).get('lumens') != 800 or (r[0].get('light') or {}).get('cone') != 60:
    fail('the copy keeps the light settings: ' + json.dumps(r[0].get('light')))
l1 = r[1].get('light') or {}
if l1.get('lumens') != 1600 or l1.get('cone') != 60 or l1.get('kelvin') != 3000 or l1.get('kind') != 'spot':
    fail('library.edit changes the lumens and keeps the rest: ' + json.dumps(l1))
if (r[2].get('light') or {}).get('lumens') != 1200:
    fail('a lamp copy takes light settings: ' + json.dumps(r[2].get('light')))
print('ok: copies keep and change their light settings')


def lit(rr):
    e = reply_with(rr, 'lux', what='illuminance')
    return num(e['lux'], 'lux') - num(e.get('sun', 0), 'sun') - num(e.get('moon', 0), 'moon'), e


rr = go(ROOM + [cmd('library.place', {'item': u_pot, 'at': [2.0, 2.0]}), INSPECT30, cmd('illuminance', {'point': [2.0, 2.0, 0.0]})], 'placing the edited pot light')
lights = objects_named(inspected(rr), 'lights', 'lights')
if len(lights) != 1 or lights[0].get('lumens') != 1600 or lights[0].get('cone') != 60:
    fail('placing the copy makes one fixture with its settings: ' + json.dumps(lights)[:400])
z = num(lights[0].get('z'), 'the fixture height')
lux, e = lit(rr)
near(lux, 1600.0 / 0.8418 / (z * z), 0.02 * 1600.0 / 0.8418 / (z * z), 'illuminance under the 1600 lm, 60 degree pot light')
rr = go(ROOM + [cmd('library.place', {'item': u_lamp, 'at': [2.0, 2.0]}), INSPECT30, cmd('illuminance', {'point': [2.0, 2.0, 0.0]})], 'placing the lamp copy')
f = furnishings_of(inspected(rr))
fl = (f[0].get('light') if f else None) or {}
at = fl.get('at')
if len(f) != 1 or fl.get('lumens') != 1200 or not (isinstance(at, list) and len(at) == 3 and at[2] > 0.3):
    fail('the placed lamp reports its light {kind, lumens, kelvin, at}: ' + json.dumps(f)[:400])
lux, e = lit(rr)
if e.get('lights') != 1:
    fail('the lamp is one light of the scene: ' + json.dumps(e)[:200])
want = 1200.0 / (4 * math.pi) / (at[2] ** 2)
near(lux, want, 0.05 * want, 'illuminance under the 1200 lm lamp at height %.3f' % at[2])
rr = go(ROOM + [cmd('library.place', {'item': 'light-pendant', 'at': [2.0, 2.0]}), cmd('illuminance', {'point': [2.0, 2.0, 0.0]})], 'the stock lamp')
if reply_with(rr, 'lux', what='illuminance').get('lights') != 0:
    fail('a lamp model without light settings emits nothing, as before')
for bad in ({'lumens': -5}, {'kelvin': 100}, {'kind': 'laser'}, {'cone': 400}):
    refused([], cmd('library.edit', {'item': u_pot, 'light': bad}), 'light settings out of range')
print('PASS 06')
