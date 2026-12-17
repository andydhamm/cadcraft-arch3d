# arch3d build status

Updated 2026-12-17 10:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 31 of 31: Doors, windows and cabinets know what they are — 8 of 32 segments merged · 1 of 15 acceptance checks**

18,726 workspace tests passing at the last merge · 2077 segments merged in all · 0 of 17 seats working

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
| 31 | Doors, windows and cabinets know what they are | building | 1 / 15 | 4.0 h so far · expected done Dec 17 21:02–Dec 18 15:34 UTC |

## Phase 31 segments

14 queued, 8 merged, 5 merging, 3 gate, 2 working, 1 replaced

| Segment | What | State | Seat |
|---|---|---|---|
| `upstream-sync-c58ab5293` | merge upstream upstream/main up to c58ab5293 (2 commits) | merging | claude-sonnet-b |
| `p31-marks` | Marks: D/W codes read back exactly | gate | claude-sonnet-c |
| `p31-load-migration` | Old drawings get their types through the table, unknown names become labels | merging | claude-sonnet-b |
| `p31-arch-rules-from-type` | Placement rules, double doors, hardware and detection read the type | gate | claude-sonnet-d |
| `p31-arch3d-rules-from-type` | 3D glass, leaves, fixed doors and hardware read the type; panes and leaf boxes | merging | claude-sonnet-a |
| `p31-elevation-from-type` | Elevation swing lines from the type | working | qwen4-ws1 |
| `p31-plan-symbols-from-type` | Plan symbols from the type: dual swing, pairs, casements | gate | claude-sonnet-b |
| `p31-ifc-operation` | IFC door operation and window partitioning from the type | working | claude-sonnet-a |
| `p31-sink-base` | Placing a sink makes a sink base; cabinets report their codes | merging | claude-sonnet-b |
| `p31-part-names-owner` | Incremental owner and sort rank of the new opening parts | merging | claude-sonnet-c |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 17 09:13 | `p31-marks` | refused | 0 pass | claude-sonnet-d |
| Dec 17 09:13 | `harden-p30-fix-material-record-hex` | merged | 18,726 pass | tturbo-mac |
| Dec 17 09:13 | `harden-p30-guide-30-electrical-plates` | merged | 18,726 pass | qwen4-ws1 |
| Dec 17 09:13 | `p31-leaf-construction` | merged | 18,726 pass | claude-sonnet-a |
| Dec 17 09:13 | `p31-style-table` | merged | 18,726 pass | claude-sonnet-c |
| Dec 17 08:41 | `p31-part-names-io` | merged | 18,692 pass | claude-sonnet-c |
| Dec 17 08:41 | `p31-part-names-render3d` | merged | 18,692 pass | claude-sonnet-a |
| Dec 17 07:58 | `harden-p23-arch-context-menu` | merged | 18,688 pass | qwen4-ws1 |
| Dec 17 07:58 | `p31-cabinet-codes` | merged | 18,688 pass | claude-sonnet-d |
| Dec 17 07:58 | `p31-part-names-probe` | merged | 18,688 pass | claude-sonnet-a |
| Dec 17 07:58 | `p31-opening-types` | merged | 18,688 pass | claude-sonnet-c |
| Dec 17 07:58 | `harden-p30-fix-icons-strip-light-and-round-shrubs` | merged | 18,688 pass | tturbo-mac |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| bonsai-ws5 | bonsai2-27b | held | 396 |
| claude-sonnet-a | sonnet | agent | 293 |
| claude-sonnet-b | sonnet | gate | 303 |
| claude-sonnet-c | sonnet | gate | 200 |
| claude-sonnet-d | sonnet | gate | 230 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 2034 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | down | 189 |
| mai-flash-b | mai-code-1.1-flash | down | 143 |
| mai-flash-esc | mai-code-1.1-flash | down | 221 |
| qwen4-ws1 | qwen4 | agent | 321 |
| tturbo-mac | tturbo-ultraheretic | agent | 1659 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 1088 |
