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

Phase 40, item B7, re-writes the `craftsman` and `modern` entries only, and only after the
scripts of both were changed (window boxes under the craftsman's two `w0` windows, a corner
window joining the modern house's two ground-floor windows at `[14, 0]`). Before that change,
with the scripts as they stood at the end of B6, `10_old_drawings.py` passed on this branch:
the old scripts still gave the old digests, `craftsman` `dxf` 8860719c454602d78b8ea371071bbb6bafd55bc8f3a5cfbab8f5d4e280810641,
`glb` a83465068a0f8daf783b21165b43c313f3d4847c0ca43046e5b2766574845b20, `ifc`
d2ce1c40bceb8411dd5450bd3be888cb3a954bc4022380eeff3257449a69a57a, `svg`
a0c2f8bbfbe5adbbf591d0b35cf537bf1b12c9b8dfcfb6ab54833a2470942a4f, `again`
2c6c2029f1ddca7352dab7bcb9c3c8bd462e762b518bf9b376e6a350f3c25d4f; `modern` `dxf`
9f74a59cb2e74e798ae13cab9030046500dfb0d0ead6c31447b275401fe55f0d, `glb`
c3dde264e8984cf7ff86c30e4274277612e17ca38dd393835d19163271826d4d, `ifc`
0a7ca863f7a400da332a2bbe0b1ef02cb0c022348bde3e6a24bf30d11ed06797, `svg`
4f4838bcc020d14bf849e2cadffc227406d0938105c82818fffa36d14e6aa3d4, `again`
b33f99ca22a214ba87cef743ad21f77fa30cfd28e1bd5df3bbd8952c64fa554a. The entries were then
written again from the changed scripts, with the same `one()` of `10_old_drawings.py`: `craftsman`
`dxf` 3afce944b85c0d87d3b56f0470b1e33e684e6a47145034a87a032cc2c28008ff, `glb`
78317fd5ea95d61a998075a0c3ad86b4d981eee5e4e660e3a03d30fa95d38087, `ifc`
2216fbe863120cddb883e62671d45fa024cdf4db28d7525538f70b4af60c807c, `svg`
660296be03aaca1e86fab757bdbd82969259b9152d0e5219b4f38313ab91d5c1, `again`
32b6d540d1c07882bde3768039736f25abc4eb5c7733d82991b5460e156c005d; `modern` `dxf`
f528cbd539f073b8019688f5c95c796a3a4422e10f3d50c2e81665e579ae72ee, `glb`
d3e53c9a756f455b5f8d25d256cbe3dd4d358d1cddb72a23aa19c1a976947d68, `ifc`
db335641791bbac826ebc6f9a9229ec4ce3ad161c96865dbe251a94f8f07902b, `svg`
1d0f70afc15a927f2900028a53fcf0c26d118598037fd4e80fc3230b12ee15e5, `again`
e38ccd549d5c95c17efd0f5a1b9279ba434b0d6fc4274740c44c17cd092e29d4. Every other house stays
as the version before made it.
