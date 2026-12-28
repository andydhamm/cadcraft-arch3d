# The scripted user guide

Each folder under `sections/` is one section of the arch3d user guide. A section is one file,
`section.json`, that holds both the words the reader sees and the steps that prove them. The test
`crates/ui-egui/tests/guide_sections.rs` replays every section against the real interface on each
run, so a section that no longer matches the program fails.

The pictures are not committed. `CADCRAFT_GUIDE_OUT=<dir>` makes the same test render them:

```text
cargo test -p cadcraft-ui-egui --test guide_sections
CADCRAFT_GUIDE_ONLY=03-doors cargo test -p cadcraft-ui-egui --test guide_sections
CADCRAFT_GUIDE_OUT=/tmp/guide cargo test -p cadcraft-ui-egui --test guide_sections
CADCRAFT_GUIDE_SECTIONS=/tmp/my-sections cargo test -p cadcraft-ui-egui --test guide_sections every_guide_section_follows_the_rules_and_replays_clean
```

The last line replays sections from another folder.

`sections/01-first-floor-plan/section.json` is the pattern. Read it before writing a section.

## Building the pages

```text
python3 tools/guide/build_guide.py --out /tmp/guide --only 01-first-floor-plan,02-walls
python3 tools/guide/build_guide.py --out /tmp/guide --no-render
```

The first renders the named sections (pictures under `DIR/img/`) and writes `DIR/<section>.md`,
`DIR/index.html` and `DIR/GAPS.md`. The second skips the rendering and writes the pages without
pictures. `GAPS.md` always lists the gaps of every section. Its tests:
`python3 -m unittest discover tools/guide`.

## What a section is for

A section teaches one job the way a person does it: with the mouse, in the Home Design workspace,
in the order they would do it. It is written for someone who has never used the program. The
topics come from the chapters of the Chief Architect reference manual (see
`docs/arch3d/CHIEF-REFERENCE.md`); the manual tells us which jobs need a guide. Every word is our
own: never copy or paraphrase the manual's text, and describe only what this program does.

## The file

```text
{
  "title":       "Doors",                      shown as the heading; unique among sections
  "summary":     "...",                        one or two sentences: what the reader will have done (40+ characters)
  "reference":   "...",                        the manual chapter and the CHIEF-REFERENCE.md section the topic comes from
  "start":       "...",                        what the reader begins with; needed when there are setup steps
  "launch":      "none" | "sample",            none (default): the start page; sample: the sample house, as --sample
  "measurement": "metric" | "imperial",        default metric
  "steps":       [ ... ],
  "notes":       "..."                         optional, for maintainers; not shown to the reader
}
```

The window is always 1600 x 900.

## Steps

Each step is an object with exactly one kind.

| Step | What it does |
| --- | --- |
| `{"label": "Door"}` | Clicks the one widget with this accessible label. When several widgets share it, add `"index": n` (0 is the first in the window, top to bottom). |
| `{"keyword": "Base"}` | Clicks that keyword of the running prompt in the command line; use it for a prompt keyword, and `label` for everything else; `{"keyword": 1}` clicks the second keyword. |
| `{"see": "tr0"}` | Checks that the named object, or the surface for a key such as `wall/w0/right` or `room/r0/floor`, can be seen in the 3D view as it is now: a pick at its projected centre strikes it. Put one before the shot of anything the section made or changed, and choose a view that shows it: Cutaway, Floor overview, a saved camera inside the room, or the outer face. |
| `{"plan": [x, y]}` | Clicks the plan at a drawing point, in drawing units. The point must be inside the plan panel at the current zoom. |
| `{"drag": [x, y], "to": [[x, y], ..]}` | Presses at a drawing point, moves the pointer through the points (`"frames"`: 1 to 120 frames per leg, default 8) and lets go at the last. `"by": [[dx, dy], ..]` takes offsets in drawing units from the press point instead of `to`; `"screen": true` makes the points window points; `{"drag": {"handle": "rotate"}, ..}` presses the centre of that handle of the selected object. `"hold": true` keeps the button down. Example: `{"drag": [8, 5], "by": [[2, 0]], "say": "Drag the door two metres along the wall."}`. |
| `{"release": true}` | Lets go of a held drag where the pointer is. Needs no `say`. Example: `{"release": true}` after `{"drag": [8, 5], "by": [[2, 0]], "hold": true, "say": "Drag the door and hold."}`. |
| `{"click": [x, y]}` | Clicks a window point. Use it only for what `label` and `plan` cannot reach (the 3D view, a dialog). `"button": "secondary"` for the other button. |
| `{"scroll": [x, y], "lines": -30}` | Turns the wheel over a window point; negative lines move further down a list. `{"scroll": [128, 600], "lines": -30}` brings the lower groups of the tool set into view. |
| `{"key": "Escape"}` | Presses a key (egui key name: `Escape`, `Enter`, `Delete`, `F8`). |
| `{"text": "2.4"}` | Types text into whatever has the keyboard. |
| `{"run": "<command id>", "params": {..}}` | Runs a command directly. See the rules below. |
| `{"control": "<method>", "params": {..}}` | A control-interface method such as `ui.set`. |
| `{"inspect": true}` | The `ui.inspect` reply, for an `expect`. |
| `{"shot": "door-placed", "caption": ".."}` | A picture of the window at this point. The name is lower-case letters, digits and dashes, without `.png`. |
| `{"expect": {"at": "/reply/walls", "len": 4}}` | Checks the result of the step before it. |
| `{"restart": true}` | Closes and reopens the app with its saved workspace. |

Other keys on a step:

- `"say"`: the sentence the reader sees for this step, in Markdown. Name the control in bold as it
  is labelled on screen: "In the Doors and Windows group, click **Door**."
- `"setup": true`: the step builds the starting drawing and is not shown to the reader. Setup steps
  come first, before anything the reader does.
- `"gap"`: see the rules.

A step's result is `{"ok": true, "reply": ..}` or `{"ok": false, "error": ".."}`. `expect` reads it
with a JSON pointer in `"at"` and one or more tests: `equals`, `len`, `minLen`, `min`, `max`,
`contains` (a substring, or a member of a list), `exists` (true or false).

## Rules the test enforces

1. Every step the app is asked to do succeeds.
2. Every interface step (`label`, `keyword`, `plan`, `drag`, `click`, `text`) outside setup has a `say` of at least 12 characters. A `"see"` step only looks, and a `"release"` step ends a drag already said, so they need none.
3. A `run` or `control` step outside setup is a **gap**: a step the reader would have to type as a
   command. It needs a `say` and a `gap` of at least 20 characters. Read-only steps are exempt:
   `inspect`, any command whose id ends in `.inspect`, `workspace.catalog`, and `workspace` with no
   params. A `gap` note on any step is accepted only when it names a left-out reason (see
   [Left out](#left-out)): it contains `file dialog` or `final render`, in any case. The guide test
   then still reports every gap step as a problem, because the guide holds no gap.
4. A section has at least 3 interface steps (`label`, `keyword`, `plan`, `drag`, `release`, `click`, `text`) outside setup; `"see"` is not one.
5. At least 3 shots, each with a caption of at least 12 characters and a name used once.
6. At least 3 `expect` steps, each right after the step it checks (several may follow one step).
7. `title`, `summary` and `reference` are filled in; the folder is `NN-words-with-dashes`.
8. The whole guide holds no gap: any step with a `gap` note is a problem line `<folder>: ...`.
9. Each of the 34 sections has its `section.json`. The lists of names are in the test file.
10. A text step types a value: a number, a length, a name, a date, a time or coordinates. It makes no
    choice, in setup or outside it. The test refuses a `text` step that:
    - types JSON (an object, an array or a quoted string): a prompt asks for one value at a time;
    - types a library id (an id in the sample catalog, or text starting `item:` or `finish:`): click
      the item in the Library;
    - types an object or surface id (`w0`, `room/r0/floor`): click the object;
    - types a keyword of the running prompt, in full or as its capital letters and digits: click it
      with a `keyword` step;
    - is reached with no command running: a `text` step answers a prompt.

A gap is allowed only for what the list under [Left out](#left-out) names. Every other job is done
with the interface; if you find one that cannot be, report it as a fault to fix, not as a gap. Do
not hide a typed command inside setup.

## What the tools do today

The Architecture tools work with the mouse:

- **A click starts a tool or runs it at once.** A running tool says in the command line what to do
  next. The few tools with no click mode are named in the list below.
- **A refused click is explained.** A tool that cannot do what a click asked says why in the command
  line and keeps running.
- **In Home Design the plan ends above the command line,** so a `plan` step never lands on it.
- **Points are plan clicks.** Answer a prompt for a point with a `plan` step.
- **Options have defaults.** After the clicks a tool requires, one `Enter` finishes it with the
  defaults. A tool that places one object per click ends its run on `Enter`. A tool that requires
  no click finishes on `Enter` straight away.
- **A prompt keyword is clicked with a `keyword` step.** `{"keyword": "Base"}` answers
  `[Base/Wall/Tall]`. A long prompt shows its keywords on an options strip above the input row; the
  strip and the row are both inside the command line. When a keyword asks for a value, type it with a
  `text` step and press `Enter`.
- **`Escape` cancels the tool.** What a tool already placed click by click (wall segments, outlets,
  plants) stays; undo removes it.
- **A click in the plan selects an object**, so a job on a selection needs no command.
- **A tool below the fold needs a scroll first.** At 1600 x 900 the upper groups show at the top.
  Before an Electrical and Lighting tool use `{"scroll": [128, 600], "lines": -8}`; before a tool in
  Site and Terrain or any group after it use `"lines": -30`.
- **Library items** are placed the same way: click the category tile, the item tile, then the plan.
- **The Library has buttons for your own items.** **Copy to User Catalog**, in an item's details, makes a
  copy you can change; **Edit Item**, on that copy, opens its form; **New Material**, at the top of the
  Materials category and of the User catalog, opens the material editor.

Each tool's clicks, in the order it asks. "Enter" is `{"key": "Enter"}`; names in square brackets
are keywords.

**Walls**

- **Wall:** click the start, then each next point (each segment is built at once); click the first
  point to close, or Enter. After the first point: [Type/Thickness/Height/Arc/Oval/Close].
  [Arc] makes the next wall part of a circle: click a point on it, then its end. [Oval] makes it
  part of an oval, starting from the end of one of its axes: click the centre, then how far out the
  oval goes on the side the wall turns to, then where the wall stops, or [Quarter/Half], or type
  the degrees. A door or window goes in a curved wall as in a straight one and follows the curve.
- **Niche:** click a point on a wall, Enter. [Width/Height/Sill/Depth]
- **Split Wall:** click the split point on a wall, Enter. [Height]
- **Framing:** gives the house a frame and shows it. Click [House] for all of it, or click the corners of a part of
  the plan, then Enter. [None] shows the finish again, [Remove] a click inside a part, and [Off] takes the frame away.
- **Detect from Linework:** runs at once and opens its review.

**Doors and Windows**

- **Door, Window, Garage Door:** click a wall, then click the place on it, or Enter to use the first
  click. After the first click: [Width/Height/Sill/Hinge/Swing].
- **Cased Opening:** an opening with no door, from the floor up. Click a wall, then the place on it,
  or Enter. After the first click: [Width/Height/Sill/Mark].
- **Edit Opening:** uses the selected door or window, otherwise click one; click
  [Width/Height/Sill/Swing/Style] (a window also has [Grille], a hinged door [Hardware]), type the
  value or click its keyword, Enter; Enter again ends. [Grille] asks for the bars across and then the
  bars down. [Hardware] offers [None/Passage/Privacy/Entry/Finish/Deadbolt/Hinges]; a function then
  asks for the handle [Knob/Lever/Handleset], [Finish] for
  [Satin-nickel/Chrome/Brass/Bronze/Black] and [Hinges] for [2/3/4/5].
- **Move Opening:** click the door or window, click its new place, Enter. This click mode was not
  yet merged when this list was written; without it the click is refused.

**Rooms and Levels**

- **Room:** click each corner, click the first corner again, then Enter or [Close].
- **Level:** Enter adds the next level. [Name/Elevation]
- **Room Detect:** runs at once.
- **Room Label:** click inside a room, then Enter to label it with its name, or type a new one.
  [Interior/Standard]
- **Show Level:** answer by clicking the level's name (a `keyword` step), not by typing its number.
  With only one level it says so and ends.
- **Room Moldings:** click inside a room, Enter. [Base/Crown/Chair/Profile]

**Stairs and Railings**

- **Stair:** click the start, click the direction, Enter. It goes up to the next level, so there
  must be one. After the start: [Width/From/To/Shape/Arc]. **[Shape]** then **[L]** or **[U]** and
  [Left/Right] makes a stair with a landing: it climbs, turns a quarter (L) or a half (U) at the
  landing and climbs on. [Split] says how many risers come before the landing (half when you do not
  say); each flight needs at least two. The well above, its guard and the side railings follow the
  turn. Change the shape, the turn, the split, the width, the tread depth and the number of
  risers later in Properties or with `stair.edit`, which also takes `start` and `direction`. As a
  command: `stair` with `shape: "l"|"u"`, `turn: "left"|"right"`, `risersToLanding: n`. **[Arc]** makes a curved flight: click the
  direction the flight sets off in, then click a point on the curve; the flight is built at once.
  Treads are sectors, the going is measured on the centre line, and a curve is refused when the
  radius is not over half the width, the treads get under 152 mm at the inner edge, or the flight
  would turn a full circle. As a command: `stair` with `arc: {through: [x, y]}` or
  `arc: {radius: r}` (positive turns left). Curved flights have no skirt boards and do not switch
  their railings off beside a curved wall (set `railLeft`/`railRight`), and L and U shapes cannot
  be curved.
- **Railing:** click each point, then Enter or [Close]; a click on the first point also ends it.

**Roof and Ceilings**

- **Roof Automatic:** runs at once. If the automatic roof already exists, Enter rebuilds it.
  [Pitch/Overhang/Style], and with the style chosen the setting it adds: the parapet of a flat roof, the
  rise of an arched or curved one, or the height where the slope of a gambrel, mansard, Dutch gable or
  half hip changes.
- **Roof Plane:** click both ends of the eave, click the side the plane rises to, Enter. With the
  side prompt: [Pitch/Overhang/Arch/Eyebrow]. An arch or an eyebrow spans from the eave to the side
  you click.
- **Dormer:** each click on a sloping roof places one, the click at the middle of its front wall; Enter ends.
  [Gable/Hip/Shed/Arched/Eyebrow/Width]
- **Skylight:** each click places one, the click at the middle of its lower edge; Enter ends. [Width]
- **Tray Ceiling:** click inside a room; the tray is made at once. Before the click:
  [Inset/Drop/Sides].
- **Soffit:** click the start, click the end, Enter. [Depth/Drop]

**Foundation and Deck**

- **Foundation:** Enter builds it. [Stem/Slab/Depth]
- **Deck:** click each corner, then click the first point again, press Enter or click [Close].
- **Wall Framing:** click what to set, then each wall, Enter to end; Enter before the first click takes all walls.
  [Bearing/Notbearing/Balloon/Blocking/Twostudcorners/Ladder/Oneplate/House]. [Balloon] runs the studs up through the
  floor into the wall over them. [House] takes back what a wall has of its own.
- **Opening Framing:** click what to set, then each door or window, Enter to end; Enter before the first click takes
  all of them. [Threeplies/Flat/Onedge/Kings/Trimmers/House]
- **Room Framing:** click the start and the end of a line in a room: the joists under its floor run that way. Or click
  [Blocking], [Noblocking] or [House], then each room; Enter to end. [Line] goes back to drawing. [House] takes back
  what a room has of its own. A garage takes none: its floor is cement, concrete or gravel.

**Kitchen and Bath**

- **Cabinet:** click [Base/Wall/Tall], then click where it goes.
- **Fixture:** click [Sink/Lavatory/Toilet/Bathtub/Shower/Range/Refrigerator/Dishwasher], then click
  where it goes.
- **Countertop:** click a base cabinet, Enter. [Thickness/Overhang/Material]
- **Fill Cabinet Run:** click the inner face of a wall, Enter. [Kind/Width]
- **Backsplash:** click a countertop (or a cabinet with one), Enter. [Height/Material]

**Electrical and Lighting**

- **Light Fixture:** click inside a room for each light, Enter to end.
  [Recessed/Pendant/Sconce/Dome/Floor/LEd]
- **Outlet:** click a wall for each outlet, Enter to end.
  [Duplex/GFCI/240V/Data/Phone/Coax/HDMI/USB/Combo/Height/Style/Gangs]. [Style] asks for
  [Toggle/Decorator]; [Combo] asks for its ports, [Data/Phone/Coax/HDMI/USB], then [Done].
- **Switch:** click a wall for each switch, Enter to end.
  [Single-pole/Three-way/Dimmer/Height/Style/Gangs]
- **Light Set:** Enter for the default name, click each light or [All], Enter.
- **Connection:** click a switch, click each light it works, Enter.
- **Auto Outlets:** click inside a room or [All], Enter. [Spacing] states the spacing rule.

**Site and Terrain**

- **Site Location:** Enter keeps the location shown. [Latitude/Longitude/North/TimeZone]
- **Terrain:** Enter makes flat ground around the building, or click the perimeter points, then
  Enter. [Margin/Elevation] first; [Undo/Elevation/Close] while clicking points.
- **Plant:** click for each plant, Enter to end. The species names and [Height] are keywords.
- **Contours:** Enter. It needs a terrain.
- **Cut and Fill:** runs at once and logs the volumes.

**Dimensions and Schedules**

- **Auto Exterior Dimensions:** runs at once.
- **Schedule:** click where the table goes, Enter. [Door/Window/Cabinet/Room/Electrical/Fixture]
- **Drive Dimension:** click a dimension, type the new value, Enter.
- **New Plan View:** Enter takes the default name. [Floor/Ceiling/Roof/Framing]

**Views and Sheets**

- **Elevation:** click where you stand, click where you look, Enter; or click
  [North/South/East/West], Enter.
- **Section:** click both ends of the cut line, click the side to look at if you want, Enter.
- **Camera:** click where it stands, click what it looks at, Enter. [Name/Height/Lens]
- **3D View:** runs at once; the 3D view is already part of Home Design.
- **Maximize Pane** (View menu, Ctrl/Cmd+Shift+M, or the button in the corner of the drawing or the 3D
  view): that one fills the panel area; run it again to get the panels back as they were.
- **Walkthrough:** no click mode; the click is refused and the command line says why, without the
  words "invalid parameters".
- **Sheet:** Enter. [Number/Name/Size/Scale/Views]
- **Framing Plan:** runs at once and opens the framing plan of the shown level as a tab.
- **Wall Framing Drawings:** click a wall, or Enter for all walls; the drawings lie below the plan.

**Render**

- **Render 3D:** runs at once with its defaults and writes no picture file.
- **Render Look:** click a setting, click or type its value, Enter to end.
- **Sun:** click [Date/Time/Now/SummerSolstice/WinterSolstice/Noon/Save], then Enter to end.
- **Sun Study:** no click mode; the click is refused and the command line says why, without the
  words "invalid parameters".
- **Realism Ladder:** no click mode; the click is refused and the command line says why, without the
  words "invalid parameters".
- **Material Painter:** click a material in the Library's Materials category, then click outside or
  inside a wall to paint that face, or click inside a room to paint its floor; Enter to end.
  [Material/Component/Object/Room/Floor/Plan]

## Left out

Two things the harness cannot run are left out of the guide. They are not gaps in a section: a
section does not contain them, and the guide test refuses any `gap` note.

- A step that opens a **file dialog**.
- A step that starts a **final render**.

Setting a camera below ground is no longer left out: drag the camera's height handle in the plan.

### When a section drags

A section whose job moves something in the plan uses `drag` steps, not a typed command. Sections
whose folder starts with `02-`, `03-`, `07-` or `14-` MUST hold at least one non-setup `drag` step
(the test's problem line says `drag`). Drag when the reader would move an opening along its wall,
a wall by its body or end handle, a piece of furniture, or the camera's eye, target or height.
Give each drag step a `say`, and `expect` the new position right after it.

## Writing a good section

- Start from the start page (`"launch": "none"`, then **New Home Plan**) or from the sample house.
  Build anything else the section needs in setup steps and describe it in `start`.
- New Home Plan shows about 13 m by 20 m of drawing centred on (12, 9). Keep the house between
  x 6 to 18 and y 1 to 17 so every `plan` click lands in the panel.
- Check what the reader should see, not only that a step ran: after placing a door, `arch.inspect`
  with `{"openings": true}` and expect one more opening; after a roof, expect its planes.
- Take a shot where the screen has changed in a way the reader should recognise.
- One job per section. Twelve to thirty steps is the usual size.
- Plain words. Say "click", "the plan", "the 3D view". Give lengths with their unit.

## The Architecture tool set

The labels `label` steps can click, by group (from `workspace.catalog`; when in doubt, run it in a
step and read the reply in the failure message):

| Group | Tools: label (`command`) |
| --- | --- |
| Walls | Wall (`wall`), Niche (`niche`), Split Wall (`wall.split`), Detect from Linework (`archdetect`), Post (`post`), Beam (`beam`), Exterior Trim (`wall.trim`), Framing (`framing`) |
| Doors and Windows | Door (`door`), Window (`window`), Garage Door (`garagedoor`), Cased Opening (`casedopening`), Edit Opening (`opening.edit`), Move Opening (`arch.opening.move`), Door and Window Trim (`opening.trim`), Window Frame (`opening.frame`) |
| Rooms and Levels | Room (`room`), Level (`level`), Room Detect (`roomdetect`), Room Label (`room.label`), Show Level (`level.show`), Room Moldings (`room.moldings`), Wainscot (`room.wainscot`) |
| Stairs and Railings | Stair (`stair`), Railing (`railing`) |
| Roof and Ceilings | Roof Automatic (`roofauto`), Roof Plane (`roofplane`), Tray Ceiling (`tray`), Soffit (`soffit`), Ceiling Beams (`room.beams`), Dormer (`dormer`), Skylight (`skylight`) |
| Foundation and Deck | Foundation (`foundation`), Deck (`deck`), Wall Framing (`wall.framing`), Opening Framing (`opening.framing`), Room Framing (`room.framing`), Cast Concrete Wall (`wall.cast`), Canopy (`canopy`) |
| Kitchen and Bath | Cabinet (`cabinet`), Countertop (`countertop`), Fixture (`fixture`), Fill Cabinet Run (`cabinet.fill`), Backsplash (`backsplash`) |
| Electrical and Lighting | Light Fixture (`lightfixture`), Outlet (`outlet`), Switch (`switch`), Light Set (`lightset`), Connection (`connection`), Auto Outlets (`outlets.auto`) |
| Site and Terrain | Site Location (`site`), Terrain (`terrain`), Plant (`plant`), Contours (`terrain.contours`), Cut and Fill (`terrain.volumes`) |
| Dimensions and Schedules | Auto Exterior Dimensions (`dimauto`), Schedule (`schedule`), Drive Dimension (`dimdrive`), New Plan View (`planview`) |
| Views and Sheets | Elevation (`elevation`), Section (`section`), Camera (`camera`), 3D View (`view3d`), Walkthrough (`walkthrough`), Sheet (`sheet`), Framing Plan (`framing.plan`), Wall Framing Drawings (`framing.walls`) |
| Render | Render 3D (`render`), Render Look (`look`), Sun (`sun`), Sun Study (`sunstudy`), Realism Ladder (`render.ladder`), Material Painter (`paint.material`) |

Some labels appear twice (a tool and a menu entry, for example **Window**): give `"in"`. A group
below the fold of the tool set needs a scroll before its label can be reached.

## Posts and beams

`post` (**Post**) places a post with every click; `Size`, `Height`, `Square` and `Round` change the next
one, and `sTyle` gives a ready-made one.
A post stands on the plan's level and is as tall as its ceiling unless a height is given.

| `style` | The post |
| --- | --- |
| `craftsman` | A square shaft, wider at the foot, on a brick pier with a concrete cap |
| `round` | A round shaft, thinner at the top, with a base and a capital |
| `boxed` | A square shaft with a base and a capital |
| `paired` | Two shafts on one pier |
| `plain` | The plain post again |

A style only fills in sizes and materials; each can be given or changed on its own: `topSize`, `baseHeight`,
`capitalHeight`, `projection`, `trimMaterial`, `pairSpacing` (between two shafts), `pierHeight` (0 for no pier),
`pierWidth`, `pierCapThickness`, `capOverhang`, `pierMaterial`, `capMaterial`, and `material` for the shaft.

`beam` (**Beam**) chains beams from click to click; a click on a post means its centre. `Arc` asks for
a point on the arc before each end, and `Line` goes back to straight (`through` in the command).
`Width` and `Depth` change the next one. A beam rests on the posts under its ends (on the taller
one when they differ); with no post there its top is at the level's ceiling. `beam.edit` with
`bottom` sets the height of its underside, and `"bottom": null` puts it back on the posts.

`Under` hangs something below the next beams, between the faces of their posts:

- **An arch** (`arch`: `segment`, `round`, `ellipse`, `tudor`), solid up to the beam or, with `archOpen`, a bent
  timber. `archRise`, `archDepth` (over the crown), `archWidth`, `keystoneWidth`, and a material for the arch and for the
  keystone. A round arch rises by half its width.
- **Braces** in both corners (`brace`: `straight`, `curved`, `bracket`, `corbel`) with `braceReach` along the beam,
  `braceDrop` down the post, `braceThickness`, `braceWidth` and `braceMaterial`.

`ends` cuts both ends of a beam (`square`, `bevel`, `cloudLift`, `scroll`), and `overhang` runs it on past its posts.
A porch front:

```sh
cargo run -q -p cadcraft-cli -- run --metric \
  --cmd 'post {"at":[0,0],"style":"craftsman"}' --cmd 'post {"at":[3.6,0],"style":"craftsman"}' \
  --cmd 'beam {"from":[0,0],"to":[3.6,0],"depth":0.3,"overhang":0.4,"ends":"cloudLift","arch":"segment","archRise":0.35}' \
  --cmd 'arch.inspect {"posts":true,"beams":true}'
```

A beam curved in plan takes no shaped ends, arch or braces. An arch or a brace that does not fit between the posts or
under the beam is refused.

`canopy` puts a slab out of a wall with nothing under it: `{"wall": "w0", "width": 3, "projection": 1.5, "bottom":
2.4}`. It is a wide beam of concrete, so `beam.edit` changes it.

Both are in the menu under Architecture, Walls, Posts and Beams, with Edit and Delete entries
(`post.edit`, `post.delete`, `beam.edit`, `beam.delete`); Move, Copy, Rotate, Mirror and Erase work
on them, and `arch.inspect` lists them with `"posts": true` and `"beams": true`. They are not walls:
they make no rooms, joins or roof outlines.

## Changing walls

Select one or more walls and change their thickness, height, type, side or top level in Properties, or run
`wall.edit` with an `id` (or `ids`) and what to change: `wall.edit {"id": "w0", "thickness": 0.3}`.

- A new type brings its own thickness; give `thickness` too to keep another one.
- A height of its own ends "to ceiling" and a top level.
- The centre line stays where it is. The rooms on both sides, the automatic roof, and the cabinets, fixtures,
  wall lights and furnishings against the wall follow.
- Dragging a wall takes its doors, windows and devices, the rooms and the automatic roof along. Cabinets and
  fixtures stay where they are.
- A change that a door, a window, a split wall or a curve cannot take is refused and says which one.

Room Detect keeps each room's name, type, heights, finishes and id. A wall drawn across a room makes two with
the same settings.

## Deleting

Select an object and press Delete, use Erase, or pick Delete from its right-click menu. This works for
walls, doors and windows, rooms and decks, roofs, stairs, railings, plants, and everything else the
Architecture menu makes. The commands are `wall.delete`, `opening.delete`, `room.delete`,
`roof.delete`, `stair.delete`, `railing.delete`, `plant.delete` and so on; each takes an `id`, or the
selected object without one. Undo brings it all back in one step.

- A wall takes its doors, windows, niches, outlets, switches and backsplashes with it. The rooms beside it
  stay as they are until Room Detect runs again.
- An automatic roof follows when a whole building goes. While a building's outline has a wall missing the
  roof stays as it was.
- A stair takes its railings and the open well above it. A deck takes the railings on its edges.

**Delete Level** (`level.delete`, in the menu under Architecture, Rooms and Levels) deletes the level shown
in the plan and everything on it, after a yes or no: its walls, rooms, stairs, cabinets, roof, plan views,
schedules, dimensions and cameras. Stairs that reach the level go too. The floors above come down into its
place; deleting a basement or a landing leaves the others where they are. After deleting the top floor run
Roof Automatic for the one below. Deleting the only level leaves an empty one.

## Finding widgets and checking pictures (phase 27)

**The label rule.** A `label` step counts only widgets that are visible: drawn this frame, with the centre of
their rect inside the window and inside the visible (clipped) area of the panel that holds them. A label with no
visible widget is refused, and the error says "not visible". A label that matches visible widgets in more than
one panel is refused unless the step has `"in"` (the error says `"in"` and names the panel of each match). `"in"`
names a panel: a dock panel by the label on its tab (`Tool Sets`, `3D View`, `Library`, `Properties`, `Drawing`),
`menu` (the menu bar and any open menu), `command line` or `status bar`. A panel's own tab is not inside it.
`"index"` then picks among the visible matches inside `"in"`. The step answers the click point, the rect, the
panel clicked (`in`) and the panel of every match (`matches`).

```json
{"label": "Window", "in": "Tool Sets", "say": "In the Doors and Windows group, click **Window**."}
{"label": "Window", "in": "menu", "say": "Open **Architecture** and click **Window**."}
```

**Scrolling to a widget.** `{"scroll": "<panel>", "to": "<label>"}` scrolls that panel until the widget is wholly
inside its visible area, and answers `{"rect": [x, y, w, h]}`. It is refused when no widget of the panel has that
label. The form with a point and `"lines"` stays.

```json
{"scroll": "Tool Sets", "to": "Light Fixture", "say": "Scroll the tool set down to the Electrical and Lighting group."}
```

**The plan form of see.** `{"see": "cb0", "in": "plan"}` passes when the plan draws the object inside the canvas
and the plan's own pick at its centre finds it (the selection does not change). It answers `{"at": [x, y],
"picked": "cb0"}`; its error says "not visible in the plan".

```json
{"see": "cb0", "in": "plan"}
```

**See that clicks, and double clicks.** `{"see": "w0/left", "click": true}` (the 3D form) clicks the 3D view at the
pick point once the target is visible. A `plan` step and a `click` step take `"double": true`, a double click.

```json
{"see": "r0/floor", "click": true, "say": "Click the floor of the room in the 3D view."}
{"plan": [12, 9], "double": true, "say": "Double-click the room to open its settings."}
```

**Reading the screen.** `ui.inspect` also answers `"popup"`, the title of the menu or popup open this frame (a
menu by its menu-bar label) or null, and `"layout"`, `{"name": <layout tab or null>, "sheet": <sheet name or
null>, "views": [<view ids>]}`.

```json
{"inspect": true}
{"expect": {"at": "/reply/popup", "equals": "Architecture"}}
{"expect": {"at": "/reply/layout/sheet", "equals": "A-101"}}
```

**The two picture rules.**

- A shot after a model change needs a see. The test compares the objects `arch.inspect` lists at each shot with
  those at the previous shot. When objects were added or changed, a `see` since the previous shot (3D or plan
  form) must name one of them (a surface key such as `wall/w0/left` names `w0`). A change only to cameras,
  levels, the sun, the look or plan views needs any `see`. A new or changed view or sheet needs instead an
  `expect` on a `ui.inspect` reply whose `layout` names it. The problem says "see".
- A shot taken while `popup` is not null fails and the problem says "menu", unless the shot says
  `"menu": true`.

```json
{"shot": "architecture-menu", "menu": true, "caption": "The Architecture menu lists every tool."}
```

## Sections 29 to 34

The last six sections are required like the others: `29-material-library` (the material library),
`30-electrical-plates` (outlet, switch and plate devices), `31-door-and-cabinet-hardware` (handles, pulls and
hinges), `32-light-fixtures` (light fixture items), `33-plumbing-and-mechanical` (plumbing and mechanical
fixtures) and `34-your-own-items` (the reader's own library items). The driver gives every run an empty user
library, so `user:` ids are stable. A `text` step may not type a library id, including ids starting `material:`,
`device:`, `hardware:`, `fixture:`, `user:` or `local:`. The read-only `library` (with no `for` key) and
`library.item` need no gap.

What a section teaches is never done in its setup. In these six, a setup step may not run `outlet`, `switch`,
`electrical.edit`, `material.new`, `library.edit`, `library.copy`, `library.add`, `paint.material`,
`paint.object`, `schedule`, `fixture`, `lightfixture`, `library.place`, `opening.edit`, `cabinet.edit`,
`library.local` or `library.install`, nor `door` or `cabinet` with any of the params `hardware`, `pull`,
`hinge`, `latch` or `hardwareFinish`. The problem line is `<folder>: setup runs <command>`.
