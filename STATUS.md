# arch3d build status

Updated 2026-12-17 23:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 31 of 31: Doors, windows and cabinets know what they are — 29 of 34 segments merged · 3 of 15 acceptance checks**

19,131 workspace tests passing at the last merge · 2118 segments merged in all · 0 of 19 seats working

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
| 31 | Doors, windows and cabinets know what they are | building | 3 / 15 | 17.0 h so far · expected done Dec 18 01:31–Dec 18 16:30 UTC |

## Phase 31 segments

29 merged, 2 replaced, 2 merging, 2 queued, 1 working

| Segment | What | State | Seat |
|---|---|---|---|
| `p31-projecting-3d` | Bay, box and bow windows stand out with seat, head board, sill and roof | merging | qwen4-ws1 |
| `p31-icons-from-geometry` | Icons drawn from the new geometry; marks keep only operation lines | merging | qwen4-ws2 |
| `p31-library-types` | The library offers types; items carry their fields and marks | working | tturbo-mac |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 17 21:58 | `p31-ui-types` | merged | 19,131 pass | qwen4-ws2 |
| Dec 17 21:58 | `p31-window-sashes` | merged | 19,131 pass | qwen4-ws1 |
| Dec 17 21:24 | `p31-plan-tag-mark` | merged | 19,119 pass | qwen4-ws5 |
| Dec 17 20:31 | `harden-p30-paint-electrical` | merged | 19,116 pass | qwen4-ws5 |
| Dec 17 20:00 | `harden-p31-part-names-io` | merged | 19,105 pass | qwen4-ws5 |
| Dec 17 19:34 | `harden-p31-part-names-render3d` | merged | 19,098 pass | qwen4-ws5 |
| Dec 17 19:34 | `harden-p31-marks` | merged | 19,098 pass | tturbo-mac2 |
| Dec 17 19:34 | `p31-cmd-type-params-defaults` | merged | 19,098 pass | qwen4-ws1 |
| Dec 17 19:08 | `upstream-sync-4a6cf5f52` | merged | 19,056 pass | qwen4-ws2 |
| Dec 17 18:39 | `p31-cmd-type-params-impl` | merged | 19,004 pass | qwen4-ws1 |
| Dec 17 17:52 | `harden-p30-library-copy-edit` | merged | 18,997 pass | tturbo-mac |
| Dec 17 17:52 | `harden-p31-schedule-type` | merged | 18,997 pass | qwen4-ws1 |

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
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | agent | 2077 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | down | 189 |
| mai-flash-b | mai-code-1.1-flash | down | 143 |
| mai-flash-esc | mai-code-1.1-flash | down | 221 |
| qwen4-ws1 | qwen4 | merging | 391 |
| qwen4-ws2 | qwen4 | gate | 34 |
| qwen4-ws5 | qwen4 | idle | 124 |
| tturbo-mac | tturbo-ultraheretic | agent | 1677 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 1118 |
