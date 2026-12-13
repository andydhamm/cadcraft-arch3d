# A look change leaves a picture in the 3D view (guide section 23), and the Render Look tool can go back to Auto.
# needs: p29-look-exposure-auto, p29-guide-sections-g
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
from collections import Counter
steps = section_steps('23-sun-and-lighting', 'look') + [INSPECT]
r, out = run_shots(steps, 'section 23 to its look picture')
img = shot_img(out, 'look', 'phase-29-look.png')
pts = [c for _, _, c in region_px(img, pic_rect(r, len(steps) - 1))]
col, n = Counter(pts).most_common(1)[0]
if n / len(pts) > 0.90:
    fail('after the look change the 3D picture is ' + str(round(100.0 * n / len(pts), 1)) + '% the one colour ' + str(list(col)))
burnt = sum(1 for p in pts if min(p) >= 250) / len(pts)
if burnt > 0.5:
    fail('after the look change ' + str(round(100 * burnt)) + '% of the 3D picture is burnt out to white')
s = house() + [{'run': 'look', 'params': {'exposure': {'ev100': 9}}}] + tool('Render Look') + [KW('Exposure'), STATE]
i_state = len(s) - 1
s += [KW('Auto'), ESC, ESC, {'run': 'look', 'params': {}}]
r2, _, _ = ui_script(s, timeout=850)
keys = session(r2, i_state).get('keywords') or []
if 'Auto' not in keys:
    fail('the Render Look tool, at Exposure, must offer the keyword Auto; it offers ' + json.dumps(keys) + ' with the prompt ' + json.dumps(session(r2, i_state).get('prompt')))
all_ok(r2, s, 0, 'Render Look by clicks')
look = json.dumps(ok(r2, len(s) - 1, 'look {}'))
if '"exposure": "auto"' not in look:
    fail('after Exposure, Auto the look must have exposure auto: ' + look[:400])
print('PASS')
