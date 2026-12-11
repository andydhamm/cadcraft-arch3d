# Phase-27 check helpers (the guide tells the truth). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p27lib.inc')).read())
# Builds on the phase-26 library (house, tool, STATE, session, idle, start_plan, ui_script, ok, refused, view,
# open_panels, rect, is_rect, within, overlap, all_ok, png, fail, keep_artifact, ...).
#
# THE CONTRACT this phase adds (the checks drive exactly this):
#   1. Every tool that places an object on a level places it on the level the plan shows (ui.inspect
#      'workspaceView'.'planLevel', the index of that level in 'levels'): walls, rooms, stairs (their bottom level),
#      cabinets, fixtures, furnishings and electrical devices. arch.inspect rows of those objects carry 'level': n.
#   2. A face seen from inside takes the sky light like any other face: in Shaded and Shaded Edges, at the view3d.see
#      point of an interior wall face, the pixel is not near black (Cutaway from above and a camera inside a room).
#   3. ui.inspect 'canvasRect' never overlaps cmdline.state 'rect', in every workspace (Drafting too).
#   4. Driver step {'label': X} counts only widgets drawn this frame whose rect centre lies inside the window and
#      inside the visible (clipped) area of the panel that holds them. No such widget: refused, the error says
#      'not visible'. Two or more and neither 'in' nor 'index': refused, the error says '"in"' and names the panel of
#      each match by the name 'in' takes. 'in' names a panel: a dock panel by the label on its tab ('Tool Sets',
#      '3D View', 'Library', 'Properties', 'Drawing', ...), 'menu' (the menu bar and any open menu), 'command line' or
#      'status bar'; a panel's own tab is not inside it. 'index' picks among the visible matches (inside 'in' when
#      given). The step answers {'at': [x, y], 'rect': [x, y, w, h], 'in': '<panel of the clicked widget>',
#      'matches': ['<panel of each visible match>', ...]}. (A bare 'index' keeps working for the locked checks of
#      earlier phases; the guide test refuses it across panels, rule 9c.)
#   5. Driver step {'scroll': '<panel>', 'to': X} scrolls that panel until the widget labelled X lies wholly inside the
#      panel's visible area, and answers {'rect': [x, y, w, h]}, the widget's rect after scrolling. Refused when no widget
#      of the panel carries X. The form {'scroll': [x, y], 'lines': n} stays.
#   6. ui.inspect gains 'popup': null, or the title of the menu or popup open this frame (a menu by its menu-bar label).
#   7. ui.inspect gains 'layout': {'name': '<layout tab>' | null, 'sheet': '<sheet name>' | null, 'views': ['<view id>']}:
#      the open layout tab (null in model space), the sheet it holds and the arch views drawn on it.
#   8. Driver step {'see': '<id>', 'in': 'plan'} passes when the plan draws the object inside canvasRect and the plan's
#      own pick at its centre finds it (the selection is unchanged); it answers {'at': [x, y], 'picked': '<id>'}, and
#      its error says 'not visible in the plan'. {'see': '<target>', 'click': true} (the 3D form) clicks the 3D view at
#      the pick point once the target is visible. 'plan' and 'click' steps take 'double': true (a double click).
#   9. Guide test rules (each problem a line '<folder>: <what is wrong>'):
#      a. A shot after a model change needs a see: the objects arch.inspect lists (every list it can give) are compared
#         at each shot with the previous shot (the first time with the state after the setup steps). When objects were
#         added or their records changed, a see step (3D or plan form) since the previous shot must name one of them
#         (a surface key 'wall/w0/left' names w0). Changes only to cameras, levels, the sun, the render look or plan
#         views need any see since the previous shot. A new or changed view or sheet needs instead an expect on a
#         ui.inspect reply whose 'layout' names it, between the change and the shot. The problem says 'see'.
#      c. A label step whose answer lists matches in more than one panel, and that has no 'in', is a problem that
#         says '"in"'.
#      b. A shot taken while ui.inspect 'popup' is not null is a problem that says 'menu', unless the shot step has
#         'menu': true.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-26', 'p26lib.inc')).read())

ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
SECTIONS = os.path.join(ROOT, 'docs', 'arch3d', 'guide', 'sections')
GUIDE_TEST = ['cargo', 'test', '-q', '-p', 'cadcraft-ui-egui', '--test', 'guide_sections']


def panel_rect(v, label):
    """The rect of an open dock panel, by its id ('toolSets', 'view3d', 'canvas', ...)."""
    return rect(open_panels(v).get(label), 'the panel ' + label)


def guide_problems(sections):
    """Runs the guide test on a folder of sections {folder: section}; returns (passed, {folder: [problem lines]})."""
    import subprocess, tempfile
    tmp = tempfile.mkdtemp()
    for folder, sec in sections.items():
        os.makedirs(os.path.join(tmp, folder))
        json.dump(sec, open(os.path.join(tmp, folder, 'section.json'), 'w'), indent=1)
    p = subprocess.run(GUIDE_TEST + ['--', 'every_guide_section_follows_the_rules_and_replays_clean', '--exact', '--nocapture'],
                       cwd=ROOT, capture_output=True, text=True, timeout=850, env=dict(os.environ, CADCRAFT_GUIDE_SECTIONS=tmp))
    lines = [l.strip() for l in (p.stdout + p.stderr).splitlines()]
    return p.returncode == 0, {f: [l for l in lines if l.startswith(f + ':')] for f in sections}, (p.stdout + p.stderr)


WALLS27 = {'points': [[8, 5], [16, 5], [16, 13], [8, 13]], 'closed': True, 'thickness': 0.2, 'exterior': True}


def small_section(title, middle, tail=None):
    """A sound small section: a square house, one base cabinet placed by clicks, its picture after a plan see."""
    steps = [
        {'run': 'home.new', 'setup': True}, {'key': 'Escape', 'setup': True}, {'key': 'Escape', 'setup': True},
        {'run': 'wall', 'params': WALLS27, 'setup': True}, {'run': 'roomdetect', 'params': {}, 'setup': True},
        {'shot': 'start', 'caption': 'The square house before the cabinet is placed.'},
        {'label': 'Cabinet', 'say': 'In the Kitchen and Bath group, click **Cabinet**.'},
        {'inspect': True},
        {'expect': {'at': '/reply/session/running', 'equals': 'cabinet'}},
        {'keyword': 'Base', 'say': 'Click **Base** in the command line.'},
        {'plan': [12, 12.8], 'say': 'Click against the north wall to place the cabinet.'},
        {'key': 'Escape'}, {'key': 'Escape'},
        {'run': 'arch.inspect', 'params': {'cabinets': True}},
        {'expect': {'at': '/reply/cabinets', 'len': 1}},
    ] + middle + [
        {'shot': 'placed', 'caption': 'The base cabinet stands against the north wall.'},
        {'run': 'arch.inspect', 'params': {'walls': True}},
        {'expect': {'at': '/reply/walls', 'len': 4}},
        {'shot': 'walls', 'caption': 'The four walls of the house are unchanged.'},
    ] + (tail or [])
    return {'title': title, 'summary': 'Place one base cabinet against the north wall of a square house and show it in the plan.',
            'reference': 'Chief Architect X18 Reference Manual: Cabinets (CHIEF-REFERENCE.md section 6)',
            'start': 'An 8 m square house with one detected room.', 'measurement': 'metric', 'steps': steps}
