# MCP Examples

These JSONL files are example sessions for agents using the CADCraft MCP server. Each file is a sequence of JSON-RPC 2.0 requests that can be replayed with `cadcraft-cli mcp --headless < FILE.jsonl` from the repository's root.

## Topics

- `01-walls-and-openings.jsonl`: Basic wall creation, doors, and windows.
- `02-rooms-roof-and-levels.jsonl`: Room detection, roof generation, and level management.
- `03-materials.jsonl`: Assigning finishes to walls, roofs, and floors.
- `04-kitchen-casework.jsonl`: Placing cabinets and fixtures in a kitchen.
- `05-build3d-and-render.jsonl`: Building the 3D scene, probing, and rendering.
- `06-exports.jsonl`: Exporting the model to IFC, OBJ, and glTF.
- `07-site-and-lights.jsonl`: Site location, terrain, plants, and lighting.
- `08-detect-a-plan.jsonl`: Detecting arch objects from a DXF plan.
- `09-library.jsonl`: Searching the library, placing three items, painting a room, and exporting a GLB.
- `10-electrical.jsonl`: An outlet and a switch on a wall, two lights wired to the switch, the circuit's brightness, auto-placed outlets, and the electrical inspection.
- `11-photoreal.jsonl`: Photoreal stills: a camera saved with the photoreal technique and a Panini lens, the look, the learned denoiser's status, and a tiny render.

## Replaying

To replay a session, run:

```sh
cadcraft-cli mcp --headless < docs/arch3d/mcp-examples/01-walls-and-openings.jsonl
```

Run it from the repository's root: the sessions write their files (such as `house.dxf`) into the current folder, and the detection example reads `examples/`.

A session confined with `--automation-read-root` and `--automation-write-root`, as an agent's should be, refuses the commands whose files the roots cannot check yet (`render`, `render.ladder`, `sunstudy`, `look`, `illuminance`, `terrain`, `lightfixture`, `lightfixture.edit`, `plant.species` and the `library` commands), so examples 07, 09, 10 and 11 stop partway there. The other seven run confined, for example `cadcraft-cli mcp --headless --automation-read-root . --automation-write-root .`.

## Tools Used

- `initialize`: Starts the session.
- `new_drawing`: Creates a new metric drawing.
- `execute`: Runs a command (e.g., `wall`, `door`, `roofauto`).
- `inspect_drawing`: Inspects the current drawing state.
- `render`: Renders the 3D view to a PNG.
- `save`: Saves the drawing to a DXF file.
