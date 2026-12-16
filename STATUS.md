# arch3d build status

Updated 2026-12-16 16:30 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 30 of 30: The catalogs: real pictures, real choices, your own items — 56 of 70 segments merged · 2 of 12 acceptance checks**

18,263 workspace tests passing at the last merge · 2019 segments merged in all · 0 of 17 seats working

## Phases

| # | Phase | Status | Acceptance checks | Time |
|---|---|---|---|---|
| 0 | Survey | done | — | 0.2 h |
| 1 | Walls and joins | done | 9 / 9 | 31.0 h |
| 2 | Openings | done | 9 / 9 | 15.8 h |
| 3 | Rooms, floors, ceilings and levels | done | 9 / 9 | 56.2 h |
| 4 | Automatic roofs | done | 11 / 11 | 52.1 h |
| 5 | Stairs, railings and decks | done | 9 / 9 | 16.1 h |
| 6 | The 3D view, properly | done | 9 / 9 | 12.1 h |
| 7 | Generated elevations and sections | done | 9 / 9 | 8.2 h |
| 8 | Recognition from plain DXF | done | 10 / 10 | 16.6 h |
| 9 | Terrain and site | done | 12 / 12 | 19.4 h |
| 10 | Lighting, light fixtures and final renders | done | 11 / 11 | 14.2 h |
| 11 | Ray-traced Finalize Render | done | 13 / 13 | 15.5 h |
| 12 | Exports and interoperability | done | 15 / 15 | 15.2 h |
| 13 | Polish | done | 13 / 13 | 29.0 h |
| 14 | The library | done | 13 / 13 | 36.9 h |
| 15 | Electrical, technical illustration and the showcase house | done | 14 / 14 | 115.8 h |
| 16 | Ceilings and foundations | done | 20 / 20 | 63.2 h |
| 17 | Stairs, decks, railings and openings in detail | done | 14 / 14 | 49.6 h |
| 18 | Interior finish, kitchen and bath | done | 20 / 20 | 733.6 h |
| 19 | Light, sky and cameras | done | 17 / 17 | 118.1 h |
| 20 | Plan views and dimensions | done | 13 / 13 | 54.9 h |
| 21 | Schedules, elevations and sheets | done | 13 / 13 | 105.8 h |
| 22 | Photoreal stills | done | 15 / 15 | 38.1 h |
| 23 | Home Design workspace | done | 9 / 9 | 30.5 h |
| 24 | The first plan, fixed, and a scripted user guide | done | 5 / 5 | 10.6 h |
| 25 | Every tool works with the mouse | done | 7 / 7 | 24.0 h |
| 26 | No typed choices, and every picture shows its subject | done | 8 / 8 | 12.9 h |
| 27 | The guide tells the truth | done | 6 / 6 | 16.7 h |
| 28 | Drag to move | done | 6 / 6 | 21.3 h |
| 29 | Every picture shows its subject | done | 13 / 13 | 65.8 h |
| 30 | The catalogs: real pictures, real choices, your own items | building | 2 / 12 | 76.1 h so far · expected done Dec 17 11:42–Dec 19 04:35 UTC |

## Phase 30 segments

56 merged, 7 merging, 4 gate, 3 working, 1 replaced

| Segment | What | State | Seat |
|---|---|---|---|
| `p30-fix-library-add-cabinet-panic` | library.add of a cabinet or fixture panics: stored positions are Vec2 objects, not arrays | merging | mai-flash |
| `p30-fix-material-record-hex` | Library records and library.edit replies spell a material's colours #rrggbb (contract item 2) | merging | claude-sonnet-b |
| `p30-fix-switch-plate-faces` | Switch plates build a toggle lever or a decorator rocker; 240v and single low-voltage outlets build their face | merging | claude-sonnet-a |
| `p30-fix-door-hardware-ids` | Door hardware items use the contract ids hardware:door-<function>-<handle> and hardware:door-entry-handleset | gate | claude-sonnet-c |
| `p30-fix-door-hardware-on-the-leaf` | Door hardware: every box is built (not collapsed by material) and sits on the leaf as built, so a probe at handleAt/deadboltAt/hingesAt finds 'hardware' | merging | claude-sonnet-d |
| `p30-fix-paint-hardware-pull` | paint.object with a hardware pull or knob item swaps the cabinet pull | merging | tturbo-mac |
| `p30-fix-lamp-copy-light-travels` | A lamp model's copy places a lit lamp; stock lamp models stay dark | working | claude-sonnet-a |
| `p30-fix-library-edit-light-kind` | Edit Library Item refuses a light kind other than point or spot | merging | claude-sonnet-b |
| `p30-fix-mechanical-meshes-placed` | Mechanical equipment is built where it stands, at its elevation, filling its box | gate | claude-sonnet-d |
| `p30-fix-edit-combo-ports` | library.edit refuses ports on a combination-plate copy: it reads the plate style, not the device kind | merging | tturbo-mac |
| `p30-fix-copy-size-places-casework` | A resized fixture or cabinet copy places at the stock size: run_place drops the copy's size | gate | darwin-ws3 |
| `p30-fix-installed-defaults-reload` | An installed package's top-level licence and source still apply after the library reloads | working | claude-sonnet-b |
| `p30-fix-door-schedule-hardware-column` | A door schedule placed with the Schedule tool shows the Hardware column when a door has hardware | gate | tturbo-mac |
| `p30-fix-guide-29-keep-built-in-tile` | Guide section 29 leaves the built-in tile on the floor and paints its own tile pattern on a wall | working | tturbo-mac2 |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 16 15:41 | `harden-p30-lamp-copy-light-edit` | refused | 0 pass | qwen4-ws5 |
| Dec 16 14:33 | `harden-p30-arch3d-tile-pattern` | merged | 18,263 pass | qwen4-ws1 |
| Dec 16 13:59 | `harden-p30-guide-33-plumbing-mechanical` | merged | 18,249 pass | qwen4-ws1 |
| Dec 16 13:59 | `harden-p30-builtin-materials` | merged | 18,249 pass | tturbo-mac2 |
| Dec 16 13:59 | `harden-p30-guide-32b-lamp-and-lit-room` | merged | 18,249 pass | qwen4-ws1 |
| Dec 16 13:59 | `p30-guide-require-sections` | merged | 18,249 pass | claude-sonnet-b |
| Dec 16 13:39 | `harden-p18-shower-niche-1` | merged | 18,231 pass | qwen4-ws1 |
| Dec 16 13:18 | `harden-p27-lit-from-inside` | merged | 18,207 pass | qwen4-ws1 |
| Dec 16 12:51 | `p30-guide-33-plumbing-mechanical` | merged | 18,202 pass | claude-sonnet-d |
| Dec 16 12:33 | `harden-p30-render-io-devices` | merged | 18,201 pass | tturbo-mac2 |
| Dec 16 12:12 | `harden-p30-docs-user-guide` | merged | 18,191 pass | qwen4-ws1 |
| Dec 16 11:46 | `p30-guide-33-plumbing-mechanical` | refused | 18,167 pass | claude-sonnet-b |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| bonsai-ws5 | bonsai2-27b | held | 396 |
| claude-sonnet-a | sonnet | agent | 284 |
| claude-sonnet-b | sonnet | agent | 295 |
| claude-sonnet-c | sonnet | gate | 194 |
| claude-sonnet-d | sonnet | gate | 225 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 1997 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | idle | 189 |
| mai-flash-b | mai-code-1.1-flash | idle | 143 |
| mai-flash-esc | mai-code-1.1-flash | idle | 221 |
| qwen4-ws1 | qwen4 | gate | 261 |
| tturbo-mac | tturbo-ultraheretic | gate | 1640 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 1069 |
