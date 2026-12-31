# Phase-45 check helpers (legend, material swatches, numbered notes, ready-made rooms). A fixture, not a check:
#   exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p45lib.inc')).read())
# It loads phase 31's library and with it all before it: run, cmd, fail, near, num, errors, was_refused, inspected.
# Names defined here start with st_.
import json, math, os, re, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'phase-31', 'p31lib.inc')).read())


def st_ok(cmds, what, **more):
    """Run; no step may be refused. Returns the replies."""
    rc, rr, so, se = run(cmds, expect_ok=False, **more)
    if rc != 0 or errors(se):
        fail(f"{what}: refused: {' | '.join(errors(se)[:3]) or se[-500:]}")
    return rr


def st_refused(setup, bad, what, say=(), look=None):
    """`bad` is refused after `setup` with a sentence that has the words of `say`, and `look` reads the same before and after."""
    look = look or cmd('arch.inspect', {"schedules": True, "sheets": True})
    rc, rr, so, se = run(setup + [look, bad, look], expect_ok=False)
    errs = errors(se)
    if len(errs) != 1:
        fail(f"{what}: one refusal expected, got {errs or se[-300:]}")
    for word in say:
        if word.lower() not in errs[0].lower():
            fail(f"{what}: the refusal does not say `{word}`: {errs[0]}")
    if len(rr) < 2 or rr[-1] != rr[-2]:
        fail(f"{what}: the refused step changed something")
    return errs[0]


def st_dxf(path):
    """The (code, value) pairs of a DXF file."""
    lines = open(path, encoding='utf-8', errors='replace').read().splitlines()
    return [(int(a), b.strip()) for a, b in zip(lines[0::2], lines[1::2])]


def st_entities(pairs):
    """Every entity, table or object record as (type, [(code, value)])."""
    out = []
    for code, value in pairs:
        if code == 0:
            out.append((value, []))
        elif out:
            out[-1][1].append((code, value))
    return out


def st_png(path):
    """(width, height, pixel(x, y) -> (r, g, b)) of an 8-bit PNG."""
    import struct, zlib
    data = open(path, 'rb').read()
    pos, idat = 8, b''
    while pos < len(data):
        n, kind = struct.unpack('>I4s', data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        if kind == b'IHDR':
            w, h, depth, colour = struct.unpack('>IIBB', body[:10])
        elif kind == b'IDAT':
            idat += body
        pos += 12 + n
    if depth != 8 or colour not in (2, 6):
        fail(f"{path}: an 8-bit RGB or RGBA PNG expected, got depth {depth}, colour type {colour}")
    bpp = 3 if colour == 2 else 4
    raw, stride, rows, prev = zlib.decompress(idat), w * bpp, [], bytearray(w * bpp)
    for y in range(h):
        f, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a, b, c = line[i - bpp] if i >= bpp else 0, prev[i], prev[i - bpp] if i >= bpp else 0
            if f == 1:
                line[i] = (line[i] + a) & 255
            elif f == 2:
                line[i] = (line[i] + b) & 255
            elif f == 3:
                line[i] = (line[i] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(line)
        prev = line
    return w, h, lambda x, y: tuple(rows[y][x * bpp:x * bpp + 3])
