# arch3d build status

Updated 2026-12-10 12:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 25 of 25: Every tool works with the mouse — 43 of 54 segments merged · 0 of 7 acceptance checks**

15,724 workspace tests passing at the last merge · 1720 segments merged in all · 0 of 15 seats working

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
| 25 | Every tool works with the mouse | building | 0 / 7 | 19.8 h so far · expected done Dec 10 15:24–Dec 11 01:41 UTC |

## Phase 25 segments

43 merged, 5 working, 4 merging, 1 queued, 1 gate

| Segment | What | State | Seat |
|---|---|---|---|
| `p25-view3d-panel-rows` | The 3D panel's controls are two rows, without the electrical buttons | working | claude-sonnet-c |
| `p25-guide-a-walls-openings-rooms` | Guide sections 02, 03, 04, 05 use the interface for every step | working | claude-sonnet-b |
| `p25-guide-b-levels-foundations-roofs` | Guide sections 06, 07, 08, 09 use the interface for every step | merging | claude-sonnet-b |
| `p25-guide-c-stairs-decks-framing` | Guide sections 10, 11, 17 use the interface for every step | merging | claude-sonnet-c |
| `p25-guide-d-kitchen-furniture-materials` | Guide sections 12, 13, 14, 15 use the interface for every step | working | mai-flash-b |
| `p25-guide-e-electrical-and-light` | Guide sections 16, 23 use the interface for every step | merging | claude-sonnet-a |
| `p25-guide-f-site-and-plants` | Guide sections 18, 19 use the interface for every step | working | mai-flash-esc |
| `p25-guide-g-drawings-and-views` | Guide sections 20, 21, 22, 24, 26 use the interface for every step | working | claude-sonnet-d |
| `p25-guide-h-first-plan-detect-workspaces` | Guide sections 01, 25, 27, 28 use the interface for every step | merging | bonsai-a |
| `upstream-sync-451f84779` | merge upstream upstream/main up to 451f84779 (18 commits) | gate | mai-flash |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 10 11:36 | `p25-move-opening-by-click` | merged | 15,724 pass | claude-sonnet-d |
| Dec 10 10:55 | `harden-p25-tool-tray` | refused | 15,747 pass | darwin-ws3 |
| Dec 10 10:16 | `p25-guide-readme` | merged | 15,720 pass | claude-sonnet-b |
| Dec 10 09:59 | `p25-view3d-sky-and-ground` | merged | 15,720 pass | claude-sonnet-b |
| Dec 10 09:39 | `p25-tool-archdetect` | merged | 15,716 pass | claude-sonnet-d |
| Dec 10 09:00 | `p25-material-painter-tool` | merged | 15,712 pass | claude-sonnet-c |
| Dec 10 08:37 | `p25-furnishing-moves-in-plan` | merged | 15,708 pass | claude-sonnet-b |
| Dec 10 08:37 | `p25-project-information` | merged | 15,708 pass | claude-sonnet-d |
| Dec 10 08:37 | `p25-room-fields-in-properties` | merged | 15,708 pass | darwin-ws3 |
| Dec 10 08:37 | `p25-view3d-camera-picker` | merged | 15,708 pass | mai-flash |
| Dec 10 08:16 | `p25-prompt-keywords-are-widgets` | merged | 15,689 pass | tturbo-mac |
| Dec 10 08:16 | `p25-tool-look` | merged | 15,689 pass | tturbo-mac |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | merging | 1606 |
| bonsai-b | bonsai2-27b | merging | 1556 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | idle | 227 |
| claude-sonnet-b | sonnet | agent | 231 |
| claude-sonnet-c | sonnet | agent | 157 |
| claude-sonnet-d | sonnet | agent | 165 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 1632 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | gate | 157 |
| mai-flash-b | mai-code-1.1-flash | agent | 114 |
| mai-flash-esc | mai-code-1.1-flash | agent | 192 |
| tturbo-mac | tturbo-ultraheretic | agent | 1440 |
| tturbo-mac2 | tturbo-ultraheretic | idle | 858 |
