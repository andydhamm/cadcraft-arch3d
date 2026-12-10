# arch3d build status

Updated 2026-12-10 22:45 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 26 of 26: No typed choices, and every picture shows its subject — 0 of 16 segments merged · 0 of 8 acceptance checks**

15,823 workspace tests passing at the last merge · 1739 segments merged in all · 0 of 15 seats working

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
| 25 | Every tool works with the mouse | done | 7 / 7 | 24.0 h |
| 26 | No typed choices, and every picture shows its subject | building | 0 / 8 | 1.1 h so far · expected done Dec 11 01:16–Dec 20 07:13 UTC |

## Phase 26 segments

12 queued, 2 gate, 1 merging, 1 working

| Segment | What | State | Seat |
|---|---|---|---|
| `p26-cmdline-observables` | cmdline.state reports the command line's rect and one rect per keyword widget; the driver gains a keyword step | merging | claude-sonnet-b |
| `p26-refusal-sentence` | A tool's refusal is echoed as a sentence, without the invalid-parameters lead, and the tool keeps running | working | claude-sonnet-d |
| `p26-grille-by-numbers` | Edit Opening asks for a grille as two numbers, and offers Swing and Style values as keywords | gate | claude-sonnet-c |
| `p26-painter-click-targets` | Material Painter: a plan click paints the wall face on its side or the room's floor; a Material keyword changes the material | gate | claude-sonnet-a |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 10 22:29 | `harden-p25-furnishing-moves-in-plan` | merged | 15,823 pass | darwin-ws3 |
| Dec 10 20:28 | `harden-p25-view3d-sky-and-ground` | merged | 15,816 pass | bonsai-b |
| Dec 10 19:52 | `harden-p25-room-fields-in-properties` | merged | 15,802 pass | tturbo-mac2 |
| Dec 10 19:25 | `harden-p25f-cabinet-click-backs-onto-wall` | merged | 15,793 pass | darwin-ws3 |
| Dec 10 18:45 | `harden-p25-tool-archdetect` | merged | 15,774 pass | tturbo-mac2 |
| Dec 10 18:24 | `harden-p25-move-opening-by-click` | merged | 15,762 pass | tturbo-mac |
| Dec 10 17:18 | `harden-p25-view3d-panel-rows` | merged | 15,756 pass | bonsai-b |
| Dec 10 16:04 | `p25f-cabinet-click-backs-onto-wall` | merged | 15,746 pass | claude-sonnet-b |
| Dec 10 15:01 | `p25-guide-gap-rule` | merged | 15,742 pass | claude-sonnet-d |
| Dec 10 14:43 | `p25-view3d-panel-rows` | merged | 15,738 pass | claude-sonnet-c |
| Dec 10 14:15 | `p25-view3d-panel-rows` | refused | 15,737 pass, 1 fail | claude-sonnet-c |
| Dec 10 13:51 | `upstream-sync-451f84779` | merged | 15,734 pass | mai-flash |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | agent | 1634 |
| bonsai-b | bonsai2-27b | agent | 1587 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | gate | 231 |
| claude-sonnet-b | sonnet | idle | 235 |
| claude-sonnet-c | sonnet | gate | 160 |
| claude-sonnet-d | sonnet | agent | 168 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 1669 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | idle | 158 |
| mai-flash-b | mai-code-1.1-flash | idle | 116 |
| mai-flash-esc | mai-code-1.1-flash | idle | 193 |
| tturbo-mac | tturbo-ultraheretic | agent | 1455 |
| tturbo-mac2 | tturbo-ultraheretic | gate | 880 |
