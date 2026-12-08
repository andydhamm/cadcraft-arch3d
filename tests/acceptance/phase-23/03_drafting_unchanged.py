# Drafting is today's interface, unchanged: on a first run, after workspace {"name": "Drafting"}, every interface
# setting the pre-phase app reported in ui.inspect "ui" has the value it had before this phase
# (fixtures/drafting_default_ui.json, captured from the pre-phase app at 1600 x 900), the 3D view and the Library are
# closed, and the window looks as it did (fixtures/drafting_default.png: under 3 % of the sampled pixels differ by
# more than 32/255 in a channel). The existing docking and menu tests pass.
# The fixtures were captured with an empty Drawing1 open, so the script uses launch "drawing" (the driver starts as
# launch "none" does, a first run in Home Design, but with Session::new(): Drawing1 open instead of no drawing).
# needs: p23-ui-script, p23-view3d-panel, p23-workspaces, p23x-driver-first-run
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p23lib.inc')).read())

gold = json.load(open(fixture('drafting_default_ui.json')))
gold_png = png(fixture('drafting_default.png'))
res, out, _ = ui_script([{"inspect": True}, {"run": "workspace", "params": {"name": "Drafting"}}, {"inspect": True}, {"shot": "drafting.png"}],
                        render=True, launch='drawing')
if view(res, 0).get('name') != 'Home Design':
    fail(f"a first run starts in Home Design before the switch, it started in {view(res, 0).get('name')!r}")
ok(res, 1, 'workspace Drafting')
rep = ok(res, 2, 'ui.inspect')
v = view(res, 2)
if v.get('name') != 'Drafting' or v.get('toolsetTab') != 'Drafting':
    fail(f"Drafting keeps the Drafting tool set tab: name {v.get('name')!r}, tab {v.get('toolsetTab')!r}")
if v.get('startPage') is not False:
    fail("Drafting never shows the Home Design start page")
op = open_panels(v)
if 'view3d' in op or 'library' in op:
    fail(f"Drafting's default has no 3D view and no Library open; open panels are {sorted(map(str, op))}")
ui = rep.get('ui') or {}
# The dock layout's stored form may gain the 3D panel as a closed entry; every other pre-phase setting must be equal.
skip = {'docking', 'dockingVersion'}
bad = [k for k in gold if k not in skip and ui.get(k) != gold[k]]
if bad:
    fail("Drafting's settings differ from the pre-phase interface: " + ", ".join(f"{k}: {json.dumps(ui.get(k))[:60]} (was {json.dumps(gold[k])[:60]})" for k in bad[:6]))
ok(res, 3, 'shot')
shot = os.path.join(out, 'drafting.png')
keep_artifact(shot, 'phase-23-drafting.png')
img = png(shot)
if (img[0], img[1]) != (gold_png[0], gold_png[1]):
    fail(f"the screenshot is {img[0]}x{img[1]}, the pre-phase one {gold_png[0]}x{gold_png[1]}")
a, b = region_px(img, [0, 0, img[0], img[1]], 3), region_px(gold_png, [0, 0, img[0], img[1]], 3)
frac = sum(1 for p, q in zip(a, b) if differs(p[2], q[2], 32)) / len(a)
print(f"Drafting screenshot against the pre-phase one: {frac:.2%} of sampled pixels differ")
if frac > 0.03:
    fail(f"the Drafting workspace no longer looks like the pre-phase interface ({frac:.2%} of pixels differ, limit 3 %)")
p = subprocess.run(['cargo', 'test', '-q', '-p', 'cadcraft-ui-egui', '--test', 'it', '--', 'docking_workflows', 'menubar', 'toolsets_gear', 'workspace_focus'],
                   capture_output=True, text=True, timeout=600)
if p.returncode != 0 or 'test result: ok' not in p.stdout or ' 0 passed' in p.stdout:
    fail("the existing docking, menu bar, tool set and workspace tests must pass:\n" + (p.stdout + p.stderr)[-1500:])
print("ok: Drafting is the pre-phase interface (settings, picture, existing docking and menu tests)")
print("PASS 03")
