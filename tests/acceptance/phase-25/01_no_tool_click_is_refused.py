# No tool click is refused: for every tool of the Architecture tool set, in a plan with a square house, a click
# either starts the tool (cmdline.state reports it running with a prompt) or runs it at once, and the command
# line never shows "invalid parameters".
# needs: p25-tool-level, p25-tool-foundation, p25-tool-roofauto, p25-tool-roofplane, p25-tool-tray, p25-tool-soffit, p25-tool-niche, p25-tool-split-wall, p25-tool-room-label, p25-tool-room-moldings, p25-tool-countertop, p25-tool-backsplash, p25-tool-cabinet-fill, p25-tool-outlet-switch, p25-tool-lightfixture, p25-tool-connection, p25-tool-outlets-auto, p25-tool-lightset, p25-tool-site, p25-tool-terrain, p25-tool-terrain-queries, p25-tool-plant, p25-tool-dimauto, p25-tool-schedule, p25-tool-elevation-section, p25-tool-camera, p25-tool-sheet, p25-tool-sun, p25-tool-look, p25-tool-archdetect, p25-tool-drive-dimension-planview, p25-deck-and-railing-finish, p25-stair-by-clicks, p25-edit-opening-on-selection, p25-move-opening-by-click, p25-tool-drive-dimension-planview
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p25lib.inc')).read())

TOOLS = [["Wall", "wall", 0], ["Niche", "niche", 0], ["Split Wall", "wall.split", 0], ["Detect from Linework", "archdetect", 0], ["Door", "door", 0], ["Window", "window", 0], ["Garage Door", "garagedoor", 0], ["Edit Opening", "opening.edit", 0], ["Move Opening", "arch.opening.move", 0], ["Room", "room", 0], ["Level", "level", 0], ["Room Detect", "roomdetect", 0], ["Room Label", "room.label", 0], ["Show Level", "level.show", 0], ["Room Moldings", "room.moldings", 0], ["Stair", "stair", 0], ["Railing", "railing", 0], ["Roof Automatic", "roofauto", 0], ["Roof Plane", "roofplane", 0], ["Tray Ceiling", "tray", 0], ["Soffit", "soffit", 0], ["Foundation", "foundation", 0], ["Deck", "deck", 0], ["Cabinet", "cabinet", 0], ["Countertop", "countertop", 0], ["Fixture", "fixture", 0], ["Fill Cabinet Run", "cabinet.fill", 0], ["Backsplash", "backsplash", 0], ["Light Fixture", "lightfixture", 0], ["Outlet", "outlet", 0], ["Switch", "switch", 0], ["Light Set", "lightset", 0], ["Connection", "connection", 0], ["Auto Outlets", "outlets.auto", 0], ["Site Location", "site", 1], ["Terrain", "terrain", 1], ["Plant", "plant", 1], ["Contours", "terrain.contours", 1], ["Cut and Fill", "terrain.volumes", 1], ["Auto Exterior Dimensions", "dimauto", 1], ["Schedule", "schedule", 1], ["Drive Dimension", "dimdrive", 1], ["New Plan View", "planview", 1], ["Elevation", "elevation", 1], ["Section", "section", 1], ["Camera", "camera", 1], ["Sheet", "sheet", 1], ["Render Look", "look", 1], ["Sun", "sun", 1]]
ONCE = ('roofauto', 'roomdetect', 'dimauto', 'terrain.volumes', 'archdetect', 'level.show')   # these have nothing to ask and run at once
# (Show Level in this one-level house has nothing to offer and says so: "There is only one level.")
steps = house() + [STATE]
at = {}
for label, cmd, lower in TOOLS:
    steps += tool(label, bool(lower)) + [STATE, {"key": "Escape"}, {"key": "Escape"}]
    at[label] = len(steps) - 3
r, out, _ = ui_script(steps, timeout=850)
refused_tools, silent, started = [], [], 0
prev = session(r, len(house()))['history']
for label, cmd, lower in TOOLS:
    i = at[label]
    click = r[i - 1]
    if not isinstance(click, dict) or click.get('ok') is not True:
        fail(f"the tool {label!r} was not found in the tool set (a label step): {json.dumps(click)[:300]}")
    s = session(r, i)
    new = [line for line in s['history'] if line not in prev] or s['history'][-2:]
    prev = s['history']
    if any('invalid parameters' in str(line).lower() for line in new):
        refused_tools.append(label)
    elif s.get('running') == cmd and str(s.get('prompt') or '').strip():
        started += 1
    elif cmd in ONCE and s.get('running') is None and new:
        started += 1                       # nothing to ask: it ran at once and logged what it did
    else:
        silent.append(f"{label} (running {s.get('running')!r}, last line {str(new[-1] if new else '')[:70]!r})")
if refused_tools:
    fail(f"{len(refused_tools)} tool(s) still answer a click with \"invalid parameters\": {', '.join(refused_tools)}")
if silent:
    fail(f"{len(silent)} tool(s) do not start their command with a prompt (only Roof Automatic, Room Detect, Auto Exterior Dimensions, Cut and Fill, Detect from Linework and, in a one-level plan, Show Level may run at once): {', '.join(silent)}")
print(f"ok: {started} of {len(TOOLS)} Architecture tools start or run on a click, none is refused")
print("PASS 01")
