# Fixtures of phase 38

`old-drawings.json` holds the SHA-256 of what seven houses without wall types of their own come out as: the drawing (`dxf`),
that drawing opened and saved again (`again`), the plan (`svg`), the 3D model (`glb`) and the IFC file without the time in
its head (`ifc`). The program without the phase wrote them (arch3d with its roof framing, a6dee3da), with

```sh
CADCRAFT_CLI=<that program> python3 tests/acceptance/phase-38/10_old_drawings.py --write
```

In the drawing files (`dxf`, `again`) every real number is rounded to 6 decimals before the digest is made, and -0 counts as 0;
names, handles, layers, order, whole numbers and text are taken as they are. The last digits of a computed place can depend on the
mathematics library of the machine. The house in such a file is JSON in lines cut to length, and those are put together first.
The other files are taken to the byte. All digests were written again with the same program when this rounding came in; those of
`svg`, `glb` and `ifc` came out as they were.

The check refuses to write them with a program that has wall types.

Phase 40, item B3, re-wrote the `showcase` entry only: its hip roof is the one house here with
gutters, and its gutters now meet on the mitre at the outside corners. `glb` and `ifc` change in
the gutter geometry itself (one gutter face set in the IFC). `svg` has 36 strokes fewer: in the
elevations the gutter's lines run from corner to corner and the short lines of its open ends are
gone. `dxf` and `again` hold the same views. Every other house is as the version before made it.
