# arch3d build status

Updated 2026-12-18 09:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 31 of 31: Doors, windows and cabinets know what they are — 37 of 42 segments merged · 9 of 15 acceptance checks**

19,329 workspace tests passing at the last merge · 2136 segments merged in all · 0 of 19 seats working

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
| 31 | Doors, windows and cabinets know what they are | building | 9 / 15 | 27.0 h so far · expected done Dec 18 13:22–Dec 19 10:36 UTC |

## Phase 31 segments

37 merged, 3 replaced, 2 merging, 2 gate, 1 queued

| Segment | What | State | Seat |
|---|---|---|---|
| `p31-fix-inspect-parts` | arch.inspect panes and leafBoxes list every pane and leaf the 3D builds | merging | qwen4-ws2 |
| `p31-fix-library-icon-object` | library.icon draws a placed object; the hopper window item | merging | qwen4-ws1 |
| `p31-fix-tool-type-section` | Door/window/garage tools: Type section with a Mark field | gate | qwen4-ws1 |
| `upstream-sync-699add514` | merge upstream upstream/main up to 699add514 (39 commits) | gate | qwen4-ws2 |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 18 08:30 | `harden-p30-fix-window-icons-show-their-style` | merged | 19,329 pass | tturbo-mac |
| Dec 18 08:30 | `harden-p31-fix-inspect-types` | merged | 19,329 pass | darwin-ws3 |
| Dec 18 08:01 | `p31-fix-library-icon-object` | refused | 0 pass | qwen4-ws1 |
| Dec 18 08:01 | `harden-p31-guide-section-2` | merged | 19,320 pass | qwen4-ws5 |
| Dec 18 07:40 | `harden-p31-fix-marks-shared` | merged | 19,313 pass | qwen4-ws5 |
| Dec 18 06:58 | `harden-p31-window-sashes` | merged | 19,285 pass | qwen4-ws5 |
| Dec 18 06:27 | `p31-guide-section-2` | merged | 19,247 pass | qwen4-ws1 |
| Dec 18 06:06 | `p31-projecting-plan` | merged | 19,245 pass | qwen4-ws2 |
| Dec 18 05:01 | `harden-p31-cabinet-codes` | merged | 19,242 pass | tturbo-mac2 |
| Dec 18 05:01 | `harden-p31-library-types` | merged | 19,242 pass | tturbo-mac |
| Dec 18 04:30 | `p31-fix-marks-shared` | merged | 19,226 pass | tturbo-mac |
| Dec 18 04:03 | `p31-projecting-3d` | merged | 19,223 pass | qwen4-ws1 |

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
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 2103 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | down | 189 |
| mai-flash-b | mai-code-1.1-flash | down | 143 |
| mai-flash-esc | mai-code-1.1-flash | down | 221 |
| qwen4-ws1 | qwen4 | gate | 416 |
| qwen4-ws2 | qwen4 | gate | 67 |
| qwen4-ws5 | qwen4 | gate | 159 |
| tturbo-mac | tturbo-ultraheretic | agent | 1695 |
| tturbo-mac2 | tturbo-ultraheretic | down | 1121 |
