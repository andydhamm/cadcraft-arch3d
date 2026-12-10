# Site, drawings and views by clicks alone: a terrain around the house, a plant, the automatic exterior
# dimensions, a door schedule, a south elevation, a section, a saved camera and a sheet.
# needs: p25-tool-terrain, p25-tool-plant, p25-tool-dimauto, p25-tool-schedule, p25-tool-elevation-section, p25-tool-camera, p25-tool-sheet
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p25lib.inc')).read())

E = [{"key": "Enter"}]
# Every click is inside the part of the plan the panel shows at 1600 x 900 (x 5.3 to 18.7, y -1 to 19 around the house)
# and above its bottom 70 px, where the command line lies over the plan and takes the click (y 1 and up).
door = [{"run": "door", "params": {"wall": "w0", "offset": 4, "width": 0.9}}]
elev = tool("Elevation", True) + [{"plan": [12, 2]}, {"plan": [12, 5]}] + E
jobs = [
    ("Terrain", [], tool("Terrain", True) + E, "terrain", {"terrain": True}),
    ("Plant", [], tool("Plant", True) + [{"plan": [6, 3]}] + E, "plants", {"plants": True}),
    ("Auto Exterior Dimensions", [], tool("Auto Exterior Dimensions", True) + [{"inspect": True}], "autoDims", {"autoDims": True}),
    ("Schedule", door, tool("Schedule", True) + [{"plan": [17.5, 9]}] + E, "schedules", {"schedules": True}),
    ("Elevation", [], elev, "views", {"views": True}),
    ("Section", [], tool("Section", True) + [{"plan": [6, 9]}, {"plan": [18, 9]}, {"plan": [12, 12]}] + E, "views", {"views": True}),
    ("Camera", [], tool("Camera", True) + [{"plan": [12, 1.5]}, {"plan": [12, 9]}] + E, "cameras", {"cameras": True}),
    ("Sheet", [], elev + tool("Sheet", True) + E, "sheets", {"sheets": True}),
]
done = run_jobs(jobs)
print("ok: by clicks alone: " + ", ".join(f"{n} ({c})" for n, c in done))
print("PASS 04")
