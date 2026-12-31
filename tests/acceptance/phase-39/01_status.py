#!/usr/bin/env python3
# arch.status: the status of an object, kept in the drawing (phase 39, item A1). A user marks objects as
# existing, demolish or new and reads it back through arch.inspect; the mark survives undo, copy, paste,
# save and reopen. A drawing without any mark behaves as before. A stub fails: arch.status is unknown,
# no row ever gains a status, or a refusal leaves a half-applied mark.
import json, os, subprocess, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p39lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p39-status-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')

MARK = cmd('arch.status', {"ids": ["w4"], "status": "demolish"})
LOOK = ST_HOUSE + [ST_INSPECT]

# 1. No mark, no status at all.
rr = st_go(LOOK, "house H, unmarked")
if st_has_status(rr):
    fail(f"an unmarked drawing reports no status: {inspected(rr)['walls']}")
print("ok: no mark, no status")

# 2. Mark w4 demolish: w4 reads demolish, the other four existing. One undo step, and back.
rr = st_go(ST_HOUSE + [MARK, ST_INSPECT, 'undo {}', ST_INSPECT, 'redo {}', ST_INSPECT], "mark w4, undo, redo")
if st_wall_status(rr, 0) != {'w0': 'existing', 'w1': 'existing', 'w2': 'existing', 'w3': 'existing', 'w4': 'demolish'}:
    fail(f"w4 is demolish, the rest existing: {st_wall_status(rr, 0)}")
if st_has_status(rr, 1):
    fail("one undo takes the mark back")
if st_wall_status(rr, 2).get('w4') != 'demolish':
    fail("redo brings the mark back")
print("ok: demolish w4, the rest existing; one undo step")

# 3. ids all, and none takes the marks away.
rr = st_go(ST_HOUSE + [cmd('arch.status', {"ids": "all", "status": "new"}), ST_INSPECT,
                       cmd('arch.status', {"ids": "all", "status": "none"}), ST_INSPECT], "all new, then none")
if set(st_wall_status(rr, 0).values()) != {'new'} or len(st_wall_status(rr, 0)) != 5:
    fail(f"all five walls are new: {st_wall_status(rr, 0)}")
if st_has_status(rr, 1):
    fail("none takes every mark away")
print("ok: ids all; none clears")

# 4. A wall drawn after a mark is new without being asked; an unmarked old one stays existing.
NEW_WALL = cmd('wall', {"points": [[3, 0], [3, 8]], "thickness": 0.1})
rr = st_go(ST_HOUSE + [MARK, NEW_WALL, ST_INSPECT], "a wall drawn after a mark")
got = st_wall_status(rr)
if got.get('w5') != 'new' or got.get('w0') != 'existing' or got.get('w4') != 'demolish':
    fail(f"the new wall is new, the old unmarked ones existing: {got}")
print("ok: drawn afterwards is new, unmarked before is existing")

# 5. Openings follow their wall without a mark of their own; a window drawn after the marks
#    into an existing wall is new without being marked by hand.
rr = st_go(ST_HOUSE + [MARK, NEW_WALL,
                       cmd('window', {"wall": "w4", "offset": 2.0, "width": 1.0, "height": 1.2}),  # o0 in demolished
                       cmd('window', {"wall": "w0", "offset": 2.0, "width": 1.0, "height": 1.2}),  # o1 in existing
                       cmd('window', {"wall": "w5", "offset": 2.0, "width": 1.0, "height": 1.2}),  # o2 in new
                       ST_INSPECT,
                       cmd('arch.status', {"ids": ["o1"], "status": "new"}), ST_INSPECT], "openings follow their wall")
openings = {row['id']: row for row in objects_named(inspected(rr, 0), 'openings', 'openings')}
if openings['o0'].get('status') != 'demolish' or openings['o1'].get('status') != 'new' or openings['o2'].get('status') != 'new':
    fail(f"openings follow their wall: {[(o['id'], o.get('status')) for o in openings.values()]}")
if st_wall_status(rr, 1).get('w0') != 'existing' or {row['id']: row.get('status') for row in objects_named(inspected(rr, 1), 'openings', 'openings')}['o1'] != 'new':
    fail("a new window in an existing wall: the window is new, the wall stays existing")
print("ok: openings follow their wall; a new window in an existing wall")

# 6. wall.split of a demolished wall gives two demolished walls.
rr = st_go(ST_HOUSE + [MARK, cmd('wall.split', {"id": "w4", "at": [6, 4]}), ST_INSPECT], "split a demolished wall")
got = st_wall_status(rr)
if sorted(got) != ['w0', 'w1', 'w2', 'w3', 'w4', 'w5'] or got.get('w4') != 'demolish' or got.get('w5') != 'demolish':
    fail(f"both halves of a demolished wall are demolished: {got}")
print("ok: split keeps demolish")

# 7. Copy and paste of a demolished wall give demolished walls.
base = st_go(ST_HOUSE + [MARK, ST_INSPECT], "before copy")
handle = by_id(objects_named(inspected(base), 'walls', 'walls'), 'w4', 'house H walls')['handle']
rr = st_go(ST_HOUSE + [MARK, cmd('copy', {"handles": [handle], "delta": [20.0, 0.0]}), ST_INSPECT], "copy a demolished wall")
got = st_wall_status(rr)
if sorted(got) != ['w0', 'w1', 'w2', 'w3', 'w4', 'w5'] or got.get('w5') != 'demolish':
    fail(f"the copy of a demolished wall is demolished: {got}")
rr = st_go(ST_HOUSE + [MARK, cmd('copyclip', {"handles": [handle]}), 'new {}', cmd('pasteclip', {"at": [20.0, 0.0]}), ST_INSPECT],
           "paste a demolished wall into a new drawing")
if st_wall_status(rr) != {'w0': 'demolish'}:
    fail(f"the pasted wall is demolished, not new: {st_wall_status(rr)}")
print("ok: copy and paste keep demolish")

# 8. Deleting w4 takes its mark away with it; undo brings both back.
rr = st_go(ST_HOUSE + [MARK, cmd('wall.delete', {"id": "w4"}), ST_INSPECT, 'undo {}', ST_INSPECT], "delete w4")
if st_has_status(rr, 0) or 'w4' in st_wall_status(rr, 0):
    fail("deleting the only marked wall leaves no mark")
if st_wall_status(rr, 1).get('w4') != 'demolish':
    fail("undo brings the deleted wall and its mark back")
print("ok: wall.delete takes the mark with it")

# 9. Save as DXF and open again: the same marks.
dxf = os.path.join(TMP, 'marked.dxf')
rc, rr, so, se = run(ST_HOUSE + [MARK, cmd('window', {"wall": "w4", "offset": 2.0, "width": 1.0, "height": 1.2})], save=dxf, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"saving the marked house: {' | '.join(errors(se)) or se[-400:]}")
rc, rr, so, se = run([ST_INSPECT], file=dxf, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"opening the marked drawing: {' | '.join(errors(se)) or se[-400:]}")
if st_wall_status(rr).get('w4') != 'demolish' or {row['id']: row.get('status') for row in objects_named(inspected(rr), 'openings', 'openings')}.get('o0') != 'demolish':
    fail(f"the marks survive save and reopen: {st_wall_status(rr)}")
print("ok: DXF round trip keeps the marks")

# 10. A house without any mark saves as before: no statuses field in the file, and the arch record
#     (the JSON the file carries) is the same after save, open, save again. The whole file is not
#     byte-stable across a reload (its header variables come back in another order, as before this
#     phase); the arch record is what a new field could change. The same for the bi-level showcase.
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
    """The arch record with the opening types that load materialises (door_type/window_type) taken out."""
    def walk(v):
        if isinstance(v, dict):
            return {k: walk(x) for k, x in v.items() if k not in ('door_type', 'window_type')}
        if isinstance(v, list):
            return [walk(x) for x in v]
        return v
    return walk(json.loads(payload))


plain = os.path.join(TMP, 'plain.dxf')
rc, rr, so, se = run(ST_HOUSE, save=plain, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"saving the unmarked house: {' | '.join(errors(se)) or se[-400:]}")
if b'"statuses"' in open(plain, 'rb').read():
    fail("an unmarked drawing writes no statuses field")
again = os.path.join(TMP, 'plain-again.dxf')
run([cmd('arch.inspect', {"walls": True})], file=plain, save=again)
if normalised(arch_payload(plain)) != normalised(arch_payload(again)):
    fail("the arch record of an unmarked drawing is unchanged by save, open, save again")
bilevel = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', '..', 'docs', 'arch3d', 'showcase', 'bilevel.json')
b1, b2 = os.path.join(TMP, 'bilevel.dxf'), os.path.join(TMP, 'bilevel-again.dxf')
env = {**os.environ, 'CADCRAFT_RENDER_ADAPTER': 'fallback'}
p = subprocess.run(cli_args('run') + ['--metric', '--cmd-file', bilevel, '--save', b1], capture_output=True, text=True, timeout=900, env=env)
if p.returncode != 0 or 'panicked' in p.stderr:
    fail(f"saving the bi-level showcase: {p.stderr[-400:]}")
run([cmd('arch.inspect', {"walls": True})], file=b1, save=b2)
if b'"statuses"' in open(b1, 'rb').read() or normalised(arch_payload(b1)) != normalised(arch_payload(b2)):
    fail("the bi-level showcase's arch record is unchanged by save, open, save again")
print("ok: unmarked drawings write no statuses; their arch record is unchanged")

# 11. Hostile: refused with the id (or the word) in the message, and nothing of the call is applied.
st_refused(ST_HOUSE, cmd('arch.status', {"ids": ["w99"], "status": "demolish"}), ['w99'], "an unknown id")
st_refused(ST_HOUSE, cmd('arch.status', {"ids": ["w0"], "status": "gone"}), ['gone'], "an unknown status word")
st_refused(ST_HOUSE, cmd('arch.status', {"ids": [], "status": "new"}), ['ids'], "an empty list")
st_refused(ST_HOUSE, cmd('arch.status', {"ids": ["r0"], "status": "new"}), ['r0'], "a room has no status")
st_refused(ST_HOUSE, cmd('arch.status', {"ids": ["d0"], "status": "new"}), ['d0'], "a dimension has no status")
st_refused(ST_HOUSE, cmd('arch.status', {"ids": [3], "status": "new"}), ['ids'], "an id that is not a name")
st_refused(ST_HOUSE, cmd('arch.status', {"ids": ["w0", "w99"], "status": "demolish"}), ['w99'], "one bad id refuses the whole call")
st_refused(ST_HOUSE, cmd('arch.status', {"ids": ["w0"]}), ['status'], "no status given")
st_refused(ST_HOUSE, cmd('arch.status', {"status": "new"}), ['ids'], "no ids given")
print("ok: hostile calls are refused whole")

# 12. A file with a mark for an object that is not there opens, loses that mark.
#     Plant "wall/w99" in the arch record of an otherwise unmarked house and reopen it.
def plant_statuses(path, out, statuses):
    text = open(path, 'rb').read().decode('utf-8')
    lines = text.split('\r\n')
    pairs = [[lines[i], lines[i + 1]] for i in range(0, len(lines) - 1, 2)]
    start = next(i for i, (c, v) in enumerate(pairs) if c.strip() in ('1', '3') and v.startswith('{"version"'))
    end = start
    while end + 1 < len(pairs) and pairs[end + 1][0].strip() in ('1', '3'):
        end += 1
    payload = json.loads(''.join(v for _, v in pairs[start:end + 1]))
    if statuses is None:
        payload['model'].pop('statuses', None)
    else:
        payload['model']['statuses'] = statuses
    blob = json.dumps(payload, separators=(',', ':'))
    chunks = [blob[i:i + 250] for i in range(0, len(blob), 250)]
    pairs[start:end + 1] = [[('1' if i == 0 else '3'), chunk] for i, chunk in enumerate(chunks)]
    flat = [part for pair in pairs for part in pair]
    open(out, 'w', newline='').write('\r\n'.join(flat) + '\r\n')


def plant_ghost(path, out):
    plant_statuses(path, out, {"wall/w99": "demolish"})
ghost = os.path.join(TMP, 'ghost.dxf')
plant_ghost(plain, ghost)
rc, rr, so, se = run([ST_INSPECT], file=ghost, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"a file with a mark for a gone object opens: {' | '.join(errors(se)) or se[-400:]}")
if st_has_status(rr):
    fail("the mark for a gone object is dropped on open")
print("ok: a mark for an object that is not there is dropped on open")

# 13. Splitting an existing wall in a marked drawing: both halves read existing, not new.
#     Splitting in an unmarked drawing stays unmarked.
rr = st_go(ST_HOUSE + [MARK, cmd('wall.split', {"id": "w0", "at": [3, 0]}), ST_INSPECT], "split an existing wall")
got = st_wall_status(rr)
if got.get('w0') != 'existing' or got.get('w5') != 'existing' or got.get('w4') != 'demolish':
    fail(f"both halves of an existing wall read existing: {got}")
rr = st_go(ST_HOUSE + [cmd('wall.split', {"id": "w0", "at": [3, 0]}), ST_INSPECT], "split in an unmarked drawing")
if st_has_status(rr):
    fail("a split in an unmarked drawing stays unmarked")
print("ok: split keeps the status the wall reads as")

# 14. A window drawn after the marks into an existing wall is new, without being marked by
#     hand; into a demolished or a new wall it follows the wall. A window that was there
#     before the marks stays as it was, also when its wall is split.
WIN = lambda wall: cmd('window', {"wall": wall, "offset": 2.0, "width": 1.0, "height": 1.2})
rr = st_go(ST_HOUSE + [MARK, WIN('w0'), WIN('w4'), NEW_WALL, WIN('w5'), ST_INSPECT], "windows drawn after the marks")
openings = {row['id']: row.get('status') for row in objects_named(inspected(rr), 'openings', 'openings')}
if openings != {'o0': 'new', 'o1': 'demolish', 'o2': 'new'} or st_wall_status(rr).get('w0') != 'existing':
    fail(f"windows after the marks: {openings}, walls: {st_wall_status(rr)}")
rr = st_go(ST_HOUSE + [WIN('w0'), MARK, cmd('wall.split', {"id": "w0", "at": [3, 0]}), ST_INSPECT],
           "a window from before the marks, its wall split")
openings = {row['id']: row.get('status') for row in objects_named(inspected(rr), 'openings', 'openings')}
if openings != {'o0': 'existing'} or st_wall_status(rr).get('w5') != 'existing':
    fail(f"an old window stays as it was: {openings}, walls: {st_wall_status(rr)}")
print("ok: a window drawn after the marks into an existing wall is new")

# 15. A file whose statuses hold a word this program does not know opens with its house, and
#     drops that one mark.
weird = os.path.join(TMP, 'weird-status.dxf')
plant_statuses(plain, weird, {"wall/w0": "gone", "wall/w4": "demolish"})
rc, rr, so, se = run([ST_INSPECT], file=weird, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"a file with an unknown status word opens: {' | '.join(errors(se)) or se[-400:]}")
if len(st_wall_status(rr)) != 5 or st_wall_status(rr).get('w4') != 'demolish' or st_wall_status(rr).get('w0') != 'existing':
    fail(f"the unknown mark is dropped, the house and its other marks stay: {st_wall_status(rr)}")
print("ok: an unknown status word in a file drops that one mark")

# 16. A key not spelled as status_key spells it ("wall/w04") is dropped on open, not kept for
#     ever making the drawing count as marked.
padded = os.path.join(TMP, 'padded-key.dxf')
plant_statuses(plain, padded, {"wall/w04": "demolish"})
rc, rr, so, se = run([ST_INSPECT], file=padded, expect_ok=False)
if rc != 0 or errors(se):
    fail(f"a file with a padded status key opens: {' | '.join(errors(se)) or se[-400:]}")
if st_has_status(rr):
    fail("a status key not spelled as status_key spells it is dropped on open")
print("ok: a non-canonical status key is dropped on open")

# 17. A roof and a room both r0: ids ["r0"] is refused, and the message says the roof is
#     written roof/r0.
OUTER = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2}),
         cmd('roomdetect', {}), cmd('roofauto', {"pitch": 6})]
st_refused(OUTER, cmd('arch.status', {"ids": ["r0"], "status": "new"}),
           ['r0', 'roof/r0'], "a room and a roof both r0")
print("ok: r0 shared by a room and a roof says roof/r0")
print("PASS 01")
