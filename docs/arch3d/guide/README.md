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
```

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
| `{"plan": [x, y]}` | Clicks the plan at a drawing point, in drawing units. The point must be inside the plan panel at the current zoom. |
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
2. Every interface step (`label`, `plan`, `click`, `text`) outside setup has a `say` of at least 12 characters.
3. A `run` or `control` step outside setup is a **gap**: something the reader cannot do from the
   interface. It needs a `say` and a `gap` of at least 20 characters that says what the interface
   lacks ("The Roof group has no way to choose which walls get a gable."). Read-only steps are
   exempt: `inspect`, any command whose id ends in `.inspect`, `workspace.catalog`, and `workspace`
   with no params.
4. A section has at least 3 interface steps (`label`, `plan`, `click`, `text`) outside setup.
5. At least 3 shots, each with a caption of at least 12 characters and a name used once.
6. At least 3 `expect` steps, each right after the step it checks (several may follow one step).
7. `title`, `summary` and `reference` are filled in; the folder is `NN-words-with-dashes`.

A gap is a finding, not a failure. Write the section so the reader can finish the job, mark each
command they would have to type as a gap, and say plainly what is missing. The gaps are collected
into one list for the next round of interface work. Do not hide a gap inside setup.

## What the tools do today (found on 2026-12-08)

- **A tool below the fold is not clicked.** The tool set shows the groups down to Electrical and
  Lighting at 1600 x 900. Scroll it first (`{"scroll": [128, 600], "lines": -30}`) before a `label`
  step for a tool in Site and Terrain, Dimensions and Schedules, Views and Sheets or Render.
- **Some tools start a command that asks for points.** Wall, Door, Window, Garage Door, Room, Deck,
  Railing and Stair prompt in the command line, and `plan` steps answer them. Library items work the
  same way: click the category tile, the item tile, then the plan.
- **Some tools ask for a keyword first.** Cabinet asks `[Base/Wall/Tall]` and Fixture asks for its
  kind. Answer at the command line: `{"click": [500, 845]}` puts the keyboard in the command line,
  `{"text": "Base"}` types and `{"key": "Enter"}` sends it.
- **Many tools do nothing when clicked.** Their command has no interactive mode, so the click only
  prints "invalid parameters" in the command line, and the `label` step still reports ok. Seen for
  Foundation, Tray Ceiling, Soffit, Roof Plane, Niche, Split Wall, Room Label, Level, Countertop,
  Backsplash, Fill Cabinet Run, Light Fixture, Outlet, Switch, Auto Outlets, Connection, Elevation,
  Section, Schedule, Terrain, Sheet, Camera and Sun. To tell: put `{"inspect": true}` after the
  tool click and expect `{"at": "/reply/session/running", "equals": "<command id>"}`. When the
  command is not running, do not tell the reader to click that tool: run the command with its
  params as a gap, with the note "The <label> tool has no interactive mode: clicking it only
  reports invalid parameters."
- **Clicking an object in the plan does not select it yet** (a phase 24 fix). Until it does, a job
  that needs a selection is a gap.
- **Closing an outline by clicking its first point** does not close it yet for walls (a phase 24
  fix) or decks; the typed `Close` keyword is the way.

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
| Walls | Wall (`wall`), Niche (`niche`), Split Wall (`wall.split`), Detect from Linework (`archdetect`) |
| Doors and Windows | Door (`door`), Window (`window`), Garage Door (`garagedoor`), Edit Opening (`opening.edit`), Move Opening (`arch.opening.move`) |
| Rooms and Levels | Room (`room`), Level (`level`), Room Detect (`roomdetect`), Room Label (`room.label`), Show Level (`level.show`), Room Moldings (`room.moldings`) |
| Stairs and Railings | Stair (`stair`), Railing (`railing`) |
| Roof and Ceilings | Roof Automatic (`roofauto`), Roof Plane (`roofplane`), Tray Ceiling (`tray`), Soffit (`soffit`) |
| Foundation and Deck | Foundation (`foundation`), Deck (`deck`) |
| Kitchen and Bath | Cabinet (`cabinet`), Countertop (`countertop`), Fixture (`fixture`), Fill Cabinet Run (`cabinet.fill`), Backsplash (`backsplash`) |
| Electrical and Lighting | Light Fixture (`lightfixture`), Outlet (`outlet`), Switch (`switch`), Light Set (`lightset`), Connection (`connection`), Auto Outlets (`outlets.auto`) |
| Site and Terrain | Site Location (`site`), Terrain (`terrain`), Plant (`plant`), Contours (`terrain.contours`), Cut and Fill (`terrain.volumes`) |
| Dimensions and Schedules | Auto Exterior Dimensions (`dimauto`), Schedule (`schedule`), Drive Dimension (`dimdrive`), New Plan View (`planview`) |
| Views and Sheets | Elevation (`elevation`), Section (`section`), Camera (`camera`), 3D View (`view3d`), Walkthrough (`walkthrough`), Sheet (`sheet`) |
| Render | Render 3D (`render`), Render Look (`look`), Sun (`sun`), Sun Study (`sunstudy`), Realism Ladder (`render.ladder`) |

Some labels appear twice (a tool and a menu entry, for example **Window**): give `"index"`. A group
below the fold of the tool set may not be reachable by its label; if a `label` step is refused,
that is a gap to report, and the command can be run with a `gap` note.
