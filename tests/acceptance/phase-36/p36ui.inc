# Phase-36 check helpers for the window. A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36ui.inc')).read())
# It loads phase 35's window library (through it phase 29's: ui_script, ok, all_ok, P, SECTIONS, GUIDE_TEST). Names defined here start with
# pb_ / PB_.
#
# THE CONTRACT (window). rect: [x, y, w, h] in points, null when the thing is not drawn (scrolled away, behind another tab).
#  1. The panel "project" (ui.dock operation open panel project; Window > Project Browser). ui.inspect "projectBrowser": null while it is not
#     shown, else
#       {"rect", "search": "", "focused": item | null,
#        "groups": [{"group", "name", "count", "closed": bool, "rect"}],
#        "rows": [{"item", "group", "name", "note", "open", "active", "pinned", "rect"}],     what the tree holds: without closed groups and what
#                                                                                            the search leaves out, drawn or not
#        "drawn": how many rows were drawn in the last frame, "openMs": the time the panel took in the first frame after it was opened,
#        "worstMs": the longest it took in a later one,
#        "rename": {"item", "text", "why": null | "..."} | null,
#        "menu": {"item", "buttons": [{"id", "name", "command", "enabled", "why", "rect"}]} | null,
#        "drag": {"item", "to": "before <item>" | "end <group>" | "sheet" | null} | null,
#        "picture": {"item", "state": "asked" | "making" | "ready" | "none", "why": null | "...", "rect", "digest": "<hex>" | null, "made": n} | null}
#     made: how many pictures were made since the program started.
#  2. ui.toolbars {"operation", ..}: list | show | new | copy | rename | delete | reset | add | remove | move | save | read. The bar is named by "place"
#     (toolbar, architecture, drafting, modeling, edit) and "bar" (its name; left out: the one that shows there). Buttons are counted from 0
#     through all groups of the bar. Every operation answers as list does.
#     ui.inspect "toolbars": one row per place, the bar that shows there:
#       [{"place", "bar", "program": true for the program's own, "changed": bool, "bars": [names], "rect",
#         "buttons": [{"command", "name", "group", "large", "known": bool, "why": null | "...", "rect"}]}]
#  3. ui.dialog.toolbars opens the window Customize Toolbars. ui.inspect "toolbarDialog": null, or
#       {"rect", "place", "bar", "search", "note", "commands": [{"command", "name", "rect"}], "buttons": [{"command", "group", "known", "selected", "rect"}],
#        "controls": {id: rect}}      ids: search name place bar new copy rename delete reset resetAll remove save read
#     Double click on a command: it goes to the end of the bar. A command, or a button, dragged onto a button goes before it.
import os
__p36u_file, __file__ = __file__, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-35', 'p35ui.inc')
exec(open(__file__).read())
__file__ = __p36u_file

PB_LIST = R('project.list')


def pb_house():
    """8 x 6 m from 4, 2; two floors, plan views Beds and Tiles, elevations v0..v3, cameras Front and Garden, schedule sc0, sheets A1 and A2."""
    return [R('home.new'), ESC, ESC,
            R('wall', points=[[4, 2], [12, 2], [12, 8], [4, 8]], closed=True, thickness=0.2, exterior=True, height=2.7),
            R('door', wall='w0', offset=2.0, width=0.9), R('roomdetect'), R('level', above='Level 1', name='Upper'),
            R('planview', name='Beds'), R('planview', name='Tiles'), R('elevations'),
            R('camera', name='Front', kind='orbit', azimuth=200), R('camera', name='Garden', kind='orbit', azimuth=20),
            R('schedule', kind='room', at=[20, 0]), R('sheet', name='A1', title='Plans', view='Beds', scale=100),
            R('sheet', name='A2', title='Outside', view='v0', scale=100), R('layout.set', name='Model')]


PB_OPEN = R('ui.dock', operation='open', panel='project')


def pb_ready(r, steps, n, what):
    """The first n steps are set-up: a refusal there is not the missing feature."""
    for i in range(n):
        if r[i].get('ok') is not True:
            print('SETUP REFUSED: ' + what + ' ' + json.dumps(steps[i]) + json.dumps(r[i])[:300])
            sys.exit(3)


def pb_tree(r, i, what='the project browser'):
    rep = ok(r, i, what)
    t = rep.get('projectBrowser') if isinstance(rep, dict) else None
    if not isinstance(t, dict):
        fail(what + ': ui.inspect has no projectBrowser while the panel is open')
    return t


def pb_row(tree, item, what='the tree', drawn=True):
    hits = [x for x in tree['rows'] if x['item'] == item]
    if len(hits) != 1:
        fail(f'{what}: {item} stands {len(hits)} times in the tree')
    if drawn and not hits[0]['rect']:
        fail(f'{what}: {item} is not drawn')
    return hits[0]


def pb_bar(r, i, place, what):
    rep = ok(r, i, what)
    rows = rep.get('toolbars') if isinstance(rep, dict) else None
    if not isinstance(rows, list) or [x.get('place') for x in rows] != ['toolbar', 'architecture', 'drafting', 'modeling', 'edit']:
        fail(what + ': ui.inspect has "toolbars", a row for each of the five places')
    return next(x for x in rows if x['place'] == place)


def pb_commands(bar):
    return [b['command'] for b in bar['buttons']]


def pb_dialog(r, i, what):
    rep = ok(r, i, what)
    d = rep.get('toolbarDialog') if isinstance(rep, dict) else None
    if not isinstance(d, dict):
        fail(what + ': ui.inspect has no toolbarDialog while Customize Toolbars is open')
    return d


def pb_script(what, **top):
    """Grows a script: say(steps) runs all steps so far and the new ones, and gives the replies to the new ones."""
    done = []

    def say(steps):
        start = len(done)
        done.extend(steps)
        r, out, prof = ui_script(done, timeout=850, **top)
        say.out, say.profile = out, prof
        return r[start:]
    return say
