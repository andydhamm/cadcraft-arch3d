# arch3d build status

Updated 2026-12-17 15:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 31 of 31: Doors, windows and cabinets know what they are — 19 of 33 segments merged · 2 of 15 acceptance checks**

18,892 workspace tests passing at the last merge · 2093 segments merged in all · 0 of 18 seats working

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
| 31 | Doors, windows and cabinets know what they are | building | 2 / 15 | 9.0 h so far · expected done Dec 17 20:36–Dec 18 10:31 UTC |

## Phase 31 segments

19 merged, 9 queued, 2 merging, 2 gate, 1 replaced, 1 working

| Segment | What | State | Seat |
|---|---|---|---|
| `p31-plan-symbols-from-type` | Plan symbols from the type: dual swing, pairs, casements | merging | qwen4-ws5 |
| `p31-cmd-type-params` | door, window and garagedoor take types, marks and labels | gate | qwen4-ws5 |
| `p31-opening-edit-types` | opening.edit changes types, marks and labels | merging | qwen4-ws1 |
| `p31-inspect-types` | Inspect reports type fields, marks, panes and leaf boxes | gate | qwen4-ws1 |
| `p31-window-sashes` | Window sashes: frames, meeting rails and stiles, mullions | working | tturbo-mac |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 17 14:36 | `harden-p29-paint-texture-once` | refused | 18,941 pass | darwin-ws3 |
| Dec 17 14:04 | `p31-plan-symbols-from-type` | refused | 18,897 pass | darwin-ws3 |
| Dec 17 13:40 | `upstream-sync-c58ab5293` | merged | 18,892 pass | claude-sonnet-b |
| Dec 17 13:13 | `harden-p31-part-names-probe` | merged | 18,802 pass | qwen4-ws1 |
| Dec 17 13:13 | `p31-garage-sections` | merged | 18,802 pass | qwen4-ws5 |
| Dec 17 13:13 | `p31-ifc-operation` | merged | 18,802 pass | claude-sonnet-a |
| Dec 17 13:13 | `p31-load-migration` | merged | 18,802 pass | claude-sonnet-b |
| Dec 17 13:13 | `p31-door-leaves-3d` | merged | 18,802 pass | qwen4-ws1 |
| Dec 17 12:43 | `p31-plan-symbols-from-type` | refused | 18,787 pass | claude-sonnet-b |
| Dec 17 12:16 | `harden-p19-cameras-2` | merged | 18,782 pass | qwen4-ws1 |
| Dec 17 12:16 | `harden-p24-guide-23-sun-and-lighting` | merged | 18,782 pass | qwen4-ws5 |
| Dec 17 12:16 | `harden-p30-fix-library-add-cabinet-panic` | merged | 18,782 pass | tturbo-mac |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| bonsai-ws5 | bonsai2-27b | held | 396 |
| claude-sonnet-a | sonnet | held | 294 |
| claude-sonnet-b | sonnet | held | 304 |
| claude-sonnet-c | sonnet | held | 201 |
| claude-sonnet-d | sonnet | held | 232 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 2049 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | down | 189 |
| mai-flash-b | mai-code-1.1-flash | down | 143 |
| mai-flash-esc | mai-code-1.1-flash | down | 221 |
| qwen4-ws1 | qwen4 | gate | 349 |
| qwen4-ws5 | qwen4 | gate | 95 |
| tturbo-mac | tturbo-ultraheretic | agent | 1663 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 1101 |
