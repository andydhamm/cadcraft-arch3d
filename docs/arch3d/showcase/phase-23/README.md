# Phase 23 demo — Home Design

`../phase-23-demo.json` is a UI script (the format of `tests/acceptance/phase-23/p23lib.inc`) that walks the Home Design workspace from a fresh profile: the start page, New Home Plan, four walls drawn with clicks on the plan, a door and a window started from their Architecture tool-set tools and placed with clicks, a sofa from the Library, an automatic roof, the Drafting workspace and back. The 3D view follows each step. Its `web` key holds a second script, the same first screen on the web host.

No PNGs or recording are committed. The operator renders them on the GPU host.

## Check without rendering

```
cargo test -p cadcraft-ui-egui --test home_design_demo
```

`home_design_demo_script_runs_clean` runs both scripts without drawing, asserts every step is ok, that the final drawing has 4 walls, 1 door, 1 window, a roof and one furnishing, and that the 3D view shows the drawing's revision after each step.

## Produce the shots

```
CADCRAFT_DEMO_SHOTS=/tmp/p23-shots cargo test -p cadcraft-ui-egui --test home_design_demo
```

The same test renders with wgpu and writes these 1600 x 900 PNGs into the directory:

| File | Shows |
|---|---|
| `01-start-page.png` | the fresh profile: Home Design with the start page |
| `02-new-home-plan.png` | New Home Plan: empty plan, empty 3D view, wall tool active |
| `03-four-walls.png` | four walls drawn by clicks; the 3D view shows the house |
| `04-door.png` | a door placed from the Door tool |
| `05-window.png` | a window placed from the Window tool |
| `06-sofa.png` | a sofa placed from the Library |
| `07-roof.png` | the automatic roof |
| `08-drafting.png` | the Drafting workspace |
| `09-home-design-again.png` | back in Home Design, layout and drawing kept |
| `10-web-start-page.png` | the first screen on the web host |

To record the demo, start `cargo run --release -p cadcraft` and repeat the steps by hand while recording the screen.
