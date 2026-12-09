# arch3d build status

Updated 2026-12-09 07:30 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 24 of 24: The first plan, fixed, and a scripted user guide — 4 of 38 segments merged · 0 of 5 acceptance checks**

15,373 workspace tests passing at the last merge · 1616 segments merged in all · 0 of 15 seats working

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
| 24 | The first plan, fixed, and a scripted user guide | building | 0 / 5 | 2.1 h so far · expected done Dec 09 23:17–Dec 11 13:04 UTC |

## Phase 24 segments

12 merging, 11 queued, 9 working, 4 merged, 2 gate

| Segment | What | State | Seat |
|---|---|---|---|
| `p24-walls-close-by-click` | Clicking the first corner closes a wall run | merging | mai-flash-b |
| `p24-wall-gable-command` | wall.gable: a wall's roof directive as a command, reported by arch.inspect | gate | claude-sonnet-c |
| `p24-view3d-first-fit` | The 3D panel frames the whole model until the camera is moved | working | mai-flash |
| `p24-plan-click-selects-arch` | A click on a wall or any arch object in the plan selects it | merging | claude-sonnet-b |
| `p24-statusbar-fit` | Status bar items never overlap; Tool Sets tabs fit their strip | merging | claude-sonnet-d |
| `p24-guide-03-doors` | Guide section 03: Doors | merging | tturbo-mac |
| `p24-guide-05-rooms-and-labels` | Guide section 05: Rooms and room labels | gate | bonsai-b |
| `p24-guide-06-levels` | Guide section 06: Levels: adding a second floor | merging | tturbo-mac2 |
| `p24-guide-07-foundations` | Guide section 07: Foundations | merging | claude-sonnet-a |
| `p24-guide-08-roofs` | Guide section 08: Roofs | merging | darwin-ws3 |
| `p24-guide-09-ceilings` | Guide section 09: Ceilings: trays and soffits | merging | bonsai-a |
| `p24-guide-10-stairs` | Guide section 10: Stairs | merging | claude-sonnet-d |
| `p24-guide-11-decks-and-railings` | Guide section 11: Decks and railings | merging | mai-flash-b |
| `p24-guide-12-cabinets-and-countertops` | Guide section 12: Kitchen cabinets and countertops | working | claude-sonnet-d |
| `p24-guide-13-fixtures-and-appliances` | Guide section 13: Fixtures and appliances | merging | tturbo-mac2 |
| `p24-guide-14-furniture` | Guide section 14: Furniture from the Library | merging | mai-flash-b |
| `p24-guide-15-materials-and-finishes` | Guide section 15: Materials and finishes | working | mai-flash-b |
| `p24-guide-16-electrical` | Guide section 16: Electrical: outlets, switches and lights | working | bonsai-a |
| `p24-guide-17-framing` | Guide section 17: Framing: decks and floors | working | claude-sonnet-a |
| `p24-guide-18-terrain-and-site` | Guide section 18: Terrain and the building site | working | tturbo-mac |
| `p24-guide-19-plants-and-site-objects` | Guide section 19: Plants and site objects | working | claude-sonnet-b |
| `p24-guide-20-dimensions` | Guide section 20: Dimensions | working | darwin-ws3 |
| `p24-guide-21-elevations-and-sections` | Guide section 21: Elevations and sections | working | tturbo-mac2 |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 09 06:57 | `p24-guide-04-windows` | merged | 15,373 pass | bonsai-a |
| Dec 09 06:30 | `p24-guide-02-walls` | merged | 15,373 pass | darwin-ws3 |
| Dec 09 06:01 | `p24-guide-build` | merged | 15,373 pass | claude-sonnet-a |
| Dec 09 05:24 | `upstream-sync-4eade05f6` | merged | 15,373 pass | tturbo-mac |
| Dec 09 01:38 | `harden-p23x-view3d-survives-restart` | merged | 15,336 pass | bonsai-b |
| Dec 09 01:13 | `harden-p23x-panel-rect-is-the-allotted-area` | merged | 15,331 pass | tturbo-mac2 |
| Dec 09 00:00 | `upstream-sync-6619368ab` | merged | 15,327 pass | mai-flash-b |
| Dec 08 23:28 | `harden-p23y-workspace-view-open-plan-views` | merged | 15,323 pass | bonsai-b |
| Dec 08 22:53 | `p23y-workspace-view-open-plan-views` | merged | 15,318 pass | darwin-ws3 |
| Dec 08 22:19 | `p23x-panel-rect-is-the-allotted-area` | merged | 15,316 pass | tturbo-mac2 |
| Dec 08 22:05 | `harden-p23x-home-plan-live` | merged | 15,313 pass | tturbo-mac |
| Dec 08 21:49 | `p23x-view3d-survives-restart` | merged | 15,309 pass | claude-sonnet-a |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | agent | 1565 |
| bonsai-b | bonsai2-27b | gate | 1491 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | agent | 209 |
| claude-sonnet-b | sonnet | agent | 212 |
| claude-sonnet-c | sonnet | gate | 138 |
| claude-sonnet-d | sonnet | agent | 145 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | agent | 1556 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 142 |
| mai-flash-b | mai-code-1.1-flash | agent | 98 |
| mai-flash-esc | mai-code-1.1-flash | idle | 185 |
| tturbo-mac | tturbo-ultraheretic | agent | 1399 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 819 |
