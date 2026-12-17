# Drawings saved at the end of phase 30

Phase 31 gives doors and windows typed fields in place of their style names. A drawing saved before that must still
open, and its doors and windows must be drawn as the one style-to-type table says. These two drawings were saved by
`cadcraft-cli` built at the end of phase 30 (`18e5863d4`, the phase 30 checkpoint plus the elevation swing-line fix),
before any phase 31 change.

| File | What it holds | Made with |
|---|---|---|
| `phase-30-showcase.dxf.gz` | The bilevel showcase house with its plan views, drawing set and cameras: 16 openings (hinged and shower doors, slider windows, niches). Gzipped: 35.6 MB as DXF. | `cadcraft-cli run --metric --commands docs/arch3d/showcase/bilevel.json --commands docs/arch3d/showcase/phase-20-showcase.json --commands docs/arch3d/showcase/phase-21-showcase.json --commands docs/arch3d/showcase/phase-22-showcase.json --save phase-30-showcase.dxf` |
| `phase-30-every-style.dxf` | Every phase 30 door style except shower (which needs a glass wall; the showcase has two), the wide forms marked `hinged double`, `pocket double` and `bifold double`, both garage door styles, an exterior and interior hinged door, every window style, and one window with no style given: 22 openings. | `cadcraft-cli run --metric --commands tests/fixtures/phase-30/every-style.json --save phase-30-every-style.dxf` |

Unzip the showcase before opening it (`gunzip -k`, or Python's `gzip` module into a temporary file). Both reopen with
the same openings as the replay that saved them (`arch.inspect {"openings": true}`, compared by id, kind, style and
width).

SHA-256: `phase-30-showcase.dxf.gz` cdb1df9fad4006f051f75df487c5f2aa633f4f365b0ee454eca11e3b8c4acb3f (the DXF inside
1aad6ca79561c49085792652890dbcb64efb3a72ae242749a94bfb07c4c48201); `phase-30-every-style.dxf`
629d5e06bf24ae05b1d1c1506b528c256edbdd8de604bdd9c0c6d5ef76dafdf7.
