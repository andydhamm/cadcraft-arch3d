# The Architecture tool set and menu (workspace.catalog): the groups are the twelve of the brief in house-drawing order,
# every tool names a registered command, no group holds more than 8 tools, the named tools are there; every command
# registered under the Architecture menu (fixtures/architecture_commands.txt lists the ones of the pre-phase build)
# is reachable within two submenu levels, no menu level is longer than 16 entries, and the submenus are the tool set's
# groups plus Library and Detect. The Drafting and Modeling tabs remain. No command id went away.
# needs: p23-ui-script, p23-arch-toolset, p23-menu-registrations, p23-menu-catalog
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p23lib.inc')).read())

GROUPS = ['Walls', 'Doors and Windows', 'Rooms and Levels', 'Stairs and Railings', 'Roof and Ceilings', 'Foundation and Deck',
          'Kitchen and Bath', 'Electrical and Lighting', 'Site and Terrain', 'Dimensions and Schedules', 'Views and Sheets', 'Render']
before = [l.strip() for l in open(fixture('architecture_commands.txt')) if l.strip()]
res, out, _ = ui_script([{"run": "workspace.catalog", "params": {}}, {"inspect": True},
                         {"control": "ui.set", "params": {"toolsetTab": "Drafting"}}, {"inspect": True}])
cat = ok(res, 0, 'workspace.catalog')
ts = cat.get('toolSet') or {}
names = [g.get('name') for g in ts.get('groups', [])]
if ts.get('tab') != 'Architecture' or names != GROUPS:
    fail(f"the Architecture tool set's groups must be {GROUPS}, got tab {ts.get('tab')!r} groups {names}")
registered = set(cat.get('architectureCommands') or [])
missing = [c for c in before if c not in registered]
if missing:
    fail(f"{len(missing)} commands that were under the Architecture menu before this phase are no longer registered there: {missing[:8]}")
tools = {}
for g in ts['groups']:
    t = g.get('tools') or []
    if not 1 <= len(t) <= 8:
        fail(f"group {g['name']} holds {len(t)} tools (1 to 8)")
    for x in t:
        if not x.get('label') or not x.get('command'):
            fail(f"a tool in {g['name']} lacks a command or label: {x}")
        tools[x['command']] = g['name']
# Every tool is a real command: running it with nonsense params must not answer "unknown command".
probe, _, _ = ui_script([{"run": c, "params": {"__probe__": True}} for c in sorted(tools)] + [{"run": "no.such.command.p23", "params": {}}], launch='sample')
unknown = str(probe[-1].get('error', ''))
if probe[-1].get('ok') is not False or not unknown:
    fail("the driver must report an unknown command as an error")
for c, r in zip(sorted(tools), probe):
    if r.get('ok') is False and str(r.get('error', '')) == unknown.replace('no.such.command.p23', c):
        fail(f"the tool set names {c!r} (group {tools[c]}), which is not a registered command")
for c, g in (('wall', 'Walls'), ('door', 'Doors and Windows'), ('window', 'Doors and Windows'), ('stair', 'Stairs and Railings'),
             ('railing', 'Stairs and Railings'), ('level', 'Rooms and Levels'), ('cabinet', 'Kitchen and Bath'), ('countertop', 'Kitchen and Bath')):
    if tools.get(c) != g:
        fail(f"the {c} tool belongs in {g}, it is in {tools.get(c)!r}")
menu = cat.get('menu') or {}
if menu.get('name') != 'Architecture':
    fail("workspace.catalog menu must be the Architecture menu")
subs = [i.get('name') for i in menu.get('items', []) if 'items' in i]
if subs != GROUPS + ['Library', 'Detect']:
    fail(f"the Architecture menu's submenus must be the tool set's groups plus Library and Detect, got {subs}")
reach = set()


def walk(node, depth):
    items = node.get('items') or []
    if len(items) > 16:
        fail(f"the menu level {node.get('name')!r} has {len(items)} entries (at most 16)")
    for i in items:
        if 'items' in i:
            if depth >= 2:
                fail(f"submenu {i.get('name')!r} is deeper than two levels")
            walk(i, depth + 1)
        else:
            reach.add(i.get('command'))


walk(menu, 0)
lost = sorted(registered - reach)
if lost:
    fail(f"{len(lost)} Architecture commands are not in the menu: {lost[:8]}")
if len(registered) < len(before):
    fail(f"only {len(registered)} commands are registered under Architecture, {len(before)} were")
if view(res, 1).get('toolsetTab') != 'Architecture':
    fail("Home Design opens the Tool Sets on the Architecture tab")
ok(res, 2, 'ui.set toolsetTab Drafting')
if view(res, 3).get('toolsetTab') != 'Drafting':
    fail("the Drafting tab stays beside Architecture: ui.set {toolsetTab: Drafting} did not select it")
print(f"ok: {len(tools)} tools in 12 groups; {len(reach)} Architecture commands within two submenu levels")
print("PASS 05")
