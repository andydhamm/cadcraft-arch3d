# The driver refuses a click that misses: a label step on a scrolled-out widget is refused ('not visible') and makes
# nothing; a label that two visible widgets carry (the Architecture menu and the Architecture tool-set tab) is refused
# without 'in', naming both panels (a bare 'index' still clicks, for earlier phases' checks, and answers both panels); with 'in' it clicks the one in that panel (the menu
# opens, ui.inspect 'popup' says so; the tab opens no popup); {'scroll': 'Tool Sets', 'to': ...} brings a widget wholly
# into the panel's view, and the label click on it then runs the tool. As guide sections, a scrolled-out click, an
# ambiguous label and a twin picked by a bare index are each refused for their own reason, and the same section done
# right replays clean.
# needs: p27-driver-in-and-scroll-to, p27-driver-label-visible, p27-see-plan-form, p27-guide-shot-rules
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p27lib.inc')).read())

steps, at = [], {}


def add(more, mark=None):
    steps.extend(more)
    if mark:
        at[mark] = len(steps) - 1


add(house())
add([{'label': 'Auto Exterior Dimensions'}], 'scrolled')
add([{'run': 'arch.inspect', 'params': {'autoDims': True}}], 'dims0')
add([{'label': 'Architecture'}], 'twin')
add([{'label': 'Architecture', 'index': 1}], 'twin-index')
add([{'key': 'Escape'}, {'key': 'Escape'}, {'inspect': True}], 'calm')
add([{'label': 'Architecture', 'in': 'menu'}], 'menu')
add([{'inspect': True}], 'menu-open')
add([{'key': 'Escape'}, {'inspect': True}], 'menu-closed')
add([{'label': 'Architecture', 'in': 'Tool Sets'}], 'tab')
add([{'inspect': True}], 'tab-open')
add([{'label': 'Shaded', 'in': '3D View'}], 'in-3d')
add([{'scroll': 'Tool Sets', 'to': 'No Such Tool Anywhere'}], 'scroll-none')
add([{'scroll': 'Tool Sets', 'to': 'Auto Exterior Dimensions'}], 'scroll')
add([{'label': 'Auto Exterior Dimensions'}], 'dims-click')
add([{'run': 'arch.inspect', 'params': {'autoDims': True}}], 'dims1')
add([{'inspect': True}], 'end')
r, out, _ = ui_script(steps, timeout=850)

e = refused(r, at['scrolled'], 'a label click on the scrolled-out Auto Exterior Dimensions tool')
if 'not visible' not in e:
    fail('the refusal of a scrolled-out widget must say "not visible": ' + e)
if count(r, at['dims0'], 'autoDims') != 0:
    fail('a refused label click must make nothing, arch.inspect lists auto dimensions')
e = refused(r, at['twin'], 'a bare label that the Architecture menu and the Architecture tool-set tab both carry')
for word in ('"in"', 'menu', 'Tool Sets'):
    if word not in e:
        fail('the refusal of a label carried by two visible widgets must say ' + word + ' (name "in" and each match\'s panel): ' + e)
rep = ok(r, at['twin-index'], 'a bare index on the twin label Architecture (kept for the checks of earlier phases)')
if not isinstance(rep, dict) or not isinstance(rep.get('matches'), list) or not {'menu', 'Tool Sets'} <= set(rep['matches']):
    fail('a label step must answer "matches", the panel of each visible widget carrying the label; for Architecture both '
         '"menu" and "Tool Sets": ' + json.dumps(rep))
if ok(r, at['calm'], 'ui.inspect').get('popup', 'missing') is not None:
    fail('ui.inspect must report "popup": null while no menu is open: ' + json.dumps(ok(r, at['calm'], 'ui.inspect').get('popup', 'missing')))
rep = ok(r, at['menu'], 'the label Architecture in the menu')
if not isinstance(rep, dict) or rep.get('in') != 'menu' or not is_rect(rep.get('rect')):
    fail('a label step answers {"at", "rect", "in"}; for Architecture in the menu it answered ' + json.dumps(rep))
if ok(r, at['menu-open'], 'ui.inspect').get('popup') != 'Architecture':
    fail('after a click on the Architecture menu, ui.inspect "popup" must be "Architecture": ' + json.dumps(ok(r, at['menu-open'], 'ui.inspect').get('popup')))
if ok(r, at['menu-closed'], 'ui.inspect').get('popup') is not None:
    fail('Escape closes the menu: ui.inspect "popup" must be null again')
tabs = view(r, at['tab-open'])
T = panel_rect(tabs, 'toolSets')
rep = ok(r, at['tab'], 'the label Architecture in Tool Sets')
if not isinstance(rep, dict) or rep.get('in') != 'Tool Sets' or not is_rect(rep.get('rect')) or not within(rep['rect'], T, 1.0):
    fail('Architecture in Tool Sets must click the tool-set tab inside the Tool Sets panel ' + json.dumps(T) + ', it answered ' + json.dumps(rep))
if ok(r, at['tab-open'], 'ui.inspect').get('popup') is not None:
    fail('the Architecture tool-set tab opens no menu, ui.inspect "popup" is ' + json.dumps(ok(r, at['tab-open'], 'ui.inspect').get('popup')))
rep = ok(r, at['in-3d'], 'the label Shaded in the 3D View')
V = panel_rect(view(r, at['end']), 'view3d')
if rep.get('in') != '3D View' or not within(rep.get('rect') or [0, 0, 0, 0], V, 1.0):
    fail('Shaded in the 3D View must click inside the 3D panel ' + json.dumps(V) + ', it answered ' + json.dumps(rep))
refused(r, at['scroll-none'], 'scrolling Tool Sets to a label no widget of it carries')
rep = ok(r, at['scroll'], 'scrolling Tool Sets to Auto Exterior Dimensions')
T = panel_rect(view(r, at['end']), 'toolSets')
if not isinstance(rep, dict) or not is_rect(rep.get('rect')) or not within(rep['rect'], T, 0.5):
    fail('scroll ... to must answer the widget\'s rect, wholly inside the Tool Sets panel ' + json.dumps(T) + ': ' + json.dumps(rep))
rep = ok(r, at['dims-click'], 'the label click on Auto Exterior Dimensions after the scroll')
if not within(rep.get('rect') or [0, 0, 0, 0], T, 0.5):
    fail('the label click must hit the widget inside the panel, it answered ' + json.dumps(rep))
n = count(r, at['dims1'], 'autoDims')
if n < 4:
    fail('Auto Exterior Dimensions clicked after scrolling it into view must make the square house\'s dimension strings, arch.inspect lists ' + str(n))

# As guide sections: each fault refused for its own reason; the same section done right replays clean.
SEE = [{'see': 'cb0', 'in': 'plan'}]
cases = {'01-done-right': (small_section('Done right', SEE), None),
         '02-scrolled-out': (small_section('Scrolled out', SEE + [{'label': 'Auto Exterior Dimensions', 'say': 'Click **Auto Exterior Dimensions** in the Tool Sets.'}]), 'not visible'),
         '03-twin-label': (small_section('A twin label', SEE + [{'label': 'Architecture', 'say': 'Click **Architecture** to open its tools.'}]), '"in"'),
         '04-twin-by-index': (small_section('A twin by index', SEE + [{'label': 'Architecture', 'index': 1, 'say': 'Click the second **Architecture** to open its tools.'}, {'key': 'Escape'}, {'key': 'Escape'}]), '"in"')}
passed, mine, text = guide_problems({f: s for f, (s, _) in cases.items()})
if passed:
    fail('with CADCRAFT_GUIDE_SECTIONS set to a folder holding faulty sections the guide test must fail, it passed:' + chr(10) + text[-1200:])
for folder, (_, word) in cases.items():
    if word is None and mine[folder]:
        fail('the section done right must replay clean, the guide test reports: ' + ' | '.join(mine[folder])[:900])
    # a refusal is quoted in the problem line as a JSON string (\"in\"); read it unquoted
    if word is not None and not any(word in l.replace('\\"', '"') for l in mine[folder]):
        fail('the guide test must refuse ' + folder + ' with a problem that says ' + word + ', it reports: ' + (' | '.join(mine[folder])[:900] or 'nothing for that folder'))
print('ok: a scrolled-out label and a twin label are refused; in picks the panel; scroll ... to brings the tool into view and its click makes '
      + str(n) + ' dimension strings; the guide test refuses both faults')
print('PASS 04')
