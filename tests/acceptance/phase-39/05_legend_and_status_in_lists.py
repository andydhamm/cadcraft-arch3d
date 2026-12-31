#!/usr/bin/env python3
# A legend for each stage, and the status in the lists (phase 39, item A5). A legend of a stage view
# carries one row for each status the view really shows, with the sample the plan beside it draws;
# schedules take a status column and a status filter, and the demolition list counts what goes.
# A stub fails: no status rows, a row for a status the view does not show, a filter that lists the
# demolished things as standing, or a demolished wall counted at its centre-line length.
import json, os, re, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p39lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p39-legend-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')

STAGES = cmd('planview.stages', {})
MARK_W4 = cmd('arch.status', {"ids": ["w4"], "status": "demolish"})
NEW_WALL = cmd('wall', {"points": [[3, 0], [3, 8]], "thickness": 0.2})
LOOK = cmd('arch.inspect', {"schedules": True})


def schedules(rr, nth=-1):
    hits = [r for r in rr if isinstance(r, dict) and isinstance(r.get('schedules'), list)]
    if not hits:
        fail(f"no schedules reply: {json.dumps(rr)[:400]}")
    return hits[nth]['schedules']


def only(rr, kind, nth=-1):
    found = [s for s in schedules(rr, nth) if s.get('kind') == kind]
    if len(found) != 1:
        fail(f"one {kind} schedule: {[s.get('kind') for s in schedules(rr, nth)]}")
    return found[0]


def status_rows(sched):
    """The status rows of a legend: the ones whose name is a status, in row order."""
    names = {'Existing', 'To be demolished', 'New'}
    return [r for r in sched['rows'] if r['cells'][2] in names]


def legend_of(setup, view, what):
    return only(st_go(setup + [cmd('schedule', {"kind": "legend", "view": view, "columns": ["symbol", "code", "name", "count"]}), LOOK], what), 'legend')


# 1. Demolition: Existing (grey, solid, hollow) and To be demolished (dashed, hollow).
demo = legend_of(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES], "Demolition", "legend of Demolition")
got = status_rows(demo)
if [r['cells'][2] for r in got] != ['Existing', 'To be demolished']:
    fail(f"Demolition legend status rows: {[r['cells'] for r in got]}")
existing, demolished = got
if existing.get('ink') != [128, 128, 128] or existing.get('fill') is not None or not existing.get('symbol') \
        or len(existing['symbol']) != 1 or len(existing['symbol'][0]) != 2:
    fail(f"the Existing sample is one grey solid line, hollow: {existing}")
if demolished.get('ink') is not None or demolished.get('fill') is not None or demolished.get('filled') or not demolished.get('symbol') \
        or len(demolished['symbol']) < 2:
    fail(f"the To be demolished sample is dashed (several pieces), hollow, in the table's own ink, not fixed black: {demolished}")
if demolished['cells'][1] == existing['cells'][1]:
    fail("the two status rows have codes of their own")

# 2. New Work: Existing (grey, solid, hollow) and New (filled).
new = legend_of(ST_HOUSE + [MARK_W4, NEW_WALL, STAGES], "New Work", "legend of New Work")
got = status_rows(new)
if [r['cells'][2] for r in got] != ['Existing', 'New']:
    fail(f"New Work legend status rows: {[r['cells'] for r in got]}")
existing, fresh = got
if existing.get('ink') != [128, 128, 128] or existing.get('fill') is not None:
    fail(f"the Existing sample in New Work is grey and hollow: {existing}")
if fresh.get('ink') is not None or fresh.get('fill') is not None or fresh.get('filled') is not True or not fresh.get('symbol'):
    fail(f"the New sample is filled in the table's own ink, not a black block: {fresh}")

# 3. A view without a stage gets no such row; a stage with nothing of the second status gets only Existing.
plain = legend_of(ST_HOUSE + [cmd('door', {"wall": "w0", "offset": 2.0, "width": 0.9})], "Floor Plan", "legend of Floor Plan")
if status_rows(plain):
    fail(f"a stage-less view has no status row: {[r['cells'] for r in plain['rows']]}")
quiet = legend_of(ST_HOUSE + [STAGES], "Demolition", "a demolition view with no marks")
if [r['cells'][2] for r in status_rows(quiet)] != ['Existing']:
    fail(f"nothing demolished: only Existing: {[r['cells'] for r in quiet['rows']]}")
print("ok: each stage legend has one row a status the view really shows, with its sample")

# 4. The last demolished object is set back to existing: its row goes without a command; undo brings it back.
#    A demolished cabinet keeps the row after the wall is set back: the rule is for every kind.
rr = st_go(ST_HOUSE + [MARK_W4, cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 5.0, "width": 0.9}),
                       cmd('arch.status', {"ids": ["cb0"], "status": "demolish"}), STAGES,
                       cmd('schedule', {"kind": "legend", "view": "Demolition", "columns": ["symbol", "code", "name", "count"]}), LOOK,
                       cmd('arch.status', {"ids": ["w4"], "status": "existing"}), LOOK,
                       cmd('arch.status', {"ids": ["cb0"], "status": "existing"}), LOOK,
                       'undo {}', LOOK, 'undo {}', LOOK], "set the demolished things back")
looks = [r for r in rr if isinstance(r, dict) and isinstance(r.get('schedules'), list)]
if len(looks) != 5:
    fail(f"five schedules looks: {len(looks)}")
def names_of(look):
    found = [s for s in look['schedules'] if s.get('kind') == 'legend']
    if len(found) != 1:
        fail(f"one legend in the schedules look: {[s.get('kind') for s in look['schedules']]}")
    return [r['cells'][2] for r in status_rows(found[0])]
if names_of(looks[0]) != ['Existing', 'To be demolished']:
    fail(f"both demolished: {names_of(looks[0])}")
if names_of(looks[1]) != ['Existing', 'To be demolished']:
    fail(f"the demolished cabinet keeps the row after the wall is set back: {names_of(looks[1])}")
if names_of(looks[2]) != ['Existing']:
    fail(f"the last demolished object set back: the row goes without a command: {names_of(looks[2])}")
if names_of(looks[3]) != ['Existing', 'To be demolished'] or names_of(looks[4]) != ['Existing', 'To be demolished']:
    fail(f"undo brings the rows back: {names_of(looks[3])}, {names_of(looks[4])}")
print("ok: a status row comes and goes by itself after every edit and undo, for walls and cabinets")

# 5. The status column and filter for windows: 3 windows, one demolished, one new, one existing.
WIN_HOUSE = ST_HOUSE + [
    cmd('window', {"wall": "w0", "offset": 2.0, "width": 1.0, "height": 1.2, "sill": 0.9}),   # o0
    cmd('window', {"wall": "w0", "offset": 4.5, "width": 1.2, "height": 1.2, "sill": 0.9}),  # o1
    cmd('window', {"wall": "w0", "offset": 7.0, "width": 0.9, "height": 1.2, "sill": 0.9}),  # o2
    cmd('arch.status', {"ids": ["o0"], "status": "demolish"}),
    cmd('arch.status', {"ids": ["o1"], "status": "new"}),
]
def win_sched(**kw):
    return cmd('schedule', {"kind": "window", "columns": ["number", "count", "status"], **kw})


def win_rows(setup, what):
    return only(st_go(setup + [win_sched(), LOOK], what), 'window')['rows']


rows = win_rows(WIN_HOUSE, "windows, no filter")
# Numbers over what will stand, as the New Work plan numbers them: no gap for the demolished one.
if [(r['cells'][0], r['cells'][1], r['cells'][2]) for r in rows] != [('W01', '1', 'New'), ('W02', '1', 'Existing')]:
    fail(f"no filter lists what will stand, with the status column in the legend's words: {[r['cells'] for r in rows]}")
for word, want in [('new', [('W01', '1', 'New')]), ('demolish', [('W01', '1', 'To be demolished')]), ('existing', [('W02', '1', 'Existing')])]:
    rows = only(st_go(WIN_HOUSE + [win_sched(status=word), LOOK], f"windows, status {word}"), 'window')['rows']
    if [(r['cells'][0], r['cells'][1], r['cells'][2]) for r in rows] != want:
        fail(f"status {word} lists exactly one: {[r['cells'] for r in rows]}")
print("ok: windows take the status column and the status filter")

# 6. Doors, cabinets and fixtures take the filter too.
DOOR_HOUSE = ST_HOUSE + [
    cmd('door', {"wall": "w1", "offset": 2.0, "width": 0.9}),   # o0
    cmd('door', {"wall": "w1", "offset": 5.0, "width": 1.0}),   # o1
    cmd('arch.status', {"ids": ["o0"], "status": "demolish"}),
    cmd('arch.status', {"ids": ["o1"], "status": "new"}),
]
for word, want in [('demolish', 1), ('new', 1), ('existing', 0)]:
    rows = only(st_go(DOOR_HOUSE + [cmd('schedule', {"kind": "door", "columns": ["number", "status"], "status": word}), LOOK], f"doors, status {word}"), 'door')['rows']
    if len(rows) != want or any(r['cells'][1] not in ('New', 'To be demolished', 'Existing') or r['cells'][1].lower() != word.replace('demolish', 'to be demolished') for r in rows):
        fail(f"doors status {word}: {want} row(s) of {word}: {[r['cells'] for r in rows]}")
CAB_HOUSE = ST_HOUSE + [
    cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 3.0, "width": 0.9}),  # cb0
    cmd('arch.status', {"ids": ["cb0"], "status": "demolish"}),
    cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 6.0, "width": 0.9}),  # cb1, drawn after the mark: new
]
for word, want in [('demolish', 1), ('new', 1), ('existing', 0)]:
    rows = only(st_go(CAB_HOUSE + [cmd('schedule', {"kind": "cabinet", "columns": ["number", "status"], "status": word}), LOOK], f"cabinets, status {word}"), 'cabinet')['rows']
    if len(rows) != want or any(r['cells'][1].lower() != word.replace('demolish', 'to be demolished') for r in rows):
        fail(f"cabinets status {word}: {want} row(s) of {word}: {[r['cells'] for r in rows]}")
rows = only(st_go(CAB_HOUSE + [cmd('schedule', {"kind": "cabinet", "columns": ["number", "status"]}), LOOK], "cabinets, no filter"), 'cabinet')['rows']
if len(rows) != 1 or rows[0]['cells'][1] != 'New':
    fail(f"cabinets, no filter: only the new one stands: {[r['cells'] for r in rows]}")
FX_HOUSE = ST_HOUSE + [
    cmd('fixture', {"kind": "toilet", "at": [2, 2]}),   # fx0
    cmd('arch.status', {"ids": ["fx0"], "status": "demolish"}),
    cmd('fixture', {"kind": "sink", "at": [4, 2]}),     # fx1, drawn after the mark: new
]
for word, want in [('demolish', 1), ('new', 1), ('existing', 0)]:
    rows = only(st_go(FX_HOUSE + [cmd('schedule', {"kind": "fixture", "columns": ["number", "status"], "status": word}), LOOK], f"fixtures, status {word}"), 'fixture')['rows']
    if len(rows) != want or any(r['cells'][1].lower() != word.replace('demolish', 'to be demolished') for r in rows):
        fail(f"fixtures status {word}: {want} row(s) of {word}: {[r['cells'] for r in rows]}")
print("ok: doors, cabinets and fixtures take the status column and the status filter")

# 7. An opening without a mark of its own follows its wall in a status list, and its number is the
#    plan's number in the demolition view. A new window leaves no gap on the new sheet.
FOLLOW = ST_HOUSE + [cmd('window', {"wall": "w4", "offset": 2.0, "width": 1.0, "height": 1.2, "sill": 0.9}), MARK_W4]
rows = only(st_go(FOLLOW + [win_sched(status='demolish'), LOOK], "a window in the demolished wall"), 'window')['rows']
if len(rows) != 1 or rows[0]['cells'][2] != 'To be demolished':
    fail(f"the window follows its demolished wall: {[r['cells'] for r in rows]}")
rr = st_go(FOLLOW + [STAGES, cmd('arch.inspect', {"plan": "Demolition"})], "the demolition plan's numbers")
labels = [l['text'] for l in reply_with(rr, 'plan')['plan']['labels'] if l.get('kind') == 'scheduleNumber']
if labels != [rows[0]['cells'][0]]:
    fail(f"the demolition list and the demolition plan agree on the number: {labels} vs {rows[0]['cells'][0]}")
FRESH = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
         cmd('window', {"wall": "w0", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9})]
fresh_rows = only(st_go(FRESH + [win_sched(), LOOK], "a house drawn that way from the start"), 'window')['rows']
if len(fresh_rows) != 1 or fresh_rows[0]['cells'][0] != 'W01':
    fail(f"the fresh house's window is W01: {[r['cells'] for r in fresh_rows]}")
GAP = ST_HOUSE + [
    cmd('window', {"wall": "w0", "offset": 2.0, "width": 1.0, "height": 1.2, "sill": 0.9}),  # o0, demolished
    cmd('window', {"wall": "w0", "offset": 5.0, "width": 1.2, "height": 1.2, "sill": 0.9}),  # o1, new
    cmd('arch.status', {"ids": ["o0"], "status": "demolish"}),
    cmd('arch.status', {"ids": ["o1"], "status": "new"}),
]
new_rows = only(st_go(GAP + [win_sched(status='new'), LOOK], "the new window on the new sheet"), 'window')['rows']
if len(new_rows) != 1 or new_rows[0]['cells'][0] != 'W01':
    fail(f"the new window keeps the first number, no gap: {[r['cells'] for r in new_rows]}")
print("ok: an opening follows its wall by the status it reads as; the new sheet has no gap")

# 8. The demolition list: W at 8.0 m less the two half thicknesses is 7.8 m, area 7.8 x its height.
rr = st_go(ST_HOUSE + [MARK_W4, ST_INSPECT, cmd('arch.demolition', {})], "the demolition list")
height = [w for w in objects_named(inspected(rr), 'walls', 'walls') if w['id'] == 'w4'][0]['height']
demol = [r for r in rr if isinstance(r, dict) and 'walls' in r and isinstance(r.get('walls'), list) and r['walls']
         and isinstance(r['walls'][0], dict) and 'length' in r['walls'][0]]
if len(demol) != 1:
    fail(f"one arch.demolition reply: {json.dumps(rr)[-400:]}")
walls = demol[0]['walls']
if len(walls) != 1 or walls[0].get('id') != 'w4' or abs(walls[0]['length'] - 7.8) > 1e-6 \
        or abs(walls[0]['area'] - 7.8 * height) > 1e-6:
    fail(f"the demolished W: 7.8 m and 7.8 x {height}: {walls}")
if abs(demol[0]['walls'][0].get('netArea', -1) - demol[0]['walls'][0]['area']) > 1e-6:
    fail(f"no opening in the wall: netArea is the gross area: {demol[0]['walls']}")
if (demol[0].get('openings'), demol[0].get('cabinets'), demol[0].get('fixtures')) != (0, 0, 0):
    fail(f"nothing else is demolished: {demol[0]}")

# Every kind belongs in the demolition list: a demolished stair, cabinet, fixture, post, roof and deck.
KIND_HOUSE = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
              cmd('roomdetect', {}),
              cmd('stair', {"start": [1, 1], "direction": 0, "width": 0.9, "totalRise": 2.7}),
              cmd('cabinet', {"kind": "base", "wall": "w0", "offset": 5.0, "width": 0.9}),
              cmd('fixture', {"kind": "toilet", "at": [8, 2]}),
              cmd('post', {"at": [5, 4]}),
              cmd('deck', {"polygon": [[12, 0], [16, 0], [16, 3], [12, 3], [12, 0]], "name": "Back Deck"}),
              cmd('roofauto', {"pitch": 6})]
rr = st_go(KIND_HOUSE + [cmd('arch.inspect', {"stairs": True, "cabinets": True, "fixtures": True, "posts": True, "rooms": True})], "the kinds")
insp = inspected(rr)
def first_id(key, kind):
    rows_ = objects_named(insp, key, key)
    if not rows_:
        fail(f"no {key} in the kinds house")
    return rows_[0]['id']
marks = []
for key, kind in [('stairs', 'stair'), ('cabinets', 'cabinet'), ('fixtures', 'fixture'), ('posts', 'post')]:
    marks.append(cmd('arch.status', {"ids": [first_id(key, kind)], "status": "demolish"}))
deck_id = next(r['id'] for r in objects_named(insp, 'rooms', 'rooms') if r.get('roomType') == 'deck' or r.get('type') == 'deck')
marks.append(cmd('arch.status', {"ids": [deck_id], "status": "demolish"}))
roof_id = next((r['id'] for r in objects_named(insp, 'roofs', 'roofs')), None) if 'roofs' in insp else None
if roof_id is None:
    rr2 = st_go(KIND_HOUSE + [cmd('arch.inspect', {"roofs": True})], "roofs")
    roof_id = objects_named(inspected(rr2), 'roofs', 'roofs')[0]['id']
marks.append(cmd('arch.status', {"ids": [f"roof/{roof_id}"], "status": "demolish"}))
# arch.demolition's reply is the one with a 'status' and a 'walls' list of length/area rows.
demol = [r for r in st_go(KIND_HOUSE + marks + [cmd('arch.demolition', {})], "demolish every kind")
         if isinstance(r, dict) and r.get('status') == 'demolish' and 'cabinets' in r and 'stairs' in r]
if len(demol) != 1:
    fail("one arch.demolition reply for every kind")
d = demol[0]
if (d.get('stairs'), d.get('cabinets'), d.get('fixtures'), d.get('posts'), d.get('roofs'), d.get('decks')) != (1, 1, 1, 1, 1, 1):
    fail(f"each kind counts once: {d}")
print("ok: the demolition list gives 7.8 m and its face area, and counts every kind")

# 9. CSV and HTML export carry the status word.
rr = st_go(WIN_HOUSE + [win_sched(status='demolish')], "a demolished window schedule")
handle = reply_with(rr, 'rows')['table']
csv_reply = reply_with(st_go(WIN_HOUSE + [win_sched(status='demolish'), cmd('tableexport', {"handle": handle})], "tableexport csv"), 'csv')
if 'Status' not in csv_reply['csv'] or 'To be demolished' not in csv_reply['csv']:
    fail(f"the CSV carries the status word: {csv_reply['csv'][:300]}")
html_reply = reply_with(st_go(WIN_HOUSE + [win_sched(status='demolish'), cmd('tableexport', {"handle": handle, "format": "html"})], "tableexport html"), 'html')
if '<table' not in html_reply['html'] or 'Status' not in html_reply['html'] or 'To be demolished' not in html_reply['html']:
    fail(f"the HTML carries the status word: {html_reply['html'][:300]}")
html_path = os.path.join(TMP, 'windows.html')
st_go(WIN_HOUSE + [win_sched(status='demolish'), cmd('tableexport', {"handle": handle, "path": html_path})], "tableexport by .html path")
if 'To be demolished' not in open(html_path).read():
    fail("a tableexport to a .html path writes HTML with the status word")
print("ok: CSV and HTML exports carry the status word")

# 10. A schedule made before this item gives the same table and the same bytes.
def arch_payload(path):
    lines = open(path, 'rb').read().decode('utf-8').split('\r\n')
    pairs = [[lines[i], lines[i + 1]] for i in range(0, len(lines) - 1, 2)]
    start = next((i for i, (c, v) in enumerate(pairs) if c.strip() in ('1', '3') and v.startswith('{"version"')), None)
    if start is None:
        fail(f"no arch record in {path}")
    end = start
    while end + 1 < len(pairs) and pairs[end + 1][0].strip() in ('1', '3'):
        end += 1
    return ''.join(v for _, v in pairs[start:end + 1])


def normalised(payload):
    def walk(v):
        if isinstance(v, dict):
            return {k: walk(x) for k, x in v.items() if k not in ('door_type', 'window_type')}
        if isinstance(v, list):
            return [walk(x) for x in v]
        return v
    return walk(json.loads(payload))


DOOR_SCHED = cmd('schedule', {"kind": "door"})
first = os.path.join(TMP, 'old-schedule.dxf')
rc, rr, so, se = run(ST_HOUSE + [cmd('door', {"wall": "w0", "offset": 2.0, "width": 0.9}), DOOR_SCHED, LOOK], save=first, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"saving the old schedule: {' | '.join(errors(se)) or se[-300:]}")
before = only(rr, 'door')
if before['columns'] != ['number', 'count', 'width', 'height', 'style'] or '"status":' in open(first, 'rb').read().decode('utf-8', 'replace'):
    fail(f"the old schedule keeps its columns and writes no status field: {before['columns']}")
rc, rr, so, se = run([LOOK], file=first, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"opening the old schedule: {' | '.join(errors(se)) or se[-300:]}")
after = only(rr, 'door')
if after['rows'] != before['rows'] or after['columns'] != before['columns']:
    fail(f"the old schedule's table is the same after opening: {before} vs {after}")
second = os.path.join(TMP, 'old-schedule-again.dxf')
run([LOOK], file=first, save=second)
if normalised(arch_payload(first)) != normalised(arch_payload(second)):
    fail("the arch record of an old schedule is unchanged by save, open, save again")
print("ok: a schedule made before this item gives the same table and the same bytes")

# 11. Hostile: a status filter on a sheet schedule, an unknown word, a legend of a deleted view.
rc, rr, so, se = run(ST_HOUSE + [cmd('schedule', {"kind": "sheet", "status": "new"})], expect_ok=False)
errs = errors(se)
if len(errs) != 1 or 'status' not in errs[0].lower() or 'sheet' not in errs[0].lower():
    fail(f"a status filter on a sheet schedule: {errs or se[-300:]}")
for bad, words in [(cmd('schedule', {"kind": "window", "status": "gone"}), ['gone']),
                   (cmd('schedule', {"kind": "room", "status": "new"}), ['status', 'room']),
                   (cmd('schedule', {"kind": "window", "status": 3}), ['status'])]:
    rc, rr, so, se = run(ST_HOUSE + [bad], expect_ok=False)
    errs = errors(se)
    if len(errs) != 1 or any(w.lower() not in errs[0].lower() for w in words):
        fail(f"refused with {words}: {errs or se[-300:]}")
rc, rr, so, se = run(ST_HOUSE + [cmd('schedule', {"kind": "legend", "view": "Nowhere"})], expect_ok=False)
if not errors(se) or 'Nowhere' not in errors(se)[0]:
    fail(f"a legend of a view that is not there: {errors(se) or se[-300:]}")
rc, rr, so, se = run(ST_HOUSE + [MARK_W4, STAGES, cmd('planview.delete', {"name": "Demolition"}),
                                 cmd('schedule', {"kind": "legend", "view": "Demolition"})], expect_ok=False)
if not errors(se) or 'Demolition' not in errors(se)[0]:
    fail(f"a legend for a view that was deleted is refused, naming it: {errors(se) or se[-300:]}")
print("ok: hostile status filters and a legend of a deleted view are refused or empty, never a panic")

# 12. The demolition list is a schedule of its own: one row per demolished wall with its
#     solved length, height, area and level, one per number or kind for the rest, and it
#     follows every edit. Refused, in plain words, when nothing is marked.
DEMOL = cmd('schedule', {"kind": "demolition", "columns": ["number", "count", "kind", "length", "height", "area", "netArea", "level", "status"]})
rr = st_go(ST_HOUSE + [MARK_W4, cmd('door', {"wall": "w1", "offset": 2.0, "width": 0.9}),
                       cmd('arch.status', {"ids": ["o0"], "status": "demolish"}), DEMOL, LOOK], "a demolition schedule")
demol_sched = only(rr, 'demolition')
if [(r['cells'][0], r['cells'][2]) for r in demol_sched['rows']] != [('w4', 'wall'), ('D01', 'door')]:
    fail(f"one row per demolished wall and per door number: {[r['cells'] for r in demol_sched['rows']]}")
wall_row = demol_sched['rows'][0]
if wall_row['cells'] != ['w4', '1', 'wall', '7.800', '2.700', '21.06', '21.06', 'Level 1', 'To be demolished']:
    fail(f"the wall row: solved length, height, gross and net area, level: {wall_row['cells']}")
if demol_sched['rows'][1]['cells'][1] != '1':
    fail(f"the door row counts its members: {demol_sched['rows'][1]['cells']}")
rc, rr, so, se = run(ST_HOUSE + [DEMOL], expect_ok=False)
if not errors(se) or 'demolished' not in errors(se)[0].lower():
    fail(f"a demolition schedule with nothing marked is refused in plain words: {errors(se) or se[-300:]}")
# It follows edits: marking w0 adds a row, undo takes it away.
rr = st_go(ST_HOUSE + [MARK_W4, DEMOL, LOOK, cmd('arch.status', {"ids": ["w0"], "status": "demolish"}), LOOK, 'undo {}', LOOK], "the demolition schedule follows")
looks = [r for r in rr if isinstance(r, dict) and isinstance(r.get('schedules'), list)]
if len(looks) != 3:
    fail(f"three schedules looks: {len(looks)}")
def demol_rows(look):
    found = [x for x in look['schedules'] if x.get('kind') == 'demolition']
    return [r['cells'][0] for r in found[0]['rows']] if found else []
if demol_rows(looks[0]) != ['w4'] or demol_rows(looks[1]) != ['w0', 'w4'] or demol_rows(looks[2]) != ['w4']:
    fail(f"marking and undoing changes the demolition schedule: {[demol_rows(x) for x in looks]}")
print("ok: a demolition schedule lists walls and numbers, refuses when empty, follows edits")

# 13. The wall length is the solved face in the as-built house: a 0.1 wall between two
#     0.4 walls, centre lines 8 m apart, tears down 7.6 m; a free wall keeps its 5.0 m.
THIN = [cmd('wall', {"points": [[0, 0], [0, 8]], "thickness": 0.4}),
        cmd('wall', {"points": [[8, 0], [8, 8]], "thickness": 0.4}),
        cmd('wall', {"points": [[0, 0], [8, 0]], "thickness": 0.1}),
        cmd('arch.status', {"ids": ["w2"], "status": "demolish"})]
thin_rows = only(st_go(THIN + [DEMOL, LOOK], "a thin wall between thick ones"), 'demolition')['rows']
if len(thin_rows) != 1 or thin_rows[0]['cells'][3] != '7.600':
    fail(f"the inner face, not 8.0 less 0.1: {[r['cells'] for r in thin_rows]}")
FREE = [cmd('wall', {"points": [[0, 0], [5, 0]], "thickness": 0.2}),
        cmd('arch.status', {"ids": ["w0"], "status": "demolish"})]
free_rows = only(st_go(FREE + [DEMOL, LOOK], "a wall that stands free"), 'demolition')['rows']
if len(free_rows) != 1 or free_rows[0]['cells'][3] != '5.000':
    fail(f"a free wall keeps its centre-line length: {[r['cells'] for r in free_rows]}")
# Every other kind gets its row: numbers for openings, cabinets and fixtures, a kind row for the rest.
rr = st_go(KIND_HOUSE + marks + [DEMOL, LOOK], "every kind in the demolition schedule")
rows = only(rr, 'demolition')['rows']
by_kind = {r['cells'][2]: r for r in rows}
for kind in ('stair', 'cabinet', 'fixture', 'post', 'roof', 'deck'):
    if by_kind.get(kind, {}).get('cells', [''] * 2)[1] != '1':
        fail(f"one {kind} row counting one: {[r['cells'] for r in rows]}")
# "all" is not a status filter: null is the no-filter spelling.
rc, rr, so, se = run(ST_HOUSE + [cmd('schedule', {"kind": "window", "status": "all"})], expect_ok=False)
if not errors(se) or 'all' not in errors(se)[0].lower():
    fail(f"status all is refused, naming the word: {errors(se) or se[-300:]}")
print("ok: demolition lengths come from the join, every kind is listed, all is refused")

# 14. A demolition schedule on a sheet follows the same edits as in the drawing.
rr = st_go(ST_HOUSE + [MARK_W4, cmd('schedule', {"kind": "demolition"}),
                       cmd('sheet', {"name": "Demo", "views": [{"view": "sc0", "scale": 50}]})], "a demolition schedule on a sheet")
if not any(isinstance(r, dict) and r.get('sheet') == 'Demo' for r in rr):
    fail(f"the sheet with the demolition schedule: {json.dumps(rr)[:400]}")
rr = st_go(ST_HOUSE + [MARK_W4, cmd('schedule', {"kind": "demolition"}),
                       cmd('sheet', {"name": "Demo", "views": [{"view": "sc0", "scale": 50}]}),
                       cmd('arch.status', {"ids": ["w0"], "status": "demolish"}), LOOK], "the sheet's table follows")
rows = only(rr, 'demolition')['rows']
if [r['cells'][0] for r in rows] != ['w0', 'w4']:
    fail(f"the sheet's demolition table follows the edit: {[r['cells'] for r in rows]}")
print("ok: a demolition schedule stands on a sheet and follows edits")
print("PASS 05")
