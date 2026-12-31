# arch3d build status

Updated 2026-12-31 08:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 33 of 45: Framing: the count, and changes by hand — 3 of 18 segments merged · 1 of 11 acceptance checks**

25,120 workspace tests passing at the last merge · 2216 segments merged in all · 0 of 15 seats working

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
| 27 | The guide tells the truth | done | 6 / 6 | 16.7 h |
| 28 | Drag to move | done | 6 / 6 | 21.3 h |
| 29 | Every picture shows its subject | done | 13 / 13 | 65.8 h |
| 30 | The catalogs: real pictures, real choices, your own items | done | 12 / 12 | 86.2 h |
| 31 | Doors, windows and cabinets know what they are | done | 15 / 15 | 49.7 h |
| 32 | Phase 32 | pending | 4 / 4 | — |
| 33 | Framing: the count, and changes by hand | building | 1 / 11 | 21.1 h so far · expected done Jan 03 08:00–Feb 13 15:13 UTC |
| 34 | Trusses for gable and shed roofs | building | 0 / 9 | 21.1 h so far · expected done Dec 31 09:27–Feb 06 06:23 UTC |
| 35 | The edit toolbar | building | 0 / 11 | 7.9 h so far · expected done Dec 31 09:44–Feb 09 09:25 UTC |
| 36 | The project browser and your own toolbars | building | 0 / 11 | 3.8 h so far · expected done Dec 31 10:02–Feb 12 12:27 UTC |
| 37 | The materials list, with costs | planned | — | — |
| 38 | Wall types of your own | done | 13 / 13 | — |
| 39 | Remodelling: existing, to be demolished, new | planned | — | — |
| 40 | House details | planned | — | — |
| 41 | Light that bounces, indoors, in the live 3D view | planned | — | — |
| 42 | The estate house, furnished and landscaped | planned | — | — |
| 43 | What the overview videos showed, part 1: seeing and typing | planned | — | — |
| 44 | What the overview videos showed, part 2: rooms, cabinets and foundations | planned | — | — |
| 45 | What the overview videos showed, part 3: sheets and ready-made rooms | done | — | — |

## Phase 33 segments

10 queued, 4 merging, 3 merged, 1 working, 1 replaced, 1 abandoned

| Segment | What | State | Seat |
|---|---|---|---|
| `p33-piece-names` | A piece found by its name | working | darwin-ws3 |
| `p33-edits-follow` | Changes go with their wall, room or roof | merging | qwen4-ws1 |
| `p33-room-labels` | Room labels keep off each other | merging | qwen4-ws1 |
| `p33-count-arch` | The count of the frame (arch crate) | merging | qwen4-ws1 |
| `upstream-sync-30c5f3ddf` | merge upstream upstream/main up to 30c5f3ddf (35 commits) | merging | qwen4-mac2 |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 31 06:04 | `p33-piece-names` | refused | 25,167 pass | qwen4-ws5 |
| Dec 31 03:29 | `harden-p31-projecting-3d` | refused | 25,201 pass | qwen4-ws5 |
| Dec 31 00:03 | `p33-piece-names` | refused | 25,122 pass | qwen4-ws1 |
| Dec 30 20:57 | `upstream-sync-00352159f` | merged | 25,120 pass | qwen4-ws1 |
| Dec 30 19:33 | `harden-p31-sink-base` | merged | 25,087 pass | qwen4-ws5 |
| Dec 30 17:53 | `p33-edit-data` | merged | 25,048 pass | qwen4-ws5 |
| Dec 30 15:31 | `harden-p31-projecting-3d` | refused | 25,065 pass, 1 fail | qwen4-ws5 |
| Dec 30 12:26 | `harden-p24-guide-07-foundations` | merged | 25,045 pass | qwen4-ws5 |
| Dec 30 12:26 | `harden-p1-arch-layer-bands` | merged | 25,045 pass | qwen4-ws5 |
| Dec 30 12:26 | `harden-p23v-view3d-panel-core` | merged | 25,045 pass | qwen4-ws5 |
| Dec 30 10:51 | `upstream-sync-8de467a90` | merged | 25,024 pass | darwin-ws3 |
| Dec 30 09:45 | `harden-p31-fix-tool-type-section` | merged | 24,991 pass | qwen4-ws5 |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| bonsai-ws5 | bonsai2-27b | held | 396 |
| claude-sonnet-a | sonnet | held | 294 |
| claude-sonnet-b | sonnet | held | 304 |
| claude-sonnet-c | sonnet | held | 201 |
| claude-sonnet-d | sonnet | held | 232 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | agent | 2215 |
| qwen4-mac2 | qwen4 | idle | 10 |
| qwen4-ws1 | qwen4 | gate | 688 |
| qwen4-ws2 | qwen4 | held | 143 |
| qwen4-ws5 | qwen4 | gate | 309 |
| tturbo-mac | tturbo-ultraheretic | agent | 1820 |
