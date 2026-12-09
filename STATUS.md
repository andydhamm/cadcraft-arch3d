# arch3d build status

Updated 2026-12-09 21:15 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 25 of 25: Every tool works with the mouse — 4 of 53 segments merged · 0 of 7 acceptance checks**

15,496 workspace tests passing at the last merge · 1670 segments merged in all · 0 of 15 seats working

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
| 25 | Every tool works with the mouse | building | 0 / 7 | 5.0 h so far · expected done Dec 11 17:47–Dec 14 15:10 UTC |

## Phase 25 segments

35 queued, 8 working, 5 merging, 4 merged, 1 gate

| Segment | What | State | Seat |
|---|---|---|---|
| `p25-tool-foundation` | Foundation works from a click | merging | claude-sonnet-d |
| `p25-tool-roofplane` | Roof Plane works from clicks | merging | claude-sonnet-a |
| `p25-tool-soffit` | Soffit works from two clicks along a wall | working | tturbo-mac |
| `p25-tool-split-wall` | Split Wall works from a click on a wall | merging | claude-sonnet-c |
| `p25-tool-room-label` | Room Label works from a click in a room | working | claude-sonnet-b |
| `p25-tool-room-moldings` | Room Moldings works from a click in a room | working | bonsai-ws5 |
| `p25-tool-countertop` | Countertop works from a click on a cabinet run | merging | claude-sonnet-d |
| `p25-tool-backsplash` | Backsplash works from a click on a counter | working | claude-sonnet-a |
| `p25-tool-cabinet-fill` | Fill Cabinet Run works from a click on a wall | working | mai-flash |
| `p25-tool-outlet-switch` | Outlet and Switch place a device at each click on a wall | working | claude-sonnet-c |
| `p25-tool-lightfixture` | Light Fixture places a light at each click | working | claude-sonnet-d |
| `p25-edit-opening-on-selection` | Edit Opening works on the selected door or window | merging | mai-flash |
| `p25-furnishing-moves-in-plan` | A furnishing is selected by a click and moved with the Move tool | gate | mai-flash-b |
| `p25-project-information` | Project Information sets the name and date the title block shows | working | mai-flash-esc |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 09 20:39 | `p25-material-painter-tool` | refused | 15,500 pass | darwin-ws3 |
| Dec 09 19:52 | `p25-tool-niche` | merged | 15,496 pass | claude-sonnet-b |
| Dec 09 18:38 | `p25-tool-foundation` | refused | 0 pass | claude-sonnet-d |
| Dec 09 18:38 | `p25-tool-level` | merged | 15,493 pass | claude-sonnet-c |
| Dec 09 18:38 | `p25-tool-roofauto` | merged | 15,493 pass | claude-sonnet-b |
| Dec 09 18:00 | `p25-tool-tray` | merged | 15,486 pass | tturbo-mac |
| Dec 09 16:51 | `harden-p24x-view3d-fit-frames-the-new-scene` | merged | 15,483 pass | tturbo-mac |
| Dec 09 15:49 | `p24y-guide-15-materials-and-finishes` | merged | 15,479 pass | claude-sonnet-c |
| Dec 09 15:37 | `harden-p24-view3d-first-fit` | merged | 15,479 pass | bonsai-b |
| Dec 09 15:03 | `p24x-view3d-fit-frames-the-new-scene` | merged | 15,473 pass | mai-flash-b |
| Dec 09 14:25 | `harden-p24-guide-01-by-clicking` | merged | 15,470 pass | bonsai-b |
| Dec 09 14:25 | `p24x-guide-11-decks-and-railings` | merged | 15,470 pass | mai-flash-esc |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | gate | 1585 |
| bonsai-b | bonsai2-27b | agent | 1516 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | agent | 220 |
| claude-sonnet-b | sonnet | agent | 221 |
| claude-sonnet-c | sonnet | agent | 149 |
| claude-sonnet-d | sonnet | agent | 155 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | agent | 1585 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 152 |
| mai-flash-b | mai-code-1.1-flash | gate | 109 |
| mai-flash-esc | mai-code-1.1-flash | agent | 187 |
| tturbo-mac | tturbo-ultraheretic | agent | 1413 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 829 |
