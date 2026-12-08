# arch3d build status

Updated 2026-12-08 01:15 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 23 of 23: Home Design workspace — 68 of 84 segments merged · 0 of 9 acceptance checks**

14,948 workspace tests passing at the last merge · 1561 segments merged in all · 0 of 15 seats working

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
| 23 | Home Design workspace | building | 0 / 9 | 8.6 h so far · expected done Dec 08 11:16–Dec 09 10:11 UTC |

## Phase 23 segments

68 merged, 9 queued, 3 merging, 3 working, 2 abandoned, 2 replaced, 1 gate

| Segment | What | State | Seat |
|---|---|---|---|
| `upstream-sync-4d6c74419` | merge upstream upstream/main up to 4d6c74419 (37 commits) | merging | claude-sonnet-d |
| `p23-workspaces` | Workspaces: Home Design and Drafting, each with its own layout; the workspace command; workspaceView in ui.inspect | working | claude-sonnet-a |
| `p23-library-drop-3d` | A library item can be dropped on the 3D view | merging | claude-sonnet-b |
| `p23m-menu-structure` | Menu paths: Stairs and Railings, Roof and Ceilings, Foundation and Deck | working | mai-flash |
| `p23m-menu-kitchen` | Menu paths: Kitchen and Bath | merging | mai-flash-b |
| `p23m-menu-services-site` | Menu paths: Electrical and Lighting, Site and Terrain | working | darwin-ws3 |
| `p23m-menu-library` | Menu paths: Library and Detect | gate | bonsai-b |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 08 01:00 | `p23m-menu-shell` | merged | 14,948 pass | claude-sonnet-b |
| Dec 08 01:00 | `p23m-menu-views` | merged | 14,948 pass | claude-sonnet-d |
| Dec 08 01:00 | `p23m-menu-render` | merged | 14,948 pass | claude-sonnet-a |
| Dec 08 00:25 | `p23v-view3d-menu-status` | merged | 14,945 pass | claude-sonnet-c |
| Dec 07 23:53 | `p23-arch-properties` | merged | 14,944 pass | claude-sonnet-a |
| Dec 07 23:16 | `p23v-view3d-menu-status` | refused | 0 pass | claude-sonnet-c |
| Dec 07 23:16 | `p23v-view3d-tab-with-plan` | merged | 14,941 pass | claude-sonnet-a |
| Dec 07 22:45 | `p23v-layout-version-3` | merged | 14,938 pass | claude-sonnet-d |
| Dec 07 22:03 | `p23m-uk-group-rows` | merged | 14,935 pass | claude-sonnet-c |
| Dec 07 19:48 | `p23-arch-toolset` | merged | 14,934 pass | claude-sonnet-b |
| Dec 07 19:48 | `p23-ui-script` | merged | 14,934 pass | claude-sonnet-a |
| Dec 07 19:48 | `p23v-view3d-panel-core` | merged | 14,934 pass | claude-sonnet-c |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | gate | 1530 |
| bonsai-b | bonsai2-27b | gate | 1467 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | agent | 198 |
| claude-sonnet-b | sonnet | idle | 205 |
| claude-sonnet-c | sonnet | idle | 134 |
| claude-sonnet-d | sonnet | idle | 136 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | agent | 1483 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 139 |
| mai-flash-b | mai-code-1.1-flash | idle | 89 |
| mai-flash-esc | mai-code-1.1-flash | idle | 182 |
| tturbo-mac | tturbo-ultraheretic | gate | 1363 |
| tturbo-mac2 | tturbo-ultraheretic | idle | 773 |
