#!/usr/bin/env python3
# IFC piece by piece: one IfcMember for each piece of the frame, its Tag the piece's id, its ObjectType the size, its length in
# Qto_MemberBaseQuantities; pieces of one shape share it, so that the file stays small; a changed piece is there as changed; the
# element's Name stays what glTF calls its mesh. glTF stays merged by role. A finished house has none.
# A stub fails: one element per role, a tag that repeats, a length that is not the member list's.
# needs: p33-ifc-pieces, p33-member-commands
import os, re, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p33lib.inc')).read())

base = fr_last(FR_HOUSE + [FR_ON], "the house")
stud = fr_ids(base, 'w0/', 'stud')[3]
with tempfile.TemporaryDirectory() as tmp:
    ifc, gltf = os.path.join(tmp, 'f.ifc'), os.path.join(tmp, 'f.glb')
    rr = fr_go(FR_HOUSE + [FR_ON, cmd('member.edit', {"id": stud, "size": "2x4"}), FR_SHOW, FR_LIST, cmd('export', {"path": ifc}), cmd('export', {"path": gltf})], "a framed house exported")
    f = fr_lists(rr)[-1]
    inst = step_file(ifc)
    inst = inst[0] if isinstance(inst, tuple) else inst
    text = open(ifc).read()
    members = re.findall(r"=\s*IFCMEMBER\s*\((.*)\);", text)
    ids = {m['id']: m for m in f['memberList']}
    tags = []
    for m in members:
        parts = re.findall(r"'((?:[^']|'')*)'|([^,()]+)|(\([^)]*\))", m)
        vals = [a or b.strip() or c for a, b, c in parts]
        tags += [v for v in vals if v in ids]
    if len(members) != len(ids) or sorted(tags) != sorted(ids):
        fail(f"one IfcMember for each of the {len(ids)} pieces, tagged with its id: {len(members)} members, {len(set(tags))} tags known; {members[:1]}")
    line = next(m for m in members if f"'{stud}'" in m)
    if "'2x4'" not in line or 'wall-w0-frame-stud' not in line:
        fail(f"the changed stud is a 2x4, named as its mesh: {line}")
    if text.count('IFCMAPPEDITEM(') < len(ids) // 3:
        fail(f"equal pieces share one shape: {text.count('IFCMAPPEDITEM(')} mapped items for {len(ids)} pieces")
    if text.count('Qto_MemberBaseQuantities') < 1 or text.count('IFCQUANTITYLENGTH(') < 5:
        fail("the lengths are in Qto_MemberBaseQuantities")
    lengths = [float(x) for x in re.findall(r"IFCQUANTITYLENGTH\('Length',\$,\$,([-+0-9.Ee]+)", text)]
    for want in {round(m['length'], 3) for m in f['memberList']}:
        if not any(abs(want - got) < 0.002 for got in lengths):
            fail(f"no length of {want} m among the quantities")
    if FR_NOTICE not in text:
        fail("every member says that nothing is calculated")
    j, binc = glb(gltf)
    names = [n.get('name') for n in j['nodes']]
    if names.count('wall-w0-frame-stud') != 1:
        fail(f"glTF stays merged by role: {[n for n in names if n and 'frame' in n][:8]}")
    bare = os.path.join(tmp, 'b.ifc')
    fr_go(FR_HOUSE + [FR_ON, cmd('export', {"path": bare})], "a finished house exported")
    if 'IFCMEMBER(' in open(bare).read():
        fail("a finished house has no members in its file")
print("PASS 07")
