#!/usr/bin/env python3
# Hostile input to every command of the phase: no layer, a layer of zero, of 10 m, of nothing, below zero, two main
# layers, a main layer that is not there, two layers of structure without a word which one is the main one, unknown
# functions, names and kinds of value, names that are taken, empty or a mile long, types that are not there, built-in types.
# Each is refused with a sentence that says what is wrong, and changes nothing. None of them panics.
# A stub fails: anything taken, a refusal without its reason, half of an edit left behind.
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p38lib.inc')).read())

ONE = {"material": "concrete", "thickness": 0.2, "function": "structure"}


def new(**kw):
    return cmd('walltype', dict({"name": "Mine", "layers": [ONE]}, **kw))


def layer(**kw):
    return new(layers=[dict(ONE, **kw)])


CASES = [
    ("no layer", new(layers=[]), ["layer"]),
    ("no list of layers", cmd('walltype', {"name": "Mine"}), ["layers"]),
    ("layers that are a word", new(layers="brick"), ["layers"]),
    ("a layer that is a number", new(layers=[3]), ["layers"]),
    ("a layer of zero", layer(thickness=0), ["layer 1", "thickness"]),
    ("a layer below zero", layer(thickness=-0.1), ["layer 1", "thickness"]),
    ("a layer of 10 m", layer(thickness=10), ["layer 1", "thickness"]),
    ("a huge layer", layer(thickness=1e300), ["layer 1", "thickness"]),
    ("a thickness that is a word", layer(thickness="thick"), ["layer 1", "thickness"]),
    ("no thickness", new(layers=[{"material": "brick", "function": "finish"}]), ["layer 1", "thickness"]),
    ("no material", new(layers=[{"thickness": 0.1, "function": "finish"}]), ["layer 1", "material"]),
    ("an empty material", layer(material="  "), ["layer 1", "material"]),
    ("no function", new(layers=[{"thickness": 0.1, "material": "brick"}]), ["layer 1", "function"]),
    ("an unknown function", layer(function="magic"), ["magic", "structure", "insulation"]),
    ("an unknown name in a layer", layer(width=0.1), ["width"]),
    ("layers of over a metre and a half together", new(layers=[dict(ONE, thickness=0.9), dict(ONE, thickness=0.9, function="insulation")]), ["1.8"]),
    ("forty layers", new(layers=[dict(ONE, thickness=0.01, function="board")] * 40), ["layers"]),
    ("two main layers", new(layers=[ONE, ONE], mainLayer=[1, 2]), ["mainLayer"]),
    ("two layers of structure, none the main one", new(layers=[ONE, ONE]), ["mainLayer"]),
    ("a main layer that is not there", new(mainLayer=2), ["mainLayer"]),
    ("main layer zero", new(mainLayer=0), ["mainLayer"]),
    ("half a main layer", new(mainLayer=1.5), ["mainLayer"]),
    ("an R-value below zero", layer(rValue=-1), ["layer 1", "rValue"]),
    ("an R-value that is a word", layer(rValue="good"), ["layer 1", "rValue"]),
    ("an unknown fill", layer(fill="glitter"), ["layer 1", "glitter"]),
    ("a line of a metre", layer(line=1000), ["layer 1", "line"]),
    ("an unknown side to measure to", new(dimensionTo="moon"), ["dimensionTo", "mainLayer"]),
    ("an unknown side to stay", new(reference="moon"), ["reference", "outside"]),
    ("a stud of zero", new(studSize="0x0"), ["studSize"]),
    ("studs a kilometre apart", new(studSpacing=1000), ["studSpacing"]),
    ("no name", new(name="  "), ["name"]),
    ("a name that is a number", new(name=7), ["name"]),
    ("a name a mile long", new(name="x" * 5000), ["name"]),
    ("a built-in name", new(name="exterior"), ["exterior"]),
    ("a built-in name without a type", new(name="Knee"), ["Knee"]),
    ("an unknown parameter", new(colour="red"), ["colour"]),
    ("a type that names itself below", new(below={"type": "Mine", "height": 0.5}), ["Mine", "itself"]),
    ("a name that is taken", cmd('walltype', {"name": "brick VENEER", "layers": [ONE]}), ["Brick veneer"]),
    ("changing a type that is gone", cmd('walltype.edit', {"name": "Gone", "reference": "center"}), ["Gone"]),
    ("changing nothing", cmd('walltype.edit', {"name": "Partition"}), ["layers"]),
    ("no layer left", cmd('walltype.edit', {"name": "Partition", "layers": []}), ["layer"]),
    ("a main layer that the new layers don't have", cmd('walltype.edit', {"name": "Partition", "layers": [ONE], "mainLayer": 2}), ["mainLayer"]),
    ("a new name that is taken", cmd('walltype.edit', {"name": "Partition", "newName": "Brick veneer"}), ["Brick veneer"]),
    ("a built-in type under another name", cmd('walltype.edit', {"name": "Exterior", "newName": "Outside"}), ["Exterior"]),
    ("glass of brick", cmd('walltype.edit', {"name": "Glass", "layers": [ONE]}), ["Glass"]),
    ("deleting a type that is gone", cmd('walltype.delete', {"name": "Gone"}), ["Gone"]),
    ("deleting a built-in type", cmd('walltype.delete', {"name": "Interior"}), ["Interior"]),
    ("deleting nothing", cmd('walltype.delete', {}), ["name"]),
    ("deleting a type in use", cmd('walltype.delete', {"name": "Brick veneer"}), ["Brick veneer", "w0", "w1", "w2", "w3"]),
    ("a wall of a type that is gone", cmd('wall', {"points": [[0, 9], [4, 9]], "type": "Gone"}), ["Gone"]),
    ("a room divider of a type", cmd('wall', {"points": [[0, 9], [4, 9]], "type": "Brick veneer", "divider": True}), ["divider", "Brick veneer"]),
    ("a retaining wall of a type", cmd('wall', {"points": [[0, 9], [4, 9]], "type": "Brick veneer", "retaining": True}), ["retaining", "Brick veneer"]),
    ("a curve too tight for its type", cmd('wall', {"points": [[0, 9], [0.3, 9]], "arc": {"through": [0.15, 9.15]}, "type": "Brick veneer"}), ["tight"]),
]
for what, bad, words in CASES:
    wt_refused(WT_HOUSE, bad, words, what)
print(f"ok: {len(CASES)} refusals, each with its reason, and nothing changed")

# A type so thick that a door in a corner has no room any more is refused whole; with room for it the door stays where it is.
fat = [dict(l, thickness=1.0) if l['function'] == 'structure' else l for l in WT_VENEER]
door = lambda at: cmd('door', {"wall": "w0", "offset": at, "width": 0.9, "height": 2.0})
wt_refused(WT_HOUSE + [door(0.75)], cmd('walltype.edit', {"name": "Brick veneer", "layers": fat}), ['o0', 'w0'], "a door that would lose its place")
rr = wt_go(WT_HOUSE + [door(3.0), WT_LOOK, cmd('walltype.edit', {"name": "Brick veneer", "layers": fat}), cmd('arch.inspect', {"openings": True, "walls": True, "wallTypes": True})], "a door with room")
near(reply_with(rr, 'openings')['openings'][0]['offset'] + wt_wall(rr, 'w0')['start'][0], 3.0, WT_TOL, "the door in the house")

# A wall too low for what is below its type, drawn or changed.
pony = cmd('walltype', {"name": "Pony", "layers": WT_PARTITION, "below": {"type": "Brick veneer", "height": 1.0}})
wt_refused(WT_HOUSE + [pony], cmd('wall', {"points": [[0, 9], [4, 9]], "type": "Pony", "height": 1.05}), ['1.000 m'], "a wall lower than what is below it")
wt_refused(WT_HOUSE + [pony, cmd('wall.edit', {"id": "w0", "type": "Pony"})], cmd('wall.edit', {"id": "w0", "height": 1.05}), ['w0', '1.000 m'], "a wall made lower than what is below it")

# A saved file whose type was damaged opens, says so and keeps its walls and their thickness.
import shutil, tempfile
folder = tempfile.mkdtemp()
try:
    path = os.path.join(folder, 'house.dxf')
    wt_go(WT_HOUSE + [cmd('saveas', {"path": path})], "saving")
    good = open(path, encoding='utf-8', errors='surrogateescape').read()
    # The building is one long text, cut into pieces of a line each.
    start = good.index('{"version"')
    end = good.index('\n  0\n', start)
    text = good[start:end].replace('\n  1\n', '')
    first = '"thickness":0.09,"material":"brick"'
    if text.count(first) != 1:
        fail(f"{first} is written {text.count(first)} times")
    for harm in ('-1', '99', '1e300'):
        hurt = text.replace(first, first.replace('0.09', harm))
        open(path, 'w', encoding='utf-8', errors='surrogateescape').write(good[:start] + '\n  1\n'.join(hurt[i:i + 250] for i in range(0, len(hurt), 250)) + good[end:])
        rr = wt_go([cmd('open', {"path": path}), cmd('arch.inspect', {"walls": True, "wallTypes": True})], f"a layer of {harm} m in a file")
        told = json.dumps(rr[0])
        if 'wall type `Brick veneer`' not in told:
            fail(f"opening a file with a layer of {harm} m says nothing of it: {told[:600]}")
        near(wt_wall(rr, 'w0')['thickness'], sum(l['thickness'] for l in WT_VENEER), WT_TOL, f"w0 after a layer of {harm} m")
finally:
    shutil.rmtree(folder, ignore_errors=True)
print("PASS 07")
