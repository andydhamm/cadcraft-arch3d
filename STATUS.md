# arch3d build status

Updated 2026-12-07 18:45 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 23 of 23: Home Design workspace — 57 of 84 segments merged · 0 of 9 acceptance checks**

14,922 workspace tests passing at the last merge · 1550 segments merged in all · 0 of 15 seats working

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
| 23 | Home Design workspace | building | 0 / 9 | 2.1 h so far · expected done Dec 08 03:08–Dec 16 11:41 UTC |

## Phase 23 segments

57 merged, 21 queued, 4 merging, 2 abandoned, 2 replaced, 1 gate, 1 working

| Segment | What | State | Seat |
|---|---|---|---|
| `upstream-sync-4d6c74419` | merge upstream upstream/main up to 4d6c74419 (37 commits) | gate | claude-sonnet-d |
| `p23-ui-script` | The UI script driver test and the workspace file's shared read/write | merging | claude-sonnet-a |
| `p23-arch-toolset` | The Architecture tool set tab and workspace.catalog's tool set | merging | claude-sonnet-b |
| `p23-arch-properties` | Properties shows every arch object's own fields | merging | claude-sonnet-a |
| `p23v-view3d-panel-core` | Panel::View3d: the 3D view is a dock panel beside the plan, mirrored by show_three_d | merging | claude-sonnet-c |
| `p23m-uk-group-rows` | Ukrainian rows for the Architecture group names; Detection Review moves under Detect | working | claude-sonnet-c |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 07 18:44 | `p23m-uk-group-rows` | refused | 14,923 pass | mai-flash |
| Dec 07 18:12 | `p23-arch-properties` | refused | 14,925 pass | claude-sonnet-c |
| Dec 07 16:38 | `upstream-sync-c775949ba` | merged | 14,922 pass | mai-flash |
| Dec 06 12:00 | `upstream-sync-787864e05` | merged | 14,890 pass | claude-sonnet-b |
| Dec 06 10:37 | `upstream-sync-2b392c34d` | merged | 14,842 pass | bonsai-a |
| Dec 05 15:37 | `upstream-sync-0fcbe92a4` | merged | 14,836 pass | claude-sonnet-d |
| Dec 04 06:09 | `upstream-sync-c870f8390` | merged | 14,736 pass | claude-sonnet-a |
| Dec 03 22:36 | `upstream-sync-668153154` | merged | 14,715 pass | mai-flash |
| Dec 03 21:21 | `upstream-sync-5ab5e6f34` | merged | 14,690 pass | claude-sonnet-a |
| Dec 03 19:51 | `upstream-sync-4610454c5` | merged | 14,664 pass | mai-flash-esc |
| Dec 03 14:58 | `upstream-sync-e90f00dcf` | merged | 14,542 pass | tturbo-mac2 |
| Dec 03 13:22 | `upstream-sync-0f3d445d1` | merged | 14,503 pass | claude-sonnet-d |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | idle | 1530 |
| bonsai-b | bonsai2-27b | idle | 1465 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | idle | 194 |
| claude-sonnet-b | sonnet | idle | 202 |
| claude-sonnet-c | sonnet | agent | 131 |
| claude-sonnet-d | sonnet | gate | 132 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | idle | 1476 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | idle | 138 |
| mai-flash-b | mai-code-1.1-flash | idle | 87 |
| mai-flash-esc | mai-code-1.1-flash | idle | 182 |
| tturbo-mac | tturbo-ultraheretic | idle | 1360 |
| tturbo-mac2 | tturbo-ultraheretic | idle | 773 |
