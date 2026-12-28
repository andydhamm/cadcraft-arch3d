# Getting started with arch3d

This page gets you from a fresh clone to a house in 3D, a rendered picture and an agent session.
Lengths in arch3d are metres.

## 1. Build and open the app

You need Rust 1.95 or later and a graphics driver that wgpu can use (Vulkan, Metal or DirectX 12).

```sh
git clone https://github.com/andydhamm/cadcraft-arch3d
cd cadcraft-arch3d
cargo run --release -p cadcraft
```

The app opens in the **Home Design** workspace: the Architecture tool sets on the left, the plan and
the 3D view side by side, and the Library and Properties panes on the right. The start page offers
New Home Plan, Open, Sample House and five [sample plans](samples/README.md). The status bar switches between Home Design and CADCraft's
Drafting workspace.

## 2. Draw a first house

The [scripted user guide](guide) is the best first walk-through: section
[01, a first floor plan](guide/sections/01-first-floor-plan/section.json) draws four walls, adds a
door and a window, and shows the result in 3D. Every section is replayed against the real interface
by a test, so its steps match the program.

The same house can be built headless with `cadcraft-cli`, one command at a time. Each arch command
takes a JSON form as well as its interactive prompts:

```sh
cargo run --release -p cadcraft-cli -- run --metric \
  --cmd 'wall {"points": [[0,0],[10,0],[10,8],[0,8]], "closed": true}' \
  --cmd 'door {"wall": "w0", "offset": 4}' \
  --cmd 'window {"wall": "w2", "offset": 3}' \
  --cmd 'roomdetect {}' \
  --cmd 'roofauto {}' \
  --save first-house.dxf
```

The [feature map](FEATURES.md) lists every command, and `cadcraft-cli commands <text>` prints the
parameters of any of them.

## 3. Build the showcase house headless

`cadcraft-cli` runs the same engine without a window. This builds the demo house from its command
script and saves it:

```sh
cargo run --release -p cadcraft-cli -- run --metric \
  --cmd-file docs/arch3d/showcase/bilevel.json --save showcase.dxf
```

Open `showcase.dxf` in the app, or ask the model about itself:

```sh
cargo run --release -p cadcraft-cli -- run --metric \
  --cmd-file docs/arch3d/showcase/bilevel.json \
  --cmd 'arch.inspect {"rooms": true, "levels": true}'
```

The [showcase README](showcase/README.md) describes the house and how its drawing set and gallery
are made.

## 4. Render

A quick raster render. `--adapter fallback` uses a software adapter instead of a GPU when the system
has one (on Linux, Mesa's lavapipe, in the `mesa-vulkan-drivers` package on Debian and Ubuntu):

```sh
cargo run --release -p cadcraft-cli -- render showcase.dxf showcase.png --adapter fallback
```

Useful options (`cadcraft-cli render --help` lists them all):

| Option | What it does |
|---|---|
| `--camera orbit,azimuth=A,elevation=E` | Where the camera stands |
| `--style shaded-edges` | `shaded`, `shaded-edges`, `hidden-line`, `glass-house`, `clay`, `technical`, `line-drawing`, `vector`, `watercolor` or `duotone` |
| `--sun date=2026-06-21,time=15:00,lat=51` | Sun for shadows, in local solar time; `lat` can be left out when the drawing has a site location |
| `--final path --spp 256` | The path tracer, with samples per pixel |
| `--size 1920x1080` | Image size, each side up to 8192 |

Path tracing is much faster on a real GPU. Saved cameras, looks and sun angles in the drawing are
used by the `render` command inside the app or `cadcraft-cli run`:

```text
render {"camera": "dusk", "size": [1920, 1080], "path": "dusk.png"}
```

## 5. Drive it from an agent

`cadcraft-cli mcp` is an MCP server over standard input and output. For an agent, give it the
folders it may read and write, so it cannot touch other files:

```sh
cadcraft-cli mcp --headless --automation-read-root ~/houses --automation-write-root ~/houses/out
```

In a confined session like that, the commands that read or write files the roots cannot check yet
are refused: `render`, `render.ladder`, `sunstudy`, `look`, `illuminance`, `terrain`,
`lightfixture`, `lightfixture.edit`, `plant.species` and the `library` commands. The rest of arch3d
works.

[mcp-examples](mcp-examples/README.md) holds eleven sessions (walls, roofs, kitchens, rendering,
exports, detecting a plan, the library, electrical, photoreal stills). To replay one yourself, from
the repository's root, in a session that is not confined:

```sh
cadcraft-cli mcp --headless < docs/arch3d/mcp-examples/01-walls-and-openings.jsonl
```

The sessions write their files (such as `house.dxf`) into the current folder. CADCraft's
[MCP page](../mcp.md) covers the server itself.

## 6. Run the tests

```sh
cargo test -p cadcraft-arch -p cadcraft-arch3d -p cadcraft-render3d
cargo test -p cadcraft-ui-egui --test guide_sections     # replays the 36 guide sections
```

GPU tests skip themselves when there is no compute device. Each phase's acceptance checks are
scripts under [`tests/acceptance`](../../tests/acceptance); some need the desktop app's window.

## Where next

- [User guide](USER-GUIDE.md): every part of arch3d in prose.
- [Design log](DESIGN.md): why things are the way they are, and what is still open.
- [How it is built](HOW-IT-IS-BUILT.md): the model swarm and upstream syncs.
