# The structure of a house by clicks alone: a level, a foundation, an automatic roof, a tray ceiling, a soffit,
# a roof plane, a deck closed on its first point and a stair between two levels. Each job is the tool click, its plan
# clicks, one Enter; arch.inspect then lists what was made.
# needs: p25-tool-level, p25-tool-foundation, p25-tool-roofauto, p25-tool-tray, p25-tool-soffit, p25-tool-roofplane, p25-deck-and-railing-finish, p25-stair-by-clicks
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p25lib.inc')).read())

E = [{"key": "Enter"}]
jobs = [
    ("Level", [], tool("Level") + E, "levels", {"levels": True}, 2),
    ("Foundation", [], tool("Foundation") + E, "foundations", {"foundations": True}),
    ("Roof Automatic", [], tool("Roof Automatic") + [{"inspect": True}], "roofs", {"roofs": True}),
    # a tray rises into the space under the roof, so this house gets its automatic roof first (a tray with no roof above
    # it is refused: "no roof above part of the tray")
    ("Tray Ceiling", [{"run": "roofauto", "params": {}}], tool("Tray Ceiling") + [{"plan": [12, 9]}] + E, "trays", {"trays": True}),
    ("Soffit", [], tool("Soffit") + [{"plan": [9, 5.3]}, {"plan": [15, 5.3]}] + E, "soffits", {"soffits": True}),
    ("Roof Plane", [], tool("Roof Plane") + [{"plan": [8, 5]}, {"plan": [16, 5]}, {"plan": [12, 9]}] + E, "roofs", {"roofs": True}),
    ("Deck", [], tool("Deck") + [{"plan": [10, 13.2]}, {"plan": [14, 13.2]}, {"plan": [14, 16]}, {"plan": [10, 16]}, {"plan": [10, 13.2]}],
     "decks", {"decks": True}),
    ("Stair", [{"run": "level", "params": {"name": "Level 2", "elevation": 2.9}}, {"run": "level.show", "params": {"level": 0}}],
     tool("Stair") + [{"plan": [9, 6]}, {"plan": [9, 10]}] + E, "stairs", {"stairs": True}),
]
done = run_jobs(jobs)
print("ok: by clicks alone: " + ", ".join(f"{n} ({c})" for n, c in done))
print("PASS 02")
