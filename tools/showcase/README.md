# tools/showcase

`render_all.py` renders the showcase house (`docs/arch3d/showcase/bilevel.json`) and its drawing set (`phase-20-showcase.json`, `phase-21-showcase.json`) in every view style. Python 3, standard library only.

To refresh the committed gallery, the operator runs one command from the repository root (drop `CADCRAFT_RENDER_ADAPTER` from the environment, or set it to a GPU adapter, to render on the GPU):

```sh
python3 tools/showcase/render_all.py --full --spp 1024 --photo-budget 240 --out docs/arch3d/showcase/renders
```

Other options:

```sh
python3 tools/showcase/render_all.py --out DIR \
  [--size WxH] [--spp N] [--cli-json '["cargo","run","-q","-p","cadcraft-cli","--"]'] [--no-exports] [--full] [--no-set] [--no-photo] [--photo-budget SECONDS]
```

- `--size` (default `960x720`) and `--spp` (default `64`) apply to the 3D renders; the samples to the path-traced final, the `dusk` and `noon-hdri` look cameras and the full gallery's night picture.
- `--no-exports` skips the GLB/IFC/OBJ export steps and leaves `exports` empty.
- `--full` renders the full gallery: the look cameras (dusk, noon-hdri, overview), the drawing styles, every plan view, the interior elevations, the sheet images and the drawing-set PDF. A plain run renders none of these: it is the set phase-15 check 11 has always run, in about the same time.
- `--no-set` (with `--full`) skips the drawing set after all: no `set.dxf`, plan views, interior elevations, sheets or PDF, and `drawingSet` is `null`. The look cameras still render from the house file.
- `--photo-budget SECONDS` is the time each photoreal picture (the three finals and every rung of the ladders) may take. Without it a picture is sampled until it meets its noise target, which takes a room many minutes on a fast graphics card.
- `--cli-json` is the command that runs `cadcraft-cli` (default: the cargo command); the `CADCRAFT_CLI` environment variable (a binary path) wins when set.
- The script sets `CADCRAFT_RENDER_ADAPTER=fallback` for every render step unless your environment already selects a renderer.

It replays `bilevel.json` into `DIR/bilevel.dxf`, writes the house images from it, then (with `--full`, unless `--no-set`) replays `bilevel.json`, `phase-20-showcase.json` and `phase-21-showcase.json` in one run into `DIR/set.dxf` and writes the rest from that file. The step list is `plan(levels, views, sheets, with_set)` (and options), a pure function with its own tests: `python3 -m unittest tools/showcase/test_render_all.py`.

| Files | Kind |
|---|---|
| `plan-<level>.png` for every level | `plan` |
| `electrical-lower.png`, `electrical-main.png` | `electrical` |
| `elevation-<side>.png` (south, north, east, west) | `elevation` |
| `section-<name>.png` (a, b) | `section` |
| `camera-<name>.png` for the four saved cameras; Kitchen and Living with no sun, light set Evening and EV100 5, since the raster has no bounced light | `camera` |
| `night.png` (light set Evening, camera Front: no sun; with `--full` path-traced under a night sky) | `night` |
| `path.png` (path-traced final) | `path` |
| `clay.png`, `technical.png` | `clay`, `technical` |
| `showcase.glb`, `showcase.ifc`, `showcase.obj` (unless `--no-exports`) | exports |
| `camera-dusk.png`, `camera-noon-hdri.png`, `camera-overview.png` (the saved look cameras) | `look` |
| `style-line-drawing.png`, `style-vector.png`, `style-watercolor.png`, `style-duotone.png` (camera noon-hdri) | `style` |
| `planview-<level>-floor.png` for every floor or landing level | `planview` |
| `planview-<level>-rcp.png` (reflected ceiling) | `rcp` |
| `planview-roof.png`, `planview-site.png` | `roofplan`, `siteplan` |
| `interior-<view name>.png` for every interior elevation | `interior` |
| `sheet-<sheet number>.png` for every sheet, in sheet order (`plot` of the sheet's layout to PNG at 72 dpi, 2592 x 1728 px for ARCH D, in the run that replays the set so a sheet's camera image is there) | `sheet` |
| `drawing-set.pdf` (`plot {"sheets": "all"}`) | `drawingSet` in the manifest, not an image |
| `set.dxf` | the replayed drawing set (input to the steps above) |
| `manifest.json`, `contact-sheet.png` | index, and a grid of every image at 320 px wide |

A plan's picture is taken with the elevations, sections and schedules deleted first (`view.delete`, `schedule.delete`), so that the plan fills it, and the two plan views of the entry landing move the north arrow beside it (`site`); nothing is saved.

The electrical plan views are the `electrical-*.png` images; no second set is written. A look camera the drawing does not have fails the step naming it.

Manifest keys: `images` (`file`, `kind`, `view`), `exports`, `contactSheet`, `technicalSkipped`, `scriptSha256` (of `bilevel.json`), `setScripts` (SHA-256 of `phase-20-showcase.json` and `phase-21-showcase.json`; empty with `--no-set`), `drawingSet` (`"drawing-set.pdf"` or `null`) and `sheetImages` (`true` when a PNG is written per sheet).

Technical illustration refused as "not available yet" is recorded as `technicalSkipped: true`. Any other failure exits non-zero and names the step.

The acceptance check writes to a temporary directory instead of the committed one.
