# arch3d build status

Updated 2026-12-12 00:15 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 27 of 28: The guide tells the truth — 2 of 21 segments merged · 0 of 6 acceptance checks**

16,237 workspace tests passing at the last merge · 1787 segments merged in all · 0 of 15 seats working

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
| 27 | The guide tells the truth | building | 0 / 6 | 3.8 h so far · expected done Dec 12 02:18–Jan 18 13:10 UTC |
| 28 | Drag to move | building | 0 / 6 | 1.7 h so far · expected done Dec 12 01:52–Jan 14 09:07 UTC |

## Phase 27 segments

11 queued, 5 working, 2 merged, 2 merging, 1 escalate

| Segment | What | State | Seat |
|---|---|---|---|
| `p27-level-walls-and-snap` | The Wall tool draws on the level the plan shows, and snaps only to that level | working | mai-flash |
| `p27-level-rooms-and-casework` | Rooms, cabinets, fixtures and furnishings go on the level the plan shows | working | bonsai-ws5 |
| `p27-lit-from-inside` | A face seen from inside is lit: a saved camera keeps the daylight look | working | claude-sonnet-d |
| `p27-drafting-docked-command-line` | Drafting's plan ends above the command line | escalate |  |
| `p27-driver-in-and-scroll-to` | The driver names panels: label "in", scroll to a widget, double clicks, ui.inspect popup | working | tturbo-mac |
| `p27-guide-step-keys` | Guide sections may use the new step keys | working | tturbo-mac2 |
| `p27-fold-guide-tests` | The phase-26 guide tests live in tests/it | merging | claude-sonnet-c |
| `upstream-sync-db5d8474e` | merge upstream upstream/main up to db5d8474e (1 commits) | merging | claude-sonnet-a |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 11 21:41 | `harden-p26-guide-see-and-keyword-steps` | merged | 16,237 pass | bonsai-a |
| Dec 11 20:42 | `harden-p26-guide-text-rule` | merged | 16,229 pass | tturbo-mac |
| Dec 11 20:29 | `upstream-sync-629fd1041` | merged | 16,219 pass | bonsai-ws5 |
| Dec 11 20:11 | `harden-p26-guide-text-rule` | refused | 16,229 pass | tturbo-mac |
| Dec 11 19:43 | `harden-p26-guide-text-rule` | refused | 16,229 pass | tturbo-mac |
| Dec 11 19:13 | `harden-p26-guide-text-rule` | refused | 16,229 pass | tturbo-mac |
| Dec 11 18:51 | `harden-p26-guide-text-rule` | refused | 16,229 pass | tturbo-mac |
| Dec 11 18:04 | `harden-p26-guide-text-rule` | refused | 16,229 pass | tturbo-mac |
| Dec 11 17:44 | `harden-p26-guide-text-rule` | refused | 16,229 pass | tturbo-mac |
| Dec 11 17:19 | `harden-p26-guide-text-rule` | refused | 16,229 pass | tturbo-mac |
| Dec 11 16:34 | `harden-p26-guide-text-rule` | refused | 16,229 pass | tturbo-mac |
| Dec 11 16:13 | `harden-p26-guide-text-rule` | refused | 16,229 pass | tturbo-mac |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | idle | 1704 |
| bonsai-b | bonsai2-27b | agent | 1617 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | idle | 238 |
| claude-sonnet-b | sonnet | idle | 237 |
| claude-sonnet-c | sonnet | idle | 166 |
| claude-sonnet-d | sonnet | agent | 178 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | gate | 1715 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 160 |
| mai-flash-b | mai-code-1.1-flash | agent | 118 |
| mai-flash-esc | mai-code-1.1-flash | idle | 196 |
| tturbo-mac | tturbo-ultraheretic | agent | 1488 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 906 |
