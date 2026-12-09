# arch3d build status

Updated 2026-12-09 09:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 24 of 24: The first plan, fixed, and a scripted user guide — 27 of 38 segments merged · 1 of 5 acceptance checks**

15,392 workspace tests passing at the last merge · 1639 segments merged in all · 0 of 15 seats working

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
| 24 | The first plan, fixed, and a scripted user guide | building | 1 / 5 | 3.6 h so far · expected done Dec 09 10:13–Dec 09 13:53 UTC |

## Phase 24 segments

27 merged, 6 merging, 3 queued, 2 working

| Segment | What | State | Seat |
|---|---|---|---|
| `p24-wall-gable-command` | wall.gable: a wall's roof directive as a command, reported by arch.inspect | working | claude-sonnet-c |
| `p24-view3d-default-look` | The default 3D look shows sky and ground and no black faces | working | claude-sonnet-a |
| `p24-guide-05-rooms-and-labels` | Guide section 05: Rooms and room labels | merging | bonsai-b |
| `p24-guide-16-electrical` | Guide section 16: Electrical: outlets, switches and lights | merging | bonsai-a |
| `p24-guide-23-sun-and-lighting` | Guide section 23: Sun, lights and the look of a view | merging | bonsai-ws5 |
| `p24-guide-25-plan-views` | Guide section 25: Plan views | merging | claude-sonnet-a |
| `p24-guide-27-detect-walls-from-linework` | Guide section 27: Turning plain linework into walls | merging | mai-flash-b |
| `p24-guide-28-workspaces-and-panels` | Guide section 28: Workspaces and panels | merging | claude-sonnet-d |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 09 08:52 | `p24-guide-20-dimensions` | merged | 15,392 pass | darwin-ws3 |
| Dec 09 08:52 | `p24-guide-24-schedules` | merged | 15,392 pass | claude-sonnet-b |
| Dec 09 08:52 | `p24-guide-18-terrain-and-site` | merged | 15,392 pass | tturbo-mac |
| Dec 09 08:52 | `p24-guide-21-elevations-and-sections` | merged | 15,392 pass | tturbo-mac2 |
| Dec 09 08:52 | `p24-guide-26-layout-sheets` | merged | 15,392 pass | claude-sonnet-d |
| Dec 09 08:52 | `p24-view3d-first-fit` | merged | 15,392 pass | mai-flash |
| Dec 09 08:34 | `p24-guide-22-cameras-and-3d-views` | merged | 15,386 pass | mai-flash-b |
| Dec 09 08:34 | `p24-guide-12-cabinets-and-countertops` | merged | 15,386 pass | claude-sonnet-d |
| Dec 09 08:34 | `p24-guide-17-framing` | merged | 15,386 pass | claude-sonnet-a |
| Dec 09 08:34 | `p24-guide-19-plants-and-site-objects` | merged | 15,386 pass | claude-sonnet-b |
| Dec 09 08:34 | `p24-guide-15-materials-and-finishes` | merged | 15,386 pass | mai-flash-b |
| Dec 09 08:34 | `p24-guide-13-fixtures-and-appliances` | merged | 15,386 pass | tturbo-mac2 |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | idle | 1570 |
| bonsai-b | bonsai2-27b | idle | 1493 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | agent | 213 |
| claude-sonnet-b | sonnet | idle | 216 |
| claude-sonnet-c | sonnet | agent | 140 |
| claude-sonnet-d | sonnet | idle | 150 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | idle | 1562 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | idle | 144 |
| mai-flash-b | mai-code-1.1-flash | idle | 101 |
| mai-flash-esc | mai-code-1.1-flash | idle | 185 |
| tturbo-mac | tturbo-ultraheretic | idle | 1402 |
| tturbo-mac2 | tturbo-ultraheretic | idle | 820 |
