# arch3d build status

Updated 2026-12-14 04:30 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 29 of 30: Every picture shows its subject — 18 of 34 segments merged · 4 of 13 acceptance checks**

16,801 workspace tests passing at the last merge · 1879 segments merged in all · 0 of 15 seats working · PAUSED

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
| 29 | Every picture shows its subject | building | 4 / 13 | 23.0 h so far · expected done Dec 14 15:28–Dec 15 15:52 UTC |
| 30 | The catalogs: real pictures, real choices, your own items | building | 0 / 12 | 16.1 h so far · expected done Dec 16 19:35–Dec 19 19:32 UTC |

## Phase 29 segments

18 merged, 14 queued, 1 gate, 1 merging

| Segment | What | State | Seat |
|---|---|---|---|
| `p29-raster-opening-materials` | Window glass, frame and grille take their own materials in the raster view | gate | claude-sonnet-c |
| `p29-webgl2-shadow-compare` | Shadow lookups use a comparison sampler so the lit pipelines run on WebGL2 | merging | claude-sonnet-d |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 14 03:13 | `p30-tools-package` | merged | 16,801 pass | mai-flash-esc |
| Dec 14 03:13 | `p29-camera-reset-leaves-overview` | merged | 16,801 pass | claude-sonnet-b |
| Dec 14 03:13 | `p29-join-per-level` | merged | 16,801 pass | claude-sonnet-a |
| Dec 14 03:13 | `p29-look-exposure-auto` | merged | 16,801 pass | mai-flash-b |
| Dec 14 03:13 | `p29-terrain-point-elevations` | merged | 16,801 pass | tturbo-mac2 |
| Dec 14 03:13 | `p29-driver-pictures` | merged | 16,801 pass | claude-sonnet-a |
| Dec 14 01:37 | `p30-doc-fixture-kinds` | refused | 0 pass | claude-sonnet-c |
| Dec 14 01:37 | `p30-doc-hardware` | merged | 16,774 pass | bonsai-ws5 |
| Dec 14 00:00 | `p29-inspect-level-tab` | merged | 16,770 pass | mai-flash |
| Dec 13 23:30 | `p29-backsplash-in-plan` | merged | 16,769 pass | mai-flash-esc |
| Dec 13 23:30 | `p30-arch-device-plates` | merged | 16,769 pass | claude-sonnet-c |
| Dec 13 23:30 | `p30-arch3d-tile-pattern` | merged | 16,769 pass | claude-sonnet-d |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | gate | 250 |
| claude-sonnet-b | sonnet | gate | 257 |
| claude-sonnet-c | sonnet | gate | 180 |
| claude-sonnet-d | sonnet | gate | 198 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 1837 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | gate | 178 |
| mai-flash-b | mai-code-1.1-flash | gate | 125 |
| mai-flash-esc | mai-code-1.1-flash | gate | 207 |
| tturbo-mac | tturbo-ultraheretic | gate | 1542 |
| tturbo-mac2 | tturbo-ultraheretic | gate | 977 |
