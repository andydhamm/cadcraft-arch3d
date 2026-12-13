# arch3d build status

Updated 2026-12-13 13:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 29 of 30: Every picture shows its subject — 1 of 34 segments merged · 1 of 13 acceptance checks**

16,691 workspace tests passing at the last merge · 1850 segments merged in all · 0 of 15 seats working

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
| 29 | Every picture shows its subject | building | 1 / 13 | 7.5 h so far · expected done Dec 17 16:39–Jan 21 21:06 UTC |
| 30 | The catalogs: real pictures, real choices, your own items | planning | — | — |

## Phase 29 segments

19 queued, 7 merging, 5 gate, 2 working, 1 merged

| Segment | What | State | Seat |
|---|---|---|---|
| `p29-join-per-level` | Walls join only with walls of a level they share | gate | claude-sonnet-a |
| `p29-level-show-follows-view` | Show Level activates the plan view of the shown level | merging | claude-sonnet-d |
| `p29-inspect-level-tab` | ui.inspect reports the plan level and the level tab | merging | claude-sonnet-b |
| `p29-paint-texture-once` | A painted surface is not darkened twice; the backsplash has its own colour | gate | claude-sonnet-c |
| `p29-camera-height-keeps-level` | Dragging a camera's height moves its target with it | merging | bonsai-ws5 |
| `p29-plan-without-viewcube` | The Home Design plan has no ViewCube over it | merging | mai-flash-b |
| `p29-terrain-point-elevations` | Terrain tool: Elevation applies to the corners clicked after it | working | tturbo-mac2 |
| `p29-contours-report` | The Contours tool says how many lines the plan draws | merging | claude-sonnet-b |
| `p29-backsplash-in-plan` | The plan draws backsplashes | gate | tturbo-mac |
| `p29-railing-on-deck` | A railing drawn over a deck stands on the deck | gate | mai-flash |
| `p29-railing-plan-symbol` | The plan draws a railing as two lines with posts | merging | claude-sonnet-d |
| `p29-look-exposure-auto` | Render Look tool: Exposure offers Auto and says which way the scale runs | gate | mai-flash-b |
| `p29-shader-registry` | One registry of every 3D shader, and a test that translates each to GLSL ES 3.00 | working | claude-sonnet-d |
| `p29-desktop-start` | The desktop app opens Home Design on its start page | merging | claude-sonnet-b |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 13 12:22 | `p29-default-sun-angle` | merged | 16,691 pass | mai-flash |
| Dec 13 02:27 | `harden-p28-guide-no-gaps` | merged | 16,690 pass | darwin-ws3 |
| Dec 12 21:10 | `harden-p27-guide-step-keys` | merged | 16,683 pass | bonsai-a |
| Dec 12 20:46 | `harden-p27-guide-shot-rules` | merged | 16,679 pass | bonsai-b |
| Dec 12 19:43 | `p28-guide-no-gaps` | merged | 16,672 pass | claude-sonnet-d |
| Dec 12 19:30 | `harden-p28-guide-07-foundations` | merged | 16,669 pass | darwin-ws3 |
| Dec 12 19:18 | `p28-guide-no-gaps` | refused | 16,669 pass | claude-sonnet-c |
| Dec 12 19:00 | `p28-guide-07-foundations` | merged | 16,666 pass | mai-flash-esc |
| Dec 12 18:39 | `harden-p27-guide-12-14-17` | merged | 16,663 pass | darwin-ws3 |
| Dec 12 17:38 | `harden-p28-guide-14-furniture` | merged | 16,637 pass | bonsai-a |
| Dec 12 17:25 | `harden-p27-driver-in-and-scroll-to` | merged | 16,620 pass | darwin-ws3 |
| Dec 12 16:30 | `p28-guide-14-furniture` | merged | 16,587 pass | claude-sonnet-b |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | gate | 246 |
| claude-sonnet-b | sonnet | idle | 254 |
| claude-sonnet-c | sonnet | gate | 176 |
| claude-sonnet-d | sonnet | agent | 191 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | yielding | 1829 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | gate | 167 |
| mai-flash-b | mai-code-1.1-flash | gate | 124 |
| mai-flash-esc | mai-code-1.1-flash | idle | 205 |
| tturbo-mac | tturbo-ultraheretic | gate | 1524 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 969 |
