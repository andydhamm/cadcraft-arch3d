# Fixtures of phase 38

`old-drawings.json` holds the SHA-256 of what seven houses without wall types of their own come out as: the drawing (`dxf`),
that drawing opened and saved again (`again`), the plan (`svg`), the 3D model (`glb`) and the IFC file without the time in
its head (`ifc`). The program without the phase wrote them (arch3d with its roof framing, a6dee3da), with

```sh
CADCRAFT_CLI=<that program> python3 tests/acceptance/phase-38/10_old_drawings.py --write
```

The check refuses to write them with a program that has wall types.
