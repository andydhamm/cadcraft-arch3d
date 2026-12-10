# Every prompt keyword can be seen and clicked: for every tool of the Architecture tool set, each keyword of its
# first prompt has a widget whose rect lies inside the command line (options strip included) and inside the
# window, no two widgets overlap, and the plan's rect stays clear of the command line. Then a click at the rect
# reported for Render Look's Backdrop (once past the right edge) really opens the backdrop choice.
# needs: p26-plan-ends-above-command-line
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p26lib.inc')).read())

TOOLS = [['Wall', 0], ['Niche', 0], ['Split Wall', 0], ['Door', 0], ['Window', 0], ['Garage Door', 0], ['Edit Opening', 0], ['Move Opening', 0],
         ['Room', 0], ['Level', 0], ['Room Label', 0], ['Room Moldings', 0], ['Stair', 0], ['Railing', 0], ['Roof Plane', 0], ['Tray Ceiling', 0],
         ['Soffit', 0], ['Foundation', 0], ['Deck', 0], ['Cabinet', 0], ['Countertop', 0], ['Fixture', 0], ['Fill Cabinet Run', 0], ['Backsplash', 0],
         ['Light Fixture', 0], ['Outlet', 0], ['Switch', 0], ['Light Set', 0], ['Connection', 0], ['Auto Outlets', 0], ['Site Location', 1],
         ['Terrain', 1], ['Plant', 1], ['Contours', 1], ['Schedule', 1], ['Drive Dimension', 1], ['New Plan View', 1], ['Elevation', 1],
         ['Section', 1], ['Camera', 1], ['Sheet', 1], ['Render Look', 1], ['Sun', 1], ['Material Painter', 1]]
MUST = {'Sun': ['Save'], 'Render Look': ['Lights', 'Backdrop'], 'Fixture': ['Range', 'Dishwasher'], 'Cabinet': ['Base'], 'Material Painter': []}
steps = house()
at = {}
for label, lower in TOOLS:
    steps += tool(label, bool(lower)) + [STATE, {'inspect': True}] + idle()
    at[label] = len(steps) - 4
r, out, _ = ui_script(steps, timeout=850)
with_keywords, total, backdrop = 0, 0, None
for label, lower in TOOLS:
    i = at[label]
    if not isinstance(r[i - 1], dict) or r[i - 1].get('ok') is not True:
        fail('the tool ' + repr(label) + ' was not found in the tool set: ' + json.dumps(r[i - 1])[:300])
    s = session(r, i)
    kws = s.get('keywords') or []
    if s.get('running') is None:
        if label in MUST:
            fail('the tool ' + repr(label) + ' must be running with a prompt after its click')
        continue
    what = label + ' (prompt ' + repr(str(s.get('prompt'))[:60]) + ')'
    box = s.get('rect')
    if not is_rect(box) or not within(box, WINDOW):
        fail(what + ': cmdline.state must report the rect of the command line, inside the window: ' + json.dumps(box))
    canvas = ok(r, i + 1, 'ui.inspect').get('canvasRect')
    if not is_rect(canvas) or overlap(canvas, box):
        fail(what + ': the plan (canvasRect ' + json.dumps(canvas) + ') must end clear of the command line (' + json.dumps(box) + ')')
    ws = widgets(s, what)
    if [k for k, _ in ws] != kws:
        fail(what + ': one widget per keyword, in order: keywords ' + json.dumps(kws) + ', widgets ' + json.dumps([k for k, _ in ws]))
    for k, rc in ws:
        if not within(rc, box) or not within(rc, WINDOW):
            fail(what + ': the keyword ' + repr(k) + ' is drawn at ' + json.dumps(rc) + ', outside the command line ' + json.dumps(box) + ' or the window')
        if rc[2] < 6 or rc[3] < 10:
            fail(what + ': the keyword ' + repr(k) + ' has a widget too small to click: ' + json.dumps(rc))
    for a in range(len(ws)):
        for b in range(a + 1, len(ws)):
            if overlap(ws[a][1], ws[b][1]):
                fail(what + ': the keywords ' + repr(ws[a][0]) + ' and ' + repr(ws[b][0]) + ' overlap: ' + json.dumps([ws[a][1], ws[b][1]]))
    for k in MUST.get(label, []):
        if k not in kws:
            fail(what + ': the keyword ' + repr(k) + ' is missing from ' + json.dumps(kws))
    if kws:
        with_keywords += 1
        total += len(kws)
    if label == 'Render Look':
        backdrop = [rc for k, rc in ws if k == 'Backdrop'][0]
if with_keywords < 15:
    fail('at least 15 tools show keywords in their first prompt, only ' + str(with_keywords) + ' did')
# the rect is where the widget really is: a plain window click there opens the backdrop choice
steps2 = house() + tool('Render Look', True) + [{'click': [backdrop[0] + backdrop[2] / 2, backdrop[1] + backdrop[3] / 2]}, STATE]
r2, _, _ = ui_script(steps2, timeout=850)
s = session(r2, len(steps2) - 1)
if s.get('running') != 'look' or 'sky' not in [str(k).lower() for k in s.get('keywords') or []]:
    fail('a window click at the rect reported for Backdrop ' + json.dumps(backdrop) + ' must open the backdrop choice (keywords with sky): running '
         + repr(s.get('running')) + ', prompt ' + repr(s.get('prompt')) + ', keywords ' + json.dumps(s.get('keywords')))
print('ok: ' + str(total) + ' keywords of ' + str(with_keywords) + ' tools are widgets inside the command line and the window; a click at Backdrop works')
print('PASS 04')
