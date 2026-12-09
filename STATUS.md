# arch3d build status

Updated 2026-12-09 18:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 25 of 25: Every tool works with the mouse — 0 of 53 segments merged · 0 of 7 acceptance checks**

15,483 workspace tests passing at the last merge · 1666 segments merged in all · 0 of 15 seats working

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
| 25 | Every tool works with the mouse | building | 0 / 7 | 1.7 h so far · expected done Dec 10 02:20–Dec 31 00:01 UTC |

## Phase 25 segments

40 queued, 6 working, 4 gate, 3 merging

| Segment | What | State | Seat |
|---|---|---|---|
| `p25-tool-level` | Level and Show Level work from a click | merging | claude-sonnet-c |
| `p25-tool-foundation` | Foundation works from a click | working | claude-sonnet-d |
| `p25-tool-roofauto` | Roof Automatic runs from a click | merging | claude-sonnet-b |
| `p25-tool-roofplane` | Roof Plane works from clicks | gate | claude-sonnet-a |
| `p25-tool-tray` | Tray Ceiling works from a click in a room | merging | tturbo-mac |
| `p25-tool-soffit` | Soffit works from two clicks along a wall | working | tturbo-mac |
| `p25-tool-niche` | Niche works from a click on a wall | working | claude-sonnet-b |
| `p25-tool-split-wall` | Split Wall works from a click on a wall | working | claude-sonnet-c |
| `p25-edit-opening-on-selection` | Edit Opening works on the selected door or window | working | mai-flash |
| `p25-move-opening-by-click` | Move Opening moves a door or window to a clicked point | gate | bonsai-ws5 |
| `p25-furnishing-moves-in-plan` | A furnishing is selected by a click and moved with the Move tool | working | mai-flash-b |
| `p25-material-painter-tool` | The Material Painter is a tool in the tool set | gate | darwin-ws3 |
| `p25-project-information` | Project Information sets the name and date the title block shows | gate | tturbo-mac2 |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 09 16:51 | `harden-p24x-view3d-fit-frames-the-new-scene` | merged | 15,483 pass | tturbo-mac |
| Dec 09 15:49 | `p24y-guide-15-materials-and-finishes` | merged | 15,479 pass | claude-sonnet-c |
| Dec 09 15:37 | `harden-p24-view3d-first-fit` | merged | 15,479 pass | bonsai-b |
| Dec 09 15:03 | `p24x-view3d-fit-frames-the-new-scene` | merged | 15,473 pass | mai-flash-b |
| Dec 09 14:25 | `harden-p24-guide-01-by-clicking` | merged | 15,470 pass | bonsai-b |
| Dec 09 14:25 | `p24x-guide-11-decks-and-railings` | merged | 15,470 pass | mai-flash-esc |
| Dec 09 14:09 | `upstream-sync-0b6038459` | merged | 15,458 pass | tturbo-mac |
| Dec 09 13:47 | `p24x-guide-14-furniture` | merged | 15,449 pass | claude-sonnet-d |
| Dec 09 13:47 | `p24x-guide-27-detect-walls-from-linework` | merged | 15,449 pass | claude-sonnet-a |
| Dec 09 13:47 | `p24x-guide-22-cameras-and-3d-views` | merged | 15,449 pass | claude-sonnet-c |
| Dec 09 13:23 | `harden-p24-statusbar-fit` | merged | 15,449 pass | tturbo-mac2 |
| Dec 09 12:10 | `harden-p24-view3d-controls-rows` | merged | 15,445 pass | bonsai-b |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | gate | 1583 |
| bonsai-b | bonsai2-27b | down | 1513 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | gate | 217 |
| claude-sonnet-b | sonnet | agent | 219 |
| claude-sonnet-c | sonnet | agent | 147 |
| claude-sonnet-d | sonnet | agent | 152 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 1574 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 150 |
| mai-flash-b | mai-code-1.1-flash | agent | 109 |
| mai-flash-esc | mai-code-1.1-flash | idle | 187 |
| tturbo-mac | tturbo-ultraheretic | agent | 1407 |
| tturbo-mac2 | tturbo-ultraheretic | gate | 826 |
