#!/usr/bin/env python3
# The frames of roofs and of the ceilings under them. Rafters stand no further apart than asked for, lie on the plates of
# the walls and meet at a ridge; hips and valleys are there where the slopes meet, two boards on every side of a skylight,
# level pieces over a gable that overhangs. Ceiling joists lie on low plates and hang where the plates are high, and then
# ties hold the rafters. One roof, one slope and one ceiling can differ from the house. A frame that is on and not shown
# changes nothing in the finished house, a curved roof has none and says so, and nothing says that a size is calculated.
# A stub fails: rafters at a fixed height over the walls, ceilings without joists, settings that change the reply alone.
# needs: framing-roofs
import os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')).read())

RING = [[0, 0], [10, 0], [10, 7], [0, 7]]
ELL = [[0, 0], [12, 0], [12, 6], [7, 6], [7, 11], [0, 11]]
ON = cmd('framing', {"enabled": True})
LIST = cmd('arch.inspect', {"framing": True, "members": True})


def house(ring=RING, wall=2.7, style='gable', pitch=6, **more):
    return [cmd('wall', {"points": ring, "closed": True, "thickness": 0.2, "exterior": True, "height": wall}), cmd('roomdetect', {}),
            cmd('room.edit', {"id": "r0", "ceilingHeight": 2.4}),
            cmd('roofauto', dict({"style": style, "pitch": pitch, "overhang": 0.4, "thickness": 0.25}, **more))]


def framing_of(cmds, what):
    rc, rr, so, se = run(cmds, expect_ok=False)
    if rc != 0 or errors(se):
        fail(f"{what}: refused: {' | '.join(errors(se)[:3]) or se[-400:]}")
    return reply_with(rr, 'framing', what=what)['framing']


def at(m):
    return [float(v) for v in m['id'].split('@')[1].split('#')[0].split(',')]


def of(f, host, role):
    """The members of one role in roofs (roof-...) or in ceilings (ceiling-...)."""
    return [m for m in f['memberList'] if m['id'].split('/')[1].split('@')[0].startswith(host) and m['role'] == role]


def rafters(f):
    return [m for m in f['memberList'] if m['role'] == 'rafter']


# 1. A gable: rafters on their distance on both sides of the ridge, the size asked for, level pieces and ties.
f = framing_of(house() + [ON, LIST], "a gable")
count = f['members']
if count.get('ridge') != 1 or count.get('hip') or count.get('valley') or count.get('flyRafter') != 4 or count.get('subFascia') != 2:
    fail(f"a gable has one ridge, four rafters at its edges and no hip: {count}")
rows = sorted({round(at(m)[0], 3) for m in rafters(f) if at(m)[1] < 3.5})
if len(rows) < 15 or max(b - a for a, b in zip(rows, rows[1:])) > 0.611 or rows[0] > 0.45 or rows[-1] < 9.55:
    fail(f"rafters stand 24 inches apart from one gable to the other: {rows}")
if {m['size'] for m in rafters(f)} != {'2x8'} or of(f, 'ridge', 'ridge')[0]['size'] != '2x10' or count.get('lookout', 0) < 12:
    fail(f"2x8 rafters, a ridge one size deeper, lookouts over both gables: {count}")
# 3.5 m of run and 0.4 m of overhang at 6/12, less half the ridge.
long = max(m['length'] for m in rafters(f))
if not 4.2 < long < 4.42:
    fail(f"a rafter goes from the eave to the ridge along its slope: {long}")
if not count.get('tie') or any(not 6.9 < m['length'] < 7.2 for m in of(f, 'tie', 'tie')):
    fail(f"ties lie from plate to plate where the ceiling hangs: {count}")
wide = framing_of(house() + [cmd('framing', {"enabled": True, "rafterSpacing": 0.4, "rafterSize": "2x6"}), LIST], "rafters closer together")
if len(rafters(wide)) < 1.4 * len(rafters(f)) or {m['size'] for m in rafters(wide)} != {'2x6'}:
    fail(f"the distance and the size of rafters are the house's to choose: {len(rafters(f))} {len(rafters(wide))}")
print("ok: a gable roof")

# 2. The heights: joists on low plates without ties, on boards under high ones with ties.
low = framing_of(house(wall=2.4) + [ON, LIST], "low walls")
if low['members'].get('tie') or len(of(low, 'ceiling-joist', 'joist')) < 20 or not len(of(f, 'ceiling-ledger', 'ledger')) >= 2:
    fail(f"joists on the plates need no ties: {low['members']}")
for wall, pitch, plate in ((2.7, 6, 2.768), (2.7, 8, 2.787), (2.4, 6, 2.468), (2.4, 3, 2.434)):
    # Just under and just over the top of the plates, between two rafters: 0.05 in from the outer face of the studs.
    tops = [ty_part(p) for p in ty_probe([[4.0, 0.06, plate - 0.01], [4.0, 0.0, plate + 0.3]], house(wall=wall, pitch=pitch) + [cmd('framing', {"show": "house"})], "the plates")]
    if tops[0] != 'wall':
        fail(f"walls of {wall} under a pitch of {pitch} end at {plate}: {tops}")
print("ok: plates, joists and ties")

# 3. Hips, valleys, openings and the other styles.
hip = framing_of(house(style='hip') + [ON, LIST], "a hip")['members']
ell = framing_of(house(ELL, style='hip') + [ON, LIST], "an ell")['members']
if (hip.get('hip'), hip.get('valley', 0), hip.get('ridge')) != (4, 0, 1) or ell.get('valley') != 1 or ell.get('hip', 0) < 5:
    fail(f"four hips; a valley in the corner of an ell: {hip} {ell}")
sky = framing_of(house(pitch=8) + [cmd('skylight', {"at": [5, 1.5], "width": 0.8, "length": 1.0}), ON, LIST], "a skylight")
if len(of(sky, 'roof-header', 'header')) != 4 or len(of(sky, 'roof-trimmer', 'trimmer')) != 4:
    fail(f"two boards on every side of a skylight: {sky['members']}")
for style, more in (('shed', {}), ('flat', {"parapetHeight": 0.5}), ('gambrel', {"upperPitch": 5, "breakHeight": 1.6, "pitch": 18}),
                    ('mansard', {"upperPitch": 4, "breakHeight": 1.6, "pitch": 18}), ('dutchGable', {}), ('halfHip', {})):
    g = framing_of(house(style=style, **more) + [ON, LIST], style)
    if len(rafters(g)) < 15 or [n for n in g['notes'] if 'left out' in n['note']]:
        fail(f"{style} is framed whole: {g['members']} {g['notes']}")
arched = framing_of(house(style='arched') + [ON, LIST], "an arched roof")
if rafters(arched) or not any(n.get('of') == 'roof' and 'curved' in n['note'] for n in arched['notes']):
    fail(f"a curved roof has no frame and says so: {arched['notes']}")
print("ok: hips, valleys, openings and styles")

# 4. One roof, one slope, one ceiling; null goes back; what cannot be is refused.
own = cmd('roof.framing', {"ids": ["r0"], "lookouts": False, "ties": False, "ridgeSize": "2x12"})
g = framing_of(house() + [ON, own, LIST], "one roof")
if g['members'].get('lookout') or g['members'].get('tie') or of(g, 'ridge', 'ridge')[0]['size'] != '2x12' or len(g['roofFraming']) != 1:
    fail(f"a roof is framed as it is asked for: {g['members']} {g['roofFraming']}")
g = framing_of(house() + [ON, cmd('roof.framing', {"id": "r0p1", "rafterSize": "2x6"}), LIST], "one slope")
if {m['size'] for m in rafters(g)} != {'2x6', '2x8'} or g['roofFraming'][0]['planes'][0]['id'] != 'r0p1':
    fail(f"one slope has rafters of its own: {g['roofFraming']}")
g = framing_of(house() + [ON, own, cmd('roof.framing', {"ids": "all", "lookouts": None, "ties": None, "ridgeSize": None}), LIST], "back to the house")
if g['members'] != f['members'] or g['roofFraming']:
    fail("null goes back to the house's values")
g = framing_of(house(wall=2.4) + [ON, cmd('room.framing', {"ids": ["r0"], "ceilingJoistDirection": 0, "ceilingJoistSpacing": 0.3}), LIST], "one ceiling")
if g['roomFraming'][0]['ceilingJoistDirection'] != 0 or not max(m['length'] for m in of(g, 'ceiling-joist', 'joist')) > 4:
    fail(f"the joists over a ceiling run the way they are asked to: {g['roomFraming']}")
for bad, says in ((cmd('roof.framing', {"ids": ["r9"], "ties": False}), 'r9'), (cmd('roof.framing', {"id": "r0p0", "ties": False}), 'whole roof'),
                  (cmd('roof.framing', {"ids": ["r0"], "rafterSize": "2x7"}), 'rafterSize'), (cmd('framing.roofs', {"level": 7}), 'level')):
    rc, rr, so, se = run(house() + [ON, bad], expect_ok=False)
    if not was_refused(rc, se) or says not in se:
        fail(f"refused with {says!r}: {se[-300:]}")
print("ok: one roof, one slope, one ceiling")

# 5. On and not shown, the finished house is the same to the byte; shown, it has rafters and joists of their own.
with tempfile.TemporaryDirectory() as tmp:
    def saved(name, more):
        path = os.path.join(tmp, name)
        run(house() + more + [cmd('export', {"path": path})])
        doc, _ = glb(path)
        return open(path, 'rb').read(), sorted(node_names(doc))
    bare, _ = saved('bare.glb', [])
    hidden, _ = saved('hidden.glb', [ON])
    _, names = saved('shown.glb', [cmd('framing', {"show": "house"})])
    if hidden != bare:
        fail("a frame that is on but not shown changes nothing in the finished house")
    for want in ('roof-r0-frame-rafter', 'roof-r0-frame-ridge', 'ceiling-r0-frame-joist'):
        if want not in names:
            fail(f"{want} is in the file: {[n for n in names if 'frame' in n]}")
print("ok: the finished house stays as it is")

# 6. The plans say the true sizes and that none is calculated.
for plan, wants in (('framing.roofs', ('Rafters 2x8 @ 610', 'Ridge 2x10', '2x8 = 38x184')), ('framing.ceilings', ('Joists 2x6 @ 406', '2x6 = 38x140'))):
    rc, rr, so, se = run(house() + [ON, cmd(plan, {}), cmd('arch.inspect', {"plan": True})])
    texts = [l['text'] for l in reply_with(rr, 'plan')['plan']['labels']]
    for want in wants + ('Sizes are not calculated',):
        if not any(want in t for t in texts):
            fail(f"{plan} says {want!r}: {texts}")
print("ok: the framing plans of the roof and of the ceiling")
