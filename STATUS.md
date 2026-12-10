# arch3d build status

Updated 2026-12-10 02:45 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 25 of 25: Every tool works with the mouse — 18 of 53 segments merged · 0 of 7 acceptance checks**

15,572 workspace tests passing at the last merge · 1689 segments merged in all · 0 of 15 seats working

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
| 18 | Interior finish, kitchen and bath | done | 20 / 20 | 96.7 h |
| 19 | Light, sky and cameras | done | 17 / 17 | 118.1 h |
| 20 | Plan views and dimensions | done | 13 / 13 | 54.9 h |
| 21 | Schedules, elevations and sheets | done | 13 / 13 | 105.8 h |
| 22 | Photoreal stills | done | 15 / 15 | 38.1 h |
| 23 | Home Design workspace | done | 9 / 9 | 30.5 h |
| 24 | The first plan, fixed, and a scripted user guide | done | 5 / 5 | 10.6 h |
| 25 | Every tool works with the mouse | building | 0 / 7 | 10.5 h so far · expected done Dec 10 19:05–Dec 11 16:53 UTC |

## Phase 25 segments

21 queued, 18 merged, 8 working, 5 merging, 1 gate

| Segment | What | State | Seat |
|---|---|---|---|
| `p25-tool-lightset` | Light Set works from a name and clicks on lights | merging | mai-flash-b |
| `p25-tool-site` | Site Location works from a click | working | mai-flash |
| `p25-tool-terrain` | Terrain works from a click | merging | claude-sonnet-d |
| `p25-tool-terrain-queries` | Contours and Cut and Fill run from a click | merging | claude-sonnet-b |
| `p25-tool-plant` | Plant places a plant at each click | merging | bonsai-ws5 |
| `p25-tool-dimauto` | Auto Exterior Dimensions runs from a click | working | claude-sonnet-c |
| `p25-tool-schedule` | Schedule works from a click and a placement point | merging | claude-sonnet-a |
| `p25-tool-elevation-section` | Elevation and Section work from clicks | gate | claude-sonnet-b |
| `p25-tool-camera` | Camera saves a camera from two clicks | working | claude-sonnet-a |
| `p25-tool-sheet` | Sheet works from a click | working | claude-sonnet-d |
| `p25-tool-sun` | Sun works from a click | working | mai-flash-b |
| `p25-tool-look` | Render Look and Backdrop work from a click | working | tturbo-mac |
| `p25-tool-archdetect` | Detect from Linework runs from a click and opens its review | working | bonsai-a |
| `p25-move-opening-by-click` | Move Opening moves a door or window to a clicked point | working | mai-flash-esc |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 10 02:07 | `harden-p25-tool-countertop` | merged | 15,572 pass | tturbo-mac |
| Dec 10 02:07 | `p25-tool-soffit` | merged | 15,572 pass | claude-sonnet-c |
| Dec 10 02:07 | `p25-tool-room-moldings` | merged | 15,572 pass | claude-sonnet-a |
| Dec 10 02:07 | `p25-tool-connection` | merged | 15,572 pass | mai-flash-b |
| Dec 10 00:53 | `harden-p25-tool-split-wall` | merged | 15,557 pass | bonsai-b |
| Dec 10 00:53 | `harden-p25-tool-roofplane` | merged | 15,557 pass | tturbo-mac |
| Dec 10 00:53 | `harden-p25-tool-roofauto` | merged | 15,557 pass | bonsai-b |
| Dec 10 00:53 | `p25-tool-outlet-switch` | merged | 15,557 pass | claude-sonnet-c |
| Dec 10 00:53 | `p25-tool-outlets-auto` | merged | 15,557 pass | claude-sonnet-b |
| Dec 10 00:53 | `p25-tool-lightfixture` | merged | 15,557 pass | claude-sonnet-d |
| Dec 09 23:37 | `harden-p25-tool-niche` | merged | 15,527 pass | tturbo-mac2 |
| Dec 09 23:37 | `p25-tool-cabinet-fill` | merged | 15,527 pass | mai-flash |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | agent | 1591 |
| bonsai-b | bonsai2-27b | agent | 1530 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | agent | 224 |
| claude-sonnet-b | sonnet | gate | 225 |
| claude-sonnet-c | sonnet | agent | 153 |
| claude-sonnet-d | sonnet | agent | 159 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | agent | 1602 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 154 |
| mai-flash-b | mai-code-1.1-flash | agent | 113 |
| mai-flash-esc | mai-code-1.1-flash | agent | 189 |
| tturbo-mac | tturbo-ultraheretic | agent | 1422 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 838 |
