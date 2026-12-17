#!/usr/bin/env python3
# Plan tags show the type mark. In the Floor Plan view, planview.edit {"labels": {"numbers": false, "marks": true}} gives
# one typeMark label per tagged object, with the object's handle and its mark as text: an interior hinged door D111101,
# a double-hung window W20201, a 0.6096 m base cabinet B24, and no schedule-number labels. With numbers and marks both on,
# each object has both labels on the same layer, and an opening's mark sits further from its wall than its number.
# A stub fails: labels.marks refused, a mark tag with the number's text, a tag on the wrong object, numbers still shown,
# both tags on one spot.
# needs: p31-opening-types, p31-marks, p31-inspect-types, p31-cabinet-codes, p31-plan-tag-mark
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

SET = TY_SETUP + [
    cmd('door', {"wall": "w4", "offset": 2.0, "width": 0.9, "height": 2.1, "style": "hinged"}),               # o0, wall y = 6
    cmd('window', {"wall": "w0", "offset": 2.0, "width": 0.9, "height": 1.2, "sill": 0.9, "style": "double-hung"}),  # o1, y = -0.1
    cmd('cabinet', {"kind": "base", "wall": "w2", "offset": 2.0, "width": 0.6096})]                          # cb0
WANT = {'o0': 'D111101', 'o1': 'W20201', 'cb0': 'B24'}
WALL_Y = {'o0': 6.0, 'o1': -0.1}
PLAN = cmd('arch.inspect', {"plan": "Floor Plan"})

# 0. The set-up: the Floor Plan tags all three with their schedule numbers (phase 21, true today).
rr = sh_run_ok(SET + [INSPECT21, PLAN], "the set-up and the Floor Plan")
insp = inspected(rr, 0)
handles = {o.get('id'): o.get('handle') for o in objects_named(insp, 'openings', 'openings')}
handles.update({c.get('id'): c.get('handle') for c in objects_named(insp, 'cabinets', 'cabinets')})
nums = sh_plan_labels(sh_plan(rr), 'scheduleNumber')
for oid in WANT:
    if len([l for l in nums if l.get('handle') == handles.get(oid)]) != 1:
        fail(f"set-up: the Floor Plan tags {oid} with its number: {[(l.get('text'), l.get('handle')) for l in nums]}")
print("ok: set-up, the Floor Plan shows the three schedule numbers")


def _phase(cmds, what):
    rc, rr, so, se = run(cmds, expect_ok=False)
    bad = errors(se)
    if rc != 0 or bad:
        fail(f"{what}: refused (phase 31's mark tags are missing): {' | '.join(bad[:3]) or se[-400:]}")
    return rr


def _one(labels, oid, what):
    hits = [l for l in labels if l.get('handle') == handles.get(oid)]
    if len(hits) != 1:
        fail(f"{what}: one label for {oid} (handle {handles.get(oid)}), got {[(l.get('text'), l.get('handle')) for l in labels]}")
    return hits[0]


# 1. Marks only.
rr = _phase(SET + [cmd('planview.edit', {"name": "Floor Plan", "labels": {"numbers": False, "marks": True}}), PLAN],
            "planview.edit labels {numbers: false, marks: true}")
plan = sh_plan(rr)
marks = sh_plan_labels(plan, 'typeMark')
for oid, mark in WANT.items():
    l = _one(marks, oid, "marks on, numbers off")
    if l.get('text') != mark:
        fail(f"{oid}'s typeMark label reads {mark}: {l}")
if len(marks) != len(WANT):
    fail(f"one typeMark label per tagged object: {[(l.get('text'), l.get('handle')) for l in marks]}")
if sh_plan_labels(plan, 'scheduleNumber'):
    fail(f"numbers off: no schedule-number labels: {[l.get('text') for l in sh_plan_labels(plan, 'scheduleNumber')]}")
print("ok: marks only: D111101, W20201 and B24 tag their objects")

# 2. Both: two labels per object on one layer; an opening's mark further out than its number.
rr = _phase(SET + [cmd('planview.edit', {"name": "Floor Plan", "labels": {"numbers": True, "marks": True}}), PLAN],
            "planview.edit labels {numbers: true, marks: true}")
plan = sh_plan(rr)
marks, nums = sh_plan_labels(plan, 'typeMark'), sh_plan_labels(plan, 'scheduleNumber')
for oid, mark in WANT.items():
    m, n = _one(marks, oid, "both on (mark)"), _one(nums, oid, "both on (number)")
    if m.get('text') != mark or not str(n.get('text') or '').startswith(('D', 'W', 'C')):
        fail(f"{oid}: the mark label reads {mark} and the number label its number: {m.get('text')!r}, {n.get('text')!r}")
    if m.get('layer') != n.get('layer'):
        fail(f"{oid}: the mark is on the number's layer {n.get('layer')}: {m.get('layer')}")
    mx, my = sh_pt(m.get('at'), f"{oid} mark")
    nx, ny = sh_pt(n.get('at'), f"{oid} number")
    if math.hypot(mx - nx, my - ny) < 0.1:
        fail(f"{oid}: the mark and the number do not sit on one spot: {(mx, my)} vs {(nx, ny)}")
    if oid in WALL_Y and not abs(my - WALL_Y[oid]) > abs(ny - WALL_Y[oid]) + 0.1:
        fail(f"{oid}: the mark sits further from its wall (y = {WALL_Y[oid]}) than the number: mark y {my}, number y {ny}")
print("PASS 08")
