# arch3d build status

Updated 2026-12-12 07:15 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 27 of 28: The guide tells the truth — 16 of 23 segments merged · 3 of 6 acceptance checks**

16,302 workspace tests passing at the last merge · 1809 segments merged in all · 0 of 15 seats working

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
| 27 | The guide tells the truth | building | 3 / 6 | 10.8 h so far · expected done Dec 12 11:33–Dec 13 06:19 UTC |
| 28 | Drag to move | building | 1 / 6 | 8.7 h so far · expected done Dec 12 15:13–Dec 13 22:13 UTC |

## Phase 27 segments

16 merged, 3 queued, 2 working, 1 merging, 1 gate

| Segment | What | State | Seat |
|---|---|---|---|
| `p27-guide-15-materials` | Guide 15 shot again, and a wall face painted by a click in the 3D view | working | claude-sonnet-b |
| `p27-guide-12-14-17` | Guide 12, 14 and 17 shot again: objects seen from a view that shows them | merging | claude-sonnet-c |
| `p27-guide-22-23` | Guide 22 and 23 shot again: a camera that sees the house, an exposure that shows it | working | mai-flash-b |
| `upstream-sync-54c2918b8` | merge upstream upstream/main up to 54c2918b8 (1 commits) | gate | claude-sonnet-a |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 12 06:49 | `p27-lit-from-inside` | merged | 16,302 pass | claude-sonnet-c |
| Dec 12 06:29 | `harden-p27-fold-guide-tests` | merged | 16,299 pass | tturbo-mac |
| Dec 12 06:29 | `p28-drag-kind-camera` | merged | 16,299 pass | claude-sonnet-a |
| Dec 12 06:29 | `p28-drag-kind-opening` | merged | 16,299 pass | claude-sonnet-b |
| Dec 12 06:05 | `upstream-sync-47d9d01f9` | merged | 16,289 pass | bonsai-a |
| Dec 12 05:47 | `p27-lit-from-inside` | refused | 16,293 pass | claude-sonnet-a |
| Dec 12 05:28 | `p28-rule-wall-move` | merged | 16,289 pass | mai-flash-b |
| Dec 12 05:28 | `p28-driver-drag` | merged | 16,289 pass | claude-sonnet-b |
| Dec 12 05:28 | `p27-guide-18-21-26` | merged | 16,289 pass | claude-sonnet-c |
| Dec 12 05:28 | `p27-guide-01-07-28` | merged | 16,289 pass | claude-sonnet-a |
| Dec 12 05:28 | `p27-guide-06-levels` | merged | 16,289 pass | claude-sonnet-d |
| Dec 12 05:28 | `p28-engine-drag-core` | merged | 16,289 pass | mai-flash-esc |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | agent | 1716 |
| bonsai-b | bonsai2-27b | agent | 1629 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | gate | 244 |
| claude-sonnet-b | sonnet | agent | 244 |
| claude-sonnet-c | sonnet | idle | 169 |
| claude-sonnet-d | sonnet | idle | 186 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | agent | 1734 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 162 |
| mai-flash-b | mai-code-1.1-flash | agent | 122 |
| mai-flash-esc | mai-code-1.1-flash | idle | 198 |
| tturbo-mac | tturbo-ultraheretic | agent | 1498 |
| tturbo-mac2 | tturbo-ultraheretic | gate | 911 |
