# arch3d build status

Updated 2026-12-10 04:15 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 25 of 25: Every tool works with the mouse — 24 of 53 segments merged · 0 of 7 acceptance checks**

15,626 workspace tests passing at the last merge · 1699 segments merged in all · 0 of 15 seats working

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
| 25 | Every tool works with the mouse | building | 0 / 7 | 12.0 h so far · expected done Dec 10 15:51–Dec 11 09:10 UTC |

## Phase 25 segments

24 merged, 13 queued, 12 working, 4 merging

| Segment | What | State | Seat |
|---|---|---|---|
| `p25-tool-site` | Site Location works from a click | merging | bonsai-ws5 |
| `p25-tool-dimauto` | Auto Exterior Dimensions runs from a click | merging | claude-sonnet-c |
| `p25-tool-camera` | Camera saves a camera from two clicks | working | claude-sonnet-a |
| `p25-tool-sheet` | Sheet works from a click | merging | claude-sonnet-d |
| `p25-tool-sun` | Sun works from a click | working | mai-flash-b |
| `p25-tool-look` | Render Look and Backdrop work from a click | working | tturbo-mac |
| `p25-tool-archdetect` | Detect from Linework runs from a click and opens its review | working | bonsai-a |
| `p25-tool-drive-dimension-planview` | Drive Dimension and New Plan View work from a click | working | claude-sonnet-b |
| `p25-deck-and-railing-finish` | Deck and Railing finish from the interface | merging | bonsai-ws5 |
| `p25-stair-by-clicks` | Stair is finished by clicks | working | mai-flash |
| `p25-prompt-keywords-are-widgets` | Every prompt keyword is a clickable widget with its own label | working | bonsai-b |
| `p25-move-opening-by-click` | Move Opening moves a door or window to a clicked point | working | mai-flash-esc |
| `p25-furnishing-moves-in-plan` | A furnishing is selected by a click and moved with the Move tool | working | bonsai-ws5 |
| `p25-room-fields-in-properties` | A room's name and floor finish are edited in Properties | working | darwin-ws3 |
| `p25-material-painter-tool` | The Material Painter is a tool in the tool set | working | claude-sonnet-c |
| `p25-project-information` | Project Information sets the name and date the title block shows | working | claude-sonnet-d |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 10 03:34 | `harden-p25-tool-outlet-switch` | merged | 15,626 pass | tturbo-mac |
| Dec 10 03:34 | `p25-tool-elevation-section` | merged | 15,626 pass | claude-sonnet-b |
| Dec 10 03:34 | `p25-tool-lightset` | merged | 15,626 pass | mai-flash-b |
| Dec 10 03:34 | `p25-tool-terrain` | merged | 15,626 pass | claude-sonnet-d |
| Dec 10 03:34 | `p25-tool-plant` | merged | 15,626 pass | bonsai-ws5 |
| Dec 10 03:34 | `p25-tool-schedule` | merged | 15,626 pass | claude-sonnet-a |
| Dec 10 02:50 | `harden-p25-tool-lightfixture` | merged | 15,603 pass | darwin-ws3 |
| Dec 10 02:50 | `harden-p25-tool-backsplash` | merged | 15,603 pass | tturbo-mac |
| Dec 10 02:50 | `harden-p25-edit-opening-on-selection` | merged | 15,603 pass | bonsai-a |
| Dec 10 02:50 | `p25-tool-terrain-queries` | merged | 15,603 pass | claude-sonnet-b |
| Dec 10 02:07 | `harden-p25-tool-countertop` | merged | 15,572 pass | tturbo-mac |
| Dec 10 02:07 | `p25-tool-soffit` | merged | 15,572 pass | claude-sonnet-c |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | agent | 1595 |
| bonsai-b | bonsai2-27b | agent | 1536 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | agent | 225 |
| claude-sonnet-b | sonnet | agent | 226 |
| claude-sonnet-c | sonnet | agent | 155 |
| claude-sonnet-d | sonnet | agent | 160 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | agent | 1611 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 155 |
| mai-flash-b | mai-code-1.1-flash | agent | 113 |
| mai-flash-esc | mai-code-1.1-flash | agent | 189 |
| tturbo-mac | tturbo-ultraheretic | agent | 1424 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 841 |
