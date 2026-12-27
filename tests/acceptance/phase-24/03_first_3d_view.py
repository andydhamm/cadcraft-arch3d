# The first 3D view: in a new plan the 3D panel frames the whole model after every edit until the camera is moved
# or a saved camera is used. Read from ui.inspect workspaceView.view3d (autoFit, pictureRect, modelRect).
# The default look shows sky and ground: under 5 % of the picture is near-black.
# needs: p24-view3d-first-fit, p24-view3d-default-look
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p24lib.inc')).read())

CAM = {"save": "corner", "kind": "orbit", "azimuth": 215, "elevation": 22, "distance": 40, "target": [12, 9, 1.2]}
steps = start_plan() + [{"plan": [8, 5]}, {"plan": [16, 5]}, {"inspect": True}, {"plan": [16, 13]}, {"plan": [8, 13]}, {"inspect": True},
                        {"shot": "three-walls.png"}]
steps += idle() + [{"run": "camera", "params": CAM}, {"run": "camera.use", "params": {"name": "corner"}}, {"inspect": True}]
r, out, _ = ui_script(steps, render=True)
keep_artifact(os.path.join(out, 'three-walls.png'), 'phase-24-first-3d-view.png')


def framed(i, what):
    v3 = view(r, i).get('view3d') or {}
    pic, model = v3.get('pictureRect'), v3.get('modelRect')
    if v3.get('autoFit') is not True:
        fail(f"{what}: the 3D panel fits the model until the camera is moved (view3d.autoFit true), got {v3.get('autoFit')!r}")
    if not is_rect(pic) or not is_rect(model):
        fail(f"{what}: view3d must report pictureRect and modelRect as [x, y, w, h], got {pic} and {model}")
    if not inside(model, pic, 0.04):
        fail(f"{what}: the model's projected box {model} must lie inside the picture {pic} with a 4 % margin on every side")
    span = max(model[2] / pic[2], model[3] / pic[3])
    if span < 0.40:
        fail(f"{what}: the model must span at least 40 % of the picture's width or height, it spans {span:.0%}")
    return span


a = framed(3, "after the first wall")
b = framed(6, "after the third wall")
px = region_px(png(os.path.join(out, 'three-walls.png')), (view(r, 6).get('view3d') or {})['pictureRect'])
black = sum(1 for _, _, c in px if max(c) < 16) / len(px)
if black > 0.05:
    fail(f"the default look shows sky, ground and lit faces: at most 5 % of the picture may be near-black, {black:.0%} is")
v3 = view(r, len(steps) - 1).get('view3d') or {}
if v3.get('autoFit') is not False:
    fail(f"using a saved camera stops the automatic fit (view3d.autoFit false), got {v3.get('autoFit')!r}")
print(f"ok: the model spans {a:.0%} of the picture after one wall and {b:.0%} after three, {black:.1%} near-black; a saved camera ends the fit")
print("PASS 03")
