# arch3d user guide

arch3d turns a plan into a building: walls, doors, windows, rooms and roofs live in the drawing, and the 3D
model, the elevations, the sections and the sheets are built from them. This guide walks through the 3D views
(phase 6) and the drawings made from the model (phase 7).

## Home Design workspace

On a first run, Home Design opens with the tool sets on the left, the plan and the 3D view side by side in the
middle, and the Library and Properties panes on the right. The plan area is the working canvas; the 3D panel
shows the live 3D scene for the same model. The start page offers New Home Plan, Open and Sample House,
and the sample plans. With a plan open you find these on the **Start** tab and under **File > Sample Plans...**.

Under them are the sample plans: a craftsman house and a modern house, each by day and at dusk, and a kitchen. A click
on one opens it as a new drawing without a file, so Save asks for a name and the sample stays as it is. **File > Sample
Plans...** shows them at any time, and `home.sampleplan {"name": "craftsman-dusk"}` opens one from a script of the window.
Their furniture, plants, materials and skies are in a catalog that you download once, `arch3d-samples`. The program asks
whether you want it. Without it the house opens with plain shapes in their place. [The samples' own page](samples/README.md)
says more about the catalog and how to render the pictures.

The Architecture tool set is organized into twelve groups, in house-drawing order:

| Group | What it holds |
| --- | --- |
| Walls | wall placement, wall splits, wall detection and related wall adjustments. |
| Doors and Windows | doors, windows, garage doors and opening edits. |
| Rooms and Levels | rooms, room detection, room labels, levels and level display. |
| Stairs and Railings | stairs, railings and their related details. |
| Roof and Ceilings | roof tools, ceiling tools and roof-related edits. |
| Foundation and Deck | foundations, decks and their framing. |
| Kitchen and Bath | cabinets, countertops, fixtures and cabinet fills. |
| Electrical and Lighting | light fixtures, outlets, switches, light sets and electrical connections. |
| Site and Terrain | site location, terrain, plants and terrain operations. |
| Dimensions and Schedules | automatic dimensions, driven dimensions, plan views and schedules. |
| Views and Sheets | elevations, sections, cameras, 3D view, walkthrough and sheet tools. |
| Render | render commands, look controls and sun studies. |

The Architecture menu follows the same groups, then adds Library and Detect. The 3D view is also a panel: it
can be shown or hidden through View > 3D View, and the command `ui.show3d` does the same.

To switch between workspaces, use the status bar switcher or run the workspace command directly. The command
takes the name of the workspace to switch to; the two literal command forms are:

`workspace {"name": "Drafting"}`

`workspace {"name": "Home Design"}`

Each workspace keeps its own dock layout. Reset Layout resets only the active workspace; it does not reset the
other. Window > Reset Palettes also stays in the active workspace: it puts back its layout and shows every tool
again. Drafting is unchanged from the interface as it was before Home Design was added.

The floor control at the right end of the Tool Bar shows the level the plan is on, with a button to the level below
and one to the level above. The list in the middle goes to any level, or shows all of them. The status bar names the
level too. `level.up` and `level.down` do the same from the command line.

Tool Search (Ctrl+Shift+F, or the magnifier on the Tool Bar) finds any tool by a part of its name. The arrow keys pick
one and Enter runs it.

Every example below is a shell block you can paste into a terminal at the repository root. Each block is
self-contained: it builds the house it needs and writes its outputs (DXF, PNG, PDF) to the current directory.
The command-line form is always the same:

- `cargo run -q -p cadcraft-cli -- run --metric --cmd '<id> <json>' ... [--save out.dxf]` runs commands in a new
  metric drawing, one `--cmd` per command, in order, and prints each command's JSON reply on its own line. A parameter
  the command does not know is ignored: the reply's `warnings` and a line on standard error name it and the closest one;
- `cargo run -q -p cadcraft-cli -- render IN.dxf OUT.png [options]` renders the 3D model of a saved drawing;
- `cargo run -q -p cadcraft-cli -- convert IN.dxf OUT.glb` exports the 3D model as glTF.

Lengths are metres. Arch objects are referred to by id (`w0` is the first wall, `v0` the first view).

### Dragging in the plan

In the plan you move things by dragging them, with no command typed:

- **Openings** (doors and windows) slide along their wall. While you drag, the plan shows the two
  distances, from each end of the wall to the opening's edges.
- **Furniture, cabinets, fixtures and plants** move across the plan. Each has a rotate handle that turns
  it. A piece that belongs against a wall keeps its back to the wall: it snaps to the nearest wall and
  turns to face the room (the back-to-wall rule).
- **Walls** move by their body, and a wall's end handles stretch it. The walls joined to it follow.
- **The active camera** shows handles for its eye, its target and its height; drag one to move that part
  of the camera, including down below ground level.

Press Escape during a drag to cancel it: everything returns to where it was. A finished drag is one
undo step, however far you dragged. When a drag cannot be done, for example an opening that would not
fit on its wall, the command line says why in a sentence and the object stays where it was.

Every drag is also a command, so scripts and MCP agents do the same jobs without a pointer:
`arch.opening.move`, `arch.wall.move`, `arch.wall.stretch`, `furnishing.edit`, `cabinet.edit`,
`fixture.edit`, `plant.edit` and `camera.edit`.

## The house

The examples use a 10 × 8 m house: one exterior wall loop 0.2 m thick and 2.4 m high, a hinged door in the
south wall, a sliding window in the north wall, the room found from the walls and a 6/12 gable roof.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":3.0,"width":0.9,"height":2.1,"style":"hinged"}' \
  --cmd 'window {"wall":"w2","offset":4.0,"width":1.2,"height":1.2,"sill":0.9,"style":"slider"}' \
  --cmd 'roomdetect {}' \
  --cmd 'roofauto {"pitch":6,"overhang":0.5,"walls":[{"wall":"w0","roof":"gable"},{"wall":"w2","roof":"gable"}]}' \
  --cmd 'arch.inspect {"walls":true,"openings":true,"rooms":true}' \
  --save house.dxf
```

## Sun position

`sun` computes the sun's azimuth and elevation for a latitude, a date and a time (`solar-noon` or a clock time
`HH:MM`). The examples use Calgary, 51.05° N. The renderer uses the same sun for shadows (`render --sun`).

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'sun {"latitude":51.05,"date":"2026-12-21","time":"solar-noon"}' \
  --cmd 'sun {"latitude":51.05,"date":"2026-06-21","time":"solar-noon"}' \
  --cmd 'sun {"latitude":51.05,"date":"2026-06-21","time":"06:00"}'
```

## Saved cameras

The buttons in the top right corner of the 3D view look at the whole model from the top, front, rear, left or right.
The front is the south side, as in the elevations. Drag to orbit on from there; Reset camera goes back to the saved
camera if one is in use.

`camera` saves named views in the drawing; they survive undo, redo and save. A `full` camera is an eye, a
target and a field of view; an `orbit` camera circles a target at an azimuth, an elevation and a distance.
`camera.use {"name":"front"}` makes a saved camera current, `camera.list` lists them and `camera.delete {"name":"front"}`
removes one. `camera.edit` changes a saved camera and leaves the rest of it as it was.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'camera {"name":"front","kind":"full","eye":[3,-8,1.6],"target":[3,0,1.05],"fov":60}' \
  --cmd 'camera {"name":"overview","kind":"orbit","azimuth":35,"elevation":30,"distance":25,"target":[5,4,1.2]}' \
  --cmd 'camera.list {}' \
  --cmd 'camera.use {"name":"front"}' \
  --cmd 'camera.delete {"name":"overview"}' \
  --cmd 'camera.list {}' \
  --save cameras.dxf
```

## Plan views

Plan views are saved named states in the drawing: a level or any level, wildcard layer rules over the current layer state, an annotation set (the default layer and text/dimension style for new annotations), and a saved zoom. Use `planview` to create and duplicate named views, `planview.open` to open a tab, `planview.close` to close it, `planview.edit` to rename or change rules, and `planview.delete` to remove one.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'planview {"name":"Level 0 Floor","level":0,"kind":"floor"}' \
  --cmd 'level {"name":"Level 2","elevation":3.0}' \
  --cmd 'planview {"name":"Level 1 Roof","kind":"roof","level":1}' \
  --cmd 'planview.list {}'
```

An open plan view sets the layers of the plan. Sheets look the same whichever plan view is open: the title block, the
schedules, and the plans, elevations and sections on them. (Only a plan put on a sheet without a level still follows the
level that is shown.) Commands on a sheet, such as `trim`, `extend`, `zoom` or a selection window, see what the sheet shows.
A layer you turn on, off, freeze or fade yourself is so on the sheets, and under the next plan view, from then on: with a
layer command or a saved layer state, and also when you set it to what the plan view had made it. When the plan view closes,
the plan stays as it is, and the elevations and sections beside it, and the framing, are as they were before. The layer list
can then say that a layer is off which the sheets still show, or the other way round: the reply of `layer` has `onSheets` for
each of these, and the Layer Properties Manager shows a small sheet beside its lamp, crossed out when the layer is not on
the sheets.

A layer state or a named view that you save while a plan view is open remembers which layers that view had changed. It gives
the plan its layers back and leaves the sheets as they were.

An older version kept no note of what plan views had changed. When you open a drawing it saved, the program works that out
from the layers, for the plan view that is open, for the ones before it, and also when all of them were closed. The sheets
show the title block, the elevations and everything else that those views hid, at once. Layers that you had turned off
yourself stay off, but for those that such a view turns off as well: nothing in the file says whose doing that was. Turn
them off once more if it was yours.

A viewport that you put on a layout yourself (`layout.new`, `mview`) belongs to no sheet. It is a window on the model as it
is: what it shows follows the open plan view and the layer list.

Other programs know nothing of plan views and go by the layer list alone. When you export a DWG or DXF file with a plan
view open, or after one, they leave out what the list says is off, on the sheets as well, such as the title block under a
framing plan or the elevations under a roof plan. `export` names every such layer in its `warnings`. Open the plan view
Working first to keep everything.

## Dimensions

Dimensions in the plan are associative: a dimension can attach each end to the building instead of to a bare point,
and it follows the model when that changes. An end attaches to a wall face, a wall centre line, an opening centre
or an object edge (a cabinet, a fixture or a furnishing). The attachments of every dimension are listed by
`arch.inspect {"dimensions": true}`, and the rows made by the automatic command below by
`arch.inspect {"autoDims": true}`.

`dimauto {level?, on?, rows?}` draws the exterior dimensions of a level. There are three rows on each side of the
house: `openings` (the opening centres along the wall), `walls` (the wall centre lines, so every wall that meets
the outside shows) and `overall` (the whole side). `rows` takes any of those names, and `on: false` removes the
dimensions again. They are regenerated with the model: move a wall or an opening and the rows follow. A row you
edit by hand (move its text, change its value) is marked edited and is left alone from then on.

`dimdrive {dimension, value, object?}` makes a dimension drive the model. It takes the handle of a dimension and a
new value in metres; the object it measures to moves and the far end stays where it is. `object` names the thing
to move (`"w5"` a wall, `"o0"` an opening, `"cb0"` a cabinet, `"fx0"` a fixture, `"f0"` a furnishing). Run
`roomdetect` afterwards to refresh the rooms, since a moved wall changes the rooms it bounds.

`room.label {id, labelArea}` chooses which area a room's label prints: `"interior"` or `"standard"`. What the label
shows at all is a switch of the plan view: `planview.edit` takes `labels: {name, area, dimensions, ceiling,
numbers}`, each on or off for that view.

`export {"path": "plan.pdf", "planView": "Floor Plan"}` writes the plan as a saved plan view shows it, with its
layers, labels and annotation set. The session is not changed: its tabs, the shown level and its layer states are
the same afterwards. `level` instead picks a level by name or index.

A plan view can also draw another level beneath the one it shows. That is the reference display: the `planview`
and `planview.edit` field `reference: {level, color?, transparency?}` draws `level` in a muted colour (a `#rrggbb`
string; `transparency` is 0 to 90) under the shown level, so an upper floor can be laid out over the one below.
`reference: null` turns it off.

The block below draws the phase-1 house, detects its rooms, dimensions it and sets a room's label. The overall
rows read 10.2 and 8.2 (the outside of the walls) and the north row 6.1 + 4.1, the two rooms either side of the
partition at x = 6:

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[10,0],[10,8],[0,8],[0,0]], "thickness": 0.2, "exterior": true}' \
  --cmd 'wall {"points": [[0,3],[10,3]], "thickness": 0.1}' \
  --cmd 'wall {"points": [[6,3],[6,8]], "thickness": 0.1}' \
  --cmd 'roomdetect {}' \
  --cmd 'dimauto {}' \
  --cmd 'arch.inspect {"autoDims": true}' \
  --cmd 'room.label {"id": "r1", "labelArea": "standard"}'
```

## Walkthrough

In the 3D pane, walkthrough mode moves the eye with W A S D and turns it with the mouse. The `walkthrough`
command is the same step as a calculator: from an eye and a heading (`yaw`, degrees, 0 = north, +Y) it moves
`forward` and `strafe` metres and turns `turn` degrees, and replies with the new eye and yaw. The eye keeps its
height.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'walkthrough {"eye":[5,-10,1.6],"yaw":0,"forward":2,"strafe":0,"turn":0}' \
  --cmd 'walkthrough {"eye":[5,-10,1.6],"yaw":0,"forward":0,"strafe":1,"turn":0}' \
  --cmd 'walkthrough {"eye":[5,-10,1.6],"yaw":0,"forward":0,"strafe":0,"turn":90}'
```

## Picking in 3D

`pick3d` casts a ray through one pixel of a camera's image and replies with the arch object it hits (its id and
handle, the same handle the 2D selection uses) and the hit point; a pixel on the sky hits nothing.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":3.0,"width":0.9,"height":2.1,"style":"hinged"}' \
  --cmd 'pick3d {"camera":{"kind":"full","eye":[3,-8,1.6],"target":[3,0,1.05],"fov":60},"size":[480,320],"pixel":[240,160]}' \
  --cmd 'pick3d {"camera":{"kind":"full","eye":[3,-8,1.6],"target":[3,0,1.05],"fov":60},"size":[480,320],"pixel":[8,8]}'
```

## Rendering

`render` draws the 3D model of a saved drawing into a PNG:

- `--camera` takes `orbit,azimuth=A,elevation=E,distance=D[,target=x,y,z][,fov=F]` or
  `full,eye=x,y,z,target=x,y,z[,fov=F]`;
- `--style` is `shaded` (the default) or one of the other styles under "Styles of the 3D view"; `--inks '#182a4a,#f7efdf'`
  gives the two colours of `duotone` (in quotes: a shell takes what follows a bare `#` for a comment);
- `--sun lat=DEG,date=YYYY-MM-DD,time=solar-noon|HH:MM` lights the model from that sun and casts shadows;
- `--ground` draws a ground plane under the model that takes the shadows;
- `--adapter fallback` uses the software renderer, so it works on a machine without a GPU (`auto`, the default,
  prefers a GPU);
- `--size WxH` sets the image size in pixels;
- `--night` renders a night scene with no sun (fixture lights only);
- `--final` runs a Finalize Render: every light shadowed, soft shadow edges, tone mapping, higher resolution.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":3.0,"width":0.9,"height":2.1,"style":"hinged"}' \
  --cmd 'window {"wall":"w2","offset":4.0,"width":1.2,"height":1.2,"sill":0.9,"style":"slider"}' \
  --cmd 'roomdetect {}' \
  --cmd 'roofauto {"pitch":6,"overhang":0.5,"walls":[{"wall":"w0","roof":"gable"},{"wall":"w2","roof":"gable"}]}' \
  --save house.dxf
cargo run -q -p cadcraft-cli -- render house.dxf overview.png --size 640x400 \
  --camera 'orbit,azimuth=35,elevation=30,distance=25' --style shaded-edges --adapter fallback
cargo run -q -p cadcraft-cli -- render house.dxf winter.png --size 640x400 \
  --camera 'orbit,azimuth=0,elevation=89,distance=40,target=5,4,0' --ground \
  --sun 'lat=51.05,date=2026-12-21,time=solar-noon' --adapter fallback
cargo run -q -p cadcraft-cli -- render house.dxf front.png --size 640x400 \
  --camera 'full,eye=3,-8,1.6,target=3,0,1.05,fov=60' --style hidden-line --adapter fallback
```

## Elevations and sections

`elevation` and `section` make linked 2D views of the model, placed in model space at `at`. They are
views, not copies: move a window and its views follow. `elevation {"side":"south"}` looks at the south face
(also `east`, `north`, `west`); `elevations` makes the outside elevations the drawing does not have yet, all in
one step and lined up below the plan; `section` cuts along the line `from`–`to` and looks the way `look` points.
Views are numbered `v0`, `v1`, … in the order they are made. `arch.inspect {"views":true}` lists every view
with its geometry and its overall width and height dimensions, and `view.delete {"id":"v4"}` removes one.

What a section cuts of the building is filled, and the ground is hatched. The courses and joints of brick, siding and
roofing thin out with the scale: at a small one only every second, fourth or eighth line is drawn, and zooming in brings
the others back.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":3.0,"width":0.9,"height":2.1,"style":"hinged"}' \
  --cmd 'roomdetect {}' \
  --cmd 'roofauto {"pitch":6,"overhang":0.5,"walls":[{"wall":"w0","roof":"gable"},{"wall":"w2","roof":"gable"}]}' \
  --cmd 'elevation {"side":"south","at":[0,-20]}' \
  --cmd 'elevation {"side":"east","at":[16,-20]}' \
  --cmd 'elevation {"side":"north","at":[0,-32]}' \
  --cmd 'elevation {"side":"west","at":[16,-32]}' \
  --cmd 'section {"from":[-1,4],"to":[11,4],"look":[0,1],"at":[0,-40]}' \
  --cmd 'arch.inspect {"views":true}' \
  --cmd 'view.delete {"id":"v4"}' \
  --cmd 'arch.inspect {"views":true}' \
  --save views.dxf
```

## Sheets and PDF

`viewsheet` places views on a paper-space layout, one viewport per view at the view's scale (1:50 unless the
view says otherwise, so one model metre is 20 paper mm), on an ARCH D sheet by default. The layout plots like
any other: `exportpdf {"layout":"Elevations","path":"elevations.pdf"}` writes it as a PDF. This is the worked
example: the four elevations of the house on an ARCH D landscape sheet at 1:50.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":3.0,"width":0.9,"height":2.1,"style":"hinged"}' \
  --cmd 'roomdetect {}' \
  --cmd 'roofauto {"pitch":6,"overhang":0.5,"walls":[{"wall":"w0","roof":"gable"},{"wall":"w2","roof":"gable"}]}' \
  --cmd 'elevation {"side":"south","at":[0,-20]}' \
  --cmd 'elevation {"side":"east","at":[16,-20]}' \
  --cmd 'elevation {"side":"north","at":[0,-32]}' \
  --cmd 'elevation {"side":"west","at":[16,-32]}' \
  --cmd 'viewsheet {"name":"Elevations","views":["v0","v1","v2","v3"],"paper":"ARCH D"}' \
  --cmd 'exportpdf {"layout":"Elevations","path":"elevations.pdf"}' \
  --save sheet.dxf
```

## Detecting a plan

`archdetect` reads a plain DXF plan (walls as parallel face lines, doors from swing arcs or sliding leaves,
windows from glass lines between jambs, rooms named from their labels) and proposes arch objects. AIA/NCS layer
names raise the confidence, they are never required; `INSERT`s are read through; units come from `$INSUNITS` or
the `units` parameter.

A dry run (`{"dryRun":true}`) lists candidates with their confidence and evidence. Accepting candidates
(`{"accept":"all"}` or a list of ids) creates the walls, openings and rooms in one undo step. If the drawing is
not in metres, accepting converts it to metres in the same step.

```sh
cargo run -q -p cadcraft-cli -- run examples/apartment.dxf \
  --cmd 'archdetect {"dryRun":true}' \
  --cmd 'archdetect {"accept":"all"}' \
  --cmd 'arch.inspect {"rooms":true}' \
  --save apartment-3d.dxf
```

The reply for a dry run includes `walls`, `openings` and `rooms` arrays. Each candidate has an `id` (`c0`, `c1`,
...), a `confidence` (0.0–1.0), and `evidence` (layers, handles, rules). The `accept` reply maps candidate ids
to created arch ids (`w0`, `o0`, `r0`).

You can also convert a DXF directly to a GLB, which runs detection first if no arch objects are present:

```sh
cargo run -q -p cadcraft-cli -- convert examples/apartment.dxf apartment.glb
```

The **Detection Review** panel (Architecture > Detection Review) lets you inspect, check and accept candidates
interactively.

## Sunken and raised rooms

A room's floor can be off its level's floor. Set **Floor height** in Properties, or `floorHeight` on the `room` command, in
metres above the level's floor: `room.edit {"id": "r0", "floorHeight": -0.4}` makes a sunken living room and
`room.edit {"id": "r0", "floorHeight": 0.2}` a raised one. `"floorHeight": null` puts it back.

- The floor is built at that height with its finish. The walls round a sunken room reach down to it, a raised floor is
  solid down to the level's structure, and where two rooms meet at a room divider the step has a face.
- A door stands on the higher of the two floors it joins, and an outside door on the floor of its room. Windows, niches,
  soffits, beams and the ceiling stay where they are: they are measured from the level's floor.
- Furnishings, cabinets, counters, fixtures, outlets, posts, railings, wall and floor lights, base and chair moldings
  stand on the room's own floor. A post keeps its top.
- The plan draws a line where the floor steps, across the doorway or along the divider, and a room label that shows the
  ceiling height shows the floor height too.
- Over another room, a sunken floor hangs into it as a closed box: the ceiling below comes down to its underside and the
  walls below stop there.
- Stairs still run from level floor to level floor.

The height must be between -3 and 3 m and below the ceiling. It is refused on a porch, a deck (which has its own height)
and an Open Below room, where it would leave less than 1 m in a room below, and where a door raised with the floor would
not fit under the top of its wall.

## Roof styles, dormers and skylights

`roofauto` makes a roof in one of ten styles over the outside walls of the top level, and `roof.edit` changes it
later; both take the same settings, and the Properties of a selected roof show them. `level` names another level, by
its name or its number (`"level": 0`); a level the drawing does not have is refused.

Where a higher storey stands on part of the level and the roof would go into it, the roof covers the rest and runs up
against the walls of that storey, with no eave and no overhang there. Any other roof is left as it is. It follows when
the storey changes, moves to another height or is deleted. A level with a storey on all of it has nothing to roof, and
`roofauto` says so; when such a storey is drawn over a roof, the roof goes, and the reply of the command names it under
`roofsRemoved`. It comes back with its settings when that storey goes or moves off (`roofsRestored`).

Beside the storey the roof keeps its style, its overhang and its gable ends; a `flat` or `shed` roof keeps its plane and a
flat roof its parapet. Where the slopes made for the rest would not meet, the roof is that of the whole building cut off
at the storey. When even that does not close, the eaves next to the storey hang over less, or all of them do, or the
slopes are plain. The reply says which under `warnings`, and under `roofsFitted` when the roof changed by itself. Where
the roof is higher than the storey it ends at, an upright wall closes it over the storey's wall.

Attic rooms whose walls end under the roof leave it whole, and so does a building beside the level unless its walls are
higher than the whole roof. While the outside walls of a storey do not stand round one closed outline, because one was
deleted or moved or an inside wall is marked as an outside one, the roof below stays as it was (`roofsKept` in the reply),
and `roofauto` on that level is refused, unless another building stands there: then that has its roof and the one under
the storey goes on through it. The same goes for the walls under the roof itself, and `roofsKept` names it then too. When
such a house is moved or mirrored with all its outside walls, the roof goes along. A wall by itself in the garden does
not matter.

| `style` | The roof | Its own settings |
| --- | --- | --- |
| `hip` | A slope from every wall; walls marked as gables make the gables | |
| `gable` | Gables on the end walls | |
| `shed` | One slope over the whole building | `lowWall` |
| `flat` | A deck with a small fall, and a parapet if you give one | `fall` (0.02), `parapetHeight` (above the deck), `parapetCapThickness`, `lowWall` |
| `gambrel` | Two slopes on each side and gables | `upperPitch`, `breakHeight` |
| `mansard` | Two slopes from every wall | `upperPitch`, `breakHeight` |
| `dutchGable` | A hip whose end slopes stop at a small upright gable | `breakHeight` |
| `halfHip` | A gable whose peak is cut off by a small hip | `breakHeight` |
| `arched` | A round arch between the side walls | `rise` |
| `curved` | An S-curve from eave to ridge, or a curve through points | `rise`, or `curvePoints` as `[run, height]` pairs from the eave, which a `rise` then scales |

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[12,0],[12,8],[0,8]],"closed":true,"exterior":true}' \
  --cmd 'roofauto {"style":"flat","parapetHeight":0.4}' \
  --cmd 'roof.edit {"id":"r0","style":"gable","pitch":9,"overhang":0.4,"rafterTailSpacing":0.6,"gableTrim":"truss"}' \
  --cmd 'dormer {"at":[4,0.8],"kind":"gable"}' \
  --cmd 'dormer {"at":[8,0.8],"kind":"shed","width":2.4}' \
  --cmd 'skylight {"at":[6,2]}' \
  --cmd 'arch.inspect {"roofs":true,"dormers":true}'
```

- **One wall:** `wall.roof {"id":"w1","roof":"halfHip"}` says what the roof does over one wall (`hip`, `gable`,
  `shed`, `dutchGable`, `halfHip`, or `auto` for what the style says), and `pitch`, `overhang` and
  `eaveHeight` (above the level's floor) give that wall its own; `null` clears one. The slopes still meet exactly:
  hips and valleys move to where they cross. An own overhang or eave height needs a hip, gable, shed or flat roof.
  `shed` marks the low wall. A wall's own setting wins over the style.
- **A curved plane by hand:** `roofplane` with `"curve":"arc"` or `"eyebrow"` and a `rise`, or `curvePoints`, spans from the
  `baseEdge` to the far side of `polygon`: a porch or an entry roof.
- **A style that does not fit** is refused with the reason, and nothing changes. When a later wall edit makes the style
  impossible, the plain roof stands in and the style comes back with the next edit that allows it.
- **A dormer** stands in the roof plane under `at`, the middle of its front wall. Sizes: `width`, `wallHeight` (above the
  roof at the front), `pitch` or `rise`, `overhang`, `windowWidth`, `windowHeight`. Left out, the pitch is the roof's
  and the walls are as high as fit. It is one object: `dormer.edit`, MOVE, COPY, ERASE and undo treat it as a whole, and
  it keeps its place when the roof is made again. Where the roof no longer has room for it, it waits as a dashed square
  in the plan, and `arch.inspect` says why.
- **A room under it** with `flatCeiling` off opens up into the dormer; a skylight leaves its ceiling open.
- **Boards:** with `fascia` on, a board covers the edge of the roof on every open side: the fascia along the level edges,
  a rake board up each gable from the fascia to the ridge. The covering ends in a thin edge just past them. They hang
  0.1 m below the roof, or as deep as `roofplane.edit {"id":"r0p0","fasciaDepth":0.2}` says for one plane. Without an overhang
  the boards stand in front of the wall. An edge has none where it ends at a wall, also one of
  the storey above, or at another roof, and dormers have their own. With `"fascia": false` the covering goes over the
  edge.
- **Soffit:** `soffit` closes the overhang between the boards and the wall, following the slope. A depth for one
  plane, `roofplane.edit {"id":"r0p0","soffitDepth":0.6}`, makes it level under the eave when it is deep enough to reach the wall.
  Where no wall stands under the eave it is a level strip that deep, 0.1 m by default.
- **Rafter tails** (`rafterTailSpacing`) leave the eaves open: no soffit and no fascia there, only the edge of the
  roof covered; the gables keep their rake boards. `"fascia": true` in `roofauto` or `roof.edit`, at once or later, puts the fascia over
  the ends of the tails. The reply lists what was left out under `warnings`.
- **Other edge settings:** `returnLength`, `rafterEnd` (`plumb`, `taper`), `gableTrim` (`beams`, `truss`),
  `beamSpacing`, `memberWidth`, `memberDepth` and `gutters`, which hang on the fascia under the edge of the covering.
  Beams come out through the rake board, and a truss stands in front of it. Returns, tails and gable timber need an
  overhang; what could not be built is under `warnings` in the reply.
- **A roof drawn or edited by hand** takes all of these edge settings, with `roof.edit {"id":"r1","gutters":true}`, with
  `roofplane.edit {"id":"r1p0","gutters":true}` or in its Properties. Its overhang is how far it goes past the walls under
  it: drawn on the lines of the walls it has none, and its boards stand in front of them. Its pitch and its thickness change plane by plane with
  `roofplane.edit`. An automatic roof stops following its walls when a plane of it is changed; the reply says so.

## Wall types of your own

**Architecture > Walls > Wall Types** opens a window with the wall types of the drawing. The button **Wall Types...** under a
selected wall in Properties opens it too. **New** makes a type, **Copy** one like the chosen one. The picture is a section
through the wall, outside at the left. In the table each layer has a material, a function, a thickness, a pattern and an
R-value; the buttons under it insert, move and remove the chosen layer. Every change is made at once and all walls of the
type follow: their rooms, dimensions, floors and studs too. One step back undoes it.

- **Material** is any word. A finish (`brick`, `siding`), a colour (`#a04030`) or a material of the library
  (`item:material:stone-granite`) in the outermost layers also shows in 3D.
- **Function** (`finish`, `sheathing`, `structure`, `insulation`, `air`, `board`) says how layers meet at a corner or where a
  wall ends on another: structure goes through sheathing, that through insulation, board, finish and air. It also gives a
  layer its pattern where none is chosen.
- **Main layer** is the structure, or the one you choose. Studs stand in it, foundations stand under it and floors run to it.
- **Dimensions to** the surface, the main layer or the middle of the wall.
- **Side that stays** is the face that keeps its place when the type gets thicker.
- **Stud size** and **stud spacing** go before those of the house. What a single wall is given goes before both.
- **Type below** makes a two-part wall: one wall of full height with one wall type for its lower part and another for its
  upper part, such as brick below and siding above. (A low wall is something else: an ordinary wall with a lower height.)
  The type of the lower part must be at least as thick. The outer faces of the two main layers are in one line, so studs
  stand over studs; a thicker finish of the upper part then stands out over the lower one. Where the main layer of the lower
  part is of concrete, or the studs of the upper part are deeper than it, the framing leaves the wall out and says so. A wall
  that you split by hand keeps its split: a type below is refused until you take the split off.
- **Outside or inside**: a new wall is an outside one when its type has sheathing or an air gap on the outer side only, or a
  finish outside and none inside, or is of bare masonry on the outer side. The window says which it is. What you set for a
  wall itself, or give as `exterior`, goes before that.
- **R-values** are what you type in, and are only added up. The program does no heat calculation.
- **Add to User Catalog** keeps a type for other drawings, **Get From User Catalog** brings it in. A wall that you copy and
  paste into another drawing brings its type, its doors, windows and outlets and their paint along, also into another window
  of the program.

A plan shows the layers where they can be told apart at its scale, and a section always. A type that walls have cannot be
deleted; the message names them. The types a drawing starts with, `Exterior` and `Interior`, leave each wall its own
thickness until you change them here. From then on their walls are as thick as their layers together.

| Command | What it does |
|---|---|
| `walltype {name, layers: [{material, thickness, function, name?, fill?, line?, rValue?}], mainLayer?, dimensionTo?, reference?, studSize?, studSpacing?, below?}` | Makes a type. Layers go from outside to inside; `mainLayer` counts them from 1. `dimensionTo` is `surface`, `mainLayer` or `center`, `reference` is `outside`, `inside` or `center`, `below` is `{type, height}`. |
| `walltype.edit {name, newName?, ...}` | Changes what is given. Answers the walls that became thicker or thinner, and those that could not keep their side (`grownBothWays`). |
| `walltype.delete {name}`, `walltype.list {}` | |
| `walltype.use {name}` | The Wall tool draws this type from now on; `null` ends it. In the tool **Type** goes through the types. |
| `library.add {kind: "wallType", objects: [name], name}`, `walltype.add {item, name?}` | Into the user catalog and out of it. |
| `arch.inspect {wallTypes, wallLayers}` | The types, and for each wall its layers in plan with the area that each covers without the openings. |

A wall of such a type takes no thickness of its own (`wall`, `wall.edit` and `wall.split` say so). A curved wall and a wall up to
a sloped ceiling have layers as others do. A glass wall has none.

## Trim, panelling and framing

All of these are under Architecture, Walls, Trim and Panelling (ceiling beams under Roof and Ceilings), in the
Architecture tool set, and in the Properties of the selected wall, opening or room. A tool asks for a style and a
click; Enter before the first click takes every outside wall, opening or room. As a command, `style` fills in the sizes,
any size beside it wins, a size alone changes only that, and `"style": "none"` takes the work away.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[9,0],[9,7],[0,7]],"closed":true,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":3}' --cmd 'window {"wall":"w0","offset":6.5,"width":1.4}' \
  --cmd 'roomdetect {}' \
  --cmd 'wall.trim {"style":"craftsman"}' --cmd 'opening.trim {"style":"craftsman"}' \
  --cmd 'room.wainscot {"style":"raised","height":1.1}' --cmd 'room.beams {"style":"coffers"}' \
  --cmd 'framing {"enabled":true}' --cmd 'opening.framing {"ids":["o1"],"headerPlies":3}' \
  --cmd 'arch.inspect {"trim":true, "framing":true}'
```

- **Exterior trim** (`wall.trim`: `simple`, `craftsman`, `belted`, `slabEdge`): boards of `cornerWidth` at corners that
  stand out, a frieze of `friezeHeight` along the top, a water table of `waterTableHeight` at the foot, a belt of
  `beltHeight` whose foot is at `beltAt` (a height, or `top`
  for the top of the wall, however high that is), and a base in a second material (`baseHeight`, `baseThickness`,
  `baseMaterial`, with a cap of `baseCapThickness`). The boards stand on the outside face, meet in mitres round the house and stop at
  the casings of doors and windows. `slabEdge` is a belt of concrete that
  stands out like the edge of a floor slab (`beltProjection`, `beltMaterial`). Curved walls take none.
- **Door and window trim** (`opening.trim`: `flat`, `craftsman`, `classic`): boards on the faces of the wall in place of
  the plain casing, on the `sides` you choose, with a head board of `headBoardHeight`, its `headOverhang` and
  `capThickness`, a window's sill (`sillThickness`) and apron (`apronHeight`), and a door's plinth blocks
  (`plinthHeight`). On an arched top the board bends round it and `keystoneWidth` sets a block at the crown.
- **Arched cased openings:** `casedopening {"wall":"w0","offset":2,"topShape":"ellipse","topRise":0.4}`; `topShape` is `round`, `segment`,
  `ellipse` or `tudor`, for windows too.
- **Wainscot** (`room.wainscot`: `flat`, `raised`, `boardAndBatten`, `shiplap`): `height`, `panelSize` (the width a panel
  comes near, or a shiplap board's height), `railWidth`, `thickness`, `capThickness`. It goes round the room between the openings and
  under low windows.
- **Ceiling beams** (`room.beams`: `beams`, `coffers`): `spacing`, `width`, `depth`, `direction` in degrees (the
  room's short way when left out), and a molding of `moldingSize` in the coffers. The ceiling must be flat.
- **Moldings:** `molding:picture-rail` and `molding:crown-stacked` are two more profiles for `room.moldings`.
- **Framing** (`framing`): `{"enabled":true}` gives the house a frame of studs, joists and rafters, and
  `{"enabled":false}` takes it away. `{"show":"house"}` shows it in place of walls, floors, ceilings and roofs, and
  `{"polygon":[[x,y], ...]}` adds a part of the plan: a wall, a floor or a roof slope whose middle lies in it shows its
  framing, so one wing can be open and the rest finished. `walls`, `floors` and `roofs` switch each kind. A part goes
  with the house when you move it. `{"removeAt":[x,y]}` puts the part under a point back, `{"show":"none"}` all of
  them.
  - Sizes: `standard` is `northAmerican` (the default, also in a metric drawing) or `metric`. `exteriorStudSize`,
    `interiorStudSize`, `joistSize` and `rafterSize` take a name (`2x4` to `2x12`, `LVL 1-3/4x11-7/8`, `45x70` to
    `45x245`, `LVL 45x300`) or thickness x depth in millimetres (`38x140`), as do `ridgeSize` and `ceilingJoistSize`, and
    `studSpacing`, `joistSpacing`, `rafterSpacing` and `ceilingJoistSpacing` a distance in metres; `null` goes back to the standard's. Joists and rafters are never deeper than
    the floor or roof they are in: without a `joistSize` every floor has the deepest that fits, up to 2x12 (45x245 in
    metric). `deckThickness` is the thickness of the boards on the joists, 18 mm.
  - Outside walls get 2x6 studs, inside walls 2x4, 16 inches (0.4064 m) between their middles, measured from the start
    of each wall's frame. In a wall too thin for its stud stands the deepest one that fits. The studs of an outside wall
    stand 13 mm behind its inner face, those of an inside wall in the middle.
  - Each wall has a plate at its foot, open at doors, and two on top, along the slope under a gable. The upper one goes on
    over the joint of the lower ones at corners and where a wall ends on another one. At slanted corners the plates are
    cut to one another. A corner has three studs, and a wall that ends on another one has a stud on each side of it to be
    fixed to. An inside wall ends against a corner of the outside walls, also when it is in line with one of them.
  - A wall that carries another storey ends level under the joists of that storey's floor. Where it goes on higher beside
    that storey, both ends of its plates have a stud.
  - The hole for a door or a window is 1 cm larger than its frame at the sides and at the top. It has a stud of full height
    and a trimmer on both sides (two trimmers past 8 ft of opening in a wall that carries something), a header, a sill
    under a window, and short studs over and under. Where the header nearly reaches the plates it stands tight under
    them, or flat boards lie between. In outside walls the header is two 2x8 up to 4 ft of opening, two 2x10 up to 8 ft, two 2x12 up to
    12 ft, then three LVL 1-3/4x11-7/8, with a filler where the studs are deeper; in inside walls it is one flat stud.
    Openings with no room between them for the studs of both share what fits; with room for one stud or none, one header
    goes over both and the highest of them says how it is made.
  - **Floors.** The top of a floor stays where it is drawn; its joists are under it, 16 inches (0.4064 m) between
    their middles, with rims round the edge of the floor. They lie on the plates of the walls below, on a plate on the
    stem wall, or on beams that reach up to them (a girder under the lowest floor is a beam of that floor's own level
    with its top below the floor). A curved wall has no studs, and the floor goes out to it. Joists run the short way, or the long way where that keeps them
    shorter between the walls. Where they would run free more than 4.9 m, an inside wall below carries them: they are
    cut and lapped over it, with blocking between them. An opening in that wall gets a header on edge. Holes for
    stairs and Open Below rooms get double joists at their sides and double headers at their ends; round a hole at a
    slant to the joists, or a round one, these stand square to them, with double boards beside the hole itself between;
    along a curved stair those are a few straight ones. `wall.framing` with
    `bearing` says that a wall carries the joists or that it does not. A floor on a slab or on the ground has no
    joists. A foundation counts on a level less than a storey over the ground, or where a stem wall goes down into it,
    under the walls with nothing else below them. A floor with
    nothing under it is framed all the same, and `notes` names it, as it names a wall that stands beside the wall below,
    joists that run more than 6.1 m with nothing under them, and double boards that end in the air, as at the inner corner of an L-shaped
    stair: a post is needed there, and none is drawn.
  - **Walls along the joists.** An inside wall that runs the way of the joists stands on a double joist. Where a joist
    of the layout lies under the wall a second one goes beside it; elsewhere two lie side by side under the middle of the
    wall. The joists beside them keep their places. A wall counts as along the joists when it is less than 1.15 degrees
    off them, by the joists of its own room where that has its own. A door in the wall changes nothing. The two go from
    one support of the joists to the next, in every such stretch with 0.6 m or more of the wall on it, so a wall shorter
    than that gets none. Where the wall ends over a hole they end at its header, and along a hole, or along the edge of
    a room whose joists run another way, the double boards there carry it. They end at a slanted edge of the floor as the
    other joists do. Beside a hole at a slant to the joists the boards round the hole carry the wall. Two walls side by side have two joists each; walls so close that these would stand in one another share
    them. Right over a beam that runs the same way under the floor, or over a wall that is said to carry (`bearing`), one
    joist is enough. An outside wall, a curved one, a railing, and one whose studs come up from the storey below
    (`balloon`) get none. The framing plan gives their size as it does for other double boards (`(2) 2x10`), and
    `memberList` has each of the two as a `joist`. `room.framing` sets their size with that of the others.
  - **Garages.** The floor of a garage is cement, concrete or gravel, never wood: no joists, rims, blocking or plates lie
    in it, on any level and any foundation, and `room.framing` refuses it. A room of type `garage` is one. A room without
    a type (`other`) counts as one when a garage door opens into it, and so does a part of the plan with a garage door
    and no room; `notes` says so. Give such a room another type if it is none. A garage door between a garage and the
    room behind it makes no garage of that room. The wooden floor beside a garage goes on
    under the wall between the two and ends there with a rim, on a plate on a stem wall. The foundation has none under an
    inside wall, so the frame shows one there, with its footing. Where the frame shows, the concrete of the garage also
    goes out under the outside walls round it, lower at a door that stands lower, and under the wall between two garages. A storey over a garage has joists like
    any other. No steps are drawn between a house and a garage that lies lower: put a stair there.
  - **Roofs.** The underside and the outside of a roof stay where they are drawn; its rafters lie in its thickness, on the
    underside, with room for the boards on them. They are 2x8, 24 inches (0.6096 m) between their middles, or the
    deepest that fits. They lie with a notch on the plates of the walls below, which end at one height round the house
    where the slopes allow it, and meet at a ridge board one size deeper. Hips, valleys and the shorter rafters between
    them and the eave are cut to one another, and where slopes of unlike pitch meet the boards follow the line they are
    drawn at. A board goes across the ends of rafters that reach out past the wall. A gable that overhangs has short
    level pieces (lookouts) from the first rafter inside over the wall to a rafter at the edge, as far in as out where the
    ceiling leaves room; they are less deep where they would stand in the wall. Round dormers and
    skylights stand two rafters on each side with double headers, and over the roof of a gable or hip dormer the shorter
    rafters end on boards along the edges of its hole. A roof that ends at a higher storey ends on a board on that wall. Gable, hip, shed,
    gambrel, mansard, Dutch gable, half hip and flat roofs are framed, and planes drawn by hand. A curved roof is not, nor
    one thinner than 0.1 m, nor narrow strips that only cover the tops of walls, nor many roofs in one place: these stay
    the finished roof where the frame shows. The slopes of one roof can have rafters of unlike sizes; the ridge is as deep
    as the deepest ask.
  - **Ceilings under a roof.** A flat ceiling has joists of 2x6, 16 inches between their middles, across the ridge or the
    way that is much shorter. Where the plates lie less than 89 mm over the ceiling the joists lie on them and the space
    under them is filled out; where the plates are higher they hang on a board on the studs, and where they are lower, as
    in a storey and a half, they are nailed to the rafters, and under a dormer run on to its front. Inside walls end under them and carry them. Beside a hipped
    end short joists go the other way, up to the first long one, and at an inner corner under a low roof the long ones end
    at a header between their neighbours. Where the ceiling joists do not lie on the plates, ties of 2x6 from plate to plate
    stand beside every second pair of rafters. A vaulted room has neither.
  - What cannot be framed cleanly is left out, and `notes` says so with the roof or the room it is about: pieces with
    nothing to rest on, slopes that lie beside each other at different heights, the walls and the roof of a dormer, joists
    longer than a board. It also names rafters with no wall or beam under an end, as in a porch without posts, or that hang on the edge of
    another roof, how far a
    hip between slopes of unlike pitch hangs under them, and rafters or joists that stand further apart than asked for.
    In the window each note is said on the command line when it comes up and stands in the Properties of the roof or the room.
  - **One wall** (`wall.framing {"ids":["w0"], ...}`): `studSize`, `studSpacing`, `topPlates` (1 to 3), `bearing`
    (whether an inside wall carries something; not said, one does where joists would run free more than 4.9 m),
    `cornerLayout` (`three` or `twoAndClips`), `junctionLayout` (`pair`, or `ladder` for short pieces between two
    studs), `blocking` at half height, and `balloon` for studs that run up through the floor into the wall over it;
    the joists then hang on a board along the studs. For a corner or a junction it is enough that one of the two walls
    asks.
  - **The floor of one room** (`room.framing {"ids":["r0"], ...}`): `joistDirection` in degrees (0 runs along x),
    `joistSize`, `joistSpacing`, and `blocking` in the middle of the joists. A room whose joists run another way than
    those round it has double boards at its edge, and a wall under these carries them. Under joists of two depths a wall
    ends at the deeper ones, and the plates on a foundation lie as high as the joists over them.
    `ceilingJoistDirection`, `ceilingJoistSize` and `ceilingJoistSpacing` are for the joists over its ceiling.
  - **One roof** (`roof.framing {"ids":["r0"], ...}`): `rafterSize`, `rafterSpacing`, `ridgeSize`, `lookouts` (`false`: no
    level pieces over the gable walls) and `ties`. An id such as `r0p1` is one slope: it takes `rafterSize` and
    `rafterSpacing` for that slope alone. It stays with the slope over the same wall when the roof is made again; when
    that slope is gone it is dropped, and the reply says so. The reply and Properties give the size that is there.
  - **One opening** (`opening.framing {"ids":["o0"], ...}`): `headerSize`, `headerPlies`, `headerKind` (`onEdge` or
    `flat`), `headerSide` (`outside`, `inside` or `middle` of the studs), `kingStuds` and `trimmers` on each side.
  - `ids` takes a list or `"all"`, and `null` goes back to the house's value. The four are tools too (**Wall
    Framing**, **Opening Framing**, **Room Framing** and **Roof Framing** in the Foundation and Deck group of the tool set: choose what
    to set, then click walls, openings, rooms or roofs; for the direction of joists draw a line in the room), and the
    Properties of a wall, an opening, a room and a roof show the same values while the house has a frame, those of a roof
    also for each of its slopes. With nothing selected they show the sizes of the whole house. A click on a rafter or on a joist
    over a ceiling in its framing plan selects the roof or the room. What depends on the
    size of the opening stays empty there until you set it; the reply says what it is.
  - The reply counts the pieces by kind (`members`). `arch.inspect {"framing":true, "members":true}` lists each one
    with its size and length, and `floorFraming` says for each level how its joists run and how high they are. Walls
    of concrete or glass, cast, retaining, curved and very thin, low or short walls have no studs and keep their
    finish; `notFramed` lists them with the reason. `notes` says where a size did not fit and what is there in its
    place.
  - The frame is a drawing aid. Its sizes are common starting points and are not calculated: a builder, an engineer or
    the local code has to confirm them. Framing plans, drawings of walls, and elevations and sections with `framing` say so,
    and so do the files with a frame in them: IFC in the description of each member, glTF in `asset.extras`, OBJ in a comment.
  - **Framing plan** (`framing.plan`): opens the framing plan of the shown level, `{"level":"Upper"}` that of another one
    and `{"roof":true}` that of the roofs, seen from above: what lies under another roof does not show. With a `level`
    beside it, it is the plan of the roofs of that level alone, all of them to be seen. `{"ceiling":true}` is that of the
    joists over the ceilings of a level under a roof. **Framing Plan** in the Views and Sheets group and **Roof Framing
    Plan** in the Roof and Ceilings group open them, and the menu Framing under that name has **Ceiling Framing Plan** too
    (`framing.roofs`, `framing.ceilings`). Walls are thin lines, bearing walls are shaded, studs are filled, headers are
    dashed, joists and rafters are double lines, and bearing walls and beams below that carry the floor are dashed
    outlines. Each field of joists has its size and distance with an arrow along them (`Joists 2x10 @ 406`, in inches where the drawing's
    lengths or units are feet or inches: `@ 16"`), each header
    its size (`(2) 2x10`); a line under the plan gives those sizes in millimetres (`2x10 = 38x235 mm`). It is a plan view like any other (`planview {"name":"My framing","kind":"framing"}` makes one of your own), so it
    goes on a sheet and into `export {"planView":...}`. The text can be read at 1:50 and at 1:100.
  - **Layers:** `S-FRAM-WALL`, `S-FRAM-FLOR`, `S-FRAM-CLNG` for the joists over ceilings, `S-FRAM-ROOF`, and `S-FRAM-IDEN` for the sizes and arrows. They are off in every
    other plan view until a layer rule names them (`{"pattern":"S-FRAM-*","on":true}`) or you turn them on. With both on, the joists of the floor show and not those over the ceilings. DXF files
    hold what is on: the pieces as lines, the sizes as text.
  - **Drawing of a wall** (`elevation {"wall":"w0","framing":true}`): the studs of one wall, from outside or from the side
    `look` gives, with the size over each opening, the hole left for it, and under each stud its distance from the left
    end. `framing.walls {"ids":["w0","w4"]}` or `"all"` makes several in rows under the plan and passes over the walls
    that have one. An opening too small for its mark is given in the notes by its distance from the left. The drawing of
    a wall that is deleted says so and stays until you delete it. **Wall Framing Drawings** in the Views and Sheets group of the tool set does it with a click on a wall.
  - **Sections and elevations** take `"framing":true`, or **View framing** in Properties (`view.edit {"id":"v0","framing":true}`).
    A section then shows the finish as an outline with the cut pieces inside it, a cross in those cut across, and the ones
    just beyond the cut; concrete stays filled. An elevation shows the frame in place of the finish. Without it a view
    always shows the finish, also while the 3D view shows the frame.
- **Cast concrete** (`wall.cast`: `smooth`, `boards`): the faces show the panels of the form (`panelWidth`,
  `panelHeight`), their joints (`jointWidth`), the holes of the ties (`tieSpacing`, `tieDiameter`) and, with `boards`, the mark of
  each form board (`boardWidth`).
- **Thin metal frames:** `opening.frame {"style":"metal"}`, or `width`, `depth` and `material` of your own.

## Ceilings and foundations

Ceilings are built from the room's rough underlying level, then optionally trimmed by a finish stack. Use
`flatCeiling` to let a room follow the roof underside instead of a flat plane, and set `ceilingStack` to a named
stack such as `drywall` or `suspended` to model the finished underside. The stack is top-to-bottom, and the
finished ceiling is the rough ceiling minus the total stack thickness. Trays recess the ceiling inside a room,
soffits create a boxed underside under cabinets or a drawn outline, and `foundation {"kind":"stem"}` adds
concrete stem walls and footings beneath the level's exterior walls when no lower level exists.

The phase-16 showcase in `docs/arch3d/showcase/phase-16-demo.json` builds a small house with a vaulted living
room, a tray in the dining room, soffits over kitchen wall cabinets, a suspended utility ceiling and a basement
with stem foundations. The same commands can be replayed directly with the CLI and then inspected by `arch.inspect`.

```json
[
  {"cmd": "level", "params": {"name": "Level 1", "elevation": 0}},
  {"cmd": "level", "params": {"name": "Basement", "elevation": -2.7}},
  {"cmd": "wall", "params": {"points": [[0, 0], [12, 0], [12, 4], [12, 9], [0, 9], [0, 4], [0, 0]], "thickness": 0.2, "height": 2.4, "exterior": true}},
  {"cmd": "wall", "params": {"points": [[0, 4], [12, 4]], "thickness": 0.1, "height": 2.4, "type": "interior"}},
  {"cmd": "roomdetect", "params": {}},
  {"cmd": "room", "params": {"polygon": [[0.1, 0.1], [7.95, 0.1], [7.95, 3.95], [0.1, 3.95], [0.1, 0.1]], "name": "living", "type": "living", "flatCeiling": false}},
  {"cmd": "room", "params": {"polygon": [[8.05, 0.1], [11.9, 0.1], [11.9, 3.95], [8.05, 3.95], [8.05, 0.1]], "name": "utility", "type": "utility", "ceilingStack": "suspended"}},
  {"cmd": "tray", "params": {"polygon": [[0.1, 4.05], [5.95, 4.05], [5.95, 8.9], [0.1, 8.9], [0.1, 4.05]], "inset": 0.6, "depth": 0.3}},
  {"cmd": "soffit", "params": {"over": ["cb0", "cb1", "cb2", "cb3"]}},
  {"cmd": "foundation", "params": {"kind": "stem"}},
  {"cmd": "camera", "params": {"name": "SouthWest", "kind": "full", "eye": [-2, -2, 5], "target": [4, 2, 1.8], "fov": 60}} 
]
```

When a room sits under a roof the `flatCeiling` guard can refuse an attempt that would rise the flat ceiling above
its roof underside, while a vaulted room keeps the roof line as the ceiling. Trays and soffits both auto-seat
ceiling-hung items, and their underside values are available in `arch.inspect` and in `build3d {"ceiling": ...}`.
The basement level is still below the main floor, so its exterior walls convert to `Concrete 0.2` and keep their
footings under the floor structure.

## Light, sky and cameras

The renderer keeps a drawing-wide look and a per-camera override, so each saved camera can hold its own
exposure, tone map, sun angle, backdrop, light set and cutaway state. Exposure is controlled with
`EV100` (`render` and `camera` keys both accept `"auto"` or `{"ev100": n}`), and tone mapping stays in the
look as `aces`, `hable` or `none`.

`sunangle` stores a named sun direction in the drawing. A new angle can be added from a date and time at the
site (`{"name": "dusk", "date": "2026-06-21", "time": "19:30"}`) or directly from a compass azimuth and
altitude (`{"name": "noon", "azimuth": 180, "elevation": 62}`); the renderer resolves it to a sun vector in
site-drawing coordinates. The look can reference it with `"sun": {"angle": "dusk"}` while a one-off render can
also override it with `{"sun": {"azimuth": 300, "elevation": -3}}`.

`backdrop` selects the sky or HDRI that fills the background behind the model, and its intensity and rotation
are part of the environment. `{"kind": "sky"}` gives the analytic clear sky that follows the sun (day, twilight from 0 to -6 degrees, night with a moon); `{"kind": "hdri", "item":
"polyhaven:kloofendal-puresky", "rotation": 25, "horizon": 5}` uses the sample HDRI. A Radiance `.hdr` picture of up to
8192 pixels may be given (`"path"` or a library item): the drawing keeps a map of 1024 pixels that lights the scene and
the detail of up to 4096 pixels as an ordinary picture of a few MB, so the clouds behind the model are sharp in the 3D
view and in the final render. Past the drawing's budget for pictures the detail is halved, and the reply says so.
Set the backdrop again to give an older drawing the detail. `horizon` raises the picture by as many degrees and shows
what is under its own horizon: in the pictures of nothing but sky that is a smear, so leave it at 0 or below for those.
In the window, the Backdrop tool's File option asks for the
picture and its other options are the library's backdrops; `library.local` takes a folder of `.hdr` files into the library.

A `.hdr` file does not say how bright its values are. Where the middle of the sky is near 1, as in almost every file, it is
taken as a clear day's (2760 cd/m²); a sky of 50 or more is read as cd/m², and so is a chart of a few flat colours. The
reply's `sky` says which (`relative`, `calibrated`, `chart`, or `given` with `skyLuminance`) and how bright the middle of the sky is. `"skyLuminance"` sets
that in cd/m² for any file, and `intensity` multiplies it. A dusk picture needs all of it said, since the camera would
otherwise expose it like a day: `backdrop {"kind": "hdri", "path": "dusk.hdr", "skyLuminance": 60}` with a low, weak sun and
a dusk's exposure, `render {..., "sun": {"azimuth": 250, "elevation": 2, "intensity": 300}, "exposure": {"ev100": 9}}`. A sky with the sun in it gives a shadow
of its own beside that of the sun light. The reply's `warnings` then say so, and where the picture's sun stands: `"sky":
{"pictureSun": false}` on `look`, a camera or one `render` takes it out of the picture, and `"sun": {"azimuth", "elevation"}`
with these numbers puts the sun light in its place. `lightset` stores named
lighting groups so a camera can say `"lightSet": "Evening"` while the same drawing keeps `"Day"` as its all-off
reference; a render can also take a temporary `lightSet` without changing the model. For interior scenes, the
same pattern applies to lineal strips: `lightfixture {"type": "LED strip", "under": [...]}` is a cabinet strip,
`lightfixture {"type": "LED strip", "room": "r0", "inset": 0.5}` wraps a room perimeter, and
`lightfixture {"type": "LED strip", "tray": "tr0"}` follows a recessed ceiling tray.

`camera` saves a view with its own pose and own look. A `full` camera stores `eye`, `target` and `fov`; an
`overview` camera stores `level`, `lowerLevels` and `cutaway` settings; `camera.reset` goes back to the saved
state, `camera.orbit` rotates or scales the live orbit camera, and `camera.edit` applies new pose or look keys
without leaving the saved version behind. `pick3d` uses the same camera parameters and a near clip or cutaway
accepts the filter values from the final draw.

The block below is self-sufficient: a house and a light first, then the `Evening` light set the look names, the
site, the two sun angles, the sky, the look and three saved cameras. The HDRI backdrop is one line in the same
pattern, `backdrop {"kind": "hdri", "item": "polyhaven:kloofendal-puresky", "rotation": 25, "intensity": 1.0,
"horizon": 6}`, and needs the library's sample item, so it is not in the replayed block.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[10,0],[10,8],[0,8],[0,0]], "thickness": 0.2, "exterior": true}' \
  --cmd 'lightfixture {"at": [5, 4]}' \
  --cmd 'lightset {"name": "Evening", "lights": {"lf0": {"on": true}}}' \
  --cmd 'site {"latitude": 51.05, "longitude": -114.07, "trueNorth": 0}' \
  --cmd 'sunangle {"name": "dusk", "azimuth": 300, "elevation": -3}' \
  --cmd 'sunangle {"name": "noon", "date": "2026-06-21", "time": "solar-noon"}' \
  --cmd 'backdrop {"kind": "sky"}' \
  --cmd 'look {"exposure": {"ev100": 4}, "sun": {"angle": "dusk"}, "lightSet": "Evening"}' \
  --cmd 'camera {"name": "dusk", "kind": "full", "eye": [5, -18, 1.7], "target": [5, 6, 1.35], "fov": 58}' \
  --cmd 'camera {"name": "noon-hdri", "kind": "full", "eye": [5, -18, 2.2], "target": [5, 8, 1.5], "fov": 55, "technique": "path", "sun": {"angle": "noon"}}' \
  --cmd 'camera {"name": "overview", "kind": "overview", "level": 0, "lowerLevels": false, "cutaway": true}'
```

The 3D pane uses the same look: the active camera's own, else the drawing's. Its controls are Cutaway, Clip box,
Near clip, Exposure, Tone map, Sun angle, Sky, Reset camera and Floor overview, and each one runs a command
above.

The saved views are the same camera object the render and pick commands use, so a single drawing can keep a dusk
sky view, a noon HDRI path-trace and a cutaway floor overview side by side. The `docs/arch3d/showcase/phase-19-demo.json`
script in the showcase folder replays the whole set and saves the three named cameras as a single record.

## Lighting and final renders

The lighting model is built from the same room model as the 3D view: fixtures sit on the ceiling, wall or floor,
with a 3D housing and a light source. The pane shadows only the nearest and brightest eight lights; camera moves
never rebuild shadow maps, and a fixture edit rebuilds the shadow maps only for the changed light. Finalize Render
uses a still from the current camera, renders every light with a high-resolution shadow map, soft shadow edges and
extra antialiasing, then tone-maps the frame before saving it.

In the 3D pane, in `render` and in raster stills a metal (a material with metalness) mirrors its surroundings: outdoors
the sky and the ground of the environment, sharper the smoother it is, in a room a light ceiling, a darker floor and a
glint of each lamp that casts shadows. It does not mirror the objects around it; a path-traced still does.

The sun's shadows there show things down to about a centimetre around one house. The more ground the houses, fences and
trees of a drawing cover, the coarser they get: 2 to 3 cm for 60 m of them. Ground that lies in the sun does not count,
nor does a long thin road, whose own shadow is left out away from the house. Slimmer things cast their full shadow in a
path-traced still.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[-0.1,-0.1],[4.1,-0.1],[4.1,4.1],[-0.1,4.1],[-0.1,-0.1]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'roomdetect {}' \
  --cmd 'lightfixture {"room":"r0","rows":2,"cols":2}' \
  --cmd 'lightfixture.types {}' \
  --cmd 'lightfixture.edit {"id":"lf3","height":2.3}' \
  --cmd 'illuminance {"at":[1,1,0]}' \
  --save house.dxf
cargo run -q -p cadcraft-cli -- render house.dxf night.png --night --final
```

The 4 × 4 m room has a 2.4 m ceiling and four default pot lights at (1,1), (1,3), (3,1) and (3,3), so the
reply to `illuminance {"at":[1,1,0]}` is about 165 lx for direct light from the nearest fixture. This is the
same control value as the interactive light test and is valid for a 60° cone with 800 lm at 3000 K.

The `render` command can also be used as a JSON command from the engine or as a file render from the CLI. For a
night scene the renderer uses the site and the current camera; `sunstudy` requires a saved site and renders one still
per hour from the current camera.

```text
render {"path":"night.png","size":[1200,900],"camera":{"kind":"orbit","target":[2,2,1.2],"azimuth":215,"elevation":26,"distance":10,"fov":60},"sun":false,"final":true}
sunstudy {"date":"2026-06-21","from":"08:00","to":"18:00","step":"1h","path":"study/house"}
```

The interactive pane exposes the same workflow as the headless renderer: the pane button, `render --final`, and
`render {"final":true}` all run a Finalize Render. A final still keeps every light shadowed, softens the
penumbra, tone-maps the scene and stays cached until the camera or the scene changes. This adds one more step
beyond the pane's live lighting: the sun, the fixtures and the shadow atlas are all still in the interactive view,
but the Finalize Render is a one-off, high-quality still.

## Styles of the 3D view

The row of buttons above the 3D view chooses how the model is drawn, and so does `style` in the `render` command
(`--style` in the command-line program). Where the panel is too narrow for all of them, the » at the
end of the row lists every style, and the wheel moves the row sideways.

| Button | `style` | What you get |
|---|---|---|
| Shaded | `shaded` | Materials under the sun and the lamps |
| Shaded Edges | `shaded-edges` | The same with the edges drawn over it |
| Hidden Line | `hidden-line` | Edges alone, those behind something left out |
| Glass House | `glass-house` | Everything see-through |
| Clay | `clay` | A plain grey model under the same light |
| Technical | `technical` | Flat material colours with dark outlines; a material with a picture or a pattern in its mean colour |
| Line Drawing | `line-drawing` | Ink on white paper as drawn by hand: outlines heavy, inner edges light, far ones faint |
| Vector | `vector` | Each surface in the one colour of its material, in up to three flat tones, with thin outlines and a flat sun shadow |
| Watercolor | `watercolor` | Washes of the materials' colours on paper that stays bare at the border, with loose ink lines |
| Duotone | `duotone` | The shaded picture printed in two inks |

The last four are pictures to show a client. The same view gives the same picture every time, to the last stroke, and
they work in the live view, in a still and in a raster Finalize. The path tracer always shows materials and light: it
takes no style, these no more than the others. A `render` that names one of the four is that drawing even when the
camera was saved for path-traced pictures. Ask for the path tracer in the same render (`final`, `technique` or `rung`)
and you get its picture, with a warning that the style is not used.

Plants are drawn as an illustrator draws them: a tree or a shrub as a crown with a scalloped outline, a lawn as one
calm area. In watercolor a lawn is a wash with a soft change of tone, in a line drawing white paper with a few short
strokes in the foreground and along its rim, in the vector style one flat green and a darker one in the shadow, in
duotone an even tone. Paths and beds get one clean line where the grass ends. Paint the ground under and around the
grass models as grass too: seen from above the lawn then goes on in the painted ground without a step. You do not mark
a lawn: grass models of the category Plants that are at most 10 cm high, stand close and together cover at least 4 m²
are one, however many tiles they come in, outside or in a room; a few tiles among them may be up to 12.5 cm high. Each
lawn keeps its own colour, so a carpet of thyme beside the grass stays purple. A single tuft, taller grass and a
meadow are drawn as plants.

`duotone` prints in deep blue on warm paper unless you name the dark ink and the paper yourself:

```text
render {"path":"front.png","camera":"front","size":[1600,900],"style":"watercolor"}
render {"path":"poster.png","camera":"front","size":[1600,900],"style":"duotone","inks":["#5a1f2b","#fbf3e4"]}
```

## Path-traced Finalize

When a compute device is available, the Finalize Render switches to a path-traced solver that models real light
transport by Monte Carlo sampling. Each pixel traces many rays (samples per pixel, `spp`) and bounces up to a
maximum depth (`bounces`), with Russian roulette terminating chains. This gives natural **bounced light** (indirect
illumination from surfaces), a physically based **sun and sky** (100 000 lx sun, 2 500–5 000 nits sky), **glass**
(smooth dielectric, IOR 1.5, exact Fresnel), **glossy and mirror materials** (GGX metallic-roughness; a mirror
below a roughness of 0.02), **area lights** (a Lambertian emitting rectangle, peak lumens/π cd), and **IES files**
(photometric candela curves over vertical and horizontal angles, scaled to the fixture's lumens). A guided
a-trous **denoiser** (5 passes, guided by first-hit albedo and normal) cleans the result.

The raster path stays as a fallback: when compute shaders are absent (WebGL2, or `CADCRAFT_RENDER_LIMITS=webgl2`)
Finalize runs the raster pipeline and reports `"final":"raster"`.

### Render parameters

The `render` command (CLI flags or the engine JSON) accepts these Finalize parameters:

| Parameter   | Default       | Description                                                                 |
|-------------|---------------|-----------------------------------------------------------------------------|
| `final`     | `path`        | `path` (path-traced) or `raster` (raster pipeline)                          |
| `spp`       | 256           | samples per pixel (max 65536)                                               |
| `bounces`   | 4             | maximum light-bounce depth (max 32)                                         |
| `seed`      | 0             | Monte Carlo seed — same seed gives the same image on the same adapter        |
| `denoise`   | true          | enable the guided a-trous denoiser                                          |
| `rt`        | false         | use hardware ray queries when available (software fallback always works)    |
| `snapshots` | —             | list of sample counts at which to save an intermediate frame (max 8)        |

The reply keys are `final`, `spp`, `bounces`, `seed`, `denoised`, `rt`, `pipeline_cache`, `radiance`,
`path_traces`, and `snapshots`.

### The picture of a camera

A saved camera can keep the size and quality of its picture. When the active camera has them, the 3D view shows the button
**Render This Picture**. It makes the picture in exactly that size and quality, whatever the size of the window. The 3D view shows
the whole picture while it gets finer, and you can go on working in the rest of the window. **Cancel** stops it, **Back to the 3D
View** puts it away while it goes on, and **Save PNG** writes it in its full size when it is done. The sample plans have such
cameras.

- The picture shows what the saved camera sees, not a view you have turned by hand, and the plan as it was when you pressed the
  button.
- If the plan has models that are not downloaded yet, you are asked first: the picture would show simple shapes in their place.
- It needs a graphics card that can trace light. Without one, the program says so and offers a simple picture of the same size.
- In the browser version it cannot be made.

To give a camera of your own these settings, open **More** in the 3D view. Under **Picture of This Camera** set width, height,
samples, bounces and denoiser, and press **Save with Camera**. More samples make a cleaner picture and take longer. A picture takes at most 4096 samples from its camera;
the `render` command makes one with more when you give it `spp`.

As commands, `camera` and `camera.edit` take the settings under the names `render` has for them. `render` with that camera then
uses them, and any value given to `render` itself wins:

```text
camera.edit {"name": "Main", "size": [1600, 900], "spp": 256, "bounces": 6, "denoise": "learned"}
render {"path": "main.png", "camera": "Main"}
render {"path": "quick.png", "camera": "Main", "spp": 16}
render {"path": "view.png", "camera": "Main", "final": false}
camera.edit {"name": "Main", "size": null, "spp": null, "bounces": null, "denoise": null}
```

The third line is a quick look, the fourth the picture the 3D view shows, and the last one takes the settings away. A drawing with
such a camera opens in older versions too; they leave the settings out.

### Large scenes

Copies of one library item share its triangles on the graphics card, in the 3D view and in the path tracer, however each
is placed, turned, sized, mirrored or painted (a painted picture is laid out for each copy, which then keeps its own).
So a garden costs its different plants, not their number. A scene that is still too big for the card is an error that
says what it needs, what the card has, and which items take the most; the drawing stays as it is, and the 3D view shows
the same words. Fewer different models, or simpler ones, make it fit.

### Pipeline cache

Compiled shaders are cached per adapter and driver under `CADCRAFT_PIPELINE_CACHE_DIR` (default: the XDG cache
directory). Re-rendering the same scene on the same adapter does not recompile.

### Area lights and IES files

The catalogue includes an **LED panel 600** (a 0.6 × 0.6 m Lambertian area light, 3600 lm, 4000 K) placed on the
ceiling. Place it in a room with `lightfixture {"room":"r0","rows":1,"cols":1,"type":"LED panel 600"}`.
An IES photometric file (vertical and horizontal candela curves, lumens) describes a fixture's angular distribution;
attach one with `lightfixture.edit {"id":"lf0","ies":"file.ies"}`.

### Path-traced illuminance

`illuminance {"at":[x,y,z],"method":"path"}` returns the path-traced illuminance in lux at a point, computed
with the same units and physics as the direct method but including bounced light. The direct method
(`"method":"direct"`, the default) uses shadow rays only.

### Exposure

When the sun is on, the path tracer uses `render {"exposure": "auto"}` by default, which adjusts the exposure
based on the scene's luminance to prevent blown-out highlights or crushed shadows. You can override this with
a fixed exposure value.

### CLI flags

```
cargo run -q -p cadcraft-cli -- render IN.dxf OUT.png --final path --spp 1024 --bounces 8 --seed 42 --no-denoise --rt
cargo run -q -p cadcraft-cli -- render IN.dxf OUT.png --final raster
```

The path-traced commands and render calls below need a compute device (GPU or a software compute adapter). They are
shown in a `text` block for reference and are not executed by the engine tests.

```text
render house.dxf path.png --final path --spp 1024 --bounces 8 --seed 42 --no-denoise --rt
render house.dxf raster.png --final raster --spp 256 --bounces 4
illuminance {"at":[2,2,0],"method":"path"}
```

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[-0.1,-0.1],[4.1,-0.1],[4.1,4.1],[-0.1,4.1],[-0.1,-0.1]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'roomdetect {}' \
  --cmd 'lightfixture {"room":"r0","rows":2,"cols":1}' \
  --cmd 'lightfixture {"room":"r0","rows":1,"cols":1,"type":"LED panel 600"}' \
  --cmd 'illuminance {"at":[2,2,0]}' \
  --save path-demo.dxf
```

## Exporting IFC, OBJ and glTF

arch3d exports the building model to three interoperable formats: IFC (Industry Foundation Classes), OBJ (Wavefront)
and glTF (GL Transmission Format). The format is chosen by the file extension.

- `cadcraft-cli convert house.dxf house.ifc` writes an IFC4 file.
- `cadcraft-cli convert house.dxf house.obj` writes an OBJ file and a `house.mtl` material library beside it.
- `cadcraft-cli convert house.dxf house.glb` writes a binary glTF file.
- `cadcraft-cli run --cmd '...' --export house.ifc` exports the current session's drawing.

The `export` command is also available via MCP or the engine API:
- `export {"path": "house.ifc"}` writes the file.
- `export {"format": "glb"}` returns the file contents as base64-encoded data in the reply.

### IFC4 contents

The IFC export follows IFC4 (ISO 16739-1). It includes:
- **Spatial structure**: `IfcProject`, `IfcSite` (with latitude, longitude, and elevation from the site location),
  `IfcBuilding`, and one `IfcBuildingStorey` per level, placed at its elevation.
- **Elements**: Walls, doors and windows (in their host walls), slabs, roof planes (in their roof), stairs, railings,
  spaces (rooms with their areas), terrain, plants, and light fixtures.
- **Geometry**: Each body is an `IfcTriangulatedFaceSet` derived from the 3D view's meshes. Voids (like door openings)
  are represented as boxes subtracted from the host wall. Spaces are prisms from floor to ceiling.
- **Wall layers**: an `IfcMaterialLayerSet` for each wall type with layers, from outside to inside, on its walls. A wall with
  another type below has the layers of both parts in an `IfcMaterialConstituentSet`, as a wall can have one set only.
- **Determinism**: GlobalIds are hashed from stable keys (e.g., `wall/3`), so two exports of the same model are
  byte-identical if `SOURCE_DATE_EPOCH` is set. OwnerHistory is omitted.

### Checking exports

Validators are external tools:
- **IFC**: Use [IfcOpenShell](https://ifcopenshell.org/) (Python library) to validate and inspect IFC files.
- **glTF**: Use the [Khronos glTF Validator](https://github.khronos.org/glTF-Validator/) to check glTF files.

### Example

This example builds a simple house, exports it to IFC, OBJ, and glTF, and verifies the export command works.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":3.0,"width":0.9,"height":2.1,"style":"hinged"}' \
  --cmd 'window {"wall":"w2","offset":4.0,"width":1.2,"height":1.2,"sill":0.9,"style":"slider"}' \
  --cmd 'roomdetect {}' \
  --cmd 'roofauto {"pitch":6,"overhang":0.5,"walls":[{"wall":"w0","roof":"gable"},{"wall":"w2","roof":"gable"}]}' \
  --cmd 'export {"path":"house.ifc"}' \
  --cmd 'export {"path":"house.obj"}' \
  --cmd 'export {"path":"house.glb"}' \
  --cmd 'export {"format":"glb"}' \
  --save house-export.dxf
```

## Materials

The `material` command assigns finishes to exterior walls, roofs, and room floors. These finishes affect the 3D
appearance and are exported with embedded textures in GLB files. The path tracer and the raster view both draw the
textures themselves, so bricks, joints and grain show in a final render and colour the light they bounce.

- **Walls**: `siding` or `brick` on the exterior wall faces.
- **Roof**: `shingles` on the roof planes.
- **Floors**: `wood` on the room floor surface.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":3.0,"width":0.9,"height":2.1,"style":"hinged"}' \
  --cmd 'window {"wall":"w2","offset":4.0,"width":1.2,"height":1.2,"sill":0.9,"style":"slider"}' \
  --cmd 'roomdetect {}' \
  --cmd 'roofauto {"pitch":6,"overhang":0.5,"walls":[{"wall":"w0","roof":"gable"},{"wall":"w2","roof":"gable"}]}' \
  --cmd 'material {"walls":"exterior","finish":"siding"}' \
  --cmd 'material {"walls":["w0"],"finish":"brick"}' \
  --cmd 'material {"roofs":"all","finish":"shingles"}' \
  --cmd 'material {"rooms":["r0"],"finish":"wood"}' \
  --cmd 'export {"path":"materials.glb"}' \
  --save materials.dxf
cargo run -q -p cadcraft-cli -- render materials.dxf materials.png --adapter fallback
```

## Cabinets and fixtures

`cabinet` and `fixture` commands place kitchen and bathroom elements. Cabinets are placed with their back against
a wall (by offset or point/rotation) and include carcass, doors, and counters. Fixtures include sinks, toilets,
bathtubs, ranges, refrigerators, and dishwashers. Their `offset` is the distance from the start of the wall to the
middle of the cabinet or fixture; in a run of cabinets (`widths`) it is the middle of the first one. A sink or a hob
from the library that is let into the counter has its room in the cabinet under it as well, a corner cabinet too, and in
the base cabinets beside it when it is wider than its own.

- **Cabinets**: `base`, `wall`, `tall`. Base cabinets have a counter at 0.914 m.
- **Fixtures**: `sink`, `lavatory`, `toilet`, `bathtub`, `shower`, `range`, `refrigerator`, `dishwasher`.
- **Plan layers**: `A-FLOR-CASE` (base cabinets), `A-FLOR-CASE-UPPR` (wall cabinets), `P-FLOR-FIXT` (plumbing fixtures),
  `A-FLOR-APPL` (appliances).

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[6,0],[6,4],[0,4],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'roomdetect {}' \
  --cmd 'cabinet {"kind":"base","wall":"w0","offset":1.0,"width":1.5}' \
  --cmd 'cabinet {"kind":"base","wall":"w0","offset":2.5,"width":1.5}' \
  --cmd 'cabinet {"kind":"wall","wall":"w0","offset":1.0,"width":1.5}' \
  --cmd 'fixture {"kind":"sink","wall":"w0","offset":1.75}' \
  --cmd 'fixture {"kind":"range","wall":"w0","offset":3.25}' \
  --cmd 'fixture {"kind":"refrigerator","wall":"w1","offset":1.0}' \
  --cmd 'fixture {"kind":"dishwasher","wall":"w0","offset":4.25}' \
  --cmd 'arch.inspect {"cabinets":true,"fixtures":true}' \
  --save kitchen.dxf
```

## Large models

`arch.sample {"house": true}` generates a benchmark house with two levels, 300 walls, 150 openings, rooms, and a hip
roof. `build3d {}` builds the full 3D scene. `build3d {"incremental": true}` rebuilds only changed objects, reporting
`rebuilt` (count of objects rebuilt), `objects` (total objects), and `rebuildMs` (time taken). This is useful for
checking performance on large models.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'arch.sample {"house":true}' \
  --cmd 'build3d {}' \
  --cmd 'arch.wall.stretch {"id":"w52","end":"end","to":[8,9.7]}' \
  --cmd 'build3d {"incremental":true}' \
  --save large-model.dxf
```

A house with many models shows itself first: walls, floors and roof are there at once, and the furniture and plants follow in
groups while a line at the bottom of the 3D view says how many are there. You can go on meanwhile: turn the view, draw, undo,
open another plan or close this one. A picture of the window, **Finalize Render** and **Render This Picture** are always of the whole
house.

## MCP examples for agents

The `docs/arch3d/mcp-examples/` directory contains JSONL sessions that demonstrate how to use the MCP server to build houses, detect plans, and export models. Each file is a sequence of JSON-RPC requests that can be replayed with `cadcraft-cli mcp < FILE.jsonl`. See the README in that directory for details.

## The library

One library holds everything you can place. It opens on nine categories: Furniture; Appliances and plumbing fixtures;
Cabinet parts (door and drawer styles, pulls, counters); Lighting and electrical; Materials; Doors and windows; Plants;
Backdrops; and the User catalog with its Trash. Under each are folders, then items with a preview. The older catalogues
(door and window sizes, plants, light fixtures, materials, cabinet and fixture kinds) appear in it as items, and their
commands keep working. The 3D symbols are `.glb` meshes from the committed sample set (`assets/library/sample/`), each
with a source and a licence; an item with no licence does not load. Every size is in metres.

### Searching

The Library panel searches text over item names, keywords and folder names, plus filter chips (category, symbol type,
placement, source, style, tag) that combine with AND; remove a chip to widen the search again. Zero results is a valid
answer. Back and Forward step through the filter history; a filter can be saved and reopened, and items can be tagged,
with Favorites as a built-in tag. The same search is the `library` command:

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'library {"text": "chair", "chips": [{"kind": "symbolType", "value": "chair/stool"}]}'
```

### Placing

Click an item, move into a plan or 3D view and click to place it (`library.place {"item", "at": [x,y], "rotation"?,
"level"?}` does the same headless). The placed symbol is a furnishing on the layer of its category. Where it lands
depends on its placement and what you clicked:

- a floor item stands on the level's floor at the click;
- a wall item puts its back on the nearest wall face within 0.3 m of the click;
- a ceiling item hangs with its top at the room's ceiling, and one thinner than the drawn ceiling (20 mm) under it;
- a sink or cooktop clicked over a base cabinet goes into it, with a counter cut-out and a false top drawer, and a
  faucet snaps to its sink's back centre;
- an appliance such as a 0.6 m dishwasher clicked in the gap between two base cabinets takes the gap, and the counter
  runs on over it;
- a cabinet-part item (a door style or a pull) clicked over a cabinet's front or pull swaps that style instead of
  placing anything.

`"elevation"` sets the height above the level's floor. In a drawing with a terrain it may be negative, for ground lower
than the floor. `"onTerrain": true` stands furniture on the ground at the point instead, on top of a path that lies
there; where there is no terrain the command says so. It goes on standing there: moved or copied, or with the ground
changed under it, it takes the new height. `furnishing.edit` takes `onTerrain` too, and a typed `elevation` ends it.
Parametric plants stand on the ground without it.

Afterwards size, elevation, rotation and materials edit in place, and furnishings move, copy, reflect and centre like
other objects.

### The painters and the eyedropper

`paint.material {"material", "target", "scope", "mode"}` puts a material (a library material, a finish or a colour) on
the clicked surface; `paint.object {"item", "target", "scope"}` swaps like items, such as every bar pull for a knob.
The scope says how far a click reaches: `component` (the clicked part), `object`, `room` (every surface or like item in
the clicked one's room that has the clicked material or item), `floor` or `plan`. Mode `paint` replaces the material;
`blend` keeps the texture and tints it. The eyedropper picks a material up from the model for the next paint, and each
painter click is one undo step. Trim takes materials too: `room/r0/base` (`crown`, `chair`), `moldingLine/ml0`,
`opening/o0/casing` and a cabinet's `crown`, `lightRail` and `frame` are targets like `cabinet/cb0/front`. So are the
parts of doors and windows: `opening/o0/leaf` is the leaf of a door or the panels of a garage door, and
`opening/o1/frame` the frame with its sashes, mullions and grille bars. A frame's paint goes over the material
`opening.frame` gave it.
A roof's covering is `roof/r0`, and the parts of its edges are `roof/r0/fascia` (with the returns), `roof/r0/rake`,
`roof/r0/soffit`, `roof/r0/gutter` and `roof/r0/timber` (rafter tails, beams and trusses in the gables); the boards of its
dormers wear the same paint.

The ground takes materials as well: `terrain/t0` is the terrain, out to the horizon, and `terrain/tm1` the path, driveway
or sidewalk with that label. The picture lies flat as seen from above, true to size, and runs on over slopes and from the
site to the horizon: `paint.material {"material": "brick", "target": "terrain/tm1", "scope": "component"}`. Deleting the
terrain or a path takes its paint with it. A new path takes the same materials: `terrain.modify {"path": {"kind":
"sidewalk", "polygon": [...], "material": "brick"}}`, or a library material in place of `brick`.

### The user catalog and the Trash

`library.add {"objects": [...], "name", "insertionPoint"?}` turns objects you built into a user item that places as a
group, and Copy to User Catalog makes an editable copy of a stock item. Deleting a user item moves it to the Trash,
which restores or empties. The user catalog lives outside the drawing, in `CADCRAFT_LIBRARY_USER_DIR`, else
`$XDG_DATA_HOME/cadcraft/library`, else `~/.local/share/cadcraft/library`; the web build has the sample set only.

### Set as Default

Set as Default on a cabinet, door, window or furnishing (`arch.default {"id"}`) makes the next one of its kind match.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[4,0],[4,3],[0,3],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true}' \
  --cmd 'cabinet {"kind": "base", "wall": "w0", "offset": 0.5, "width": 0.6}' \
  --cmd 'arch.default {"id": "cb0"}' \
  --cmd 'cabinet {"kind": "base", "wall": "w0", "offset": 1.5}' \
  --cmd 'arch.inspect {"cabinets": true}'
```

### Backdrops

`backdrop` sets what the 3D view, the raster Finalize and the path tracer show behind the model: a solid colour
(`{"kind": "color", "color": "#204060"}`), a two-colour sky gradient (`{"kind": "gradient", "topColor", "bottomColor"}`), an
image, flat or 360-degree equirectangular (`{"kind": "image", "item", "projection"}`), or none. It shows through window
glass too, a little darker for the glass. A backdrop never lights the scene.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[4,0],[4,3],[0,3],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true}' \
  --cmd 'backdrop {"kind": "color", "color": "#204060"}' \
  --cmd 'backdrop {"kind": "gradient", "topColor": "#87CEEB", "bottomColor": "#E0F0FF"}' \
  --cmd 'backdrop {"kind": "none"}'
```

### Installing catalogs

`tools/library/` downloads the Sweet Home 3D CC-0 and CC-BY libraries and converts them to `.glb`, outside the Rust
code. `library.install {"path": dir}` adds such a converted folder as an installed catalog (read-only; install it again
to update it). `library.local {"path": dir, "license", "category"?}` reads `.glb` items from a folder outside the
repository with one licence for the whole folder, sizes from the mesh bounds and categories from folder names where it
has them. The licence is yours to give: never commit a local catalog. The folder is read once: what was learned of its
files is kept in `local-files.json` in your library folder, and a file is read again as soon as it changes. A file that
could not be read, because a disk or a share did not answer, is tried again the next time. What you gave the folder with
the command is remembered with it.

### A furnished house

This block builds the two-room house, places a sofa and a rug in the living room, a run of three base cabinets in the
kitchen with a sink in the middle one and a dishwasher in the gap, paints both rooms' walls, sets a backdrop and exports
`library.glb`:

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[4,0],[8,0],[8,5],[4,5],[0,5],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true}' \
  --cmd 'wall {"points": [[4,0],[4,5]], "thickness": 0.1, "height": 2.4, "exterior": false}' \
  --cmd 'roomdetect {}' \
  --cmd 'library.place {"item": "sofa-futon", "at": [0.55, 2.5], "rotation": 90}' \
  --cmd 'library.place {"item": "rug-oriental", "at": [1.8, 2.5], "rotation": 90}' \
  --cmd 'cabinet {"kind": "base", "wall": "w1", "offset": 0.6, "width": 0.6}' \
  --cmd 'cabinet {"kind": "base", "wall": "w1", "offset": 1.4, "width": 0.9}' \
  --cmd 'cabinet {"kind": "base", "wall": "w1", "offset": 3.0, "width": 0.6}' \
  --cmd 'library.place {"item": "own:sink-kitchen", "at": [5.4, 0.4]}' \
  --cmd 'library.place {"item": "own:dishwasher-60", "at": [6.65, 0.4]}' \
  --cmd 'paint.material {"material": "material-oak", "target": "wall/w5/left", "scope": "room"}' \
  --cmd 'paint.material {"material": "#e8e0d0", "target": "wall/w1/left", "scope": "room"}' \
  --cmd 'backdrop {"kind": "color", "color": "#204060"}' \
  --cmd 'export {"path": "library.glb"}'
```

## Electrical

Outlets and switches are arch objects with ids `el0`, `el1`, … A device sits on a wall (`wall`), on one of its two
faces (`side`, `left` or `right` looking from the wall's start to its end), `offset` metres along the wall from its
start to the plate's centre (or `at`, a plan point projected onto the wall), and `height` metres above its level's
floor. Outlet kinds are `duplex`, `gfci` and `240v`; switch kinds are `single-pole`, `three-way` and `dimmer`. The
standard heights are filled in when `height` is omitted: outlets 0.3 m, switches 1.2 m; an outlet with `"counter":
true` sits 0.15 m above the counter top of the base cabinet in front of it and is refused where there is none. A
device in a doorway or past the wall's end is refused. Outlets draw on layer `E-POWR` and switches on `E-LITE`; in 3D
every device is a 0.07 × 0.115 m plate standing 0.006 m proud of the wall face (glTF node `electrical-el<n>`).
`electrical.edit {"id", "offset"?, "height"?, "side"?, "kind"?}` moves or retypes one, `electrical.delete {"id"}`
removes it.

A `connection` runs from a switch (`from`) to one or more light fixtures (`to`); `bulge` (-1 to 1, default 0) bows the
arc the plan draws. Switches that reach the same light form one circuit, and `circuit.brightness {"switch",
"brightness"}` (0 to 1) sets the brightness of every light in that switch's circuit; the 3D build scales the lights'
lumens by it. `outlets.auto {"room"}` fills a room with duplex outlets so that no point of a usable wall run is more
than 1.8 m along the wall from an outlet. Runs break at floor-reaching openings (doors, not windows) and, in a kitchen,
at the wall behind a counter, where a `gfci` outlet goes over every counter run instead; `"dryRun": true` only reports
the labels it would place. The reply names the placed devices and the largest remaining gap.

`view.electrical {}` is the Electrical view: a layer state that keeps every `E-*` layer on and draws every other layer
at 70% transparency. A light set is a named selection of fixtures with a state for each,
`lightset {"name": "Evening", "lights": {"lf0": {"on": true, "brightness": 0.5}, "lf1": {"on": false}}}`; a
`camera` saved with `"lightSet"` or a `render` given one applies it to that frame only, and the fixtures themselves
keep their state. `lightset.list {}` lists the sets, `lightset.delete {"name": name}` removes one.
`arch.inspect {"electrical": true}` reports the devices, the connections, the circuits with their brightness and each
room's largest outlet gap; `{"lightSets": true}` adds the light sets and `{"lights": true}` the fixtures with their
brightness.

A room with an outlet, a switch, two lights wired to the switch at three-quarter brightness, and the rest of the
outlets placed automatically:

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[6,0],[6,4],[0,4],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true}' \
  --cmd 'roomdetect {}' \
  --cmd 'outlet {"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left"}' \
  --cmd 'switch {"kind": "single-pole", "wall": "w0", "offset": 3.0, "side": "left"}' \
  --cmd 'lightfixture {"room": "r0", "rows": 1, "cols": 2}' \
  --cmd 'connection {"from": "el1", "to": ["lf0", "lf1"], "bulge": 0.5}' \
  --cmd 'circuit.brightness {"switch": "el1", "brightness": 0.75}' \
  --cmd 'outlets.auto {"room": "r0"}' \
  --cmd 'arch.inspect {"electrical": true, "lights": true}' \
  --save electrical.dxf
```

## Split levels

A level's elevation is free: `level {"name", "elevation", "kind"?}` adds one at any height, and `kind` is `floor`
(the default) or `landing`. Level 0 always exists, at elevation 0; `level {"above": 0}` still stacks a storey on it.
Commands name a level by its name or its index (`"level": "Landing"` or `"level": 1`); a door's or window's `level`
takes the name. A wall with `topLevel` runs from its own level's floor to the top level's ceiling, so one wall can
stand beside both a landing and the storey above it; `arch.inspect {"walls": true}` shows each wall's `level`,
`topLevel`, `bottom` and `top`. An opening's sill is measured from the floor of the level you give, so a door with
`"level": "Landing"` on a spanning wall opens from the landing, and it is refused on a wall that does not span that
level. A stair's `fromLevel` and `toLevel` can be any two levels, so a split level is two half flights that meet on the
landing; `arch.inspect {"stairs": true}` lists each flight's rise. `level.show {"level": name|index|"all"}` picks the
one level the plan draws, the site drawing on every level. `level.edit` changes a level's name, elevation, ceiling,
structure or kind.

Each level has a grade class: it is *above grade* when its floor is at or above the finished grade at every sample
taken 0.3 m outside every exterior wall that spans it (every 0.5 m along the wall and at both ends), otherwise it is a
*basement*. `arch.inspect {"levels": true}` reports each level's `gradeClass` and `aboveGradeArea`, and the reply's
`aboveGradeArea` sums the interior room area of the floor levels classed above grade; landings do not count.

The split-level test house: a lower storey, a landing 1.35 m up with the door, an upper storey at 2.7 m, one wall
spanning the lower storey and the landing, and two half flights:

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'level {"name": "Landing", "elevation": 1.35, "kind": "landing"}' \
  --cmd 'level {"name": "Upper", "elevation": 2.7, "kind": "floor"}' \
  --cmd 'wall {"points": [[0,0],[6,0],[6,4],[0,4],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true}' \
  --cmd 'wall {"points": [[6,0],[6,4]], "thickness": 0.2, "exterior": false, "level": 0, "topLevel": "Landing"}' \
  --cmd 'door {"wall": "w4", "offset": 2.0, "width": 0.9, "height": 2.1, "level": "Landing"}' \
  --cmd 'stair {"start": [2,0.5], "direction": 90, "width": 1.0, "fromLevel": 0, "toLevel": "Landing"}' \
  --cmd 'stair {"start": [8,0.5], "direction": 90, "width": 1.0, "fromLevel": "Landing", "toLevel": "Upper"}' \
  --cmd 'arch.inspect {"levels": true}' \
  --save split-level.dxf
```

## Stairs, decks and railings

A `stair` stands on its well: it runs between two levels, cuts the floor above and draws the full plan symbol, the
treads with the UP arrow on the lower level and the DN arrow on the upper one, and the break line where the flight
passes through the cut plane. `shape` `l` or `u` puts a landing in it, with `turn` (`left` or `right`) and `risersToLanding` (the
risers before the landing, half by default); the landing counts as one tread, so all risers stay equal.
`stair.edit` changes a placed stair: `shape`, `turn` and `risersToLanding`, and also `width`, `treadDepth`, `risers`,
`totalRise`, `start` and `direction`. The well, its guard and the railings follow.
`deck {polygon, height?, name?, level?, boardDirection?, rails?}` raises a closed outline to
`height`, boards it (`boardDirection` in degrees) and frames it: a ledger on the house wall, joists,
a beam and posts, with rails on the open edges (`rails`: `auto`, `on`, `off` or one value per edge).
`railing {points, level?, height?, style?, thickness?, postSpacing?, inset?}` runs a rail along a path in `panel` or
`balusters` style, with posts at `postSpacing` and the whole line `inset` from the path.

Windows take a grille and a shaped top: `window {.., "grille": {"across", "down", "part"?}, "topShape": "round"}` divides
the glass into `across` by `down` lights (`"part": "top"` keeps the grille in the upper half, where a bar closes it), and `topShape`
gives the head its shape. The block below makes two levels, a stair between them, a deck and two windows:

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'wall {"points":[[10,0],[10,8]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'wall {"points":[[10,8],[0,8]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'wall {"points":[[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'roomdetect {"level":0}' \
  --cmd 'level {"above":0}' \
  --cmd 'stair {"start":[1.0,2.0],"direction":0.0,"width":1.0,"fromLevel":0,"toLevel":1}' \
  --cmd 'deck {"polygon":[[2,8.1],[7,8.1],[7,11.1],[2,11.1],[2,8.1]],"height":0.9,"name":"Rear deck","level":0}' \
  --cmd 'window {"wall":"w0","offset":2.0,"width":1.2,"height":1.2,"sill":0.9,"grille":{"across":3,"down":2}}' \
  --cmd 'window {"wall":"w0","offset":8.5,"width":0.9,"height":1.5,"sill":0.6,"topShape":"round","grille":{"across":2,"down":2,"part":"top"}}'
```

## Interior finish

A room's `type` sets its default finish layers: kitchens, baths, utility rooms and entries use tile or stone floors,
bedrooms and living areas use carpet or wood, and each wall and ceiling takes the room's finish template unless a paint
material overrides it. A room can also carry base and crown moldings from `room.moldings` without changing the underlying
finish assignment.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[6,0],[6,4],[0,4],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'roomdetect {}' \
  --cmd 'room.edit {"id":"r0","type":"kitchen"}' \
  --cmd 'room.moldings {"id":"r0","moldings":[{"kind":"base"},{"kind":"crown"}]}' \
  --cmd 'arch.inspect {"rooms":true,"moldings":true}'
```

For a trim-only run, pass the profile or size on each molding entry:

```json
{"room":"r0","moldings":[{"kind":"base","profile":"molding:base"},{"kind":"crown","profile":"molding:crown","size":[0.07,0.12]}]}
```

## Kitchen and bath

Cabinet runs become kitchen objects: base and wall cabinets, a corner cabinet with a shared countertop, fillers against the
wall, and a backsplash on the wall behind the run. Bath rooms get shower enclosures, glass pony walls and niches as wall
openings, while the room's finishes and moldings keep the room visually complete.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[6,0],[6,4],[0,4],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'roomdetect {}' \
  --cmd 'room.edit {"id":"r0","type":"kitchen"}' \
  --cmd 'cabinet {"kind":"base","wall":"w0","offset":1.0,"width":0.6,"depth":0.6,"counter":true}' \
  --cmd 'cabinet {"kind":"base","wall":"w0","offset":2.2,"width":0.8,"depth":0.6,"counter":true}' \
  --cmd 'cabinet {"kind":"wall","wall":"w0","offset":1.0,"width":0.8,"crown":"molding:crown"}' \
  --cmd 'fixture {"kind":"sink","at":[2.0,1.5]}' \
  --cmd 'fixture {"kind":"range","at":[4.3,1.5]}' \
  --cmd 'room.moldings {"id":"r0","moldings":[{"kind":"base"},{"kind":"crown"}]}' \
  --cmd 'arch.inspect {"cabinets":true,"fixtures":true,"rooms":true,"moldings":true}'
```

```json
{"kind": "base", "wall": "w0", "offset": 1.2, "width": 0.6, "depth": 0.6, "counter": true}
```

## The showcase house

The showcase house is a saved command script: `docs/arch3d/showcase/bilevel.json` is a JSON array of
`{"cmd", "params"}` steps, each run like a `--cmd` step. It builds a split-entry bi-level: a Lower level at -1.2 m (a
basement), an Entry landing at 0.15 m with the front door and the two half flights, a Main level at 1.5 m that stays
above grade on a lot sloping 1.5 m from front to back, a driveway, sidewalks and planting beds draped on the terrain,
trees and shrubs, the kitchen casework and baths, seven saved cameras, the Evening and Day light sets, four
elevations and two sections. Inside the walls of the Main level are three bedrooms, a dining room and a hall; the
Living room is vaulted, the Dining room has a tray ceiling, a soffit hangs over the kitchen wall cabinets, the Lower
Utility room has a suspended ceiling, and a stem foundation carries the walls.

Saved cameras: `Front`, `Back`, `Kitchen`, `Living`, `dusk`, `noon-hdri`, `overview`. The last three carry their own
looks.

`cadcraft-cli run --metric` replays the file through its JSON steps-file flag (`cadcraft-cli run --help`
lists it; `docs/arch3d/showcase/README.md` shows the exact command line and describes the house), and
`crates/engine/tests/showcase.rs` replays it through the engine and asserts the brief's numbers.

`tools/showcase/render_all.py` (Python 3, standard library only) replays the script once into `bilevel.dxf` and then
renders every view style from it: a plan per level, the Electrical view of two levels, the four elevations, the two
sections, the saved cameras, a night render with the Evening light set, the path-traced final, clay and technical
illustration, the glTF, IFC and OBJ exports, and a contact sheet with a `manifest.json`. It also writes the plan
views, the look cameras, the sheet images and `drawing-set.pdf`:

```sh
python3 tools/showcase/render_all.py --out target/showcase
```

`--size WxH` and `--spp N` set the 3D renders' size and samples; `tools/showcase/README.md` lists every file it
writes.

The run above is the quick one. `--full` adds the slow output (decision 69): the look cameras, one picture in each of the
four drawing styles, a path-traced night picture, the plan views, the
interior elevations, the sheet images and `drawing-set.pdf`, and the photoreal pictures: one ladder folder per photoreal
camera (`ladder-kitchen`, `ladder-living`, `ladder-dusk`, each holding one PNG per realism rung and a labelled contact
sheet) and three 1920 x 1080 finals (`photoreal-kitchen.png`, `photoreal-living.png`, `photoreal-dusk.png`). All of
them go into the folder given by `--out`; the committed gallery is refreshed with
`python3 tools/showcase/render_all.py --full --spp 1024 --photo-budget 240 --out docs/arch3d/showcase/renders`. `--no-photo` leaves the ladders and
finals out of a full run. The photoreal finals take much longer than everything else.

## Schedules and labels

A schedule is a live TABLE in the drawing, linked to a `Schedule` record by id (`sc0`, `sc1`, …). The kinds are
`door`, `window`, `cabinet`, `room`, `electrical`, `fixture`, `sheet`, `legend` and `material`. A `sheet` schedule is the sheet index: the
number and title of every sheet, kept up to date. `schedule {"kind": "door", "at": [x, y]}` places one on `A-ANNO-SCHD`; its
rows are recomputed after every command that changes the model, so a resized door moves into its group at once.
Identical items share one number: doors (and garage doors and cased openings) group by kind, style, width and height;
windows by style, width, height and sill; cabinets by kind, width, depth, height, fronts, doors and drawers; rooms by
their floor, wall and ceiling finishes. Numbers are `D01`, `W01`, `C01`, … in order of each group's lowest id, derived
on every read, never stored. `opening.edit {"id", "width"?, "height"?, "sill"?, "style"?}` resizes an opening and
re-validates it against the placement limits.

A `legend` shows each electrical and plan symbol a plan view uses, once, with its name: `schedule {"kind": "legend",
"view": "Electrical"}`. Without `view` it goes by the open plan view, with `"view": "all"` by the whole plan. The drawing in
its `symbol` column has the lines of the symbol in the plan; an export to CSV has the symbol's code there. The rows follow the
plan like those of every schedule: with the last three-way switch its row is gone. A plan view that a legend shows can be
renamed but not deleted.

A `material` schedule shows the materials you really see, once each: `schedule {"kind": "material", "room": "Kitchen"}`. The
`swatch` column has a small picture of the material, or its color, and `where` tells what it is on, floor first, then walls,
ceiling and the rest. Without `room`, or with `"room": "all"`, it lists the house, with `level` one level. Painted, a surface's
swatch follows. A tint makes a swatch of its own. An export to CSV has the material's key in the `swatch` column, and another
program that opens the DXF shows each swatch as a square of the material's average color. In the window it is **Schedule** >
**Material**, and **Materials of** in the Properties of the table chooses the room. Send it to a sheet like every schedule.

The numbers also draw in the plan: a plan view whose `labels.numbers` is on (Working, Floor Plan, Kitchen & Bath)
puts each door, window and cabinet number beside it on `A-DOOR-IDEN`, `A-GLAZ-IDEN` and `A-FLOR-CASE-IDEN`, and every
elevation tags its openings and cabinets on `A-ELEV-IDEN`.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[6,0],[6,4],[0,4],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":1.5,"width":0.9,"height":2.1,"style":"hinged"}' \
  --cmd 'window {"wall":"w2","offset":3.0,"width":1.2,"height":1.2,"sill":0.9,"style":"slider"}' \
  --cmd 'roomdetect {}' \
  --cmd 'schedule {"kind":"door","at":[0,-8]}' \
  --cmd 'schedule {"kind":"window","at":[8,-8]}' \
  --cmd 'schedule {"kind":"room","at":[16,-8]}' \
  --cmd 'arch.inspect {"schedules":true}' \
  --save schedules.dxf
```

## Furnished rooms

**Furnish Room** (Architecture > Rooms and Levels) puts a whole room of furniture into a room of your plan: five kitchens, five baths, three bedrooms, three
living rooms and three offices. Choose the kind, then the room, and click inside the room. The set is turned and mirrored so
that most of it fits, away from door swings and high windows, and the command line names what was left out and why. One undo
takes it all away. In a script:

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[4,0],[4,3.4],[0,3.4]],"closed":true,"thickness":0.2,"exterior":true}' \
  --cmd 'roomdetect {}' \
  --cmd 'door {"wall":"w0","offset":3.2,"width":0.8}' \
  --cmd 'room.furnish.list {}' \
  --cmd 'room.furnish {"room":"r0","set":"kitchen-l"}' \
  --save kitchen.dxf
```

`turn` (0, 90, 180 or 270: the set's back wall at the lower, right, upper or left side of the plan) and `mirrored` choose the way
round yourself. `replace` takes the furniture, cabinets and fixtures of
the room away first (lamps, railings, a water heater or a panel stay); without it, a room in which furniture leaves less than three
quarters of the set a place is refused. The cabinets and fixtures are ordinary ones: change, move or delete each as usual. In a room that isn't
a rectangle the largest one in it is used, and the command says so.

## Numbered notes on a picture

A camera picture on a sheet can carry numbers, with a list of what they mean beside it. Open the sheet, choose **View Note**
(Architecture > Dimensions and Schedules), click a place on the picture and type the text; go on with the next one, or press Enter. With **Object** the note hangs on
the wall, opening, room, cabinet or fixture you click. In a script:

```text
view.note {"sheet":"A5","text":"Oiled oak","at":[0.2,0.3]}
view.note {"sheet":"A5","text":"Drawers","attach":{"object":"cb0","corner":"center"}}
view.note.delete {"sheet":"A5","id":"n0"}
sheet.picture {"sheet":"A5","width":200,"pixels":[1600,900]}
```

`at` runs from 0 to 1 from the picture's lower left corner; `picture` is the view's number when a sheet has more than one.
The numbers always run from 1 without a gap. Move a number with the mouse, or select it and press Delete: its note goes
along. The list can be moved too. **Remake Picture** (`sheet.picture`) makes a picture again, larger or after changes in the
house; each number stays on what it was about. When a note's object has been deleted, its number is red and the list says it.

## Interior elevations and view notes

`elevation {"room": "Kitchen", "level": "Main", "side": "west", "at": [x, y]}` makes an interior elevation: it
looks at one wall of one room and restricts the scene to that room box. The side names the wall it faces (`north`,
`east`, `south`, `west`); `wall` names a wall id instead. Interior elevations draw the cabinet door swings on
`A-ELEV-SWNG`, the schedule numbers on `A-ELEV-IDEN`, and material patterns (courses and joints from the surface's
texture) on `A-ELEV-PATT`; each cabinet run and the floor-to-ceiling height are dimensioned automatically. None of
this grows the view's extent or its overall dimensions.

A view note is text, a marker or a dimension attached to the view, not the model: `view.note {"view":"v6","text":
"backsplash to ceiling","at":[u,v]}` adds one, `view.dim {"view":"v6","from":[u,v],"to":[u,v]}` adds a dimension,
and `view.note.delete {"view":"v6","id":"n0"}` removes one. Notes live in view coordinates (u across, v up) and
survive every regeneration; a note attached to an object corner follows it, and detaches to its last position if the
object goes. Notes change no 3D and bump no revision.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[6,0],[6,4],[0,4],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'roomdetect {}' \
  --cmd 'cabinet {"kind":"base","wall":"w3","offset":1.0,"width":1.5}' \
  --cmd 'elevation {"room":"r0","level":0,"side":"north","at":[0,-12]}' \
  --cmd 'view.note {"view":"v0","text":"base run","at":[1.0,0.9]}' \
  --cmd 'arch.inspect {"views":true}' \
  --save interior.dxf
```

## Sheets

A sheet is a paper-space layout with a locked viewport per view at the view's scale (one model metre is 1000/scale
paper mm), a master title block and callout markers. `project.info {"name", "number", "client", "date"}` sets the project name and date
used by the title-block macros. `sheet {"name", "number", "title", ...}` makes a sheet: `"camera": name` puts a 3D
render on it (the cover), `"view": name` puts a phase-20 plan view on it (drawn from a copy of the drawing with
that view applied, so one sheet can show Lower and another Main whatever the session shows), and `"views": [...]`
places elevations, sections and interior elevations. `sheet.edit` changes a sheet and `sheet.delete`
removes one.

The master title block is the block `ARCH-TITLE-BLOCK`, made once and never overwritten; its attribute defaults are
macros (`%sheet_number%`, `%sheet_title%`, `%project%`, `%date%`, `%scale%`) and each sheet's INSERT holds the
expansions. Every placed elevation, section and interior elevation gets a callout in the plan (`<view number>/<sheet
number>` on `A-ANNO-SYMB`); `sheet.open {"view": name}` and a double-click on a callout open the sheet. `plot
{"sheets": "all", "path": "set.pdf"}` (or a list of sheet names) writes one PDF, a page per sheet in sheet order.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'door {"wall":"w0","offset":3.0,"width":0.9,"height":2.1,"style":"hinged"}' \
  --cmd 'roomdetect {}' \
  --cmd 'elevation {"side":"south","at":[0,-20]}' \
  --cmd 'project.info {"name":"Demo","date":"2026-11-09"}' \
  --cmd 'sheet {"name":"Elevations","number":"A-301","title":"Elevations","views":["v0"],"scale":100}' \
  --cmd 'plot {"sheets":"all","path":"set.pdf"}' \
  --save sheets.dxf
```

## Photoreal stills

A photoreal still is a path-traced `render` with a camera that behaves like a real one. Save a camera with
`technique: "photoreal"` and render it:

```text
camera {"name":"photo","kind":"full","eye":[3,-6,1.6],"target":[3,0,1.2],"fov":60,"technique":"photoreal"}
render {"camera":"photo"}
```

A photoreal picture may have up to 8192 pixels a side and as many in all as the graphics card holds in one piece, about 67
million on most cards and 4 million where a processor stands in for one; a larger one is refused with the number. The
learned denoiser works through a large picture in overlapping pieces that leave no seams. A card short of memory for it
takes smaller pieces; where even that is too much the picture is made without it, and `denoiseFallback` says so. The normal picture ends at the
size of the card's textures (2048 pixels a side): a larger one is made that large in the same proportions, and the reply's
`size` and `warnings` say so.

The technique turns on all eight rungs below. `render.ladder` shows them one at a time.

| Rung | Name             | What it adds (cumulative)                                                        |
|------|------------------|----------------------------------------------------------------------------------|
| 0    | today            | the path tracer as it was: neutral lens                                           |
| 1    | lens             | the camera's own lens: projection, compression, shift, aperture and focus         |
| 2    | edges            | rounded edges, so corners catch light                                             |
| 3    | materials        | full materials (clear coat, anisotropy, sheen, transmission) and surface variation |
| 4    | light            | 12 bounces, a sun disc of 0.53°, and a firefly clamp of 32                        |
| 5    | film             | the photoreal film: bloom 0.1, vignette 0.15, contrast 1.05                       |
| 6    | adaptive         | adaptive sampling to a noise target of 0.02, a 600 s time budget, a roughness guide |
| 7    | learned denoiser | the learned denoiser                                                              |

### Lens

These keys go on `camera` (save or update), on `look`, or on one `render` call. The field of view stays the vertical
one. The thin lens is modelled on a 36 mm wide sensor: the focal length is `f = 0.018 / tan(hfov / 2)`, the aperture
diameter is `f / N`, and the focus distance is measured along the view axis.

- `projection` is `rectilinear` or `panini`; Panini keeps the horizontal field of view and tames wide-angle stretching.
- `compression` (0 to 1, default 0.7) is the Panini compression.
- `shift` (-1 to 1) is a fraction of the frame height: +0.25 moves the horizon 25 % of the height down the image.
- `aperture` is `null` (a pinhole, everything sharp) or an f-number from 0.5 to 64.
- `focus` is `null` or a distance in metres (0 to 10000], or `{"pick":[x,y]}`, a pixel of the render `size`; the
  reply echoes the distance it resolved to as a number.

The raster views (the live pane, `camera` previews and the hidden-line views) take only `projection` and `shift`.
Depth of field is rendered by the path tracer only.

### Film

`film` is `null`, `"photoreal"` or an object. Bloom, vignette and the grade are applied after exposure.

- `bloom` (0 to 1) and `bloomThreshold` (above 0): how much light above the threshold spreads, as a round glow.
- `vignette` (0 to 1): multiplies the image by `1 - v (d / d_corner)^2`, with `d` the distance from the centre.
- `whiteBalance` is `null` or 1500 to 15000 K: divides by the colour of that temperature, normalised to green.
- `contrast` (0.5 to 2): `(x - 0.18) contrast + 0.18`.
- `saturation` (0 to 2): scales about the luminance.
- `lift` (-0.5 to 0.5): added after the rest.

The sun also takes `disc` (0 to 10), its angular diameter in degrees.

### Lamps and things that glow

The face of a lit light fixture is as bright as its lumens spread over its size, in the colour of its `kelvin`: 300 lumens
from a dome of 15 cm radius are a few hundred cd/m², a small downlight of 800 lumens is about 20,000. At a day's exposure
a lamp is therefore pale, as it is in a photograph.

A model (`.glb`) glows where its material has an `emissiveFactor`, with its picture and `KHR_materials_emissive_strength`
where it has them: 1 is 1000 cd/m², about a lampshade with a lamp in it, so a flame wants a strength of 5 to 10. What
glows lights what is around it, without a light of its own. A furnishing that has a light (`furnishing.edit {"light"}`)
is lit by that instead: its glowing parts are then only seen, straight or through its frosted glass, and are dark while the
light is off.

The light of a lamp stands inside its model. Where the model is closed around it the light passes through the model, as in
the normal view; a shade that is open above or below throws its shadow.

A model's glass (`KHR_materials_transmission`, with `KHR_materials_ior` and `KHR_materials_volume`) is seen through, clear
up to a roughness of 0.3 and frosted above; the share the factor leaves is the colour of the material. Metal lets no light
through, so `metalness` takes from the transparency. A material with
alpha blending covers as much as its alpha says. Materials of your own do both: `transparency`, and `glow` in cd/m²
(`material.new {"name": "Opal", "class": "glass", "color": "#ffd0a0", "glow": 1500}`). A drawing keeps a model as it
was read when it was first placed there: in one saved before models could glow, they do not.

### The view out of the windows

By day the open air is ten to fifty times as bright as a lit room, so a camera exposed for the room shows white windows.
Photographers put a grey film on the glass or blend in a second, darker picture of the view. `windowStops` does that:
the camera sees what is behind the windows that many stops darker, 0 (off, the default) to 10, each stop half the light.
It goes on `look`, on a `camera` or on one `render`:

```text
render {"camera":"kitchen","final":"path","exposure":{"ev100":8},"windowStops":3}
```

3 suits a room with sun or lamps in it on a clear day, 4 or 5 a dim one, 1 or 2 an overcast day or a garden in the
shade. A rule: take the exposure the view would need outside (about EV 15 in the sun, 12 to 13 under clouds or in the
shade), subtract the room's, and leave the view two to three stops brighter than that, as the eye expects it.

The light that comes in, the room and an automatic exposure stay as they are. It works for a camera inside a room with a
ceiling or in a bay window, and reaches everything seen through a window, a glazed or open door, a cased opening, a
glass wall, a dormer or a skylight that leads outdoors: sky, garden and the house's own outer walls alike, and their
image in a pane or a mirror. The shine of a window on a floor or a table top is light in the room and stays. A room or a
closet behind an inner glass door keeps its brightness, and so does the view past an open side of a room where no wall
stands. A picture or colour backdrop has its own brightness and is not darkened. Only the path tracer does it; the live
view and the raster pictures do not. Where it changes nothing, from outside or in a building without a way to look out,
the reply's `textureNote` says so.

### Bounced light in the shaded picture

A shaded picture lights a room from its own probe grids: brighter at the window, darker in the corners, tinted by
the colour of the walls, as the path tracer finds it. It is on by default. Turn it off with `bounceLight` on a
`look`, a `camera` or one `render`:

```text
look {"bounceLight": false}
render {"camera":"kitchen","final":"raster","bounceLight":false}
```

Off gives back the flat room light of before, to the pixel. In the window, open **Render Look** and
use the **Bounce light** keyword (on/off); a saved camera keeps its own look, so change that one
with `camera.edit`. Clay, the drawing styles and the outdoors do not
change either way. The first picture of a new light waits while the grids are worked out; camera moves reuse
them. The 3D view in the window works it out while you go on, and
shows it when it is there. A room too dark to see anything in, such as one that has no window and no lamp yet, keeps
a plain working light in the window; a picture shows it as dark as it would be.

It is not the path tracer: it has no mirror images in gloss and no sharp light through water.
On a card with little room the view is drawn without it and says so once; `render`'s reply
says `bounceLight: "fallback"` then, and `seconds` gives the still's wall time. The kitchen
sample by day, lamps off, was measured patch by patch against the path tracer (guide section
49, "Bounced light in the 3D view"); seven of the eight patches are within 25 %, the dark
island front held at its measured −31 %.

### Render-only keys

These apply to one `render` call only:

- `edges`: `false`, `true` or `{"radius": 0 to 0.05}` (metres);
- `materials`: `basic` or `full`; `variation`: surface variation on or off;
- `clamp`: `null` or a positive limit (display units at the starting exposure) on everything a path adds after its
  first hit; `clampLoss` in the reply says how much that removed;
- `adaptive`: stop sampling pixels that have settled; `noiseTarget` (0.001 to 1); `timeBudget` in seconds (1 to
  86400), with `spp` then the cap per pixel;
- `denoise`: `false`, `true`, `filter` or `learned`;
- `pfm`: a path to write a linear float image (PFM).

The reply says how the render ended and how clean it is: `stop` is `samples`, `noise target` or `time budget`;
`noise` is the 95th percentile of the relative noise over hit pixels; `sppMean` is the mean samples per pixel;
`clampLoss` is what the clamp removed; `denoiser` is `none`, `filter` or `learned`; `denoiseFallback` is present
when the learned denoiser was asked for and the filter ran instead, and says why.

### The learned denoiser

`denoiser.info {}` reports whether the learned denoiser can run and which models are loaded. It is native only. On
the web, or on a machine without a compute device, `denoise: "learned"` falls back to the filter and the reply says
so in `denoiseFallback`.

### The ladder

`render.ladder {"camera":"photo","path":"dir"}` renders the camera at each rung to `dir/rung-<n>.png` and joins them
in `dir/ladder.png`, a labelled sheet eight images wide. It takes `size`, `spp`, `seed`, `noiseTarget` and
`timeBudget`.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points":[[0,0],[6,0],[6,4],[0,4],[0,0]],"thickness":0.2,"height":2.4,"exterior":true}' \
  --cmd 'camera {"name":"photo","kind":"full","eye":[3,-6,1.6],"target":[3,0,1.2],"fov":60,"technique":"photoreal"}' \
  --cmd 'render.ladder {"camera":"photo","path":"target/guide/ladder","size":[48,32],"spp":2,"timeBudget":5}'
```

The same session is in `docs/arch3d/mcp-examples/11-photoreal.jsonl`.

## The catalogs

The library holds more than furniture: materials, electrical plates, door and cabinet hardware, lights, and plumbing
and mechanical fixtures are items too, and every one can be copied and edited. Everything here is also a command, so an
agent reaches it the same way; the session is in `docs/arch3d/mcp-examples/phase-30-catalogs.json`.

### Materials

A library material has a class (`tile`, `carpet`, `siding`, `wood`, `laminate`, `concrete`, `stone`, `glass`, `metal`,
`brick`, `plaster`, `fabric` or `other`), a colour, roughness, metalness, transparency, an optional texture and an
optional tile pattern. Several materials of one class are its variants: stone has granite and others, metal has
stainless and others. The painter takes a material id, a finish, a `#rrggbb` colour, or a class word. A class word
paints the class's first material (`glass` is `material:glass-clear`, `stone` is `material:stone-granite`, `metal` is
`material:metal-stainless`, `laminate` is `material:laminate-grey-light`; the other classes take the first of their
own). A painted drawing carries the materials it uses, so it opens the same on a machine without your catalog.

The floor of a garage is concrete until you choose another one: `material:cement-smooth`, `material:gravel-grey` (a
picture of gravel at its true size), a concrete, a tile, a carpet, or the class words `cement` and `gravel`. Wood is
refused there: the finish, the classes `wood` and `laminate`, and a material with a word for wood in its name (`oak`,
`parquet`, `planks`, `bamboo` and the like) unless the name also says what else it is, as in `Wood look tile`. When you
paint all floors at once the garages keep theirs, and the reply lists them as `skipped`. A room that becomes a garage,
by its type, a garage door or a wall that moves, loses the wood on its floor in the same step; the reply lists it in
`woodRemoved`. So does a garage whose material you make wood with `library.edit`. A garage that has wood in an older
drawing keeps it until you choose another floor.

`material.new {"name", "class"?, "color"?, "texture"?, "size"?, "roughness"?, "metalness"?, "transparency"?,
"glow"?, "pattern"?}` makes a material of your own in the user catalog (folder Materials) and replies with its id, such as
`user:slate-grey`. `texture` is an image path or an item id (16 MiB and 4096 pixels at most). A tile pattern is
`{"shape": square|rectangle|hexagon|plank, "layout": grid|brick|third|herringbone, "tile": [w, h], "colors":
["#rrggbb", ...], "grout": {"width", "color"}}`. `arch.inspect {"materials": true}` lists the materials the drawing
carries.

A scanned material brings more images than its colour: give `texture` the colour and any of `normalMap`,
`roughnessMap`, `metalnessMap`, `occlusionMap` and `heightMap` (PNG or JPEG paths, the same limits), and `size` the real
width and height in metres that one repeat covers. An image takes the place of the material's one roughness or metalness
number; a height map without a normal map gives the relief. `normalStyle` is `opengl` (the default) or `directx`, the
way the normal map's green channel points. `grain` says whether the grain of a `wood` or `laminate` runs `across` the
image (the default) or `up` it: doors, drawer fronts and beams then show it along their long side, cabinet sides show it
upright. Painting the material puts every image into the drawing in one undo step, as the file it came in (images over
2048 pixels are reduced; a drawing keeps 128 MiB of pictures, those of its furniture included, and past that makes the
largest smaller and says so), and on furniture it is laid from the sides of a box, so a
repeat has its real size there too. Transparent pixels of the colour image are holes that light passes through. The
images can also come with a catalog: an item's `maps` names their files with the same keys. The path tracer draws them at
up to 4096 pixels, the raster view at up to 1024, both at less when a scene has more than fits memory; the render reply
then says so in `textureNote`.

```sh
export CADCRAFT_LIBRARY_USER_DIR="$(mktemp -d)"
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[6,0],[6,4],[0,4],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true}' \
  --cmd 'material.new {"name": "Slate Grey", "class": "stone", "color": "#405060", "roughness": 0.4}' \
  --cmd 'material.new {"name": "Hall Tile", "class": "tile", "pattern": {"shape": "square", "layout": "brick", "tile": [0.2, 0.1], "colors": ["#aa0000", "#00aa00"], "grout": {"width": 0.01, "color": "#cccccc"}}}' \
  --cmd 'paint.material {"material": "user:slate-grey", "target": "wall/w0/left", "scope": "component"}' \
  --cmd 'paint.material {"material": "glass", "target": "wall/w1/left", "scope": "component"}' \
  --cmd 'arch.inspect {"materials": true}'
```

### Electrical plates

`outlet` and `switch` take `style` (`toggle` or `decorator`) and `gangs` (1 to 4). Outlet kinds are `duplex`, `gfci`,
`240v` and the low-voltage kinds `data`, `phone`, `coax`, `hdmi`, `usb` and `combo`; a `combo` plate carries `ports`, a
list of up to six of `data`, `phone`, `coax`, `hdmi` and `usb`. `electrical.edit` takes the same keys. The Properties
panel shows a plate's style and gangs. `schedule {"kind": "electrical"}` makes a table that groups identical plates
(number, count, kind, gangs, and so on). A plate is a surface of its own: `paint.material {"target":
"electrical/el0"}` paints it, and an unpainted plate keeps the plate material.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[6,0],[6,4],[0,4],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true}' \
  --cmd 'outlet {"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "style": "decorator", "gangs": 2}' \
  --cmd 'outlet {"kind": "combo", "wall": "w0", "offset": 2.5, "side": "left", "ports": ["data", "hdmi"]}' \
  --cmd 'switch {"kind": "dimmer", "wall": "w0", "offset": 3.5, "side": "left", "style": "decorator"}' \
  --cmd 'paint.material {"material": "brick", "target": "electrical/el0", "scope": "component"}' \
  --cmd 'schedule {"kind": "electrical", "at": [8, 0]}' \
  --cmd 'arch.inspect {"electrical": true}'
```

### Door hardware

`door {"hardware": ...}` fits a hinged door with a set: either `{"handle": knob|lever|handleset|none, "function":
passage|privacy|entry|dummy, "deadbolt", "hinges": 2 to 5, "finish": satin-nickel|chrome|brass|bronze|black}` or a
door-set item id. The sets are `hardware:door-passage-knob`, `-privacy-knob`, `-entry-knob`, `-passage-lever`,
`-privacy-lever`, `-entry-lever`, `hardware:door-entry-handleset` and `hardware:door-deadbolt`. `opening.edit {"id", "hardware": ...}` changes
or, with `null`, removes it. `schedule {"kind": "door"}` places the table, whose `hardware` column reads handle,
function, deadbolt and hinges, and doors with different hardware get different rows.

### Cabinet hardware

`cabinet` takes `pull`, `hinge` and `latch` (a `hardware:` item id each, or `null`) and `hardwareFinish` (a finish name
that all three take), and `cabinet.edit` changes them. The stock items are bar pulls (96, 128 and 160 mm), a cup pull,
round, square and T knobs, concealed and butt hinges, and magnetic and roller latches.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[6,0],[6,4],[0,4],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true}' \
  --cmd 'door {"wall": "w1", "offset": 2.0, "width": 0.9, "hardware": {"handle": "lever", "function": "entry", "deadbolt": true, "hinges": 3, "finish": "satin-nickel"}}' \
  --cmd 'door {"wall": "w0", "offset": 3.0, "hardware": "hardware:door-entry-lever"}' \
  --cmd 'opening.edit {"id": "o1", "hardware": {"handle": "knob", "function": "privacy", "finish": "black"}}' \
  --cmd 'cabinet {"kind": "base", "wall": "w2", "offset": 1.0, "width": 0.6, "pull": "hardware:pull-bar-96", "hinge": "hardware:hinge-concealed", "latch": "hardware:latch-magnetic", "hardwareFinish": "brass"}' \
  --cmd 'schedule {"kind": "door", "at": [8, 0]}'
```

### Lights

A stock light is an item `lightfixture:<name>`, such as `lightfixture:Pendant`. Copy it with `library.copy` and edit its
`light` settings with `library.edit {"item", "light": {"kind", "lumens", "kelvin", "cone", "falloff", "ies"}}`
(lumens 0 to 1,000,000; kelvin 1000 to 12000; cone 0 to 180 degrees). Placing the copy runs the stock `lightfixture`
command with those settings, so it is one undo step.

### Plumbing and mechanical kinds

`fixture {"kind"}` takes the kitchen and bath kinds (`sink`, `lavatory`, `toilet`, `bathtub`, `shower`, `range`,
`refrigerator`, `dishwasher`), the utility sinks, the faucets and valves (`faucet-bath`, `faucet-kitchen`, `faucet-bar`,
`shower-valve`, `tub-filler`) and the mechanical kinds `water-heater`, `water-heater-tankless`, `furnace`,
`air-handler`, `heat-pump`, `water-softener`, `sump-pump` and `electrical-panel`. `fixture.types {}` lists them.
`schedule {"kind": "fixture"}` lists the fixtures of the drawing.

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[6,0],[6,4],[0,4],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true}' \
  --cmd 'fixture {"kind": "water-heater", "at": [1.0, 3.0]}' \
  --cmd 'fixture {"kind": "furnace", "at": [3.0, 3.0]}' \
  --cmd 'fixture {"kind": "heat-pump", "at": [5.0, 3.0]}' \
  --cmd 'schedule {"kind": "fixture", "at": [8, 0]}'
```

### Your own items

`library.copy {"item"}` copies any stock item into the user catalog; the copy is `user:<slug>`, such as
`user:device-duplex` for `device:duplex`, and `library.edit` changes it. `library.edit` takes `name`, `keywords`,
`notes` and `size` for every copy, and one settings key for the kind it copies: `material` (class, color, texture,
size, roughness, metalness, transparency, glow, pattern), `device` (style, gangs, ports), `hardware` (finish, size) or
`light` (above). A key for another kind is refused, and stock items cannot be edited. A deleted item goes to the Trash.

```sh
export CADCRAFT_LIBRARY_USER_DIR="$(mktemp -d)"
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'library.copy {"item": "device:duplex"}' \
  --cmd 'library.edit {"item": "user:device-duplex", "name": "Kitchen outlet", "device": {"style": "decorator", "gangs": 2}}' \
  --cmd 'library.copy {"item": "hardware:pull-bar-96"}' \
  --cmd 'library.edit {"item": "user:hardware-pull-bar-96", "name": "Brass pull", "hardware": {"finish": "brass"}}' \
  --cmd 'library.copy {"item": "lightfixture:Pendant"}' \
  --cmd 'library.edit {"item": "user:lightfixture-pendant", "light": {"lumens": 900, "kelvin": 2700}}'
```

### Catalogs

A catalog is a package of items. The packages come from release assets of the fork, built by the pipeline in
`tools/library/README.md` (fetch, convert, curate, textures, package). `library.install {"path": dir}` adds an unpacked
package as a read-only catalog and replies with its items, licences and version; install again to update. It needs an
unpacked package, so this block is text:

```text
library.install {"path": "/path/to/unpacked-package"}
```

`library.local {"path", "license", "category"?, "folder"?, "symbolType"?, "placement"?, "dedupe"?, "noRedistribution"?}`
reads a folder of `.glb` files under one licence. `category` files the items (Furniture by default; not User),
`folder` names their folder, `symbolType` and `placement` set how they search and where they stand, `dedupe` drops
items another catalog already has, and `noRedistribution` marks its items as not redistributable whatever the licence
says, also after the next start. SimHome stays a local catalog and is never committed; its converter writes outside the work tree and its folder
is read like this:

```text
library.local {"path": "/path/to/simhome-glb", "license": "research only", "noRedistribution": true, "dedupe": true}
```

### The catalogs a plan needs

Some plans use furniture, plants, materials or skies that do not come with the program. They are in a catalog: a file that you
download once and can then use in all your plans. When you open such a plan, you can use it at once. Plain shapes of the right
size and colour stand where things are missing, and you are asked whether you want to download the catalog.

- The question shows each catalog, the website it comes from, its full address, its size, its licences, and how many things in
  the plan come from it. Tick the ones you want.
- **Download** gets them while you go on working. You can cancel at any time. The real things then replace the plain shapes; you
  do not need to open the plan again. If the plan has many models, the program may not respond for a minute or two.
- **Not Now** leaves the plan as it is. You can download later: **Architecture > Library > Catalogs of This Drawing > Catalog List**.
- **Do not ask again for this plan** stops the question for this plan on this computer, until the plan needs other catalogs.

Nothing is downloaded until you press Download, and only you can press it: an agent or a script cannot. The file is checked
first. It must be exactly the file the plan names (same size and checksum), and it may hold only models, pictures and text, no
programs. The check does not show who made the file. Whoever wrote the plan chose the address, so download only from a website
you trust. A website can pass the download on to another one; the message afterwards says which one the file came from. Only
`https` addresses of public websites are used. If you already have a different catalog with the same name, you are asked before
it is replaced.

The website learns what every website learns: your internet address, and which file you ask for. It is told that `CADCraft`
asks, and gets no name and nothing of the plan. But a plan's author can give each copy of a plan an address of its own, and so
see who downloads. The address goes into every plan in which you use something of the catalog. The download does not use a proxy
server.

If a download fails, a message says why. If it says that you can try again, open the Catalog List and press **Download...**. If the
file is not the one the plan was made with, ask the person who made the plan. If the program says that another catalog of yours
has things with the same names, the plan does not use them, because they are not the ones it means. To use the right ones,
delete that catalog's folder (`installed/` in the library folder) and download again.

**The Catalog List** shows the catalogs of the open plan. You can download, add, change or remove them there. Usually you do not
need to: when you use something from a catalog that can be downloaded, the catalog is added to the list, and it goes when you
delete the last thing from it. A plan normally holds the models and pictures it uses, so other people see it complete. Tick **Do
not save its models and pictures in the file** to make the file much smaller; people who open it then need the catalog.

Things from your own folder (`library.local`), or from a catalog without a download address, are saved in the plan too. Other people
see them, but cannot download them. The command line says so when you first use one, and the Catalog List counts them.

The same as commands:

```sh
export CADCRAFT_LIBRARY_USER_DIR="$(mktemp -d)"
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'library.pack {"name": "garden-set", "version": "1.2.0", "address": "https://packs.example.com/garden-set-1.2.0.zip", "bytes": 48211034, "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "license": "CC0-1.0", "items": {"gs:bench": {"kind": "symbol", "name": "Bench", "category": "Furniture", "size": [1.6, 0.6, 0.85]}}}' \
  --cmd 'library.place {"item": "gs:bench", "at": [2, 2]}' \
  --cmd 'library.packs {}'
```

`library.packs {}` lists the catalogs with their state (`installed`, `missing`, or `other` for another catalog of the name),
`used` (things in the drawing), `standIns` (its items without their model or picture), `installedVersion` (when you have
another version than the drawing lists), `fromFolder` (you installed it from a folder, so nobody checked where it comes
from) and `kept` (items the catalog does not hold, which therefore always stay in the
drawing); its `pack` objects are what `library.pack` takes, so a script can begin with them. `library.pack {"name",
"address"?, "bytes"?, "sha256"?, "version"?, "license"?, "leaveOut"?, "items"?}` adds or changes an entry; what you leave out
stays as listed, or as the installed catalog says. A version is numbers, with at most a short mark behind them: `1.2.0`,
`2026-12-28`, `2.0-rc1`. The question shows only names of licences in `license` (`CC0-1.0`, `CC-BY-4.0`), and otherwise
"see the catalog". `library.pack.delete {"name"}` removes one. A script you run in the window
(SCRIPT) that lists missing catalogs waits for your answer first.

**No command downloads**, whatever a plan, a script or an agent asks for. Outside the window a person allows it with a flag:

- `cadcraft-cli packs plan.dxf` lists the catalogs the plan needs, as JSON. It downloads nothing.
- `cadcraft-cli packs plan.dxf --download` downloads the ones you do not have.
- `cadcraft-cli run plan.dxf --download-packs ...` does the same before the steps of a run.
- A terminal shows how far a download is. That goes to stderr, so what a script reads from stdout stays as it is.

The agent server (`cadcraft-cli mcp`) has no such flag. It says what is missing (`missingCatalogs` in the reply of `open`) and
how a person gets it. In the browser version you cannot download catalogs; it says so.

To publish a catalog of your own: make the zip file (`tools/library/package.py`), put it at an `https` address, print its
entry with `package.py --entry PACKAGE.zip --address URL --release 1.0.0`, and install the unpacked folder with those fields:
`library.install {"path", "address", "bytes", "sha256", "version", "license"}`. Every plan you then draw with it lists it.

## How a guide section is written

A section is `docs/arch3d/guide/<nn-slug>/section.json`; the format is in `docs/arch3d/guide/README.md` and
`crates/ui-egui/tests/guide_sections.rs` replays every section. Its steps use the keys `run`, `control`,
`inspect`, `click`, `plan`, `drag`, `release`, `scroll`, `key`, `text`, `label`, `keyword`, `see`, `shot`,
`expect` and `restart`. A `shot` step also takes these keys:

- `same`: `true` says the picture is meant to look like the shot before, so the test does not ask it to differ.
- `prompt`: `true` says a command prompt is meant to stay open in the picture; without it the test refuses a shot taken while one is open.

The test renders every section and applies the picture rules to all of them, whether or not the section carries
the old `rules` key (accepted and ignored): what a shot's `see` points at must look different from the shot
before, a 3D `see` must land on something drawn, and a shot keeps no pointer, no caption prefix and no level tab
other than the plan's level.

## Out of scope

Not part of arch3d so far: upscaling, volumetrics, caustics, animated renders, polygonal bokeh, the exposure
triangle, film or depth of field in the live pane, SSAO, TAA, cascaded shadows, animated walkthrough paths, and gamepad or 3D-mouse input.
Moldings, material regions, plan check, materials list and costing, and the contextual toolbar are also out of scope.
