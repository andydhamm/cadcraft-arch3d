# arch3d build status

Updated 2026-12-13 22:00 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 29 of 30: Every picture shows its subject — 7 of 34 segments merged · 1 of 13 acceptance checks**

16,743 workspace tests passing at the last merge · 1863 segments merged in all · 0 of 15 seats working · PAUSED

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
| 29 | Every picture shows its subject | building | 1 / 13 | 16.6 h so far · expected done Dec 15 11:02–Dec 17 20:20 UTC |
| 30 | The catalogs: real pictures, real choices, your own items | building | 0 / 12 | 9.6 h so far · expected done Dec 19 18:23–Jan 06 19:25 UTC |

## Phase 29 segments

17 queued, 8 merging, 7 merged, 1 working, 1 gate

| Segment | What | State | Seat |
|---|---|---|---|
| `p29-join-per-level` | Walls join only with walls of a level they share | merging | claude-sonnet-a |
| `p29-inspect-level-tab` | ui.inspect reports the plan level and the level tab | merging | mai-flash |
| `p29-paint-texture-once` | A painted surface is not darkened twice; the backsplash has its own colour | merging | tturbo-mac |
| `p29-terrain-point-elevations` | Terrain tool: Elevation applies to the corners clicked after it | merging | tturbo-mac2 |
| `p29-backsplash-in-plan` | The plan draws backsplashes | merging | mai-flash-esc |
| `p29-railing-on-deck` | A railing drawn over a deck stands on the deck | merging | mai-flash |
| `p29-look-exposure-auto` | Render Look tool: Exposure offers Auto and says which way the scale runs | merging | mai-flash-b |
| `p29-webgl2-shadow-compare` | Shadow lookups use a comparison sampler so the lit pipelines run on WebGL2 | working | claude-sonnet-d |
| `p29-desktop-start` | The desktop app opens Home Design on its start page | merging | bonsai-ws5 |
| `p29-view3d-blank` | Control view3d.blank: draw the 3D frame without the scene's meshes | gate | claude-sonnet-b |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 13 21:23 | `p29-shader-registry` | merged | 16,743 pass, 1 fail | darwin-ws3 |
| Dec 13 21:23 | `p30-doc-electrical-plates` | merged | 16,743 pass, 1 fail | mai-flash |
| Dec 13 21:23 | `harden-p29-plan-without-viewcube` | merged | 16,743 pass, 1 fail | darwin-ws3 |
| Dec 13 21:23 | `harden-p29-railing-plan-symbol` | merged | 16,743 pass, 1 fail | darwin-ws3 |
| Dec 13 21:23 | `harden-p29-level-show-follows-view` | merged | 16,743 pass, 1 fail | darwin-ws3 |
| Dec 13 21:23 | `harden-p29-default-sun-angle` | merged | 16,743 pass, 1 fail | qwen4-ws1 |
| Dec 13 20:51 | `p29-camera-height-keeps-level` | merged | 16,709 pass | bonsai-ws5 |
| Dec 13 20:17 | `p29-contours-report` | merged | 16,708 pass | claude-sonnet-b |
| Dec 13 19:55 | `harden-p23-workspaces` | merged | 16,706 pass | qwen4-ws1 |
| Dec 13 19:09 | `p30-doc-material-spec` | merged | 16,699 pass | bonsai-ws5 |
| Dec 13 15:37 | `p29-inspect-level-tab` | refused | 16,696 pass | claude-sonnet-b |
| Dec 13 14:29 | `p29-desktop-start` | refused | 16,697 pass | claude-sonnet-b |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | agent | 247 |
| claude-sonnet-b | sonnet | gate | 254 |
| claude-sonnet-c | sonnet | idle | 180 |
| claude-sonnet-d | sonnet | agent | 196 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | idle | 1837 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | idle | 177 |
| mai-flash-b | mai-code-1.1-flash | idle | 125 |
| mai-flash-esc | mai-code-1.1-flash | idle | 207 |
| tturbo-mac | tturbo-ultraheretic | idle | 1535 |
| tturbo-mac2 | tturbo-ultraheretic | down | 971 |
