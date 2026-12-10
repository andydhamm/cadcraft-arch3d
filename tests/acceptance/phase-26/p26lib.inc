# Phase-26 check helpers (no typed choices; every picture shows its subject). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p26lib.inc')).read())
# Builds on the phase-25 library (house, tool, STATE, session, idle, start_plan, ui_script, ok, view, open_panels,
# is_rect, fail, keep_artifact, ...).
#
# THE CONTRACT this phase adds (the checks drive exactly this):
#   1. Control method cmdline.state gains
#        'rect': [x, y, w, h] | null     everything the command line draws and takes clicks on this frame: the input
#                                        row, the options strip, the history lines (window points)
#        'keywordWidgets': [{'keyword': '..', 'rect': [x, y, w, h]}]   one entry per keyword of the running prompt,
#                                        in the prompt's order: the clickable widget drawn for it this frame
#      Every keyword widget lies inside 'rect' and inside the window, and no two overlap. A prompt too long for
#      the input row moves its keywords to an options strip (rows above the input row, part of 'rect').
#   2. Driver step {'keyword': 'Save'} clicks the centre of that keyword's widget (exact text, else ignoring ASCII
#      case); {'keyword': 1} clicks the prompt's second keyword. It is refused when no prompt is running, when the
#      prompt has no such keyword, or when the widget is not inside the window and the command line's rect.
#   3. ui.inspect 'canvasRect' is the area that takes plan clicks. In Home Design the plan ends above the command
#      line: canvasRect and cmdline.state 'rect' never overlap.
#   4. A tool that cannot do what a click asked says why as a sentence in the history, without the lead
#      'invalid parameters for', and keeps running. Commands run directly (run steps, MCP, CLI) keep their errors.
#   5. Edit Opening, keyword Grille: two numbers in turn, the bars across and then the bars down. No prompt takes JSON.
#   6. Material Painter: started from the tool set it asks for a material, and a click on a material tile of the
#      Library (category Materials) answers it. Then a plan click on a wall or within 0.25 m of one of its faces
#      paints the face on the click's side of the wall's centre line; a click inside a room, further from its
#      walls, paints the room's floor; Enter ends. Browsing the Library does not cancel the painter.
#   7. Control method view3d.see {'target': '<arch id or surface key>'} -> {'visible': bool, 'at': [x, y] | null,
#      'struck': '..' | null}: whether a pick at the target's projected centre, in the 3D panel's view as it is now,
#      strikes the target. The driver and guide step {'see': '<target>'} succeeds only when it does; its error says
#      'not visible'.
#   8. CADCRAFT_GUIDE_SECTIONS=<dir> makes the guide test every_guide_section_follows_the_rules_and_replays_clean
#      read its sections from <dir>. Each problem it reports is a line '<folder>: <what is wrong>'.
#   9. Guide rule: a text step types a value. It is a break when it types one of the running prompt's keywords (the
#      message says 'keyword'), anything that parses as a JSON object, array or string ('JSON'), a library item id
#      ('library'), an object or surface id ('object or surface id'), or when no command is running.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-25', 'p25lib.inc')).read())

E = [{'key': 'Enter'}]
WINDOW = [0, 0, SIZE[0], SIZE[1]]


def KW(k):
    return {'keyword': k}


def within(inner, outer, slack=0.5):
    return (inner[0] >= outer[0] - slack and inner[1] >= outer[1] - slack and inner[0] + inner[2] <= outer[0] + outer[2] + slack
            and inner[1] + inner[3] <= outer[1] + outer[3] + slack)


def overlap(a, b, slack=0.5):
    return (a[0] + a[2] > b[0] + slack and b[0] + b[2] > a[0] + slack and a[1] + a[3] > b[1] + slack and b[1] + b[3] > a[1] + slack)


def all_ok(results, steps, start, what):
    for j in range(start, len(steps)):
        s = steps[j]
        if any(k in s for k in ('label', 'plan', 'keyword', 'run', 'click')):
            r = results[j]
            if not isinstance(r, dict) or r.get('ok') is not True:
                fail(what + ': the step ' + json.dumps(s) + ' (step ' + str(j) + ') failed: ' + json.dumps(r)[:400])


def new_lines(before, after):
    return [l for l in after['history'] if l not in before['history']]


def widgets(s, what):
    """The keyword widgets of a cmdline.state reply, checked for shape: [(keyword, rect)]."""
    w = s.get('keywordWidgets')
    if not isinstance(w, list):
        fail(what + ': cmdline.state must list keywordWidgets: ' + json.dumps(s)[:300])
    out = []
    for e in w:
        if not isinstance(e, dict) or not isinstance(e.get('keyword'), str) or not is_rect(e.get('rect')):
            fail(what + ': a keyword widget needs a keyword and a rect with a size: ' + json.dumps(e)[:200])
        out.append((e['keyword'], e['rect']))
    return out
