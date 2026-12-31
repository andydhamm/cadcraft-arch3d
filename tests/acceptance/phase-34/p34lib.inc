# Phase-34 check helpers (trusses). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p34lib.inc')).read())
# It loads phase 33's library (which loads the earlier ones). Names defined here start with tr_ / TR_.
import math, os, struct, tempfile
__p34_file, __file__ = __file__, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-33', 'p33lib.inc')
exec(open(__file__).read())
__file__ = __p34_file

TR_ROLES = ('topChord', 'bottomChord', 'web', 'heel')
TR_STEP = 0.6096


def tr_house(length=10.0, depth=7.0, style='gable', pitch=6, height=2.7, points=None, more=()):
    """Four walls 0.2 thick (w0 south, w1 east, w2 north, w3 west), their room, and an automatic roof."""
    pts = points or [[0, 0], [length, 0], [length, depth], [0, depth]]
    return [fr_wall(pts, height=height), cmd('roomdetect', {}), *more,
            cmd('roofauto', dict(style=style, pitch=pitch, overhang=0.4, thickness=0.25)), FR_ON]


def tr_on(kind=None, roof='r0'):
    """The roof with trusses; `kind` None: as the span asks for."""
    p = dict(ids=[roof], system='trusses')
    if kind:
        p.update(trussKind=kind)
    return cmd('roof.framing', p)


def tr_off(roof='r0'):
    return cmd('roof.framing', dict(ids=[roof], system=None, trussKind=None))


def tr_list(f, what):
    t = f.get('trusses')
    if not isinstance(t, list):
        fail(f"{what}: arch.inspect with framing and members has no list `trusses`: {sorted(f)[:40]}")
    for one in t:
        for k in ('id', 'roof', 'kind', 'span', 'pitch', 'heel', 'peak', 'foot', 'at', 'pieces'):
            if k not in one:
                fail(f"{what}: a truss has no `{k}`: {one}")
    return t


def tr_pieces(f, truss, role):
    """The rows of the member list that are pieces of this truss."""
    return [m for m in f['memberList'] if m.get('truss') == truss['id'] and m['role'] == role]


def tr_notes(f, roof='r0'):
    return ' | '.join(str(n.get('note')) for n in f.get('notes') or [] if n.get('id') == roof and n.get('of') == 'roof')


def tr_points(cmds, what):
    """The corners (x, y, z up) of every mesh of the shown frame, by the name of its node."""
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, 'f.glb')
        fr_go(list(cmds) + [FR_SHOW, cmd('export', {"path": path})], what)
        j, binc = glb(path)
    out = {}
    for n in j['nodes']:
        if 'mesh' not in n or '-frame-' not in str(n.get('name')):
            continue
        t = n.get('translation') or [0, 0, 0]
        for prim in j['meshes'][n['mesh']]['primitives']:
            a = j['accessors'][prim['attributes']['POSITION']]
            v = j['bufferViews'][a['bufferView']]
            at, step = v.get('byteOffset', 0) + a.get('byteOffset', 0), v.get('byteStride') or 12
            pts = [struct.unpack_from('<3f', binc, at + k * step) for k in range(a['count'])]
            out.setdefault(n['name'], []).extend((x + t[0], y + t[1], z + t[2]) for x, y, z in pts)
    return out
