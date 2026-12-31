# Phase-36 check helpers for the commands (cadcraft-cli). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36lib.inc')).read())
# It loads phase 31's library (which loads the earlier ones). Names defined here start with pb_ / PB_.
# Parameters are written as dict(...) or keywords, never as a brace literal behind a command's name.
#
# THE CONTRACT (engine). An item of the project has a name of its own: "level:0", "plan:Level 1", "view:v0", "camera:Front", "sheet:A1",
# "layout:Layout1", "schedule:sc0", "saved:Corner" (kind, colon, what its own command calls it).
#   project.list -> "items": [{"item", "group", "kind", "name", "note", "level", "open", "active", "pinned"}], "groups": [{"group", "name", "count"}]
#     groups, in this order: pinned floors plans views cameras sheets schedules framing saved. An item stands in one of them, once: a pinned one
#     in "pinned"; a plan view of kind framing and an elevation that shows the frame in "framing"; layouts that are no sheet behind the sheets.
#   project.open item; project.rename item name; project.delete item; project.pin item [on]; project.order item before (an item of its group, or
#   null: to the end); project.place item [sheet] [at: mm on the paper] [scale]. Each is one undo step (open: as the kind's own command is).
import os
__p36_file, __file__ = __file__, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')
exec(open(__file__).read())
__file__ = __p36_file


def pb_c(name, /, **params):
    return cmd(name, params)


PB_LIST = pb_c('project.list')
PB_UNDO = pb_c('u')
PB_GROUPS = ['pinned', 'floors', 'plans', 'views', 'cameras', 'sheets', 'schedules', 'framing', 'saved']
# 8 x 6 m, two floors, one or more of everything the project browser lists. The model tab stays the current one.
PB_HOUSE = [
    pb_c('wall', points=[[0, 0], [8, 0], [8, 6], [0, 6]], closed=True, thickness=0.2, exterior=True, height=2.7),
    pb_c('door', wall='w0', offset=2.0, width=0.9), pb_c('roomdetect'), pb_c('level', above='Level 1', name='Upper'),
    pb_c('planview', name='Furniture'), pb_c('planview', name='Tiles'),
    pb_c('elevations'), pb_c('section', **{'from': [4, -2], 'to': [4, 8], 'name': 'Cut A'}),
    pb_c('camera', name='Front', kind='orbit', azimuth=200), pb_c('camera', name='Garden', kind='orbit', azimuth=20),
    pb_c('schedule', kind='room', at=[20, 0]), pb_c('schedule', kind='door', at=[30, 0]),
    pb_c('framing', enabled=True), pb_c('framing.plan', level=0), pb_c('framing.walls', ids=['w0']),
    pb_c('sheet', name='A1', title='Plans', views=[dict(view='Furniture', scale=100), dict(camera='Front', width=120)]),
    pb_c('sheet', name='A2', title='Outside', view='v0', scale=100),
    pb_c('view', option='save', name='Corner'), pb_c('level.show', level=0, keepView=True)]
# What the old places know, asked in this order.
PB_KNOW = [pb_c('planview.list'), pb_c('sheet.list'), pb_c('camera.list'), pb_c('layout.list'), pb_c('view', option='list'),
           pb_c('arch.inspect', views=True, schedules=True, levels=True)]


def pb_do(cmds):
    """(refusals, replies): a reply for each command, None for one that printed none. The command line prints nothing for an empty reply, so
    each command is followed by view.get, whose reply marks its end."""
    mark = pb_c('view.get')
    rc, _, so, se = run([x for c in cmds for x in (c, mark)], expect_ok=False)
    try:
        lines = [json.loads(line) for line in so.splitlines() if line.strip()]
    except ValueError as e:
        fail(f'a reply is no JSON: {e}')
    out, k = [], 0
    for c in cmds:
        ends = isinstance(lines[k], dict) and 'viewportPx' in lines[k] if k < len(lines) else True
        if ends and c != mark:
            out.append(None)
        else:
            out.append(lines[k] if k < len(lines) else None)
            k += 1
        k += 1
    return errors(se) or ([se[-300:]] if rc else []), out


def pb_run(setup, cmds, what):
    """The replies of `cmds` after `setup`; a refused set-up is never taken for the missing feature."""
    bad, rr = pb_do(setup)
    if bad:
        print(f'SETUP REFUSED: {what}: ' + ' | '.join(bad[:3]))
        sys.exit(3)
    bad, rr = pb_do(setup + cmds)
    if bad:
        fail(what + ': refused: ' + ' | '.join(bad[:3]))
    return rr[len(setup):]


def pb_refused(setup, bad, words, what):
    """Each of `words` stands in the refusal of `bad`, and the project is what it was."""
    said, rr = pb_do(setup + [PB_LIST, bad, PB_LIST])
    said = ' '.join(said)
    if 'unknown command' in said or not said:
        fail(what + ': it must be refused: ' + said[:200])
    for w in words:
        if w.lower() not in said.lower():
            fail(f'{what}: the refusal must say {w!r}: {said[:300]}')
    lists = [r for r in rr if isinstance(r, dict) and 'items' in r and 'groups' in r]
    if len(lists) != 2 or lists[0] != lists[1]:
        fail(what + ': a refusal changes nothing')


def pb_known(k):
    """The items the old places know, by group, from the replies to PB_KNOW: (item, name), in their own order."""
    plans, sheets, cams, layouts, saved, arch = k
    sheet_names = [s['name'] for s in sheets['sheets']]
    views = [('view:' + v['id'], v['name'], v.get('framing') is True) for v in arch['views']]
    return {
        'floors': [(f"level:{l['index']}", l['name']) for l in sorted(arch['levels'], key=lambda l: -l['elevation'])],
        'plans': [('plan:' + p['name'], p['name']) for p in plans['planViews'] if p['kind'] != 'framing'],
        'views': [(i, n) for i, n, f in views if not f],
        'cameras': [('camera:' + c['name'], c['name']) for c in cams['cameras']],
        'sheets': [('sheet:' + n, n) for n in sheet_names]
                  + [('layout:' + l['name'], l['name']) for l in sorted(layouts, key=lambda l: l['tabOrder']) if l['name'] not in sheet_names],
        'schedules': [('schedule:' + s['id'], s['name']) for s in arch['schedules']],
        'framing': [('plan:' + p['name'], p['name']) for p in plans['planViews'] if p['kind'] == 'framing'] + [(i, n) for i, n, f in views if f],
        'saved': [('saved:' + v['name'], v['name']) for v in saved['views']]}


def pb_groups(listed):
    """{group: [(item, name)]} of a project.list reply, in its order; every item once and in the right order of groups."""
    ids = [i['item'] for i in listed['items']]
    if len(set(ids)) != len(ids):
        fail('an item stands twice in project.list: ' + str([i for i in ids if ids.count(i) > 1][:4]))
    if [g['group'] for g in listed['groups']] != PB_GROUPS or any(not g['name'] for g in listed['groups']):
        fail('project.list names the groups ' + str(PB_GROUPS) + ': ' + str(listed['groups'])[:300])
    order = [PB_GROUPS.index(i['group']) for i in listed['items']]
    if order != sorted(order):
        fail('the items of project.list stand group by group')
    out = {g: [(i['item'], i['name']) for i in listed['items'] if i['group'] == g] for g in PB_GROUPS}
    if [g['count'] for g in listed['groups']] != [len(out[g]) for g in PB_GROUPS]:
        fail('the counts of the groups: ' + str(listed['groups']))
    if any(i['pinned'] is not (i['group'] == 'pinned') or i['kind'] != i['item'].split(':')[0] for i in listed['items']):
        fail('pinned items stand in the group of the pinned ones, and the kind is the word before the colon')
    return out


def pb_same(listed, know, what, pins=()):
    """project.list has what the old places know: each once, under the same name, in the same order; the pinned ones above."""
    have, want = pb_groups(listed), pb_known(know)
    for g in PB_GROUPS[1:]:
        rest = [x for x in want[g] if x[0] not in pins]
        if have[g] != rest:
            fail(f'{what}: {g}: the project has {have[g]}, the old places know {rest}')
    if [x[0] for x in have['pinned']] != list(pins):
        fail(f"{what}: pinned: {have['pinned']}, wanted {list(pins)}")
