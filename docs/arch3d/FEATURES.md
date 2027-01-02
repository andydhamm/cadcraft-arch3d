# arch3d feature map

Every arch3d command, grouped as the **Architecture** menu groups them. Each one runs from the
menu or tool set in the desktop app, from the app's command line, from `cadcraft-cli run --cmd
'<id> <json>'`, and over MCP. The JSON form never opens a dialog.

`cadcraft-cli commands <text>` prints any command's parameters, for example
`cadcraft-cli commands roofauto`. This list was taken from that catalog at commit 06c01c639
(145 commands); the [scripted guide](guide) shows most of them in use.

## Architecture › Walls

| Command | Name | Aliases |
|---|---|---|
| `arch.wall.move` | Move Wall |  |
| `arch.wall.stretch` | Stretch Wall |  |
| `niche` | Niche |  |
| `wall` | Wall | `wal` |
| `wall.edit` | Edit Wall |  |
| `walltype` | New Wall Type (Wall Types) |  |
| `walltype.edit` | Edit Wall Type (Wall Types) |  |
| `walltype.add` | Wall Type From User Catalog (Wall Types) |  |
| `walltype.delete` | Delete Wall Type (Wall Types) |  |
| `walltype.list` | List Wall Types (Wall Types) |  |
| `walltype.use` | Draw With Wall Type (Wall Types) |  |
| `wall.split` | Split Wall |  |
| `wall.delete` | Delete Wall |  |
| `wall.trim` | Exterior Trim |  |
| `wall.cast` | Cast Concrete Wall |  |
| `opening.trim` | Door and Window Trim |  |
| `opening.frame` | Window Frame |  |
| `opening.framing` | Opening Framing |  |
| `room.wainscot` | Wainscot |  |
| `framing` | Framing |  |
| `wall.framing` | Wall Framing |  |
| `framing.walls` | Wall Framing Drawings |  |
| `post` | Post |  |
| `post.edit` | Edit Post |  |
| `post.delete` | Delete Post |  |
| `beam` | Beam |  |
| `beam.edit` | Edit Beam |  |
| `beam.delete` | Delete Beam |  |
| `canopy` | Canopy |  |

## Architecture › Doors and Windows

| Command | Name | Aliases |
|---|---|---|
| `door` | Door | `dr` |
| `garagedoor` | Garage Door | `gd` |
| `opening.corner` | Join Windows at a Corner |  |
| `opening.delete` | Delete Opening |  |
| `opening.edit` | Edit Opening |  |
| `opening.uncorner` | Take Corner Windows Apart |  |
| `window` | Window | `wn` |

`opening.edit` also takes `shutters`: a pair beside the frame, on the wall's outside face
(louvred, panelled or board and batten, half the opening's width or a size of its own, a
material, and hinges with a holdback). A pair that would overlap a neighbour, run past the
wall's end, or stand on an inside door, a garage door or a bay window is refused.

`opening.edit` also takes `windowBox`: a box under a window's sill, on the wall's outside
face, as wide as the frame or a size of its own, 0.2 deep and 0.2 high, with two brackets
under 1.5 m (three over) and plants from the library (default `plant-small`, five). A box on
a door, a bay window, a sill too low for it, or wider than the frame with shutters is refused.

`opening.corner` joins two flat windows at an outside corner of two walls (60° to 135°,
equal sills and head heights), moving each to the corner with its width kept; `post` is 0
(glass meeting glass) or 0.02–0.3 m. `opening.uncorner` takes them apart again. Inside
corners, bay and bow windows, and windows with shutters or a window box are refused.

## Architecture › Rooms and Levels

| Command | Name | Aliases |
|---|---|---|
| `level` | Level |  |
| `level.edit` | Edit Level |  |
| `level.delete` | Delete Level |  |
| `level.show` | Show Level |  |
| `level.up` | Up One Level |  |
| `level.down` | Down One Level |  |
| `moldingline` | Molding Line |  |
| `moldingline.delete` | Delete Molding Line |  |
| `moldingline.edit` | Edit Molding Line |  |
| `room` | Room | `rm` |
| `room.edit` | Edit Room |  |
| `room.label` | Room Label |  |
| `room.moldings` | Room Moldings |  |
| `room.framing` | Room Framing |  |
| `room.delete` | Delete Room |  |
| `roomdetect` | Room Detect | `rd` |
| `room.furnish` | Furnish Room |  |

## Architecture › Stairs and Railings

| Command | Name | Aliases |
|---|---|---|
| `railing` | Railing | `rl` |
| `railing.delete` | Delete Railing |  |
| `stair` | Stair | `st` |
| `stair.edit` | Edit Stair |  |
| `stair.delete` | Delete Stair |  |

## Architecture › Roof and Ceilings

| Command | Name | Aliases |
|---|---|---|
| `roof.framing` | Roof Framing |  |
| `framing.ceilings` | Ceiling Framing Plan (Framing) |  |
| `framing.roofs` | Roof Framing Plan (Framing) |  |
| `roofauto` | Roof Automatic (Roof) | `ra` |
| `roofplane` | Roof Plane (Roof) | `rp` |
| `roofplane.edit` | Edit Roof Plane (Roof) |  |
| `roof.delete` | Delete Roof (Roof) |  |
| `roof.edit` | Edit Roof (Roof) |  |
| `dormer` | Dormer |  |
| `dormer.delete` | Delete Dormer |  |
| `dormer.edit` | Edit Dormer |  |
| `skylight` | Skylight |  |

Dormers (gable, hip, shed, arched and eyebrow) go in straight, gambrel, mansard, arched,
curved and flat roofs, and skylights in straight slopes. `roof.edit` and `roofplane.edit`
take `gutters`: the gutter runs along the roof's edge and meets at outside corners on the
mitre; inside corners are cut on the mitre. There are no downspouts yet.
| `room.beams` | Ceiling Beams |  |
| `soffit` | Soffit |  |
| `soffit.delete` | Delete Soffit |  |
| `soffit.edit` | Edit Soffit |  |
| `tray` | Tray Ceiling |  |
| `tray.delete` | Delete Tray |  |
| `tray.edit` | Edit Tray |  |
| `wall.gable` | Gable End |  |
| `wall.roof` | Roof at Wall |  |

## Architecture › Foundation and Deck

| Command | Name | Aliases |
|---|---|---|
| `deck` | Deck | `dk` |
| `deck.edit` | Edit Deck |  |
| `foundation` | Foundation |  |
| `foundation.delete` | Delete Foundation |  |
| `foundation.edit` | Edit Foundation |  |

## Architecture › Kitchen and Bath

| Command | Name | Aliases |
|---|---|---|
| `backsplash` | Backsplash |  |
| `backsplash.delete` | Delete Backsplash (Delete) |  |
| `backsplash.edit` | Edit Backsplash |  |
| `cabinet` | Cabinet |  |
| `cabinet.delete` | Delete Cabinet (Delete) |  |
| `cabinet.edit` | Edit Cabinet |  |
| `cabinet.face` | Cabinet Face |  |
| `cabinet.fill` | Fill Cabinet Run |  |
| `countertop` | Countertop |  |
| `countertop.delete` | Delete Countertop (Delete) |  |
| `countertop.detach` | Detach Countertop |  |
| `countertop.edit` | Edit Countertop |  |
| `fixture` | Fixture |  |
| `fixture.delete` | Delete Fixture (Delete) |  |
| `fixture.edit` | Edit Fixture |  |
| `fixture.types` | Fixture Types |  |

## Architecture › Electrical and Lighting

| Command | Name | Aliases |
|---|---|---|
| `circuit.brightness` | Circuit Brightness (Electrical) |  |
| `connection` | Connection (Electrical) |  |
| `connection.delete` | Delete Connection (Electrical) |  |
| `connection.edit` | Edit Connection (Electrical) |  |
| `electrical.delete` | Delete Electrical (Electrical) |  |
| `electrical.edit` | Edit Electrical (Electrical) |  |
| `illuminance` | Illuminance |  |
| `lightfixture` | Light Fixture |  |
| `lightfixture.delete` | Delete Light Fixture |  |
| `lightfixture.edit` | Edit Light Fixture |  |
| `lightfixture.types` | Light Fixture Types |  |
| `lightset` | Light Set |  |
| `lightset.delete` | Delete Light Set |  |
| `lightset.list` | List Light Sets |  |
| `outlet` | Outlet (Electrical) |  |
| `outlets.auto` | Auto Outlets (Electrical) |  |
| `switch` | Switch (Electrical) |  |
| `view.electrical` | Electrical View |  |

## Architecture › Site and Terrain

| Command | Name | Aliases |
|---|---|---|
| `plant` | Plant |  |
| `plant.edit` | Edit Plant |  |
| `plant.delete` | Delete Plant |  |
| `site` | Site Location |  |
| `terrain` | Terrain |  |
| `terrain.contours` | Contours |  |
| `terrain.delete` | Delete Terrain |  |
| `terrain.modify` | Terrain Modifier |  |
| `terrain.modify.delete` | Delete Terrain Modifier |  |
| `terrain.query` | Terrain Elevation |  |
| `terrain.volumes` | Cut and Fill |  |

## Architecture › Dimensions and Schedules

| Command | Name | Aliases |
|---|---|---|
| `schedule` | Schedule |  |
| `schedule.delete` | Delete Schedule |  |
| `schedule.edit` | Edit Schedule |  |
| `view.dim` | View Dimension |  |
| `view.note` | View Note |  |
| `view.note.delete` | Delete View Note |  |

## Architecture › Views and Sheets

| Command | Name | Aliases |
|---|---|---|
| `elevation` | Elevation | `elev` |
| `elevations` | All Elevations |  |
| `planview` | New Plan View (Plan Views) |  |
| `planview.close` | Close Plan View (Plan Views) |  |
| `planview.delete` | Delete Plan View (Plan Views) |  |
| `planview.edit` | Edit Plan View (Plan Views) |  |
| `planview.list` | List Plan Views (Plan Views) |  |
| `planview.open` | Open Plan View (Plan Views) |  |
| `planview.stages` | Remodel Plan Views (Plan Views) |  |
| `project.info` | Project Information |  |
| `section` | Section | `sect` |
| `sheet` | Sheet |  |
| `sheet.delete` | Delete Sheet |  |
| `sheet.edit` | Edit Sheet |  |
| `sheet.list` | List Sheets |  |
| `sheet.picture` | Remake Picture |  |
| `sheet.open` | Open Sheet |  |
| `view.delete` | Delete View |  |
| `view.edit` | Edit View |  |
| `view3d` | 3D View |  |
| `viewsheet` | View Sheet |  |
| `walkthrough` | Walkthrough |  |

## Architecture › Render

| Command | Name | Aliases |
|---|---|---|
| `backdrop` | Backdrop |  |
| `build3d` | Build 3D |  |
| `look` | Render Look |  |
| `material` | Material |  |
| `paint.material` | Material Painter |  |
| `paint.object` | Object Painter |  |
| `paint.pick` | Material Eyedropper |  |
| `pick3d` | Pick 3D |  |
| `render` | Render 3D |  |
| `render.ladder` | Realism Ladder |  |
| `sun` | Sun |  |
| `sunangle` | Sun Angle |  |
| `sunangle.delete` | Delete Sun Angle |  |
| `sunangle.list` | List Sun Angles |  |
| `sunstudy` | Sun Study |  |

`look` and `render` take `bounceLight` (on by default, saved only when off): the shaded styles
light each room from probe grids worked out for that room — sky through its windows plus what
bounced — instead of one flat room light. Render Look's tool has a **Bounce light** keyword
(on/off). `render`'s reply says `bounceLight`: `done` when the grids lit the picture, `off`
when they did not, `fallback` when the card had no room for it and the picture was drawn with
the flat light instead. A room whose wall a cutaway takes away has the flat light while one looks in from outside. `illuminance` with `method: "probes"` answers the same grids at a point
(lux, rooms, probes, rays and seconds). Clay, the drawing styles, hidden-line, technical,
glass-house and the outdoors do not move with the switch, and a saved camera keeps its own look.

## Architecture › Library

| Command | Name | Aliases |
|---|---|---|
| `arch.default` | Set as Default |  |
| `furnishing.center` | Center Furnishing |  |
| `furnishing.delete` | Delete Furnishing |  |
| `furnishing.edit` | Edit Furnishing |  |
| `library` | Library |  |
| `library.add` | Add to User Catalog (User Catalog) |  |
| `library.copy` | Copy to User Catalog (User Catalog) |  |
| `library.delete` | Delete Library Item (User Catalog) |  |
| `library.edit` | Edit Library Item (User Catalog) |  |
| `library.filter` | Library Filters |  |
| `library.filter.apply` | Apply Library Filter |  |
| `library.filter.delete` | Delete Library Filter |  |
| `library.icon` | Library Icon |  |
| `library.install` | Install Catalog |  |
| `library.item` | Library Item |  |
| `library.local` | Local Catalog |  |
| `library.pack` | Edit Catalog Entry (Catalogs of This Drawing) |  |
| `library.pack.delete` | Delete Catalog Entry (Catalogs of This Drawing) |  |
| `library.packs` | Catalog List (Catalogs of This Drawing) |  |
| `library.place` | Place From Library |  |
| `library.tag` | Tag Library Item |  |
| `library.trash` | Library Trash (User Catalog) |  |
| `material.new` | New Material (User Catalog) |  |

## Architecture › Detect

| Command | Name | Aliases |
|---|---|---|
| `archdetect` | Detect from Linework |  |

## Dimension menu (arch3d additions)

| Command | Name | Aliases |
|---|---|---|
| `dimauto` | Auto Exterior Dimensions |  |
| `dimdrive` | Drive Dimension |  |

## Not on a menu: command line, CLI and MCP only

| Command | Name | Aliases |
|---|---|---|
| `arch.demolition` | Demolition List |  |
| `arch.inspect` | Arch Inspect |  |
| `arch.opening.move` | Move Opening |  |
| `arch.sample` | Arch Sample |  |
| `arch.status` | Object Status |  |
| `camera` | Camera |  |
| `camera.delete` | Delete Camera |  |
| `camera.edit` | Edit Camera |  |
| `camera.list` | List Cameras |  |
| `room.furnish.list` | List Furnished Rooms |  |
| `camera.orbit` | Orbit Camera |  |
| `camera.reset` | Reset Camera |  |
| `camera.use` | Use Camera |  |
| `denoiser.info` | Denoiser Info |  |
| `plant.species` | Plant Species |  |
