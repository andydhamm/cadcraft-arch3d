#!/usr/bin/env python3
# The five kinds, by what is in them: one bottom chord (two in a scissor truss), two top chords (one in a mono truss) and the webs the
# name says; which kind a span gets when none is asked for; and what a kind that does not go with its roof is told.
# A stub fails: a name without its webs, one kind for every span.
# needs: p34-truss-lay, p34-truss-command
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p34lib.inc')).read())

WANT = {'kingPost': (2, 1, 1), 'fink': (2, 1, 4), 'howe': (2, 1, 5), 'scissor': (2, 2, 3), 'mono': (1, 1, 2)}
VAULT = [cmd('room.edit', {"id": "r0", "flatCeiling": False})]


def look(cmds, kind, what):
    f = fr_last(cmds, what)
    t = tr_list(f, what)
    if not t or any(one['kind'] != kind for one in t):
        fail(f"{what}: {kind} trusses: {sorted({one['kind'] for one in t})} {tr_notes(f)}")
    for one in t:
        got = tuple(len(tr_pieces(f, one, r)) for r in ('topChord', 'bottomChord', 'web'))
        if got != WANT[kind]:
            fail(f"{what}: {one['id']} has top chords, bottom chords and webs {got}, a {kind} truss has {WANT[kind]}")
        if sorted(one['pieces']) != sorted(m['id'] for m in f['memberList'] if m.get('truss') == one['id']):
            fail(f"{what}: `pieces` of {one['id']} are not those of the list")
    print(f"ok: {what}: {len(t)} {kind}")


look(tr_house(depth=4.4) + [tr_on()], 'kingPost', "4.4 m by itself")
look(tr_house(depth=7) + [tr_on()], 'fink', "7 m by itself")
look(tr_house(depth=11.5) + [tr_on()], 'howe', "11.5 m by itself")
look(tr_house(length=8, depth=5, style='shed', pitch=3) + [tr_on()], 'mono', "a shed roof by itself")
look(tr_house(more=VAULT) + [tr_on()], 'scissor', "over a vault by itself")
for kind in ('kingPost', 'howe'):
    look(tr_house() + [tr_on(kind)], kind, f"7 m, {kind} asked for")
for kind, args, word in [('mono', {}, 'shed'), ('scissor', {}, 'vault'), ('fink', dict(style='shed', length=8, depth=5, pitch=3), 'mono'),
                         ('fink', dict(more=VAULT), 'scissor')]:
    f = fr_last(tr_house(**args) + [tr_on(kind)], f"{kind} where it does not go")
    if tr_list(f, kind) or 'keeps rafters' not in tr_notes(f) or word not in tr_notes(f):
        fail(f"{kind} there keeps rafters and the note says `{word}`: {tr_notes(f)}")
print("PASS 03")
