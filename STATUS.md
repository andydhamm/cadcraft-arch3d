# arch3d build status

Updated 2026-12-08 03:30 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 23 of 23: Home Design workspace — 73 of 85 segments merged · 2 of 9 acceptance checks**

15,001 workspace tests passing at the last merge · 1568 segments merged in all · 0 of 15 seats working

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
| 23 | Home Design workspace | building | 2 / 9 | 10.9 h so far · expected done Dec 08 10:01–Dec 09 04:41 UTC |

## Phase 23 segments

73 merged, 6 queued, 3 merging, 2 abandoned, 2 replaced, 2 working, 1 gate

| Segment | What | State | Seat |
|---|---|---|---|
| `p23-switcher` | The workspace switcher in the status bar | merging | mai-flash-b |
| `p23-live-sync` | Plan and 3D stay in step: automatic rebuild, linked selection, pick in 3D | merging | claude-sonnet-b |
| `p23-start-page` | The Home Design start page, New Home Plan and Sample House | merging | claude-sonnet-a |
| `p23m-menu-services-site` | Menu paths: Electrical and Lighting, Site and Terrain | working | claude-sonnet-c |
| `p23m-menu-library` | Menu paths: Library and Detect | gate | bonsai-b |
| `upstream-sync-92123eec3` | merge upstream upstream/main up to 92123eec3 (40 commits) | working | claude-sonnet-d |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 08 03:16 | `upstream-sync-4d6c74419` | merged | 15,001 pass | claude-sonnet-d |
| Dec 08 02:24 | `p23m-menu-structure` | merged | 14,969 pass | mai-flash |
| Dec 08 01:48 | `harden-p23m-menu-views` | merged | 14,968 pass | bonsai-a |
| Dec 08 01:48 | `harden-p23-arch-properties` | merged | 14,968 pass | tturbo-mac |
| Dec 08 01:48 | `p23-library-drop-3d` | merged | 14,968 pass | claude-sonnet-b |
| Dec 08 01:48 | `p23-workspaces` | merged | 14,968 pass | claude-sonnet-a |
| Dec 08 01:28 | `p23m-menu-kitchen` | merged | 14,949 pass | mai-flash-b |
| Dec 08 01:00 | `p23m-menu-shell` | merged | 14,948 pass | claude-sonnet-b |
| Dec 08 01:00 | `p23m-menu-views` | merged | 14,948 pass | claude-sonnet-d |
| Dec 08 01:00 | `p23m-menu-render` | merged | 14,948 pass | claude-sonnet-a |
| Dec 08 00:25 | `p23v-view3d-menu-status` | merged | 14,945 pass | claude-sonnet-c |
| Dec 07 23:53 | `p23-arch-properties` | merged | 14,944 pass | claude-sonnet-a |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | agent | 1538 |
| bonsai-b | bonsai2-27b | gate | 1472 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | idle | 202 |
| claude-sonnet-b | sonnet | idle | 207 |
| claude-sonnet-c | sonnet | agent | 135 |
| claude-sonnet-d | sonnet | agent | 136 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | idle | 1492 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | idle | 140 |
| mai-flash-b | mai-code-1.1-flash | idle | 90 |
| mai-flash-esc | mai-code-1.1-flash | idle | 182 |
| tturbo-mac | tturbo-ultraheretic | agent | 1366 |
| tturbo-mac2 | tturbo-ultraheretic | idle | 773 |
