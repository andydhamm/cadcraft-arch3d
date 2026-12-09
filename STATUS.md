# arch3d build status

Updated 2026-12-09 13:15 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 24 of 24: The first plan, fixed, and a scripted user guide — 38 of 45 segments merged · 3 of 5 acceptance checks**

15,445 workspace tests passing at the last merge · 1655 segments merged in all · 0 of 15 seats working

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
| 24 | The first plan, fixed, and a scripted user guide | building | 3 / 5 | 7.8 h so far · expected done Dec 09 14:26–Dec 09 18:49 UTC |

## Phase 24 segments

38 merged, 3 working, 2 merging, 1 gate, 1 escalate

| Segment | What | State | Seat |
|---|---|---|---|
| `upstream-sync-0b6038459` | merge upstream upstream/main up to 0b6038459 (1 commits) | gate | tturbo-mac |
| `p24x-guide-11-decks-and-railings` | Guide section 11: Decks and railings (redo: the section was never written) | escalate |  |
| `p24x-guide-14-furniture` | Guide section 14: Furniture from the Library (redo: the section was never written) | working | claude-sonnet-d |
| `p24x-guide-15-materials-and-finishes` | Guide section 15: Materials and finishes (redo: the section was never written) | working | mai-flash |
| `p24x-guide-22-cameras-and-3d-views` | Guide section 22: Cameras and the 3D view (redo: the section was never written) | merging | claude-sonnet-c |
| `p24x-guide-27-detect-walls-from-linework` | Guide section 27: Turning plain linework into walls (redo: the section was never written) | merging | claude-sonnet-a |
| `p24x-view3d-fit-frames-the-new-scene` | The 3D view's automatic fit frames the scene that was just built | working | mai-flash-b |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 09 12:10 | `harden-p24-view3d-controls-rows` | merged | 15,445 pass | bonsai-b |
| Dec 09 11:55 | `p24-guide-01-by-clicking` | merged | 15,439 pass | mai-flash-b |
| Dec 09 11:34 | `harden-p24-wall-gable-ui` | merged | 15,438 pass | tturbo-mac2 |
| Dec 09 11:03 | `harden-p24-wall-gable-command` | merged | 15,431 pass | darwin-ws3 |
| Dec 09 11:03 | `p24-wall-gable-ui` | merged | 15,431 pass | mai-flash-b |
| Dec 09 10:46 | `p24-view3d-controls-rows` | merged | 15,419 pass | claude-sonnet-c |
| Dec 09 10:02 | `p24-view3d-default-look` | merged | 15,415 pass | claude-sonnet-a |
| Dec 09 10:02 | `p24-wall-gable-command` | merged | 15,415 pass | claude-sonnet-c |
| Dec 09 09:42 | `harden-p24-plan-click-selects-arch` | merged | 15,407 pass | tturbo-mac |
| Dec 09 09:42 | `p24-guide-16-electrical` | merged | 15,407 pass | bonsai-a |
| Dec 09 09:23 | `harden-p24-walls-close-by-click` | merged | 15,396 pass | darwin-ws3 |
| Dec 09 09:23 | `p24-guide-05-rooms-and-labels` | merged | 15,396 pass | bonsai-b |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | agent | 1572 |
| bonsai-b | bonsai2-27b | agent | 1505 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | idle | 216 |
| claude-sonnet-b | sonnet | idle | 216 |
| claude-sonnet-c | sonnet | idle | 143 |
| claude-sonnet-d | sonnet | agent | 150 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | idle | 1570 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 146 |
| mai-flash-b | mai-code-1.1-flash | agent | 103 |
| mai-flash-esc | mai-code-1.1-flash | idle | 185 |
| tturbo-mac | tturbo-ultraheretic | gate | 1402 |
| tturbo-mac2 | tturbo-ultraheretic | idle | 823 |
