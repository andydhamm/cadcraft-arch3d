# arch3d build status

Updated 2026-12-17 08:30 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 31 of 31: Doors, windows and cabinets know what they are — 4 of 32 segments merged · 1 of 15 acceptance checks**

18,688 workspace tests passing at the last merge · 2071 segments merged in all · 0 of 17 seats working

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
| 30 | The catalogs: real pictures, real choices, your own items | done | 12 / 12 | 86.2 h |
| 31 | Doors, windows and cabinets know what they are | building | 1 / 15 | 2.5 h so far · expected done Dec 18 00:11–Dec 19 17:25 UTC |

## Phase 31 segments

20 queued, 4 merged, 4 merging, 2 gate, 2 working, 1 replaced

| Segment | What | State | Seat |
|---|---|---|---|
| `upstream-sync-c58ab5293` | merge upstream upstream/main up to c58ab5293 (2 commits) | merging | claude-sonnet-b |
| `p31-style-table` | One exact table from style names to types | merging | claude-sonnet-c |
| `p31-marks` | Marks: D/W codes read back exactly | gate | claude-sonnet-d |
| `p31-leaf-construction` | Door leaves built as slab, panelled, glazed, half-glazed | gate | claude-sonnet-a |
| `p31-sink-base` | Placing a sink makes a sink base; cabinets report their codes | working | claude-sonnet-b |
| `p31-part-names-owner` | Incremental owner and sort rank of the new opening parts | working | claude-sonnet-c |
| `p31-part-names-render3d` | render3d colours the new opening parts and finishes the bay roof | merging | claude-sonnet-a |
| `p31-part-names-io` | GLB and OBJ finish the bay roof like the house roof | merging | claude-sonnet-c |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 17 07:58 | `harden-p23-arch-context-menu` | merged | 18,688 pass | qwen4-ws1 |
| Dec 17 07:58 | `p31-cabinet-codes` | merged | 18,688 pass | claude-sonnet-d |
| Dec 17 07:58 | `p31-part-names-probe` | merged | 18,688 pass | claude-sonnet-a |
| Dec 17 07:58 | `p31-opening-types` | merged | 18,688 pass | claude-sonnet-c |
| Dec 17 07:58 | `harden-p30-fix-icons-strip-light-and-round-shrubs` | merged | 18,688 pass | tturbo-mac |
| Dec 17 07:14 | `harden-p29-paint-texture-once` | refused | 18,699 pass | darwin-ws3 |
| Dec 17 05:58 | `upstream-sync-d522c39e9` | merged | 18,659 pass | claude-sonnet-b |
| Dec 17 05:28 | `harden-p30-guide-32a-ceiling-fixtures` | merged | 18,651 pass | tturbo-mac |
| Dec 17 05:00 | `harden-p30-fix-library-edit-light-kind` | merged | 18,643 pass | qwen4-ws1 |
| Dec 17 05:00 | `harden-p19-strip-model-1` | merged | 18,643 pass | qwen4-ws1 |
| Dec 17 04:30 | `harden-p30-fix-mechanical-meshes-placed` | merged | 18,614 pass | darwin-ws3 |
| Dec 17 04:30 | `harden-p29-guide-picture-rules` | merged | 18,614 pass | qwen4-ws5 |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| bonsai-ws5 | bonsai2-27b | held | 396 |
| claude-sonnet-a | sonnet | gate | 291 |
| claude-sonnet-b | sonnet | agent | 301 |
| claude-sonnet-c | sonnet | agent | 199 |
| claude-sonnet-d | sonnet | gate | 229 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 2030 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | down | 189 |
| mai-flash-b | mai-code-1.1-flash | down | 143 |
| mai-flash-esc | mai-code-1.1-flash | down | 221 |
| qwen4-ws1 | qwen4 | gate | 316 |
| tturbo-mac | tturbo-ultraheretic | gate | 1656 |
| tturbo-mac2 | tturbo-ultraheretic | gate | 1085 |
