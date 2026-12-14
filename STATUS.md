# arch3d build status

Updated 2026-12-14 16:15 UTC. This page and the card in the README are regenerated every 15 minutes from the swarm's own dashboard.

**Phase 29 of 30: Every picture shows its subject — 20 of 35 segments merged · 5 of 13 acceptance checks**

16,928 workspace tests passing at the last merge · 1898 segments merged in all · 0 of 15 seats working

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
| 29 | Every picture shows its subject | building | 5 / 13 | 34.8 h so far · expected done Dec 16 19:40–Dec 28 16:28 UTC |
| 30 | The catalogs: real pictures, real choices, your own items | building | 0 / 12 | 27.9 h so far · expected done Dec 16 13:51–Dec 18 23:25 UTC |

## Phase 29 segments

20 merged, 12 merging, 2 queued, 1 working

| Segment | What | State | Seat |
|---|---|---|---|
| `p29-raster-opening-materials` | Window glass, frame and grille take their own materials in the raster view | merging | claude-sonnet-a |
| `p29-guide-sections-b` | Guide 06 and 10: the shown level is named and drawn; the second storey and the stair show | merging | claude-sonnet-d |
| `p29-guide-sections-c` | Guide 07 and 17: the foundation and the framing are seen from where they show | merging | mai-flash |
| `p29-guide-sections-d` | Guide 08 and 22: the roof plane is where it can be seen; the cameras frame the house | merging | mai-flash-b |
| `p29-guide-sections-e` | Guide 11 and 12: the railing stands on the deck; the countertop and backsplash are made and seen | working | mai-flash-esc |
| `p29-guide-sections-f` | Guide 13 and 14: fixtures and furniture stand where they belong | merging | claude-sonnet-c |
| `p29-guide-sections-g` | Guide 15 and 23: the painted wall is lit; dusk is a picture, not a white panel | merging | claude-sonnet-b |
| `p29-guide-sections-h` | Guide 18 and 19: a four-cornered sloping site with contour lines | merging | claude-sonnet-b |
| `p29-guide-sections-i` | Guide 20 and 24: dimensions and schedules that can be read | merging | claude-sonnet-d |
| `p29-guide-sections-j` | Guide 21 and 26: elevations and sheets are framed on their subject | merging | claude-sonnet-b |
| `p29-guide-sections-k` | Guide 28, 02, 03, 05: no leftover state in a picture | merging | claude-sonnet-b |
| `p29-guide-sections-l` | Guide 09, 16, 25, 27: brought under the picture rules | merging | claude-sonnet-d |
| `upstream-sync-f4a745033` | merge upstream upstream/main up to f4a745033 (11 commits) | merging | claude-sonnet-d |

## Recent merges

| When (UTC) | Segment | Result | Workspace tests | Seat |
|---|---|---|---|---|
| Dec 14 16:13 | `p30-render-io-devices` | refused | 0 pass | mai-flash |
| Dec 14 16:13 | `harden-p29-join-per-level` | merged | 16,928 pass | qwen4-ws1 |
| Dec 14 16:13 | `p30-doc-fixture-kinds` | merged | 16,928 pass | claude-sonnet-d |
| Dec 14 16:13 | `harden-p29-webgl2-shadow-compare` | merged | 16,928 pass | qwen4-ws1 |
| Dec 14 16:13 | `harden-p30-tools-textures` | merged | 16,928 pass | qwen4-ws1 |
| Dec 14 16:13 | `harden-p30-tools-attribution` | merged | 16,928 pass | qwen4-ws1 |
| Dec 14 16:13 | `p30-arch3d-material-spec` | merged | 16,928 pass | claude-sonnet-c |
| Dec 14 15:39 | `p30-library-local-filing` | refused | 16,890 pass | mai-flash-b |
| Dec 14 15:04 | `p30-driver-library-dir` | merged | 16,884 pass | claude-sonnet-c |
| Dec 14 14:30 | `p30-icon-core` | merged | 16,872 pass | claude-sonnet-a |
| Dec 14 13:46 | `p30-library-copy-edit` | merged | 16,866 pass | claude-sonnet-a |
| Dec 14 10:21 | `p29-guide-picture-rules` | merged | 16,861 pass | claude-sonnet-b |

## Seats active in the last hour

| Seat | Model | State | Rounds |
|---|---|---|---|
| bonsai-a | bonsai2-27b | down | 1744 |
| bonsai-b | bonsai2-27b | down | 1686 |
| bonsai-ws2-a | bonsai2-27b | down | 1488 |
| bonsai-ws2-b | bonsai2-27b | down | 1414 |
| claude-sonnet-a | sonnet | gate | 260 |
| claude-sonnet-b | sonnet | agent | 270 |
| claude-sonnet-c | sonnet | agent | 185 |
| claude-sonnet-d | sonnet | agent | 207 |
| darwin-ws3 | darwin-r3-exl3-3.05bpw-sc | agent | 1838 |
| kimi-k31 | k3.1-pro-highspeed | held | 111 |
| mai-flash | mai-code-1.1-flash | agent | 182 |
| mai-flash-b | mai-code-1.1-flash | idle | 136 |
| mai-flash-esc | mai-code-1.1-flash | agent | 213 |
| tturbo-mac | tturbo-ultraheretic | agent | 1564 |
| tturbo-mac2 | tturbo-ultraheretic | agent | 989 |
