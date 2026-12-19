# arch3d build status

Updated 2026-12-19 03:30 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 31 of 31: Doors, windows and cabinets know what they are — 54 of 57 segments merged · 12 of 15 acceptance checks**

19,550 workspace tests passing at the last merge · 2173 segments merged in all · 0 of 19 seats working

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
| 31 | Doors, windows and cabinets know what they are | building | 12 / 15 | 45.5 h so far · expected done Dec 19 07:37–Dec 19 09:56 UTC |

## Phase 31 segments

54 merged, 3 replaced, 1 abandoned, 1 working, 1 merging, 1 gate

| Segment | What | State | Seat |
|---|---|---|---|
| `p31-fix-projecting-built` | The 3D model builds bay, box and bow windows with projecting::projecting_meshes | working | qwen4-ws1 |
| `p31-fix-half-glazed-glass` | A half-glazed door's glass is in its upper half only | merging | qwen4-ws2 |
| `p31-fix-guide-35-replay-settles` | Guide 35 replays clean through the UI driver without its picture steps | gate | qwen4-ws2 |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 19 02:59 | `harden-p31-fix-panelled-leaf-built` | merged | 19,550 pass | qwen4-ws5 |
| Dec 19 02:25 | `harden-p31-fix-guide-35-schedule-type` | merged | 19,544 pass | qwen4-ws5 |
| Dec 19 02:02 | `p31-fix-bay-panes-match-glass` | merged | 19,533 pass | qwen4-ws5 |
| Dec 19 01:31 | `p31-fix-panelled-leaf-built` | merged | 19,532 pass | qwen4-ws5 |
| Dec 19 01:31 | `p31-fix-guide-35-schedule-type` | merged | 19,532 pass | qwen4-ws2 |
| Dec 18 23:36 | `harden-p30-guide-allow-sections` | merged | 19,529 pass | tturbo-mac |
| Dec 18 23:36 | `harden-p31-arch3d-rules-from-type` | merged | 19,529 pass | darwin-ws3 |
| Dec 18 23:01 | `p31-fix-one-mark-label` | merged | 19,521 pass | qwen4-ws1 |
| Dec 18 22:27 | `p31-fix-one-mark-label` | refused | 19,520 pass | tturbo-mac |
| Dec 18 21:46 | `p31-fix-one-mark-label` | refused | 19,521 pass | qwen4-ws1 |
| Dec 18 21:09 | `harden-p30-guide-31-hardware` | merged | 19,519 pass | tturbo-mac |
| Dec 18 21:09 | `harden-p24-guide-18-terrain-and-site` | merged | 19,519 pass | tturbo-mac |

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
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | down | 2151 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | held | 189 |
| mai-flash-b | mai-code-1.1-flash | held | 143 |
| mai-flash-esc | mai-code-1.1-flash | held | 221 |
| qwen4-ws1 | qwen4 | agent | 467 |
| qwen4-ws2 | qwen4 | gate | 99 |
| qwen4-ws5 | qwen4 | gate | 230 |
| tturbo-mac | tturbo-ultraheretic | gate | 1729 |
| tturbo-mac2 | tturbo-ultraheretic | held | 1121 |
