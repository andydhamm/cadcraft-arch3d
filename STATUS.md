# arch3d build status

Updated 2026-12-15 14:30 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 29 of 30: Every picture shows its subject — 36 of 40 segments merged · 10 of 13 acceptance checks**

17,304 workspace tests passing at the last merge · 1950 segments merged in all · 0 of 17 seats working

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
| 29 | Every picture shows its subject | building | 10 / 13 | 57.0 h so far · expected done Dec 16 04:12–Dec 23 07:07 UTC |
| 30 | The catalogs: real pictures, real choices, your own items | building | 2 / 12 | 50.1 h so far · expected done Dec 16 02:30–Dec 17 06:28 UTC |

## Phase 29 segments

36 merged, 4 merging

| Segment | What | State | Seat |
|---|---|---|---|
| `p29-fix-flat-site-contours` | Flat ground under a house draws no contour line | merging | mai-flash-esc |
| `p29-fix-plan-sees-backsplash` | The plan picks and sees a backsplash | merging | claude-sonnet-b |
| `p29-fix-shot-panel-rects` | A shot's panel rects are [x, y, w, h] like every other rect | merging | tturbo-mac |
| `upstream-sync-377ba4971` | merge upstream upstream/main up to 377ba4971 (17 commits) | merging | claude-sonnet-d |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 15 14:08 | `p30-render-io-devices` | refused | 17,308 pass | claude-sonnet-c |
| Dec 15 13:39 | `p30-io-material-roundtrip` | merged | 17,304 pass | claude-sonnet-d |
| Dec 15 13:15 | `harden-p29-guide-sections-d` | merged | 17,299 pass | tturbo-mac |
| Dec 15 13:15 | `p30-fixture-plan-symbols` | merged | 17,299 pass | tturbo-mac2 |
| Dec 15 13:15 | `p30-fixture-meshes-plumbing` | merged | 17,299 pass | claude-sonnet-d |
| Dec 15 13:15 | `harden-p29-view3d-blank` | merged | 17,299 pass | darwin-ws3 |
| Dec 15 13:15 | `harden-p30-doc-hardware` | merged | 17,299 pass | tturbo-mac |
| Dec 15 13:15 | `harden-p30-cmd-device-options` | merged | 17,299 pass | qwen4-ws1 |
| Dec 15 12:47 | `p30-fixture-meshes-mechanical` | merged | 17,268 pass | darwin-ws3 |
| Dec 15 12:21 | `p30-library-local-filing` | merged | 17,263 pass | claude-sonnet-a |
| Dec 15 11:59 | `p30-furnishing-lights` | merged | 17,257 pass | claude-sonnet-a |
| Dec 15 11:31 | `p30-icon-devices-hardware` | merged | 17,250 pass | mai-flash-b |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| bonsai-ws5 | bonsai2-27b | agent | 337 |
| claude-sonnet-a | sonnet | idle | 270 |
| claude-sonnet-b | sonnet | gate | 285 |
| claude-sonnet-c | sonnet | idle | 188 |
| claude-sonnet-d | sonnet | idle | 216 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 1920 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | idle | 186 |
| mai-flash-b | mai-code-1.1-flash | idle | 143 |
| mai-flash-esc | mai-code-1.1-flash | idle | 217 |
| qwen4-ws1 | qwen4 | gate | 166 |
| tturbo-mac | tturbo-ultraheretic | agent | 1604 |
| tturbo-mac2 | tturbo-ultraheretic | idle | 1028 |
