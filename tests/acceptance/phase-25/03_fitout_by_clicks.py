# Fitting out by clicks alone: an outlet and a switch on a wall, a ceiling light, a connection from the switch to
# the light, automatic outlets in the room, room moldings, and a base cabinet whose kind is picked by clicking the
# keyword in the prompt, with its countertop and backsplash.
# needs: p25-tool-outlet-switch, p25-tool-lightfixture, p25-tool-connection, p25-tool-outlets-auto, p25-tool-room-moldings, p25-prompt-keywords-are-widgets, p25-tool-countertop, p25-tool-backsplash
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p25lib.inc')).read())

E = [{"key": "Enter"}]
devices = tool("Outlet") + [{"plan": [10.5, 5.15]}] + E + tool("Switch") + [{"plan": [8.15, 7.5]}] + E + tool("Light Fixture") + [{"plan": [12, 9]}] + E
cab = tool("Cabinet") + [{"label": "Base"}, {"plan": [12, 12.8]}] + E
jobs = [
    ("Outlet, Switch and Light Fixture", [], devices, "electrical", {"electrical": True, "lights": True}, 3),
    ("Connection", [], devices + tool("Connection") + [{"plan": [8.15, 7.5]}, {"plan": [12, 9]}] + E, "connections", {"electrical": True, "lights": True}),
    ("Auto Outlets", [], tool("Auto Outlets") + [{"plan": [12, 9]}] + E, "electrical", {"electrical": True, "lights": True}, 4),
    ("Room Moldings", [], tool("Room Moldings") + [{"plan": [12, 9]}] + E, "moldings", {"rooms": True, "moldings": True}),
    ("Cabinet by keyword click", [], cab, "cabinets", {"cabinets": True}),
    ("Countertop", [], cab + tool("Countertop") + [{"plan": [12, 12.6]}] + E, "countertops", {"countertops": True}),
    ("Backsplash", [], cab + tool("Countertop") + [{"plan": [12, 12.6]}] + E + tool("Backsplash") + [{"plan": [12, 12.6]}] + E,
     "backsplashes", {"backsplashes": True}),
]
done = run_jobs(jobs)
print("ok: by clicks alone: " + ", ".join(f"{n} ({c})" for n, c in done))
print("PASS 03")
