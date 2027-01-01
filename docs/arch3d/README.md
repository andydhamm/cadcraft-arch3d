# arch3d — architectural 3D

"Draw a plan, get the house in 3D." arch3d adds a building model to CADCraft: walls, doors, windows, rooms,
floors, levels, roofs, stairs, railings and decks live on the `Drawing` as arch objects, so they undo, autosave,
audit and round-trip through DXF with everything else. From that one model it builds the plan symbols, the 3D
model, elevations, sections and sheets. Arch objects are in metres.

- [GETTING-STARTED.md](GETTING-STARTED.md) — build, a first house, rendering and agents, step by step;
- [USER-GUIDE.md](USER-GUIDE.md) — how to use it, with examples you can run;
- [samples](samples/README.md) — two houses and a kitchen as plans, with their pictures and model package;
- [FEATURES.md](FEATURES.md) — every arch3d command, by menu;
- [DESIGN.md](DESIGN.md) — the design log: decisions, crate layout, what each phase built and what is next;
- [HOW-IT-IS-BUILT.md](HOW-IT-IS-BUILT.md) — the model swarm that writes the code, and upstream syncs.

## Commands by phase

The first eight phases built the core; the table below lists what each added. Phases 9 to 31
(terrain, lighting, exports, the library, electrical, interiors, plan views, schedules, photoreal
stills, the Home Design workspace, the scripted guide, catalogs and opening types) are in
[DESIGN.md](DESIGN.md), and [FEATURES.md](FEATURES.md) lists all 177 commands as they are today.

Every command is a `CommandSpec` in `crates/engine/src/cmd/arch/` (plus the shared plot commands), reachable
from the Architecture menu, from `execute` / `command_line` and from the CLI as
`cadcraft-cli run --metric --cmd '<id> <json>'`. The JSON form never opens a dialog.

| Phase | What it added | Commands |
|---|---|---|
| 1 | Walls with mitred joins, plan poché, the first 3D view, glTF export | `wall`, `arch.wall.stretch`, `arch.inspect`, `build3d`, `arch.sample`, `view3d` |
| 2 | Openings: doors, windows, garage doors, their plan symbols and holes in the 3D walls | `door`, `window`, `garagedoor`, `arch.opening.move` |
| 3 | Rooms, floors, ceilings and levels | `room`, `roomdetect`, `level` |
| 4 | Automatic roofs over the exterior walls: hip, gable, shed, flat with a parapet, gambrel, mansard, Dutch gable, half hip, arched and curved, with dormers and skylights, and hand-edited roof planes | `roofauto`, `roof.edit`, `wall.roof`, `roofplane`, `dormer`, `skylight` |
| 5 | Stairs, railings and decks | `stair`, `railing`, `deck` |
| 6 | The 3D view: sun and shadows, display styles, saved cameras, walkthrough, 3D picking | `sun`, `camera`, `walkthrough`, `pick3d` |
| 7 | Linked elevation and section views, placed on sheets and plotted | `elevation`, `section`, `view.delete`, `viewsheet` (then `exportpdf` / `plot`) |
| 8 | Detecting walls, openings and rooms in plain linework (a plan drawn without arch objects), reviewed and accepted as arch objects | `archdetect` |
| 39 | Remodelling: mark objects existing, to be demolished or new, with as-built, demolition and new-work plan views | `arch.status`, `arch.demolition`, `planview.stages` |
| 40 | House details: shutters, window boxes, gutters, dormers and corner windows without a post | `opening.edit`, `opening.corner`, `dormer`, `roof.edit` |
| 41 | Light that bounces, indoors, in the live 3D view: probe grids per room, on by default, proved against the path tracer on the kitchen sample | `look` (`bounceLight`), `render`, `illuminance` (`method: "probes"`) |

## Command line

```
cadcraft-cli run --metric --cmd '<id> <json>' ... [--save out.dxf]
cadcraft-cli render IN.dxf OUT.png [--camera SPEC] [--style STYLE] [--sun SPEC] [--ground] [--adapter auto|fallback] [--size WxH]
cadcraft-cli convert IN.dxf OUT.glb
```

`render --adapter fallback` uses a software adapter instead of a GPU when the system has one (on Linux,
Mesa's lavapipe).

## Crate map

| Crate | Layer | arch3d contents |
|---|---|---|
| `doc` (`src/arch.rs`) | L1 | the arch model: `ArchModel`, `ArchId`, walls, openings, rooms, levels, roofs, stairs, views |
| `arch` | L2 | wall joins and stretch, room detection, roof generation, sun position; no rendering |
| `arch3d` | L2 | `build` / `build_dirty` → `Scene3d` (pure, incremental), meshing |
| `render` (`src/arch.rs`) | L2 | arch objects → 2D display list (plan symbols, view linework) |
| `io` | L3 | the arch record in DXF, proxy linework on save, glTF writer |
| `engine` (`cmd/arch`) | L4 | the commands above |
| `render3d` | L5 | offscreen wgpu renderer: styles, shadows, headless PNG |
| `ui-egui` | L5 | the 3D pane, walkthrough, picking |
| `apps/cadcraft-cli` | exempt | `run`, `render`, `convert` |

Budgets are tests: a 300-wall full rebuild in under 50 ms, a one-wall `build_dirty` in under 5 ms.
