# arch3d build status

Updated 2026-12-13 15:15 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 29 of 30: Every picture shows its subject — 4 of 34 segments merged · 1 of 13 acceptance checks**

16,695 workspace tests passing at the last merge · 1853 segments merged in all · 0 of 15 seats working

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
| 29 | Every picture shows its subject | building | 1 / 13 | 9.8 h so far · expected done Dec 15 20:44–Dec 20 05:45 UTC |
| 30 | The catalogs: real pictures, real choices, your own items | building | 0 / 12 | 2.9 h so far · expected done Dec 13 20:51–Feb 24 14:32 UTC |

## Phase 29 segments

19 queued, 5 gate, 5 merging, 4 merged, 1 working

| Segment | What | State | Seat |
|---|---|---|---|
| `p29-join-per-level` | Walls join only with walls of a level they share | gate | claude-sonnet-a |
| `p29-inspect-level-tab` | ui.inspect reports the plan level and the level tab | merging | claude-sonnet-b |
| `p29-paint-texture-once` | A painted surface is not darkened twice; the backsplash has its own colour | gate | claude-sonnet-c |
| `p29-camera-height-keeps-level` | Dragging a camera's height moves its target with it | merging | bonsai-ws5 |
| `p29-terrain-point-elevations` | Terrain tool: Elevation applies to the corners clicked after it | gate | tturbo-mac2 |
| `p29-contours-report` | The Contours tool says how many lines the plan draws | merging | claude-sonnet-b |
| `p29-backsplash-in-plan` | The plan draws backsplashes | working | mai-flash-esc |
| `p29-railing-on-deck` | A railing drawn over a deck stands on the deck | merging | mai-flash |
| `p29-look-exposure-auto` | Render Look tool: Exposure offers Auto and says which way the scale runs | gate | mai-flash-b |
| `p29-shader-registry` | One registry of every 3D shader, and a test that translates each to GLSL ES 3.00 | gate | darwin-ws3 |
| `p29-desktop-start` | The desktop app opens Home Design on its start page | merging | bonsai-ws5 |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 13 14:29 | `p29-desktop-start` | refused | 16,697 pass | claude-sonnet-b |
| Dec 13 13:01 | `p29-railing-plan-symbol` | merged | 16,695 pass | claude-sonnet-d |
| Dec 13 13:01 | `p29-plan-without-viewcube` | merged | 16,695 pass | mai-flash-b |
| Dec 13 13:01 | `p29-level-show-follows-view` | merged | 16,695 pass | claude-sonnet-d |
| Dec 13 12:22 | `p29-default-sun-angle` | merged | 16,691 pass | mai-flash |
| Dec 13 02:27 | `harden-p28-guide-no-gaps` | merged | 16,690 pass | darwin-ws3 |
| Dec 12 21:10 | `harden-p27-guide-step-keys` | merged | 16,683 pass | bonsai-a |
| Dec 12 20:46 | `harden-p27-guide-shot-rules` | merged | 16,679 pass | bonsai-b |
| Dec 12 19:43 | `p28-guide-no-gaps` | merged | 16,672 pass | claude-sonnet-d |
| Dec 12 19:30 | `harden-p28-guide-07-foundations` | merged | 16,669 pass | darwin-ws3 |
| Dec 12 19:18 | `p28-guide-no-gaps` | refused | 16,669 pass | claude-sonnet-c |
| Dec 12 19:00 | `p28-guide-07-foundations` | merged | 16,666 pass | mai-flash-esc |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | gate | 246 |
| claude-sonnet-b | sonnet | down | 254 |
| claude-sonnet-c | sonnet | gate | 176 |
| claude-sonnet-d | sonnet | down | 192 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 1833 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | gate | 172 |
| mai-flash-b | mai-code-1.1-flash | gate | 124 |
| mai-flash-esc | mai-code-1.1-flash | agent | 205 |
| tturbo-mac | tturbo-ultraheretic | agent | 1531 |
| tturbo-mac2 | tturbo-ultraheretic | gate | 969 |
