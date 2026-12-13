# Phase-29 check helpers (every picture shows its subject). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
# Builds on the phase-28 library (and through it on phases 23 to 27).
#
# THE CONTRACT this phase adds (the checks drive exactly this):
#   1. Driver: 'launch': 'desktop' starts the app the way apps/cadcraft starts it with no file on the command line
#      (first run, Home Design: the start page, no drawing).
#   2. Driver step {'shot': 'n.png'}: unless a button is held or the step has 'keepPointer': true, the pointer leaves
#      the window before the picture is taken. The step answers {'pointer': null | [x, y], 'prompt': null | '<id of the
#      running command>', 'history': ['<the history lines the command line shows>'], 'digest': '<hex>',
#      'panels': {'canvas': {'rect', 'digest'} | null, 'view3d': {'rect', 'digest'} | null}}: digest is a 64-bit
#      FNV-1a of the RGB bytes of the whole picture / of the panel's rect (view3d: its pictureRect).
#   3. Driver step {'see': '<target>'} (3D form) with render on also answers 'pixel': [r, g, b] (the median of the 7x7
#      pixels round 'at') and 'behind': [r, g, b] (the same with the scene's meshes not drawn).
#   4. Driver step {'run': .., 'quiet': true} adds no line to the command history, pass or fail.
#   5. ui.inspect 'workspaceView' gains 'planLevel': n, 'levelTab': {'text', 'level', 'rect'} (the active tab of the
#      plan-view strip and the level its view is pinned to) and 'planTabs': [{'name', 'active', 'level', 'rect'}].
#      Show Level makes the tab of the shown level the active one. level.show takes 'keepView': true (the level
#      changes, the active plan view does not).
#   6. Walls join only with walls of a level they share.
#   7. Dragging the height handle of a full camera moves its target by the same height (the camera stays level).
#   8. Terrain tool: every click is a boundary corner; the keyword Elevation sets the height of the corners clicked
#      after it. arch.inspect terrain has 'boundary': [[x, y], ..] and 'contourLines': n (the lines the plan draws).
#      The Contours tool says '<n> contour lines ...' or 'No contour lines ...'.
#   9. The plan draws a backsplash ({'see': 'bs0', 'in': 'plan'} passes). A railing drawn over a deck stands on it:
#      arch.inspect railings rows carry 'host': 'deck' | .. and 'baseElevation': z. A railing path along a deck edge
#      that already has a railing is refused with a sentence saying 'already has a railing'.
#  10. Render Look tool: the Exposure prompt has the keyword Auto; look {} answers the look.
#  11. 3D panel, Reset camera: with the Floor overview loaded and unmoved it returns to the camera used before it.
#  12. crates/render3d/src/shader_registry.rs lists every shader of every 3D pipeline; nothing else creates a
#      shader module for the 3D view. The test file crates/ui-egui/tests/webgl2_shaders.rs translates each to
#      GLSL ES 3.00 and prints 'webgl2 shader <label>: ok' (or ': compute only').
#  13. Guide test rules for pictures (problem lines '<folder>: ..'): 'looks the same', 'black', 'not drawn',
#      'pointer', 'level tab', 'prefix', 'prompt'. Shot keys 'same': true and 'prompt': true opt out of the first
#      and the last. Section key 'rules': 29 is accepted.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-28', 'p28lib.inc')).read())


def median_rgb(img, x, y, half=3):
    w, h, nch, rows = img
    x, y = int(x), int(y)
    px = []
    for yy in range(max(0, y - half), min(h, y + half + 1)):
        for xx in range(max(0, x - half), min(w, x + half + 1)):
            px.append(tuple(rows[yy][xx * nch:xx * nch + 3]))
    if not px:
        fail('the point ' + str([x, y]) + ' is outside the picture')
    px.sort(key=sum)
    return px[len(px) // 2]


def shot_path(out_dir, name):
    return os.path.join(out_dir, name + '.png')


def shot_img(out_dir, name, keep=None):
    p = shot_path(out_dir, name)
    if not os.path.isfile(p):
        fail('the picture ' + name + ' was not written')
    if keep:
        keep_artifact(p, keep)
    return png(p)


def section_steps(folder, shot):
    """The steps of a guide section up to its picture `shot` (earlier pictures and expects left out)."""
    sec = json.load(open(os.path.join(SECTIONS, folder, 'section.json')))
    result = []
    for s in sec.get('steps', []):
        if 'expect' in s:
            continue
        if 'shot' in s:
            if s['shot'] == shot:
                result.append({'shot': s['shot'] + '.png'})
                return result
            continue
        result.append({k: v for k, v in s.items() if k not in ('say', 'caption', 'setup')})
    fail('guide section ' + folder + ' has no picture named ' + shot)


def run_shots(steps, what, timeout=850):
    r, out, _ = ui_script(steps, timeout=timeout, render=True)
    all_ok(r, steps, 0, what)
    return r, out


def pic_rect(r, i):
    pic = (view(r, i).get('view3d') or {}).get('pictureRect')
    if not is_rect(pic):
        fail('ui.inspect gives no pictureRect for the 3D panel')
    return pic


def box(at, half, lim):
    x0, y0 = max(lim[0], at[0] - half), max(lim[1], at[1] - half)
    x1, y1 = min(lim[0] + lim[2], at[0] + half), min(lim[1] + lim[3], at[1] + half)
    if x1 - x0 < 8 or y1 - y0 < 8:
        fail('the point ' + json.dumps(at) + ' is not inside the panel ' + json.dumps(lim))
    return [x0, y0, x1 - x0, y1 - y0]


def diff_count(a, b, r, tol=12, step=1):
    pa, pb = region_px(a, r, step), region_px(b, r, step)
    return sum(1 for p, q in zip(pa, pb) if differs(p[2], q[2], tol))


def plan_px(rep, x, y):
    c, v = rep.get('canvasRect'), rep.get('view') or {}
    if not is_rect(c) or not isinstance(v.get('center'), list) or not v.get('height'):
        fail('ui.inspect must give canvasRect and view: ' + json.dumps(rep)[:200])
    k = c[3] / v['height']
    return [c[0] + c[2] / 2.0 + (x - v['center'][0]) * k, c[1] + c[3] / 2.0 - (y - v['center'][1]) * k]


def seen(r, i, what):
    res = r[i]
    if not isinstance(res, dict) or res.get('ok') is not True:
        fail(what + ': ' + json.dumps(res)[:400])
    rep = res.get('reply') or {}
    if not (isinstance(rep.get('at'), list) and len(rep['at']) == 2):
        fail(what + ': the see step gave no point: ' + json.dumps(rep)[:300])
    return rep


def P(x, y):
    return {'plan': [x, y]}


ENTER = {'key': 'Enter'}
CMD = {'click': [500, 845]}
