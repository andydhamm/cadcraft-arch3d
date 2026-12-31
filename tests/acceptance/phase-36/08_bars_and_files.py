#!/usr/bin/env python3
# Every place has bars of its own: the Tool Bar, the three tabs of the Tool Sets and the edit toolbar. A bar can take any command, lose one,
# change its order, be copied, named, switched, deleted and reset, and only that bar changes. A broken file is refused with the line that is
# wrong and changes nothing. A command this version does not have keeps its place, greyed, and that is said. The bars are the user's: they are
# there after a restart and in the next drawing, and not in the drawing's file.
# A stub fails: "invalid file" without a line, a file read halfway, an unknown command dropped or run, bars that go with the drawing.
# needs: p36-bars-core, p36-bars-command, p36-bars-draw, p36-bars-file, p36-edit-bar
import os, re
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36ui.inc')).read())

START = [R('home.new'), ESC, ESC, R('wall', points=[[4, 2], [12, 2], [12, 8], [4, 8]], closed=True, thickness=0.2, exterior=True)]
DIR = tempfile.mkdtemp()


def T(operation, **params):
    return R('ui.toolbars', operation=operation, **params)


def rows(reply):
    if not isinstance(reply, dict) or not isinstance(reply.get('toolbars'), list):
        fail('ui.toolbars answers {"toolbars": ..}: ' + str(reply)[:200])
    return {x['place']: x for x in reply['toolbars']}


def bare(row):
    return {**{k: v for k, v in row.items() if k != 'rect'}, 'buttons': [{k: v for k, v in b.items() if k != 'rect'} for b in row['buttons']]}


say = pb_script('own bars')
r = say(START + [INSPECT])
pb_ready(r, START + [INSPECT], len(START) + 1, 'a house')
r = say([T('list'), INSPECT])
first = {k: bare(v) for k, v in rows(ok(r, 0, 'ui.toolbars list')).items()}
if {k: bare(x) for k, x in ((x['place'], x) for x in r[1]['reply']['toolbars'])} != first:
    fail('ui.toolbars and ui.inspect tell the same')
draw = [b['command'] for b in first['drafting']['buttons']]
if draw[:2] != ['line', 'pline'] and draw[0] != 'line' or len(draw) < 40 or len(first['architecture']['buttons']) < 60 or first['modeling']['buttons'][0]['command'] != 'box':
    fail('the tabs of the Tool Sets are bars, with the tools they have: ' + str(draw[:4]))

# One bar changes, the others do not; reset brings back what the program came with.
r = say([T('add', place='drafting', command='wall', at=0), T('remove', place='drafting', at=1), T('move', place='drafting', at=0, to=2), T('reset', place='drafting'),
         T('copy', place='drafting', name='Site work'), T('remove', place='drafting', at=0), T('rename', place='drafting', name='Survey'),
         T('show', place='drafting', bar='Drafting'), T('show', place='drafting', bar='Survey'), T('delete', place='drafting', bar='Survey')])
got = [rows(ok(r, i, 'operation ' + str(i))) for i in range(10)]
seq = [pb_commands(x['drafting']) for x in got]
if seq[0] != ['wall'] + draw or seq[1] != ['wall'] + draw[1:] or seq[2] != draw[1:3] + ['wall'] + draw[3:] or not got[2]['drafting']['changed']:
    fail(f'added, taken off, moved: {[x[:4] for x in seq[:3]]}')
if bare(got[3]['drafting']) != first['drafting']:
    fail('reset puts back the bar as it came')
if (got[4]['drafting']['bar'], seq[4], got[4]['drafting']['program']) != ('Site work', draw, False) or got[4]['drafting']['bars'] != ['Drafting', 'Site work']:
    fail('a copy has the buttons and shows: ' + str(got[4]['drafting'])[:200])
if got[6]['drafting']['bars'] != ['Drafting', 'Survey'] or seq[6] != draw[1:] or seq[7] != draw or got[7]['drafting']['bar'] != 'Drafting' or seq[8] != draw[1:]:
    fail('renamed, switched to the other and back')
if bare(got[9]['drafting']) != first['drafting'] or any(bare(g[p]) != first[p] for g in got for p in ('toolbar', 'architecture', 'modeling', 'edit')):
    fail('deleted, the program\'s own shows again; the other places never changed')
for bad, words in ((T('add', place='drafting', command='no.such'), ['no.such']), (T('add', place='attic', command='wall'), ['attic']), (T('remove', place='toolbar', at=999), ['`at`']),
                   (T('delete', place='toolbar'), ['Tool Bar']), (T('rename', place='toolbar', name='Mine'), ['Tool Bar']), (T('copy', place='toolbar', name='Tool Bar'), ['Tool Bar']),
                   (T('copy', place='toolbar', name=' '), ['`name`']), (T('dance'), ['dance']), (T('show', place='toolbar', bar='Nope'), ['Nope'])):
    r = say([bad, T('list')])
    e = refused(r, 0, json.dumps(bad))
    if any(w.lower() not in e.lower() for w in words) or {k: bare(v) for k, v in rows(ok(r, 1, 'list')).items()} != first:
        fail(f'{bad["params"]} is refused, with {words}, and changes nothing: {e}')

# The edit toolbar: a command more, one button less, another order; it holds for every kind of object.
r = say([R('select', handles=['a0000000']), INSPECT, T('remove', place='edit', command='all.copy'), T('add', place='edit', command='wall.framing', at=0), INSPECT, T('reset', place='edit'), INSPECT])
was, now, back = (eb_bar(r, i, 'canvas', 'the edit toolbar') for i in (1, 4, 6))
ids = lambda b: [x['id'] for x in b['buttons']]
if not was or not now or ids(now) != ['wall.framing'] + [x for x in ids(was) if x != 'all.copy'] or ids(back) != ids(was):
    fail(f'the edit toolbar takes a command and loses one: {ids(was)[:4]}, then {ids(now)[:4]}')

# A file, and what is wrong in it.
path = os.path.join(DIR, 'bars.json')
r = say([CLEAR, T('new', place='toolbar', name='Mine'), T('add', place='toolbar', command='wall.split'), T('add', place='toolbar', command='door'), T('add', place='toolbar', command='line'),
         T('copy', place='architecture', name='Short'), T('save', path=path), T('reset'), T('list')])
if {k: bare(v) for k, v in rows(ok(r, 8, 'list')).items()} != first:
    fail('reset without a place: everything as it came')
good = open(path, encoding='utf-8').read().split('\n')


def line_with(text):
    hit = [i for i, l in enumerate(good) if text in l]
    if not hit:
        fail(f'the file has a line with {text}')
    return hit[0]


def broken(name, at, new):
    p = os.path.join(DIR, name + '.json')
    lines = list(good)
    lines[at:at + 1] = new
    open(p, 'w', encoding='utf-8').write('\n'.join(lines))
    return p, at + 1


where = line_with('"wall.split"')
BAD = [('garbage', *broken('garbage', where, ['  }{ ?'])), ('a place that does not exist', *broken('place', line_with('"architecture"'), [good[line_with('"architecture"')].replace('architecture', 'attic')])),
       ('a number for a command', *broken('number', where, [good[where].replace('"wall.split"', '17')])),
       ('a word that is no setting', *broken('word', where, [good[where].replace('"command"', '"comand"')])),
       ('a name without letters', *broken('name', line_with('"Mine"'), [good[line_with('"Mine"')].replace('Mine', '  ')]))]
short = os.path.join(DIR, 'short.json')
open(short, 'w', encoding='utf-8').write('\n'.join(good[:where + 1]))
BAD += [('a file that stops in the middle', short, where + 1)]
other = os.path.join(DIR, 'other.json')
open(other, 'w').write('[1, 2]\n')
BAD += [('another kind of file', other, 1)]
for what, p, line in BAD:
    r = say([T('read', path=p), T('list')])
    e = refused(r, 0, what)
    if not re.search(rf'\bline {line}\b', e):
        fail(f'{what} in line {line}: the refusal names the line: {e}')
    if {k: bare(v) for k, v in rows(ok(r, 1, 'list')).items()} != first:
        fail(f'{what}: nothing is read')
big = os.path.join(DIR, 'big.json')
open(big, 'w').write(' ' * 2_000_000 + '\n'.join(good))
refused(say([T('read', path=big)]), 0, 'a file of 2 MB')
refused(say([T('read', path=os.path.join(DIR, 'nothing-here.json'))]), 0, 'a file that is not there')

# A command this version does not have.
p, _ = broken('later', where, [good[where].replace('wall.split', 'wall.fly')])
r = say([T('read', path=p), INSPECT, STATE])
bar = pb_bar(r, 1, 'toolbar', 'a file of a later version')
if pb_commands(bar) != ['wall.fly', 'door', 'line'] or [b['known'] for b in bar['buttons']] != [False, True, True] or 'wall.fly' not in str(bar['buttons'][0]['why']):
    fail('the unknown command keeps its place, greyed, and it is said: ' + str(bar['buttons'])[:300])
if not is_rect(bar['buttons'][0]['rect']) or 'wall.fly' not in json.dumps(r[0]['reply'].get('unknown')) or not any('wall.fly' in x for x in r[2]['reply']['history']):
    fail('and reading the file says which: ' + str(r[0]['reply'].get('unknown')))
again = os.path.join(DIR, 'again.json')
r = say([dict(click=eb_mid(bar['buttons'][0]['rect'])), STATE, T('save', path=again), dict(restart=True), R('home.new'), INSPECT])
if r[1]['reply']['running'] or open(again, encoding='utf-8').read() != open(p, encoding='utf-8').read():
    fail('pressing it does nothing, and it is written back as it was')
bar = pb_bar(r, 5, 'toolbar', 'after a restart')
if bar['bar'] != 'Mine' or pb_commands(bar) != ['wall.fly', 'door', 'line'] or pb_bar(r, 5, 'architecture', 'after a restart')['bar'] != 'Short':
    fail('after a restart, in another drawing, the bars are there: ' + str(bar)[:200])
r = say([INSPECT, T('copy', place='modeling', name='Solids'), T('reset', place='toolbar'), INSPECT, T('delete', place='modeling')])
docs = [r[i]['reply']['session']['documents'] for i in (0, 3)]
if docs[0] != docs[1]:
    fail(f'the bars are the user\'s, not the drawing\'s: changing one does not touch the drawing: {docs}')

# Settings with bars that cannot be read lose the bars, not the window's arrangement, and it is said.
prof = say.profile
prof['workspace']['toolbars'] = dict(bars=[dict(place='attic')])
prof['workspace']['showStatusBar'] = False
r = say([dict(restart=True, profile=prof), R('home.new'), INSPECT, STATE])
if r[0].get('ok') is not True or r[2]['reply']['ui']['showStatusBar'] or bare(pb_bar(r, 2, 'toolbar', 'broken settings')) != first['toolbar']:
    fail('settings with broken bars: the rest is read, the program\'s own bars show: ' + json.dumps(r[0])[:200])
if not any('toolbars' in x.lower() for x in r[3]['reply']['history']):
    fail('and it is said: ' + str(r[3]['reply']['history']))
print('PASS 08')
