# Phase-28 check helpers (drag to move). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p28lib.inc')).read())
# Builds on the phase-27 library (and through it on phases 23 to 26).
#
# THE CONTRACT this phase adds (the checks drive exactly this):
#   1. Driver step {'drag': P, 'to': [Q1, Q2, ...]} presses the primary button at P, moves through the points over
#      'frames' frames per leg (default 8, the clock advancing so the press becomes a drag), and releases at the last.
#      P and Q are drawing points of the plan; with 'screen': true they are window points. 'by': [[dx, dy], ...] may
#      replace 'to': offsets in drawing units from the press point. P may be {'handle': '<part>'}: the handle of that
#      part ('rotate', 'start', 'end', 'eye', 'target', 'height') that ui.inspect 'handles' reports; refused when none.
#      'hold': true leaves the button down: later steps (inspect, run, control, key) run mid-drag, and the step
#      {'release': true} lets the button go where the pointer is. The drag step answers {'from': [x, y], 'to': [x, y]}
#      in window points.
#   2. ui.inspect gains 'drag': null, or while an arch object is dragged {'id', 'kind', 'part', 'preview', 'snap',
#      'refused'}: kind is opening | wall | furnishing | cabinet | fixture | plant | camera; part is body | start |
#      end | rotate | eye | target | height; preview is {'offset', 'toStart', 'toEnd'} for an opening (the distances
#      from the opening's two edges to the wall's centre-line ends), {'at': [x, y], 'rotation'} for a furnishing,
#      cabinet, fixture or plant, {'start', 'end'} for a wall, {'eye', 'eyeHeight', 'target'} for a camera; snap is
#      null | 'centre' | 'step' | 'wall' | 'angle' | 'end' | 'opening'; refused is null or the sentence a drop here
#      would give. The model does not change before the release.
#   3. ui.inspect gains 'lastDrag': null or {'id', 'committed': bool, 'snap', 'refused': null | sentence} for the last
#      drag that ended, and 'handles': [{'id', 'part', 'at': [x, y], 'rect': [x, y, w, h]}] for the selected arch
#      object and for the active saved camera (id = its name; parts eye, target, height).
#   4. A press on an arch object in the plan with no command running, moved past the press tolerance, drags it (and
#      selects it). One drag is one command and one undo step ('u'). Escape during a drag cancels it; the later
#      release changes nothing.
#   5. An opening slides along its wall by the pointer's travel along the wall: it snaps to the wall's centre when
#      within 0.1 m of it, else to 0.05 m steps of offset; it stops at the wall's ends and at the next opening. A
#      drop more than 1.5 m off the wall's centre line is refused with a sentence in the command line.
#   6. A furnishing, cabinet, fixture or plant follows the pointer; the rotate handle turns it about its centre so the
#      direction centre -> handle is the direction centre -> pointer snapped to 15 degrees; dropped with its outline
#      within 0.3 m of a wall face it backs onto that face and turns its back to the wall (snap 'wall').
#   7. A wall dragged by its body moves parallel to itself (the pointer's travel across the wall, in 0.05 m steps) and
#      the walls joined at its ends stretch to follow; the handles 'start' and 'end' drag one end point.
#   8. The active saved camera draws in the plan with the handles eye, target and height. Dragging 'height' by dy
#      drawing units changes eyeHeight by dy (0.05 m steps), below zero too.
#   9. The guide: no section holds a gap step; 'below ground' is no longer a left-out reason; sections 02, 03, 07 and
#      14 hold a drag step.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-27', 'p27lib.inc')).read())

INSPECT = {'inspect': True}
UNDO = {'run': 'u', 'params': {}}
RELEASE = {'release': True}
ESC = {'key': 'Escape'}


def ARCH(**keys):
    return {'run': 'arch.inspect', 'params': keys}


class Script:
    def __init__(self):
        self.steps, self.at, self.r = [], {}, None

    def add(self, more, mark=None):
        self.steps.extend(more if isinstance(more, list) else [more])
        if mark:
            self.at[mark] = len(self.steps) - 1
        return self

    def run(self, what):
        self.r = ui_script(self.steps, timeout=850)[0]
        all_ok(self.r, self.steps, 0, what)

    def get(self, mark):
        return ok(self.r, self.at[mark], mark)


def row(rep, key, oid):
    rows = [x for x in (rep.get(key) or []) if x.get('id') == oid or x.get('name') == oid]
    if len(rows) != 1:
        fail('arch.inspect ' + key + ' must list ' + oid + ' once: ' + json.dumps(rep.get(key))[:400])
    return rows[0]


def num(v, what):
    if isinstance(v, bool) or not isinstance(v, (int, float)):
        fail(what + ' must be a number, got ' + json.dumps(v)[:120])
    return float(v)


def near(a, b, tol, what):
    a = a if isinstance(a, list) else [a]
    b = b if isinstance(b, list) else [b]
    for i in range(len(b)):
        if i >= len(a) or abs(num(a[i], what) - b[i]) > tol:
            fail(what + ': expected ' + json.dumps(b) + ' within ' + str(tol) + ', got ' + json.dumps(a))


def dragging(rep, oid, kind, part, what):
    d = rep.get('drag')
    if not isinstance(d, dict) or d.get('id') != oid or d.get('kind') != kind or d.get('part') != part or not isinstance(d.get('preview'), dict):
        fail(what + ': while the button is held ui.inspect drag must report id ' + oid + ', kind ' + kind + ', part ' + part
             + ' and a preview, got ' + json.dumps(d)[:300])
    return d


def no_drag(rep, what):
    if rep.get('drag') is not None:
        fail(what + ': ui.inspect drag must be null, got ' + json.dumps(rep.get('drag'))[:300])


def last(rep, oid, committed, what):
    d = rep.get('lastDrag')
    if not isinstance(d, dict) or d.get('id') != oid or d.get('committed') is not committed:
        fail(what + ': ui.inspect lastDrag must name ' + oid + ' with committed ' + str(committed) + ', got ' + json.dumps(d)[:300])
    return d
