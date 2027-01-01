# arch3d — design log

Branch `arch3d` (fork of `storytold/cadcraft`, v0.10.0). Running log for *draw a plan, get the house in 3D*. One commit per phase, each ending at a ⛔ checkpoint.

The sections for phases 1–15 were condensed at the phase-16 checkpoint (2026-11-11); their full text is `docs/arch3d/DESIGN.md` at commit 97e939f25 and before. The sections for phases 16, 17 and 20 were shortened at the phase-21 checkpoint (2026-11-15); their full text is this file at 131a10fa7. The phase-19 and phase-21 sections and the phase-18 and phase-19 plans were shortened again at the phase-22 checkpoint (2026-11-25); their earlier text is this file at 57ae979e4. At the phase-23 checkpoint (2026-12-08) the phase-23 plan became the phase-23 section; the plan's text is this file at 7d04629e9. At the phase-24 checkpoint (2026-12-09) the phase-24 plan became the phase-24 section, its decisions were renumbered 95–99 (the plan had reused 84–88), and the phase-22 and phase-23 sections were shortened; the earlier text is this file at 61ac15a71. At the phase-25 checkpoint (2026-12-10) the phase-25 plan became the phase-25 section and the phase-24 section was shortened; the earlier text is this file at d8625651e. At the phase-26 checkpoint (2026-12-11) the phase-26 plan became the phase-26 section, its decisions 108–115 moved into the list with 116–118 added, and the phase-25 section was shortened; the earlier text is this file at ae01f97f5. At the phase-18 checkpoint (2026-12-11, held back since the phase's last merge on 2026-11-15) the phase-18 plan became the phase-18 section, placed after phase 17, with decisions 119–125, and the phase-26 section was shortened; the earlier text is this file at 709eb1250. The checks under `tests/acceptance/phase-N/` hold the numbers.

---

## Phase 0 — survey

- Workspace `crates/*`, `apps/*`, `xtask`; edition 2024, rust 1.90, MIT OR Apache-2.0. `unsafe_code = forbid`; crate roots deny unwrap/expect/panic/todo.
- Layers (`xtask/src/layers.rs`): L0 `geom`,`color` (`dxf`,`dwg` standalone) → L1 `doc` → L2 `constraints`,`fonts`,`render` → L3 `io` → L4 `engine` → L5 `ui-egui`,`mcp` → apps.
- Roadmap: 3D is 2%; `docs/gaps.md` F24 is *AutoCAD* 3D — untouched; our work is additive with its own ARCH-* rows.
- **Entities:** `Entity{handle,kind,common}`; `Common.xdata` travels with COPY/MIRROR/ARRAY. `EntityStore` is copy-on-write, so whole-drawing undo is cheap.
- **Commands:** everything user-visible is a `CommandSpec`; one implementation, two paths — JSON `Session::execute` (MCP/CLI/scripts, hostile input validated, never clamped) and interactive `Session::start`. Both under `catch_unwind`.
- **Undo:** full-`Drawing` snapshot stack. *Consequence:* anything that must undo/autosave/audit/round-trip lives inside `Drawing`.
- **Selection/grips/snaps:** `select.rs`, `spatial.rs`, `grips.rs::stretch_grip` (drags run a `grip.*` command), `snap.rs`.
- **Rendering was 2D only:** `render::build(space) -> DisplayList` through an `egui_wgpu::Callback`, no depth buffer. The 3D viewport was new work.
- **DXF custom data:** `CADCRAFT` app XDATA + XRECORDs in the named-object dictionary; `dxf_region.rs` shows the proxy-graphic pattern.
- **MCP:** a small generic tool set; `execute` forwards to `Session::execute`. No MCP tool per arch command — commands are the API.

## Crate layout (as built)

Precedent: **`constraints` (L2) — data in `doc`, algorithms in a peer crate.**

| Crate | L | Contents |
|---|---|---|
| `doc/src/arch.rs`, `doc/src/arch/*` | L1 | `ArchModel` on `Drawing::arch` with `arch_revision`/`touch_arch()`: walls, openings, rooms, levels, roofs, stairs, railings, cameras, views, `site` (location, terrain, modifiers, plants), `light` fixtures, `finish`, `casework` (cabinets, fixtures), `furnishing` + `symbols`/`images`, `paint`, `backdrop`, `defaults`, `electrical` (devices, connections, light sets), `LevelKind`, `Wall.top_level`, `plan_level`. **Phase 16:** `Room.flat_ceiling`/`ceiling_stack`, `Tray` (tr<n>, +0x78000), `Soffit` (sf<n>, +0x80000), `Foundation` (fd<n>, +0x88000). **Phase 17:** `detail.rs` (stair risers/stringers/underside/plan cut and per-side rails; railing `inset`, `host`, `auto`; deck board direction and rails; opening grille, top, sill and casing sides; door style `fixed`). **Phase 18:** `countertop.rs` (`Countertop` ct<n>, +0xC0000, edges with move, sagitta, profile, waterfall; `Backsplash` bs<n>, +0xC8000), `molding.rs` (`RoomMolding` on `Room.moldings`, `MoldingLine` ml<n>, +0xD0000, `Soffit.no_moldings`), in `casework.rs` `Fronts::Open`, `FaceLayout`, `Construction`, `FrontMount`, `CornerPref`, shelves, `filler`, crown and light rail, `backsplash_off`; `finish.rs` gains Concrete, Tile, Carpet, Drywall, Plaster; wall type `Glass`, the wall split (height, lower and upper type), `OpeningKind::Niche`, door style `shower`. **Phase 19:** `look.rs` (`Look`, `Technique`, `ExposureSetting`, `ToneMap`, `SunLook`, `SkyLook`, `MoonLook`, `ClipBox`, `SunAngle`; `ArchModel.look` / `sun_angles` / `hdr_images` / `active_camera`; `Camera3d.look` / `saved` / kind `overview` with `level`, `lower_levels`), `LightKind::Strip` and `LightFixture.tray`, backdrop kinds `sky` and `hdri` with intensity, rotation and horizon. **Phase 20:** `planview.rs` (`PlanView`, `PlanKind`, `AnnotationSet`, `RoomLabelShow`, the seven templates; `ArchModel.plan_views` / `open_plan_views` / `active_plan_view`), `autodim.rs` (`ArchModel.auto_dims`), `Room.label_area`; `doc/src/tables.rs` `LayerState` gains wildcard `LayerRule`s. **Phase 21:** `sheet.rs` (`Schedule`, `Sheet`, the sheet set; `ArchModel.schedules` / `sheets` / `sheet_set`), `ViewKind::Interior`, `ArchView` room / wall / `notes`, `ViewGeometry` patterns / indicators / labels, `ArchKind::Cabinet` / `Fixture`, `RoomLabelShow.numbers`. **Phase 22:** `Look.lens` (projection, compression, shift, aperture, focus), `Look.film`, `SunLook.disc`, `Technique::Photoreal`; `photo.rs` (`PhotoSettings`, the rung table `rung(n)`). Phases 23 to 26 added nothing here (phase 24 uses phase 4's `Wall.roof_directive`). Handle offsets by kind below `ARCH_HANDLE_SPAN 0x100000` (decision 10). |
| `geom` | L0 | `skeleton` (straight and weighted/roof skeleton, inset/outset), `region::Arrangement`, `tin`, `cdt`, `tin_ops`. |
| `arch` | L2 | `wall`, `graph`, `join`, `opening`, `symbol`, `room` (detection, `room_at`), `poly`, `area`, `label`, `roof`, `roofedge`, `stair`, `railing`, `sun`, `detect` (ARCHDETECT pipeline + `score`), `terrain` (`SiteSurface`, mesh, contours, volumes, csv, pad, retaining), `plant`, `site`, `light`, `ies`, `casework`, `casework_layout`, `library` (records, search, history, fits, place), `furnishing`, `paint`, `electrical`, `connections`, `outlets`, `grade`. **Phase 16:** `ceiling` (`mod`: the ceiling point query; `stack`, `vault`, `tray`, `soffit`, `overhead`), `foundation`. **Phase 17:** `stair_geom`, `stair_layout`, `stair_symbol`, `stair_well`, `flight_cut`, `deck`, `railing` (`RailSurface`, posts), `railing_auto`, `opening_top`. **Phase 18:** `room_finish` (the template, `unpainted_finish`), `molding_profile`, `molding_runs`, `molding_wrap`, `molding_line`, `countertop`, `countertop_edit`, `backsplash`, `casework_face`, `casework_corner`, `casework_fill`, `casework_shelves`, `casework_molding`, `casework_symbol`. **Phase 19:** `hdr` (Radiance RGBE reader), strip paths and photometry in `light`, `light_symbol`. **Phase 20:** `plan/` (`annotate`, `PlanAnnotation`, line and label kinds, `active_view`; `labels`, `ceiling`, `roof`, `reference`, `layers`), `dimension` (arch attachments), `autodim`, `drive`. **Phase 21:** `schedule` (rows, grouping, numbers), `interior` (the room box of an interior elevation), `plan/tags`, `plan/callouts`. Phases 22 to 26 added nothing here. |
| `arch3d` | L2 | `build`/`SceneCache` → `Scene3d`; `mesh` (profile prisms; several holes in one profile are bridged), `walls` (elevation profiles + holes), `openings`, `floors`, `roof`, `stairs`, `railing`, `probe` + `ray`, `camera`, `pick` (BVH), `edges`/`hlr`/`section`, `site`, `plant`, `fixture`, `light` (illuminance), `incremental`, `finish`, `uv`, `texture`, `casework`, `furnishing`, `paint`, `icon`, `electrical`. **Phase 16:** `ceiling` (`stack`, `vault`, `tray`, `overhead` clipping), `soffit`, foundation meshes, `wall_rise`; `build3d` `parts`. **Phase 17:** `stair_parts`, `flight_cut`, `railing_parts`, `deck_frame`, grilles and shaped tops in `openings`; `texture::board_finish`. **Phase 18:** `sweep` (the one mitred sweep), `molding/` (`room`, `line`), `countertop`, `backsplash`, `cabinet_parts/` (`counter`, `corner`, `filler`, `frame`, `shelves`, `appliance`, `molding`), `wall_glass`, `niche`; `incremental::object_kind_of`, `probe::arch_kind`, `PickHit.owner`. **Phase 19:** `sky` (Preetham sky, twilight fade, `moon_dir`, stars), `view_filter` (`ViewFilter`: cutaway hidden set, clip box, near clip, overview levels), `Scene3d.horizon`, strip meshes and strip illuminance, normal-map generation in `texture`. **Phase 21:** `views/` (refresh, interior elevations, patterns, indicators and tags, interior dimensions, note resolution), `hlr::visible_segments`, `texture::tile_size`; `tests/gallery_tool.rs` runs the gallery tool's Python tests from the Rust gate. **Phase 22:** `lens` (the one lens function: `dir_to_frame`, `frame_to_dir`, `project_point_lens`, `ray_at_lens`, `blur_diameter_px`), `material_ext` (`MaterialExt`, the name table `ext_for`, `resolve`), `calibrate` (the test scene of spheres, boxes and point lights). |
| `render` | L2 | `arch.rs` (arch geometry → DisplayList tagged with proxy handles; views with their patterns, indicators, tags and notes on their layers; the plan of `plan_level`; the stair symbol; the plan annotation pipeline's lines and labels, reference lines beneath the poché, auto dimensions filtered by shown level; a plan-view viewport drawn from a copy of the drawing with that view applied), `arch_site.rs`, `arch_casework.rs` (since phase 18 corner symbols, fillers, custom counters and backsplashes), `arch_furnishing.rs`, `arch_electrical.rs`, `arch_ceiling.rs`. |
| `io` | L3 | `dxf_arch.rs` (`CADCRAFT_ARCH` XRECORD, payload up to 192 MiB; save-time proxies incl. `CADCRAFT-STAIR` symbol roles; since phase 18 the payload carries moldings, countertops and backsplashes, molding lines on `A-FLOR-TRIM`), `dxf_site`, `dxf_casework`, `dxf_furnishing`, `dxf_electrical`, `dxf_ceiling`, dimension assoc xdata snap code 7 (phase 20), entity-link xdata `CADCRAFT_ARCH_LINK` kept raw by the reader (phase 21), `glb.rs` (own glTF 2.0; `node_names`, `shares_a_node`; `normalTexture` and strip nodes since phase 19; the KHR clearcoat, anisotropy, sheen, transmission and volume extensions since phase 22), `glb_lights`, `obj`, `png`, `step`, `ifc/*` (phase 18: `IfcCovering` SKIRTINGBOARD / MOLDING, the Glass material, recess openings), `gltf_read`, `image_read`, `library` (embedded sample set, incl. the sample HDRI). |
| `render3d` | L5 | `pipeline` (PBR), `light`, `lights`, `lit`, `lit_frame`, `shadow`, `shadow_atlas`, `edges`, `adapter` (one adapter request at a time per process), `offscreen` (`Style`: shaded, shaded-edges, hidden-line, glass-house, clay, technical, line-drawing, vector, watercolor, duotone), `drawing` + `drawing.wgsl` and `drawing_geometry.wgsl` (the last four, decision 171), `final_render`, `pathtrace/*` + WGSL `pt/*`, `textures`, `backdrop`. **Phase 19:** `look` (`lighting_for`), `frame_look`, `exposure` (meter, EV100, tone curves), `environment`, `sh`, `pathtrace/env`, `pathtrace/spec_albedo`. **Phase 22:** `lens` (`LensOptions`), `warp` + `warp.wgsl` (the raster post-warp), `film` (CPU), `tza` (weight reader, `info`), `unet` (CPU reference network), `look::apply_photo`; `pathtrace/lens`, `edge_table`, `adaptive`, `learned`, `post` (denoiser choice, film, kept linear image); WGSL `pt/lens`, `edges`, `bsdf_ext`, `bsdf_trans`, `variation`, `sun_disc`, `clamp`, `adapt`, `unet`; `tests/oidn_reference.rs` with `tests/fixtures/oidn-kitchen`. **Phase 25:** the default backdrop draws a sky above the horizon and ground below it in every shaded style (`backdrop.rs`, `shaders/backdrop.wgsl`, `offscreen.rs`). |
| `gpu-optin` | — | The workspace's only unsafe code: wgpu's experimental-feature token for ray queries, a pipeline cache read from disk. |
| `engine/src/cmd/arch/*` | L4 | One module per command family. **Phase 16:** `tray`, `soffit`, `foundation` (+ `.edit`, `.delete`), `room {flatCeiling, ceilingStack}`, `build3d {ceiling, level}` and `parts`. **Phase 17:** `stair` detail params and `stair.edit`, `deck {boardDirection, rails}` and `deck.edit`, `railing {postSpacing, inset}`, `window {grille, topShape}`, door style `fixed`, `arch.inspect {decks}`. **Phase 18:** `countertop` (+ `.detach`, `.edit`), `backsplash` (+ edit, delete), `cabinet.face`, `cabinet.fill`, `cabinet_opts/` (fronts, corner, shelves, molding, backsplash: parsed once, applied by a fallible `apply` before `validate_cabinet`), `room.moldings`, `moldingline`, `niche`, `wall.split`, door style `shower`; inspect modules `countertop_inspect`, `cabinet_corner_inspect`, `cabinet_molding_inspect`, `room_finish_inspect`. **Phase 19:** `look`, `sunangle`, `backdrop {kind: sky | hdri}`, `camera` look keys with `camera.reset` / `.edit` / `.use` / `.orbit` and kind `overview`, `lightfixture {type: LED strip, …}`, look params on `render`, `illuminance` and `pick3d`, `arch.inspect {cameras, sunAngles, lights}`; `engine::view_look`. **Phase 20:** `planview` (+ `.edit`, `.delete`, `.open`, `.close`, `.list`), `room.label`, `dimauto`, `dimdrive`, `export {planView}`, `view.electrical` as a plan view, `arch.inspect {plan, planViews, dimensions, autoDims}`. **Phase 21:** `opening.edit`, `schedule` / `.edit` / `.delete`, `elevation {room, wall | side}`, `view.note` / `view.dim` / `view.note.delete`, `sheet` / `.edit` / `.delete` / `.open`, `plot` / `exportpdf {sheets}`, `arch.inspect {schedules, sheets, sheetSet, numbers}`; post-command passes `refresh_schedules` and `prune_sheets`; deferred view regeneration. **Phase 22:** lens, film and `sun.disc` look keys; `render_photo`; `denoiser.info`; `render.ladder`; `pick3d` through the lens. **Phase 23:** every Architecture command's `.menu(…)` path gains its group (and a subgroup where needed); the interactive `wall` tool makes each wall as its second point is clicked; no id, alias or param changed. **Phase 24:** in `wall.rs` the interactive run closes on a pick of its first point (`close_run`) and the new command `wall.gable`; `roofauto {}` reads the walls' stored directives; `arch.inspect {walls}` rows gain `roof`. **Phase 25:** an `.interactive(…)` prompt machine in each tool's own module (level, foundation, roofauto, roofplane, tray, soffit, niche, wall_split, roomlabel, room_moldings, countertop, backsplash, cabinet_fill, electrical, lightfixture, connections, outlets_auto, lightset, site, terrain, terrain_query, plant, autodim, schedule, views (elevation, section), view (camera), sheets, sun, look, backdrop, archdetect, dimdrive, planview, paint, opening (`MoveOpeningM`), opening_edit); stair, deck and railing finish by clicks; `casework.rs` backs a clicked cabinet or fixture onto the wall it is near; the new command `project.info` in `title_block.rs`; no other id, param or reply changed (decision 102). **Phase 26:** `EngineError::sentence()` (`error.rs`), used where `session/interactive.rs` echoes a refusal at a prompt; `opening_edit.rs` asks for a grille as two numbers and offers Swing and Style values as keywords; `paint.rs::plan_target` (the painter's click decides the surface), a Material keyword, a Library answer and a 3D surface key for the running painter. Phase 7's `viewsheet` is unchanged. `engine::library` (catalogs, `LibraryIo`). `grips.rs` has a stretch grip for countertops. |
| `ui-egui` | L5 | `pane3d.rs` (the 3D pane's drawing: ten styles, walkthrough, pick → 2D selection, Finalize, own `SceneCache`; lit from the look and drawing the look's filtered scene, with a look row whose edits are queued commands run by `apply_look`; Photoreal technique and Projection chooser since phase 22), `archdetect_review.rs`, `library_panel.rs`, `electrical_tools.rs` (incl. the level picker); `plan_tabs.rs` (phase 20); a double-click on a callout runs `sheet.open` (phase 21). **Phase 23:** `workspaces.rs` (`WorkspaceKind`, the Home Design arrangement, `switch`, the `workspace` command, `workspaceView`), `workspace_file.rs`, `view3d_panel.rs` and `docking::Panel::View3d` (`LAYOUT_VERSION` 3, minimum 2), `start_page.rs` (`home.new`, `home.sample`), the Architecture tab in `palettes`, `workspace.catalog` in `menus.rs`, the switcher and 3D toggle in `chrome.rs`, arch entries in `context_menu.rs`; tests `tests/ui_script.rs` (the script driver) and `tests/home_design_demo`. **Phase 24:** `canvas/press.rs::arch_pick`; in `pane3d.rs` the automatic fit, the default look with sky light, and controls in two rows with a More menu; status bar layout in `chrome.rs`; Gable End in `context_menu.rs` and `palettes/arch_fields.rs`; `workspaceView` gains `view3d {autoFit, pictureRect, modelRect, controlRows}` and `statusBar`; the driver (`tests/support/ui_runner.rs`) gains `plan`, indexed `label` and `text` steps (and `scroll`); `tests/guide_sections.rs` replays the guide. **Phase 25:** prompt keywords drawn as clickable widgets in `cmdline.rs`, with the control method `cmdline.state` (prompt, running command, keywords, history tail); in `pane3d.rs` the saved-camera picker and the two control rows without the electrical device buttons, reported widget by widget as `workspaceView.view3d.controls [{label, rect}]`; room name and floor finish, and foundation kind and depth, in `palettes/arch_fields.rs`; the Material Painter in the Architecture tool set (`palettes/architecture.rs`); the Detection Review panel opened by the Detect tool; `guide_sections.rs` gains the left-out rule, the gap cap and the planned-sections list. **Phase 26:** in `cmdline.rs` an options strip for a prompt too long for the input row and, in Home Design, a command strip under the plan instead of the floating bar (Drafting keeps the floating bar); `cmdline.state` gains `rect` and `keywordWidgets [{keyword, rect}]`; `view3d_see.rs` (control method `view3d.see`); the Library answers a running Material Painter and a 3D click paints the struck surface; the driver gains `keyword` and `see` steps; `guide_sections.rs` gains the text rule (`typed_choice`, `typed_at_prompt`) and `CADCRAFT_GUIDE_SECTIONS`; six standalone tests `tests/guide_p26_*.rs`. **Phase 27:** Drafting docks the command line too (`docks_command_line` for every workspace); `ui.inspect` gains `popup`, `menuBar`/`popupRect` and `layout`; `see` gains the plan form (control method `plan.see`) and the 3D click form; the driver gains `in`, `scroll … to` and `double`, and refuses a label on a widget that is not visible or a twin label without `in`; `guide_sections.rs` gains the picture rules (a see after a model change, no open menu at a shot, no twin by a bare index) and the new step keys; the phase-26 guide tests live in `tests/it`. |
| `cadcraft`, `cadcraft-web` | — | The native app reads and writes the workspace file through `ui-egui::workspace_file`; the web app keeps the workspace with its dock layout in `panel_layout.rs`. Both start a first run in Home Design. |
| `cadcraft-cli` | — | `convert` (detects first when there are no arch objects; `.glb`, `.obj`, `.ifc`), `run --cmd / --cmd-file FILE.json / --export / --save` (view regeneration deferred across its steps), `render … --camera --style --sun --ground --adapter --final [raster|path]` (exit 3 `NO_ADAPTER`), the session renderer (`render_hook`; it resolves the look and the photo settings, and also renders a sheet's camera image). |
| `tools/showcase` | — | `render_all.py` (Python 3, standard library): replays the showcase scripts through `cadcraft-cli` and writes the gallery, its manifest and contact sheet; the full gallery (look cameras, plan views, interior elevations, sheet images, `drawing-set.pdf`, and since phase 22 three ladders and three 1920 × 1080 Photoreal finals) is behind `--full`; `--no-set` and `--no-photo` skip parts of it. Its step list is a pure function tested by `test_render_all.py`. |
| `docs/arch3d/guide`, `tools/guide` | — | **Phase 24:** the scripted user guide: `README.md` (the section format and rules) and 28 `sections/<nn-slug>/section.json`; `build_guide.py` (Python 3, standard library) runs the guide test with `CADCRAFT_GUIDE_OUT` and writes `index.html`, a Markdown file per section, `img/` and `GAPS.md` (`--only`, `--no-render`); `test_build_guide.py`. No picture or built page is committed. **Phase 25:** every section rewritten to interface steps; the README describes the tools as they now work and the left-out list. **Phase 26:** sections 04, 06, 09, 12, 13, 15 and 23 click their choices (`keyword` steps) and prove their pictures (`see` steps); the README has the `keyword` and `see` steps and the text rule. |

## Decisions

1. **Arch model lives in `Drawing`** (undo is a whole-`Drawing` snapshot). Data in `doc`, algorithms in `arch`.
2. **One source of truth: the arch object, not its linework.** Plan geometry is generated at draw time; DXF proxies are written only on save and not read back when arch data is present.
3. **No 3D CSG.** Walls are cut by 2D boolean on the wall *elevation profile*, then extruded; slabs/ceilings the same on room polygons; roof planes are prisms; stairs a stepped prism. Since phase 17 the same profile carries flight cuts and shaped window tops. A profile with several holes (a window and a niche) is bridged into one ring, and that case has its own test (`arch3d/tests/window_and_niche.rs`).
4. **Pure Rust, no new heavy deps.** Own glTF/OBJ/STEP writers, glTF reader and Radiance HDR reader; MIT/Apache-2.0/BSD/Zlib, wasm-compatible.
5. **The 3D pane renders offscreen** into its own colour+depth textures and presents as an image; identical on WebGPU and WebGL2.
6. **MCP stays generic.** Commands are the API.
7. **Incremental rebuild first-class:** `arch_revision` + per-object inputs (decision 33).
8. **Never crash, always deterministic:** caps, `get()`, checked arithmetic, property/fuzz tests.
9. **Additive to AutoCAD parity**; arch commands are new ids under `Architecture`.
10. **Proxy handles, not entities:** `ARCH_HANDLE_BASE = 0xFFFF_FFFF_0000_0000` + kind offset + id. Offsets: walls `+0`, openings `+0x8000`, rooms `+0x10000`, roofs `+0x18000`, stairs `+0x20000`, railings `+0x28000`, views `+0x30000`, terrain `+0x38000`, plants `+0x40000`, light fixtures `+0x48000`, cabinets `+0x50000`, fixtures `+0x58000`, furnishings `+0x60000`, electrical `+0x68000`, connections `+0x70000`, trays `+0x78000`, soffits `+0x80000`, foundations `+0x88000`; phase 18: countertops `+0xC0000`, backsplashes `+0xC8000`, molding lines `+0xD0000`. Phases 19 to 26 add no offset. Dormers and skylights: `+0xA0000`. JSON spells every handle one way (`handle_json`). `grips.rs::arch_id_from_handle` is the single disambiguator.
11. **Rough vs finished separate** (`ROUGH_ALLOWANCE` one constant).
12. **Placement limits, area rules and code limits are data in `arch`**, so commands/CLI/MCP/`ARCHDETECT` agree. Commands validate through these and **refuse — never clamp**.
13. **Shared structs** are built outside their declaring file only as `Type{required,..Default::default()}` or via a constructor; `cargo xtask literals` enforces it.
14. **Derived, never stored,** when a quantity follows from others (`Level::floor_to_floor()`; grade classes; the finished ceiling; a deck's frame; a room's ceiling text; schedule numbers and rows; a named sun angle's direction; what a Photoreal rung switches on; a room type's template finish; an automatic counter; a corner cabinet; a backsplash's segments).
15. **Probing, not counting, proves geometry.** Any new 3D feature adds probeable solids.
16. **Roofs are generated, then owned.** A `ROOFAUTO` roof regenerates while its walls change; `roofplane.edit` sets `hand_edited`. Generation is all-or-nothing.
17. **A stair's well is derived from headroom, and the hole is applied from the stair** (`well_holes_for`); the code never invents a room to hold a hole.
18. **One camera, below the renderer.** The camera math lives in `arch3d` and `render3d` re-exports it; `ray_at` inverts `project_point`.
19. **Picking is a CPU ray cast** against `Scene3d` (BVH, deterministic ties). The struck *part* picks the handle range, since ids number per kind. Since phase 19 the ray is cast against the scene filtered by the view's cutaway, clip box and near clip; since phase 22 it leaves through the view's lens.
20. **WebGL2 limits everywhere.** Devices use `downlevel_webgl2_defaults()` (the path tracer asks for its own compute device); shadow maps are read with `textureLoad`; `--adapter fallback` always exists.
21. **Views are linked objects stored with their geometry** (`ArchView` + generated lines, rings, dims, patterns, indicators, tags and notes, regenerated in `after_command` inside the command's undo step). `render` cannot call `arch3d`, so it draws the stored geometry.
22. **`ArchKind` travels with every generated line and ring;** `ArchKind::from_part(part_of(mesh))` is the one mapping. Since phase 21 casework maps to `Cabinet` / `Fixture`, not to a wall.
23. **Arch linework shows through paper-space viewports** and so in layout plots.
24. **One meaning of opening offset (the centre), and arch drawings are metre drawings** (`$INSUNITS 6`); accepting detection candidates in a non-metre drawing converts the whole drawing in the same undo step.
25. **Detection is a pure pipeline in `arch::detect`**; candidates carry confidence and evidence; layer names raise a score and are never required.
26. **The terrain is a surface; the mesh samples it.** `SiteSurface` is the one answer to *how high is the ground here*. The mesh must be closed, and every mesh change carries a closed-mesh test.
27. **Site location is data the sun reads** (`north_direction`, `true_to_drawing`).
28. **Site objects have their own handles and probe parts.**
29. **The path tracer accumulates sums; every reader divides.**
30. **GPU process state is touched one thread at a time.** Headless instances are made under one lock, never with wgpu's DEBUG flag; adapter requests also take turns.
31. **Every export names one object alike and is reproducible** (`glb::node_names`; GlobalIds are hashes of keys; `SOURCE_DATE_EPOCH`; no `HashMap` iteration order in output).
32. **A writer of a text format is tested by parsing what it wrote** (`crates/engine/tests/ifc_step_grammar.rs`); a new IFC entity adds its count there.
33. **An incremental build is the full build, cached by its inputs.** A new 3D object kind adds its section, its inputs, and its edits to `crates/engine/tests/scene_cache_equals_full.rs`.
34. **A timing bar measures the work, not the host,** and a performance check also bounds the work done.
35. **A process-wide hook has one installer** (`LibraryIo`, `IoHooks`: `OnceLock`); unit tests use `library::testing::install_io`.
36. **Coverage comes from what the kernel knows** (the path tracer's per-pixel hit count decides where the backdrop goes, and the share of a pixel's paths that went straight past the scene or through its clear glass how much of a picture shows there).
37. **Meshes compare within a tolerance** (1e-5), never by rounded keys.
38. **Levels are free; a wall's vertical extent is derived.** `Wall::spans_level` is the one selector; `bottom_z`/`top_z` the one source of heights.
39. **Up and down come from elevations, never from level order.** An integer `level` param is the level's index.
40. **Grade classes and areas are computed on read.**
41. **A light set is a view of the lights; a circuit's brightness is an edit.**
42. **A check runs against today's CLI before it is locked, and must stop at a product assertion** (an exception, or a pass, is a check defect).
43. **A scripted model is checked for where things are, and a test segment never edits what its test judges.** Containment is measured against **walls**, and the lead writes the assertion's geometry (which box, which room) into the spec.
44. **A room stores its rough ceiling; the finished ceiling is derived.** Finished = rough − the finish stack, or the roof underside for a vaulted room, plus trays, minus soffits. One point query in `arch::ceiling` answers it everywhere.
45. **What lies over a point is one query** (`arch::ceiling::overhead`): the floor of the level above, an Open Below over it, or the roof underside. Room, ceiling and level edits that would cross it are refused naming the room; roof edits are never refused, and leave a clipped ceiling and a warning.
46. **Open Below rooms are owned, not detected.** `roomdetect` keeps them, with their ids, and cuts them again.
47. **Foundations are derived from the exterior walls with no level below them.** `FOUNDATION` stores a type and a footing depth and creates no walls.
48. **A demo the brief puts on the showcase house goes on the showcase house.** Phase 16 did not at first; later phases did, and since `p21t-showcase-house-c` `bilevel.json` itself carries phases 16 to 19, with phases 20, 21 and 22 as scripts replayed after it (`phase-20-showcase.json`, `phase-21-showcase.json`, `phase-22-showcase.json`). The rendered side is closed too: the operator re-rendered the gallery on 2026-11-16 (5b4e78eca), 2026-11-23 (b21761b85) and, with phase 22's ladders and finals, on 2026-12-06 (62f250d8f).
49. **A stair's `start` is the centre of its bottom nosing line, everywhere.** One module (`arch::stair_geom`) gives tread spans and the nosing line.
50. **Automatic objects are made by the command that makes their host, never on load.** A drawing saved before the feature keeps exactly what it had.
51. **A mesh's owner comes from its material prefix, its part from `part_of`.** A part name may be shared by kinds (`post`, `footing`), so a per-object count is read from `arch.inspect`.
52. **A merge message is not evidence.** A segment's stated deliverable is confirmed in the tree at the checkpoint by reading the merge's file list. Cases: `p19-pane` (merged only tests), `p21t-showcase-house-b` (merged only tests), `p21t-gallery-tool` (an empty test file), and in phase 24 five guide-section segments merged without their `section.json`; each was landed by a later segment. A merge whose diff lacks the files its spec lists should be refused by the merger, not found at the checkpoint (decision 100 is the gate that does it for the guide).
53. **A plan view is a CADCraft layer state with rules, not a second layer system.** The templates are implicit defaults, and the plan with no view open draws as before (but see decision 60 for callouts).
54. **Plan annotation is one pipeline, made at the shown level.** `arch::plan::annotate(model, view, level)` produces every generated plan line and label. `render` draws it, `arch.inspect {plan}` reports it and `export {planView}` writes it.
55. **Building dimensions are CADCraft dimensions with an arch attachment.** Auto rows are ordinary associative dimensions regenerated inside the command's own undo step; a row edited by hand is never regenerated. Measurements in `arch.inspect` are computed from the geometry on read.
56. **A script that a later phase builds on is replayed against the commands as built before that phase scripts on it.** A demo script is replayed whole by its own segment's gate.
57. **A schedule is a CADCraft TABLE linked to a record; its content is derived.** The TABLE is found by link xdata (`CADCRAFT_ARCH_LINK`, role and key), which survives handle changes on load. Rows, grouping and numbers come from `arch::schedule` on every read.
58. **A sheet is a CADCraft layout; its content is ordinary entities linked to the sheet record.** Locked viewports, a title-block INSERT, an IMAGE for a camera render. The multi-page PDF is the existing `layouts` plot path fed in sheet order.
59. **A viewport of a plan view draws a copy of the drawing with that view applied,** so sheets can show different levels and views whatever the session shows, and the session is never touched.
60. **Annotation on a linked view belongs to the view, not the model.** Notes are stored in view coordinates or attached to a corner of an object's lines and resolved after each regeneration; they change no 3D and do not bump `arch_revision`. Likewise callouts belong to placed sheets and draw in the plan whether or not a plan view is open.
61. **View extras never change a view's extent.** Patterns, indicators, tags and notes sit on their own layers and are left out of the extent and the overall dimensions, so phase 7's numbers hold.
62. **A look is data, resolved in one place.** `Look` is stored once for the drawing and complete on each saved camera (captured at save, with `Camera3d.saved` for `camera.reset`); a camera without a look follows the drawing's. Every `render`, `illuminance` and `pick3d` resolves the effective look (`effective_look`) and overlays its own params through the one parser `apply_look_params`; the pane reads the same answer through `engine::view_look`. A render's reply echoes the look it drew with, so a check compares looks, not only pixels.
63. **Light is physical, and exposure is the only scale.** Sun, moon and fixtures are in lux and lumens, radiance in nits; a pixel's linear value is luminance × 1/(1.2 · 2^EV100), then the tone curve (ACES, Hable or none). The same exposure and curve code serves the pane, the raster view, the raster Finalize and the path tracer. Picture backdrops and edge lines stay display colours. The calibration param `albedo` makes every surface Lambertian for the furnace and HDRI numbers.
64. **One environment lights and fills.** `render3d::Environment` is an equirect map in linear nits made from an HDRI backdrop or the analytic sky (HDRI wins). `arch::hdr::reading` says what an HDR value of 1.0 stands for: what the user said (`ImageRgbe.nits`, from `skyLuminance`), 8000 nits for the bundled sky, 1 nit for a calibrated sky (median of the upper half at least 50) or a chart of at most 64 colours, else as many as make that median a clear day's 2760 nits. No value passes the sun's disc (2e9 nits). A missing HDR image is reported in the render reply and the sky stands in. It is visible only under a Sky or Hdri backdrop and otherwise lights only. The path tracer importance-samples it with MIS; the raster reads nine spherical-harmonic coefficients from the same map. The sky is a function of the sun's position, never a stored picture.
65. **The horizon is not a mesh.** `Scene3d.horizon` is a plane the renderers and probes know about and that fits, bounds, shadow bounds, hidden-line views and exports never see, so no earlier number moves.
66. **Seeing in is a filter on the scene, not a renderer feature.** `arch3d::ViewFilter` (cutaway hidden set, clip box, near clip, overview levels) yields a filtered scene cached by the filter's key; the raster, the path tracer, `pick3d` and the pane all draw or cast against that scene, so they cannot disagree.
67. **A UI segment's test must call the UI code it claims.** A UI segment's spec names the function in the UI file that the test must call, and the checkpoint greps for a non-test caller.
68. **A test must be able to fail, and a UI edit is a command.** A presence test asserts the thing is there (a count above zero of the named kind, a named object, a probe), never `>= 0` or a key's existence. A segment that claims a script change lists the script in its files. A pane control never mutates the model: it queues one command, so each edit is one undo step and scripts can do the same.
69. **A document may describe only what is in the tree.** A guide or README segment that depends on another segment's tool or script lands after it, or says what exists today. Open case: USER-GUIDE.md does not mention `render_all.py --full`, the only run that writes the plan views, look cameras, sheet images, `drawing-set.pdf` and the phase-22 ladders and finals (the `sh` block stays the plain run, since phase-13 check 09 runs it). `showcase/README.md` still says the phase-22 images are not committed, and they have been since 62f250d8f. Both are phase 27 E's. Since phase 24 the scripted guide enforces this rule by replay (decision 95).
70. **A slow tool keeps its old run as the default.** A check that has always run a tool keeps running the same set in the same time; new, slow output goes behind a flag (`render_all.py --full`), and the tool's step list is a pure function so its full mode is tested without rendering. The cost: nothing in the gate runs the full mode end to end.
71. **Lens, film and the sun's disc are look data** (`Look.lens`, `Look.film`, `SunLook.disc`, `Technique::Photoreal`), so they are stored per camera, resolved in one place (decision 62), overlaid per render and reach `pick3d` through the same parser. Neutral values are not serialized: older drawings stay byte-identical.
72. **Photoreal is a table, not a mode.** `doc::arch::photo::rung(n)` is the cumulative list of what rungs 0–7 switch on; `technique: photoreal` is rung 7 and `render.ladder` renders `rung: 0..7` with one seed. A key the request names wins over the preset; a camera's own non-neutral film and sun disc win over the preset's.
73. **Rung 0 is today's still with the lens neutral**, so for a camera without lens settings it is pixel-identical to a plain path-traced final; the lens is the camera's own from rung 1 on. Photoreal never invents a lens or an aperture (it must not lie about the design).
74. **One lens function.** `arch3d::lens` (Panini that keeps the horizontal field, shift as a fraction of the height, the 36 mm thin lens) is the reference: the path tracer's ray generation ports it, the raster views post-warp with it, `pick3d`, the pane's pick and `render {samplePoints}` call it. Verticals stay vertical for a level camera at every compression; shift is how a tall house is framed.
75. **The carriers already exist.** `Lighting` (built by `lighting_for` from the look) carries lens, film and sun disc to the interactive view, the raster Finalize, the path tracer and the pane; `render3d::look::apply_photo` maps `PhotoSettings` onto `PathOptions` for the CLI and the pane alike.
76. **Every path-tracer feature is a hook that is inert when off**: its own WGSL file and Rust module behind a frame flag, drawing no random number and doing no arithmetic when off, so existing techniques render exactly as before (check 12 compares pixels with every control named at its neutral value). The GPU material grows to 96 bytes and the frame only at its end.
77. **Linear output is an observable** (`render {pfm, pfmStage}`): radiance after the denoiser, or display-linear after the film and before the tone curve. Energy, furnace, blur and error numbers are measured there, not in 8-bit PNGs. `render {calibrate}` replaces the model with spheres, boxes and point lights for the same reason the furnace and `albedo` params exist.
78. **Material extensions come from a name table** (`arch3d::material_ext`): stainless appliances anisotropy, counters and tile clear coat, carpet and fabric sheen, glazing transmission and volume; the nine finishes of phase-14 check 01 are untouched. The path tracer reads them only under `materials: full`; glTF always exports them as KHR extensions and nothing else in the file moves. Rounded edges and variation are never exported.
79. **Noise is one number with one definition**: the 95th percentile over hit pixels of the standard error of the mean over max(L, 5 % of the frame mean). Adaptive and uniform renders stop on it, the reply reports it, and check 09 confirms it against two seeds. The clamp limits what a path adds after its first hit, in display units at the still's starting exposure, and `clampLoss` is the exact fraction of the frame's light removed.
80. **The learned denoiser is our code on committed weights.** `assets/denoise/README.md` is the specification; `render3d::tza` reads the files, `render3d::unet` is the CPU reference, `pathtrace::learned` the WGSL network tested against it. Native only; anything else falls back to the filter and the reply says so (`denoiseFallback`). Film runs on the CPU so it is deterministic on every adapter.
81. **The network's answer is kept as it is.** Nothing clamps, rescales or re-energises the learned denoiser's output; only a converged pixel keeps its input (the flat-frame rule). Two corrections were tried and removed (57ae979e4): a clamp of each pixel into its own noisy interval lost 21 % of the kitchen's light, and an energy restore after it put the noise back and took the error above the filter's.
82. **A port of a reference is held to the reference before it is tuned.** `crates/render3d/tests/oidn_reference.rs` compares our network with the output image of the official `oidnDenoise` 2.5.1 on the same inputs (five decimal places; the image is a fixture, no Open Image Denoise code is linked). Had that test come first, both corrections of decision 81 would have been seen to be fixing something that was not the network. A fix that moves one acceptance number is measured against the reference before another fix is stacked on it.
83. **A bar on a small software frame is what the reference reaches there.** The brief's half-error figure is for a GPU frame; on the software adapter's 96 × 64 kitchen the official denoiser reaches 0.68 of the filter's error, so the bar there is 0.75, and half stays on a GPU at 320 × 200 (decision 34's kin: a bar measures the work, not the host).
84. **A pixel is not converged because its samples agree.** A zero sample variance in a scene lit by rare bright paths means the pixel has not seen them yet. The adaptive estimate is taken over a neighbourhood, with a floor, and no pixel stays frozen once marked (`p22g-adaptive-robust-error`). Measure points are decided from sample counts, never the clock, so a seed gives the same image.
85. **An error against a noisy reference uses two references.** With independent halves r1 and r2, (x − r1)(x − r2) has the expectation (x − truth)², so the reference's own noise is not added to both sides of a ratio (check 10).
86. **A workspace is an arrangement, not a mode.** A workspace is the dock layout, the Tool Sets tab and the command line's history length. The active one lives in the existing `UiState` fields, so everything that reads them keeps working; the other waits in `UiState::inactive` and `workspaces::switch` swaps them. `UiState::default()` stays the Drafting arrangement, so every earlier UI test is untouched; a first run switches to Home Design explicitly (`CadApp::start_first_run`). The dock tree's type was already called `Workspace`, so the new concept is `WorkspaceKind`.
87. **An old file is the old interface.** A workspace file with no workspace name becomes the Drafting arrangement, and the app starts in Home Design once. The layout version is 3 with a minimum of 2: a version-2 layout loads unchanged with the 3D view closed.
88. **The 3D view is a dock panel, and `show_three_d` mirrors it.** `Panel::View3d` (id `view3d`) docks, tabs, floats and closes; the old switch is kept as the mirror of *the panel is open* and follows a loaded layout (`p23x-view3d-survives-restart`), so `ui.show3d` keeps its params and reply.
89. **Interface checks drive one generic script driver, and the driver starts as the apps do.** `crates/ui-egui/tests/ui_script.rs::script_runs` replays a script the check writes (commands, control methods, clicks, keys, label clicks, screenshots, restart through the workspace file, host native or web) and records the answers; every assertion is in the locked check. The first driver built its app its own way and so did not show a first run; `p23x-driver-first-run` made it use the apps' own start path. A harness that constructs the product differently from the product tests the harness.
90. **An observable reports the thing built, not a table beside it.** `workspace.catalog` first reported a tool set and menu from its own list; `p23x-catalog-toolset` made it read the real menu tree and the real tab. `workspaceView.panels[].rect` is the area the dock gave the panel, not what the panel drew (`p23x-panel-rect-is-the-allotted-area`); `planViews` is the open tabs (`p23y`). This is decision 67 for observables.
91. **A command's place in the menu comes from its own registration.** The Architecture groups are path segments in each command's `.menu(…)`, a subgroup where a group would pass 16 entries; registry-wide tests hold that every Architecture command is in a group, no level is over 16 and the ids are the pinned list. The tool set is a separate, shorter list (at most 8 per group), every entry a registered command.
92. **An interactive tool commits each object as it is finished.** The wall tool makes each wall when its second point is clicked (`p23x-wall-per-click`), so the 3D view, undo and scripts see every wall, and *live 3D* needs no special path: the panel rebuilds when `arch_revision` moves.
93. **The sample is the showcase scripts, embedded.** `home.sample` runs the model commands of `bilevel.json` and `phase-22-showcase.json` (render and export steps left out), so the sample house cannot drift from the showcase.
94. **A segment that touches every command file is split by menu group before it is handed out.** The planned `p23-menu-registrations` (61 files) and `p23-view3d-panel` (the critical path) did not fit one worker; they landed as nine `p23m-*` and four `p23v-*` segments. Size is counted in files a worker must read, not in lines changed.
95. **A guide section is data that the test replays.** `docs/arch3d/guide/sections/<nn-slug>/section.json` holds the reader's words (`say`, captions) and the steps that prove them; `crates/ui-egui/tests/guide_sections.rs` replays every section against the real interface in every test run. Pictures and built pages are never committed: `tools/guide/build_guide.py` makes them.
96. **A gap is a finding.** A command the reader would have to type is a `run` step with a `gap` note. Gaps are counted, listed in `GAPS.md` by the builder and become the next phase's work; a section never hides one in setup. Its hole (a keyword typed in a `text` step was not counted) was closed in phase 26 by decision 114.
97. **A wall owns its roof directive, and one command writes it.** `wall.gable` sets `Wall.roof_directive` and rebuilds an automatic roof; the context menu, Properties and the guide all go through it (decision 68). `roofauto {}` reads the stored directives.
98. **The 3D panel fits until touched, from one pose.** A new pane frames the whole model after every edit; the first orbit, pan, zoom or saved camera ends that until the scene is empty again. The fit keeps one fixed pose (from the south-west, 25° up) and searches only the distance, with an 8 % margin: a fit that searched every angle for the largest picture jumped between edits and sat exactly on the check's limit (9bd1084b3). A value a check bounds is built with room inside the bound, not on it.
99. **Picking the first point closes a wall run**, within the wall's thickness, exactly as the `Close` keyword does; both end the tool's run.
100. **A segment whose deliverable is one new file has a gate that looks for the file.** Five section segments passed their gate with no `section.json` because the replay test iterates over whatever is there. The sections folder is now tested to hold only section folders with exactly their `section.json` (d4e7c1349), and since phase 25 the guide test names all 28 planned sections (`PLANNED_SECTIONS`), so one that was never written fails.
101. **A plan click selects by outline, the smallest first.** `canvas/press.rs::arch_pick` tests the point against each arch object's plan outline (a wall between its faces) within the pick aperture; on overlap the smaller outline wins, so a door in a wall or a chair in a room is reachable. It returns the same proxy handle a 3D pick does, so grips, Properties and the context menu need no second path.
102. **A tool's interactive mode collects the params its command already takes and finishes through the JSON path.** The prompt machine sits in the command's own module, builds the JSON and runs the same `run` function, so the mouse, a script and MCP cannot disagree, no command id, param or reply changes, and `execute` with no params is refused as before (only a tool click starts the prompts).
103. **The tool contract** (the header of `tests/acceptance/phase-25/p25lib.inc`): a tool click never ends in *invalid parameters*; points are plan clicks in the order the prompt asks; every option has a default and one Enter after the required clicks finishes; a tool that places one object per click ends its run on Enter; a tool with nothing to ask runs at once and logs what it made; Escape cancels and leaves nothing behind.
104. **A prompt keyword is a widget.** The command line draws each keyword of the running prompt as a clickable widget whose accessible label is the keyword, and `cmdline.state` reports prompt, running command, keywords and the history tail. Its limit (a long prompt's keywords ran past the right edge) was removed in phase 26 by decision 108.
105. **A gap needs a reason from a fixed list.** The guide test accepts a `gap` only when its note names a file dialog, a final render or a camera below ground (`LEFT_OUT`), at most 6 in the whole guide (`MAX_GAPS`). The list is in the test, the README and check 07, and the brief is its source; widening it is the operator's decision.
106. **A count a check reads is taken from what was drawn.** `workspaceView.view3d.controls` lists each widget the 3D panel drew above its picture with its rect, and check 06 counts rows from the rects, not from `controlRows` (decision 90 again; the phase-24 number was the panel's own claim).
107. **A click near a wall means against the wall.** A Cabinet or Fixture clicked near a wall's room-side face is placed on that wall, backed onto it and facing the room; a click elsewhere places it free at the point (`casework.rs`, fix `p25f`). The same reading the Library has used for wall items since phase 14.
108. **A keyword is one widget inside the command line, wherever it is drawn.** A prompt that does not fit the input row moves its keywords to an options strip above it; the strip is part of the command line's rect. `cmdline.state` reports that rect and one rect per keyword widget (`rect`, `keywordWidgets`), and the checks read those rects (decision 90).
109. **In Home Design the plan ends above the command line.** The canvas panel is split into the plan and a command strip, so `app.canvas.rect`, and with it `canvasRect`, is exactly the area that takes plan clicks. Drafting keeps the floating bar (phase 23 pins its picture); there the old overlap remains and is listed as a gap. Phase 27 removed that gap: Drafting's plan ends above the command line too.
110. **A refusal at a prompt is a sentence; an error from a command is an error.** `EngineError::sentence()` drops the `invalid parameters for` lead and ends with a full stop for what a person reads in the command line; it is called at the two places `session/interactive.rs` echoes an error, so every tool gets it at once. `execute`, MCP and the CLI keep the full error.
111. **The driver clicks a keyword by its rect (`{keyword: ..}`), not by its label.** A keyword's text can also be a tool, a tab or a level name elsewhere on screen (Sun, Window, Level 2); the keyword step is unambiguous and refuses a widget outside the window or the command line, so a check that uses it also proves reach.
112. **The painter's click decides the surface.** On or within 0.25 m of a wall: the face on the click's side of the centre line. Inside a room, further from its walls: the floor. A Library click on a material answers the running painter (and starts it when idle); a 3D click arrives as the struck surface's key. One function (`paint.rs::plan_target`) holds the plan rule.
113. **A picture's subject is proved by a pick, not by a caption.** `view3d.see {target}` casts the panel's own pick at the target's projected centre (then at its largest triangles) in the view as it is, with the look's filter; the guide's `see` step fails with *not visible* and names what was struck. It sits directly before the shot.
114. **A text step types a value.** The guide test refuses a typed prompt keyword (or its abbreviation), JSON, a library id, an object or surface id, and typing with no command running; the first and last are judged at replay from `cmdline.state` just before the step. The measure now counts typed choices, not only typed commands.
115. **A rule is tested by a section that breaks it.** `CADCRAFT_GUIDE_SECTIONS=<dir>` points the guide test at another folder; check 07 writes one small section done by clicks and faulty twins (typed keyword, typed JSON, typed surface id, typed library id, a `see` on a floor under its ceiling) and requires the test to pass the first and refuse each of the others for its own reason (decision 68).
116. **An object with no mesh of its own is seen through the surface it shapes.** A tray is a recess in its room's ceiling, so `view3d.see` answers *visible* for it where the room's ceiling, inside the tray's outline, is struck at the projected point (84fdc3946, the operator's). The same reading applies to anything else that is derived geometry of another object.
117. **A required observable is tried on its target before the segment is handed out.** `p26-guide-09-ceilings` required `{see: tr0}` when `view3d.see` could never answer *visible* for a tray: 21 rounds and 10 racing rounds tried views against a target that could not pass. This is decision 42 for a segment's own gate: the lead runs the gate's key call once on today's tree, or says in the spec that it cannot pass yet and which segment makes it pass.
118. **A check's set-up is a product use, so it must be legal.** Four phase-26 checks failed on their own steps (a level named that did not exist; a tile clicked below a list's visible part; a date-and-time sun angle with no site; a history read that included a directly run command's error). When a check is written before the feature exists, its set-up steps, which use only commands that do exist, are run before it is locked.
119. **A room type's finishes are a template, read on demand.** `arch::room_finish::template(RoomType)` gives floor, wall and ceiling finishes; `unpainted_finish` resolves a surface as paint > explicit finish > template > default. Nothing is written into a room when it is detected, so re-detection, a type change (which clears the phase-13 `floor_finish`) and older drawings need no migration. The template is code, not a file. In 3D only floors take the template texture; wall faces and ceilings keep their unsplit meshes while their surface rows, the eyedropper and room-finish schedules report the template finish.
120. **One sweep builds every molding.** A profile is a library item of kind `molding` holding a closed point list; `arch3d::sweep::sweep` extrudes it along a 2D path with mitred corners and serves room moldings, molding lines and cabinet crowns and light rails. A molding's length is its 2D path length along the wall faces.
121. **A room molding runs on solid faces only.** `molding_runs::room_runs` follows the room ring's wall faces, breaks at the trim of any opening that overlaps the band (trim = width + frame + the casing on that face), and gives a face a band only when the wall's top reaches it and the band lies on a solid part: nothing on glass, nothing over a pony wall at crown height. The crown follows the finished ceiling (decision 44), wraps soffits unless `Soffit.no_moldings`, and runs round trays.
122. **A counter is derived until it is detached.** Automatic counters come from `casework_layout::counter_runs` on every read; `countertop.detach` makes a `Countertop` that claims its cabinets, and only then do edges move, bulge, take a profile or turn down. Corner cabinets are derived from geometry (`casework_corner::corner_info`) and `merge_corners` unions the two runs into one counter. Backsplash segments are recomputed from the counters and the wall cabinets over them. Areas are outline areas (arcs included, cut-outs not subtracted).
123. **Fillers never resize a cabinet.** `cabinet.fill` adds a `filler: true` cabinet of width (0, 0.15] and reports a larger gap; it is the only maker of fillers. Like every limit, refused or reported, never clamped (decision 12).
124. **A cabinet's options are parsed once and applied before validation.** `cabinet_opts::apply` is fallible and runs before `validate_cabinet`, so a refused option leaves the drawing untouched (`p18g-room-moldings-refusals` made the same true of `room.moldings`). A face layout is stored rows (kind, height, across) with 3 mm reveals; a face appliance is a row of kind `appliance` at the item's height.
125. **An owner is resolved from a paint key first, then the material prefix, then the part.** `incremental::object_kind_of(mesh)` and `probe::arch_kind(mesh)` are the two resolvers (decision 51 extended): a painted counter or backsplash still belongs to its countertop or backsplash, and `PickHit.owner` carries the answer. A split wall's upper part and a niche's back are meshes of the wall (`wall-w<n>-glass`, `niche-back:o<n>`), not objects.

## Phase 1 — walls, joins, poché, first 3D (landed)

`solve_joins` trims/extends centre-line ends to neighbour face-line intersections (L/T/X/angled/collinear); `stretch_wall` is a capped transitive BFS; `render::arch` expands solved rings + layer bands; `arch3d::build` extrudes elevations with `object: ArchId` and box UVs; `io::glb` writes glTF 2.0; wall grips run `arch.wall.stretch`. Checks 01–09 PASS. Deferrals: `is_main` joins, `reversed`, arc walls. (Pony walls came in phase 18.)

## Phase 2 — openings (landed)

`Opening` (host, offset = centre, finished + rough dims, style, hinge/swing, frame/casing/sill). `arch::opening` holds the limits (`MIN_HINGED_WIDTH 0.3`, `MIN_GARAGE_WIDTH 1.8`, `MIN_SEPARATION 0.05`, `ROUGH_ALLOWANCE 0.12`) with `validate_placement`/`place_opening`. Generated plan symbols; frame/casing/glass/leaf/sill/header meshes. `door`/`window`/`garagedoor`/`arch.opening.move`. Checks 01–09 PASS. Deferrals: bay/box/bow geometry, mullions, hardware, pocket doors, arc-wall openings. (Schedules and `opening.edit` came in phase 21.)

## Phase 3 — rooms, floors, ceilings, levels (landed)

- `render3d` really draws (depth, one light + ambient); `render` exits 3 with `NO_ADAPTER`; `build3d {probe}` via `arch3d::ray`.
- `Level{elevation, ceiling_height, structure}`, `floor_to_floor()` derived (2.4 + 0.3 = 2.7).
- `detect_rooms`: faces of the solved poché, dividers as centre lines, holes from islands.
- Areas (`arch::area`): interior, standard, living.
- 3D: a floor slab per room, a 20 mm ceiling solid under the ceiling height; Open Below no floor; Deck/Porch no ceiling.
- Numbers: interior 27.93 / 28.3725 / 18.6725; standard 31.62 / 31.11 / 20.91 = 83.64; loop → 26.72 + 0.81; Level 2 probes (2,1,2.55) floor, (2,1,1.0) nothing.
- Checks 01–09 PASS. Lesson: run every check against a stub before locking it.

## Phase 4 — automatic roofs (landed)

- `Roof{planes, edges, pitch, overhang, thickness, fascia, soffit, hand_edited}`; per-wall `roof_directive`/`roof_pitch`/`roof_overhang`.
- Generator: footprint from the outer faces of the solved poché of the top level's exterior walls, `geom::roof_skeleton`, overhang by `outset`. All-or-nothing (`RoofError`).
- Wall-to-roof clipping and opening holes on the wall's elevation profile (`mesh::push_profile_prism`), no CSG. One `underside_z` serves the roof solid, fascia, soffit and the wall-top clip.
- Numbers: hip 6/12 ridge x 4…6 at z 4.45; 4/12 3.766667; 12/12 6.5; two gables ridge −0.1…10.1; overhang 0.5 → 103.04 m²; L one valley, T two.
- Property tests on the invariants. Checks 01–11 PASS.
- Gaps: crickets, interactive plane joining, per-plane material.

### Roof styles, dormers and trim

- **Styles** (`arch::roof_shape`): `Roof.shape` holds the style and its settings. A hip, a gable and what a wall's directive says come from the skeleton. A Dutch gable cuts its end slope at a height and gives the rest to the slopes beside it; a half hip cuts the peak off the two slopes of a gable. A shed or flat roof is one plane over the outline. The planes always partition the outline, so every reader of a roof works unchanged.
- **Profiles:** a gambrel, mansard, arched or curved plane is one `RoofPlane` with a `RoofProfile` (`[distance from the eave line, height]`). `arch::roof_parts` gives walls, ceilings and labels the same plane in straight strips; `arch3d::roof_solid` makes one closed solid whose top lies the roof's thickness above, square to each stretch.
- **Parapets** are planes with a `part`: `parapet` is the solid from the eave to its top, `cap` its capping. Walls stop level at the eave under them.
- **A style that does not fit** (`RoofError::Shape`) refuses the command; a rebuild after a wall edit falls back to the plain roof and keeps the style (`build_roof_or_plain`).
- **Dormers** (`ArchModel.dormers`, `dm<n>`, handles `+0xA0000`): stored as a place and sizes, worked out by `arch::dormer` on every read. The dormer's roof has the main roof's height in the vertical, so undersides and tops of the two meet in one plan line and a cut down that line leaves no gap and no overlap. The main plane gets a hole; under the dormer's eaves it goes on as wedges up to the dormer's underside. A dormer that cannot stand stays in the drawing with its reason.
- **Per-wall eaves** (`arch::roof_eaves`): a wall's `roof_overhang` and `eave_height`. Each edge is carried out along its own slope to the lowest eave line, the skeleton is made there, and the planes are trimmed to the real overhangs, so hips and valleys lie where the slopes meet. Hip, gable, shed and flat roofs take them; the other styles refuse.
- **Direction:** a roof is the same whichever way round its walls were drawn. `poly::ring_area` is always positive; use `join::polygon_area` for the direction of a ring.
- **Openings at the edges of a wall** (`arch3d::wall_cuts`): an opening that reaches the top, the bottom or an end of its wall is taken out of the wall's outline, which can leave several pieces or none.
- **Wall tops** follow the roof's underside at the lower of the two faces. Where the roof is higher outside, a wedge (`arch3d::wall_wedge`) goes on up to it.
- **Wall ends:** `wall_ends` ends both faces of every wall on the mitre `join::solve_joins` gives them, with openings or a sloping top as without.
- **Edges** (`arch3d::roof_edge`, `arch3d::roof_board`): every plane's outline is read as sides that are closed (another plane, a wall or another roof goes on there), an eave, another level edge, or a rake. The outline is moved inwards side by side, each corner on the mitre with an open neighbour or on the line of a closed one, so the bands between two such outlines part the plane without gaps on hips, valleys and ridges alike. The slab is one closed solid (`roof_solid::solid`) that is only the covering's 20 mm over the outer 37 mm; the board (25 mm, its face 12 mm inside the edge) fills the space under it. `Side.room` is the distance to the wall below, less than 0 where the edge lies over it; what it lacks for the board the roof grows by. A wall under the other end of the roof is no room. A side is closed by a wall of any storey that passes the slab there, its foot at the ceiling of the storey under it and its head at the roof of its own; only walls of the roof's own storey count as the wall below. A side is cut where the wall beside it ends (`Around::stretches`). `Side.floor` is the top of a lower plane the edge ends over, and boards stop on it. A soffit goes to the wall: level when the plane's depth reaches it, else along the slope. The soffits of a roof are one solid round its corners. Dormers use the same code for each facet of their roof, all at one scale.
- **Boards are not stored**: they come from `Roof.fascia`, `Roof.soffit` and the depths of the planes. `RoofTrim.tail_fascia` is written only when a fascia over rafter tails was asked for.
- **Paint:** `roof/r0/<part>` (`RoofPart`) for fascia, rake, soffit, gutter and timber; `arch3d::paint::roof_part` says which mesh is which.
- **Trim** (`Roof.trim`, `arch3d::roof_trim`): returns, rafter tails, beam ends or a truss, gutters. A plane drawn by hand stores no overhang: `Side.room` gives it. `roof::trim_shown` says what was built, for the warnings of the commands.
- Numbers: over the 10 x 8 m house, gambrel 24/12 to 2.0 then 6/12: knee at 4.4, ridge 5.95; Dutch gable at 1.0: end slope to 3.4, ridge 6.2 long; half hip at 1.0: ridge 6.0; flat with a 0.4 parapet: top 0.4 above the deck's high side at 2.556 plus its thickness.
- Not done: dormers in a curved, gambrel or mansard plane; one gambrel wall beside a plain one; an arch over a building of several widths; mitred gutter corners and downspouts.

### Woodwork, framing and cast concrete

- **Posts and beams** (`doc::arch::timber`): `Post.parts` holds the pier, the taper, the trim and the pair, `Beam.parts` the shaped ends, the arch and the braces; both are skipped when plain. `arch::timber` has the arch curves (the four-centred one is two arcs a side, solved for a pointed crown) and the clear width between the posts' faces. Meshes `column-pier | -cap | -trim`, `girder-arch | -key | -brace`.
- **Boards** (`arch::boards`): one upright prism on a face, mitred at the face's ends. `wall_trim` lays them along the straight sides of each building's outline (`wall_trim::outside` tells which face that is, however the wall was drawn), `panelling` round a room's walls and over its ceiling, `frame` inside the walls, floors and roofs (below); a tilted board has a foot and a top plane. `arch3d::boards` makes the meshes; the material follows the part in the name after a colon and `boards::materials` defines it.
- **Openings** (`arch3d::opening_dress`): the boards of `Opening.trim` stand on the wall's face and replace the plain casing there. `opening_trim::{trim_interval, trim_height, trim_drop, trim_head}` tell moldings, wainscot and wall trim where they stop.
- **Framing** (`ArchModel.frame`, `Wall.framing`, `Opening.framing`): only settings are stored, never a member. Sizes are `doc::arch::LumberSize`, named in one table (`lumber.rs`); a size or distance that is not set comes from `LumberStandard::layout`. `arch::frame::HouseFrame::make(model, prev)` lays out the members per wall, floor and roof and moves over every part whose inputs are the same; the 3D build, and with it glTF, IFC and the elevations, and the replies read the members from there, and nothing else lays out any. A `Member` has a `MemberKey` (host, role, place), its size, its length and its board. `MemberRole` and the part of the house give the names of its meshes (`frame-stud`, `frame-roof-header`) and its IFC type; `frame::of_mesh` reads them back. `enabled` is the switch of the frame, `whole` and `areas` say where it shows. An area is a ring in plan, not a list of objects, so a roof made again keeps its open slopes; it moves with the walls it holds. Wall trim, wainscot and room moldings show on finished walls only (`HouseFrame::shows`); the schedule counts them all. `frame::unframed` says why a wall has no studs, `HouseFrame::unframed` also when none fit in its length or height. The lintel piece of a finished opening is left out where the frame has a header. A framed plane keeps its place in `Roof.planes` with no outline for the mesh, so dormer indices hold.
- **Frames of walls** (`arch::frame::{meet, wall, opening}`): `meet` sees every wall as a strip of timber from above (13 mm inside an outside wall's inner face, in the middle of an inside one, the whole body of a wall without studs) and says where each frame ends. Where several walls end at one point, walls without studs come first, then two that go on in one another (up to a bend of 50 degrees, cut half way), then outside walls, higher ones and the lower id; each stops at the near face of those before it, and the first runs on to the far face of the others. Where two outside walls meet, an inside wall never counts as going on in one of them. A wall it runs into gets a `Joint`, one it crosses cuts it in two, but a much lower wall without studs only leaves a `Note`, and of two framed ones the much higher one runs on. `Lap` is where the upper top plate of a wall can go on over the wall it ends at; `lap_plates` keeps those where both are level and equally high. `storeys` caps a wall where a wall or the outline of a higher level stands on it: it ends there level, whatever roof leans on it. A stretch under 0.3 m gets no height of its own. A wall does not meet the walls of the level over it; one that goes higher than their foot (a garage beside a house) stops beside them and comes after the walls under them. `wall` lays the plates per straight piece of the top (a slope makes a plate thicker upright, not in its size), then openings, ends, joints, a stud where the top bends or one on both sides where it steps, and the layout: a stud of the layout gives way to one that stands there already. `opening` groups openings less than two studs apart under one header. The hole is the unit's frame with 1 cm round it, not the cut in the finished wall. The number of studs beside an opening is what fits: trimmers first, one king in the middle for two neighbours; `Fitted` keeps what stands there for the replies. `LumberStandard::header` holds the bands. A size that does not fit gives way to the deepest plain board that does (`LumberSize::fitting`) and leaves a `Note`. A wall's foot plate stays at its drawn foot; its top follows the floor over it (below).
- **Frames of floors** (`arch::frame::floor`): laid out per level before the walls, since these end at the joists. The finished floor never moves: the joists end a deck's thickness under it. `outline` gives the outline of each building of a level: the roof's footprint where that is true and whole, else a trace of the outside walls. `input` gathers what is under the floor (walls, stem walls, beams, the walls that go on up past it) and its rooms and holes; `FloorIn` equal to that of the frame before means the same floor. `Under` is a ring with the height of the joists there, and `storeys` ends the walls below at it; walls of concrete end a plate lower (`HouseFrame::cut`). `settled` first finds out which inside walls carry: those that are said to, and those without which a joist runs free more than 4.9 m; the layout is made again only when that answer changes. `Bay` lays one field of joists: the boards along its edges (`area::Plan` keeps what is taken), then the joists on the layout, cut over what carries them, lapped by moving every second piece over by one board, then blocking. The way of the joists is chosen on the whole outline, before rooms of their own way are taken out of it. `Part` is a piece whose joists are alike: the level's, that of rooms framed alike (`area::spread` takes their outline out to the middle of the walls and over partitions that end free), or the floor between a hole at a slant and the box round it. `slant::squared` first brings the edges of a hole or a room that are nearly square to the joists out to where they are: the last digits of the corners of a house at an angle, or a stair turned by a degree, change nothing in the boards. `slant::Boxed` makes that box, square to the joists, and says what between the two needs boards: a corner that one straight line cuts off where the hole is round, since boards along it rest on those of the box at both ends, and otherwise all of it, framed square to the hole when that has square corners of its own. `Laying::rims` closes the rim where the box reaches over the edge of the floor. The level's piece lays the double boards between two pieces; each lays those round a hole, and a piece keeps clear of the boards of the ones before it. Plates (`Laying::plates`) lie at the underside of the piece over them and end at every plate they meet. `Laying::corners` follows every double board to what holds its ends, and names the rooms where one ends in the air. A foundation holds a floor over another level only where `input::foundations` finds a wall with nothing below it and the floor less than 1.8 m over the ground, or a stem wall drawn down into it. A joist belongs to the room its middle is under (`FloorMade::rooms`), or to the level when no room is there; `HouseFrame::floor_under` adds those that run on under an open room. `WallFraming.balloon` joins a wall with the one of the same length over it, and the floor hangs on a ledger there. No size is worked out from a load.
- **Heights of walls** (`arch::wall_top`): `wall_span`, and the line of a wall's top under a roof.
- **Cast concrete** (`arch::cast`, `arch3d::cast`): plates with round holes on a 2 mm skin that shows in the joints. The top line comes from the wall's own mesh, so a skin follows whatever the roof does to its wall. A face has at most 4000 plates and as many ties: a larger one gets larger panels.
- **UVs** are metres with u along the grain (`arch3d::timber`), round an arch too. A picture that is no wood lies upright on every face instead (`arch3d::paint::lay_board`); the renderer divides by `MaterialDef.tile`.
- **Materials by key:** a command with a `material` or `...Material` param is registered through `engine::cmd::arch::paint::with_materials`, which copies the material and its pictures into the drawing and refuses an unknown key. `ArchModel::own_materials` lists every part that names one, so its pictures are kept.
- **Double joists under walls** (`arch::frame::floor::under_walls`): `standing` gathers the inside walls that stand on a floor, without railings, each with the stretches where a bearing wall or a beam lies right under it (a wall nobody says carries something does not count, so moving one changes nothing in the floor over it); `settled` keeps those along the joists of the level or of a room, so a wall across them changes nothing in the floor. `settled_again` keeps what was found of the bearing walls when only the walls on the floor are others. `Bay::under_walls` works on one piece of floor with its joists laid out. Walls run along them within `area::STRAIGHT`, the limit of the outline. Those less than two boards apart are one `Line`. `place_for_two` takes the joist of the layout whose middle is less than one and a half boards off, else the middle of the wall, else the nearest place beside what stands there. Between two supports with 0.6 m of wall two boards are kept in `Bay::laid`; they end end to end over a support, and the joist of the layout they take the place of (`Bay::doubled`, as far as it was laid) does not lap in the other stretches. Where something parts the place of one board alone the other goes on past it. Where they would end against boards that run nearly along them (`ends_alongside`) the wall stands on those already. They are of role `joist`: a `trimmer` stands beside a hole. The plan tells them from joists that lap by their ends (`Stick.paired`) and labels them with the double boards.
- **Garages in a framed house** (`arch::garage`, `arch::frame::floor::garage`): `GarageDoors::is_garage` is the one place that says which rooms are garages: those of that type, and those of type `other` a garage door opens into. A garage door between two rooms says nothing (`telling`) where one of them is a garage without it, also through a row of rooms. `other` is what a room has that nobody gave a type to, so any other type is taken as said on purpose. `Garages::find` gives those of a level, with the parts of the plan that have a garage door and no room (found from the walls, once for each change of them). `beside` cuts them out of the outline of the building together with what lies under the outside walls round them (`with_walls`), so that an edge of the wooden floor lies on the garage's face of the wall between the two. What lies under the wall between two garages belongs to the first of them. `without_steps` takes off the small step that stays in the edge where the outside wall that goes on from the wall between is thicker. From there on it is an edge like one at an outside wall: `walls_along` takes inside walls there too, and rim, sill plate and stem follow. A garage with the house all round it is a hole with headers. `HouseFrame::concrete` is the concrete that only a framed house shows: `Edge`, the floor of the garage under the outside walls round it, in place of the rim; `Stem` and `Footing` under the wall beside it where the foundation has none, or has it on the garage's side. It is drawn where the frame shows and in framed sections, so a frame that is on but not shown changes nothing. `storeys` ends the walls under a garage at the underside of its concrete. A wall of studs that begins at the corner of a house whose floor lies higher begins beside that floor (`meet`, `beside_floor`), and concrete that stands beside a floor is left free by its rims and plates (`FloorIn.blocks`). The finish of the floor is concrete for every garage without one of its own (`room_finish`); `material` and `paint.material` refuse wood, and a stored one is drawn as it is. `garage::named_wood` says what wood is: the classes wood and laminate, and every name with a word for wood that has no word for another material in it. `engine::cmd::arch::garage_floors::settle`, a pass after every command, compares the garages with those of the drawing before it and takes the wood off the floors of the new ones, whatever made them garages; the reply names them in `woodRemoved`.
- **Frames of roofs** (`arch::frame::roof`): laid out per roof after the walls. The underside of a rafter is the underside of the drawn roof (`slope::Slope`, one per plane or per strip of a broken one, coplanar ones joined), its size the asked one or the deepest that leaves `SHEATHING` over it; so vaults, soffits and eaves stay as drawn. `meet` says what is along every side of a slope (`What`) and which lines two slopes meet in (`Meeting`, by `Fold`), `lines` makes boards of them (`Beam`): ridges, knees, valleys and hips in that order, each cut by those before it, then ledgers at the walls the roof ends at, sub-fascias, and rims on the plates of a flat roof with parapets. A line's board is as deep as the deepest rafters that end at it where both slopes have room (`lines::beam`). Of two valleys at the end of a lower ridge the longer goes on up the slope (`carried_on`) and carries. `rafters` lays the strips between them (`cut::runs`: the strip of a board, cut along whatever lies in its whole width), from one start for all slopes whose rafters run one way, so that they meet at the ridge; two boards on every side of a hole; at a gable that overhangs lookouts from a rafter as far inside as they reach out, or right behind the wall where ceiling joists stand there (`inside_the_wall`), in the deepest size that clears the plates (`lines::shallower`); boards and jack rafters over the slanted edges of a dormer's hole (`Well::corners`). A foot over a plate gets a `Seat`, a notch in the `Board`. `RoofIn` holds everything a roof is laid out from: only walls that reach it, or are higher than the lowest that does, so an inside wall that moves frames no roof again. Boards of the floors beside a roof count as what it can rest on. `not_too_many` bounds the work: past `MOST_WORK` the rest of the roofs get no frame and a note. A roof of narrow slopes that lie wholly over walls gets none either (`is_a_cover`). `HouseFrame::planes_shown` hides the finish of the planes that have rafters and of no other, and `keeps_ceiling` that of a ceiling with neither joists nor rafters.
- **Heights under a roof** (`frame::roof::seat`, `frame::ceiling`): the plates of an outside wall lie where a rafter is notched by 38 to 89 mm and at most a quarter of its depth, at one height round the house where every wall's range allows it, and low enough for the ceiling joists where that can be (`Cap`s, which `storeys` turns into the tops of walls). `ceiling::plan` joins the rooms that inside walls part and one ceiling height joins, and sets the underside of their joists (`Held`): on the plates up to 89 mm over the ceiling, on ledgers where the plates are higher, beside the rafters where they are lower. Inside walls end under the joists. `ceiling::lay` runs after the roofs, with the `Bay` of the floors: joists across the ridge, or the other way where that is much shorter; beside a hipped end short ones to the first long one, with a long one right where they end (`closing`); headers for those that end short of an inner corner (`with_headers`); ends cut along the rafters (`Board.trims`). They hang under every slope, also one without rafters (`roof::covers`). Ties (`roof::ties`) lie on the plates beside every second pair of rafters where the joists do not.
- **What nothing holds is left out** (`frame::held`): after a roof or a ceiling is laid out, `prune` takes off the rafters, lookouts, headers and joists that at an end neither meet the side of something nor lie on it, and then what those held. The `RoofNote` says how many. A tail past the wall may hang free. Slopes that lie beside each other at different heights keep a rafter each along that line, and a note says so. `without_a_wall` counts the rafters whose lower or upper end goes on past the last wall or beam; the board across their ends hangs on them and holds none. `gaps::is_open` finds places wider than asked for that no other note is about.
- **What is set for one slope** (`frame::slope_settings::follow`): a point in it. Every rebuild moves the point to the slope over the same wall, else to the one with the same eave line, and says how many had no such slope.
- **Roofs that belong together:** hand-drawn planes are a roof each. `roof::beside` gives a roof those of its level that share a side with it; the group is laid out as one and each keeps its own pieces, a shared board the first of them. A roof that runs into one of a lower level, or a larger one, ends on its top (`slope::end_on`). `roof::ends` frames the upright ends over the skirt of a Dutch gable and over a storey.
- **Drawings of the frame:** `PlanKind::Framing` and the templates Framing Plan and Roof Framing Plan; `framing.ceilings` makes the plan of the joists over the ceilings of a level from `ceiling_framing_plan`, which is no template; layers `FRAME_LAYERS`, created off by the `framing` command. `PlanView::apply_layers` applies a view's rules and keeps those layers off in any other kind of plan unless a rule or a saved layer names them, so views stored before there was a frame stay as they are. `arch::plan::framing::framing_plan(model, house, level, parts)` makes lines, fills and labels for the `FrameParts` whose layers are on; nothing is laid out while they are all off, and a missing layer counts as off. It reads `HouseFrame` only: members become `Stick`s (direction, stretch, distance across), boards side by side one bundle, bundles at one distance a `Field`. A label gives a distance that the joists of the floor were laid at and that two of the field have with no board between them; rooms at other distances are fields of their own. The beams under a floor are those its joists rest on (`HouseFrame::rests_on`). Joists whose ends move on evenly end along an edge at a slant and stay one field; a small field that says what a larger one says goes without a label where it has no room, and double boards have one label for each size (`beside_one`). Boards leave the word on a stair free (`beside_words`). `Covers` leaves out what lies under another roof, unless `FrameParts.roof_level` picks the roofs of one level (the level of the open view). `named_sizes` gives the trade names in millimetres. `arch::plan::place` finds the places: `Drawn` holds every line in a grid, `best` takes the first free `Spot`, else the one with the fewest lines in it, which is then masked; the floor of a garage counts as taken for a text about joists outside it (`keep_off`). `text_width` is the drafting font's own widths (a test in `render` holds them together). `render::arch_framing::push_frame` draws it; `io::dxf_framing` writes it as proxies. With no level shown the plan takes the lowest: joists of several floors over one another say nothing.
- **Views with `ArchView.framing`** (`arch3d::views::framing`): `refresh` builds the scene once from the finished house, whatever the 3D view shows, so a view without `framing` costs the same with and without a frame. `Frames` makes the `HouseFrame` once for all framed views, and the open house only for framed elevations. A section gets the rings of the members it cuts (hollow, with a cross when cut across), the visible lines of those that begin within one spacing beyond, and `ViewRing.hollow` for the finish of everything with a frame. The floor of a level without rooms is no object: `ArchKind::Level` names it by the index of the level. `ArchView::framed_wall` is the drawing of one wall: its members alone, `spread` moves the numbers of close studs apart, and its extent takes in its words so that a sheet leaves room. Members hide lines of the finish by their own faces (`hlr::Before`), at the depth they have there. The distance of the studs is the one of the layout (`HouseFrame::stud_spacing`). `remove_walls` leaves the wall's id in such a view, which then says that the wall is gone. Such a drawing has no callout in the plan.
- A PDF layer starts visible when its objects are plotted because they are on where they are drawn: a sheet can show a layer that is off in the plan.
- Not done: glazed corners without a post; trim on curved walls; beams under a sloping ceiling; in the framing: bracing, landings, trusses, curved roofs, the walls and roofs of dormers, the studs of parapets, the border of a tray.

## Phase 5 — stairs, railings and decks (landed)

- `plan_stair` (closest to 168.75 mm under `MAX_RISER 0.196`; `MIN_TREAD 0.254`; `MIN_HEADROOM 2.032`), `headroom_ok`, `well_start`, `flight_polygon`, `well_polygon`, `well_guard_path`; railing limits (`GUARD_HEIGHT 0.914`, handrail 0.864–0.965, `MAX_BALUSTER_GAP 0.1016`).
- `stair` cuts the well in one mutation; `deck` is a `RoomType::Deck` room with `deck_height`.
- Numbers: 2.7 → 16 × 0.16875, 15 × 0.254, run 3.81; deck 0.9 → 5 × 0.18; well area 3.302.
- Checks 01–09 PASS (03 and 07 rewritten for phase 17's parts and hosts).
- Still open: no stair/railing grips. Out of scope: winders, curved/spiral, ramps, goosenecks.

## Phase 6 — the 3D view, properly (landed)

- `arch::sun` (NOAA form); PBR; one sun shadow map (1024² to 4096², decision 172); MSAA; styles shaded, shaded-edges, hidden-line, glass-house.
- `Camera3d` saved in the model (`camera {name, …}`, `camera.use`, `camera.edit`, `camera.delete`, `camera.list`), full camera + `walkthrough`; `pick3d` on a CPU BVH; `render --style --sun --ground --adapter fallback`.
- Numbers: 51.05° N, 2026-06-21 solar noon → elevation 62.39°, azimuth 180°.
- Checks 01–09 PASS.
- Gaps: hard-edged shadow, `camera`'s echo form in radians.

## Phase 7 — generated elevations and sections (landed)

- `ArchView` (elevation or section) with stored `ViewGeometry`; `arch3d::views::refresh` uses the assisted `hlr` and `section` kernels (no second one).
- `elevation`, `section`, `view.delete`, `viewsheet` (a layout with one locked viewport per view at 1000/scale). Proxies `CADCRAFT-VIEW` on save.
- Numbers: south elevation 11.2 m wide, 5.474 m high; door 0.9 × 2.1; section rings 0.48 m²; ARCH D PDF 2592 × 1728.
- Checks 01–09 PASS.
- Gaps: scope is a plan rectangle.
- Planner rule: a spec that points at internals names them, lists their file, and says to expose them when private.

## Phase 8 — recognition from plain DXF (landed)

- `arch::detect`: `flatten` (INSERTs to depth 16, arcs refitted) → `walls` (parallel faces 0.04–0.6 m apart, merged across gaps ≤ 2.6 m unless a crossing face spans the gap) → `junctions` → `openings` → `rooms` (labels as names) → `layers`.
- `archdetect {dryRun | accept, minConfidence, units, layers}`; `convert` runs it first; the Detection Review panel.
- `geom::region::Arrangement` built once per group (450 s → 353 ms on 11,271 entities).
- Numbers: apartment.dxf P = R = 1.0; synthetic walls 1.0/1.0, doors 1.0/0.958, windows 0.972/1.0.
- Checks 01–10 PASS; 07 reports the three real plans and does not gate (the two Moorfields plans find 1 and 0 walls).
- Gaps: unitless plans read as metres; no editing of candidates; curved walls.

## Phase 9 — terrain and site (landed)

- `SiteLocation`, `Terrain` (boundary, points, elevation lines, modifiers Flat/Hill/Path, pad), `Plant`/`PlantSpecies` (14 built in), `Wall.retaining/freeboard/footing`.
- `SiteSurface` (decision 26) → `site_mesh` → terrain solid with a 1 m skirt. Pads flatten to first floor − structure with a margin and a 1:2 slope; basements cut. A higher floor reaching past those below it has a pad of its own only where it stands on the ground: a foundation is under it, or less than 2 m lie between it and the ground (or the first floor's pad).
- Plan on `C-TOPO-*`, `C-ROAD`, `L-PLNT`, `A-ANNO-NRTH`. `site`, `terrain` (+ `.modify`, `.query`, `.contours`, `.volumes`, `.delete`), `plant`, `plant.species`.
- Numbers: 1.25 at (25,12); contours x = 5…35, major at 20 labelled 1.00; cut/fill 6.25/6.25; retaining 2.5 / 1.4995, top 2.65.
- Checks 01–12 PASS.
- Gaps: no terrain/plant grips or site panel in the UI (the tools work from clicks since phase 25); one label per major contour; the pad slope is sampled.
- Planner rules: a spec lists every file it leans on; each required test gets its numbers; a mesh refinement is points unless a kink needs an edge.

## Phase 10 — lighting, light fixtures and final renders (landed)

- `LightFixture` on `E-LITE` (`lf{n}`), catalogue and photometry in `arch::light` (800 lm in 60° = 950.36 cd). Housings; ceiling cut-outs for recessed cans, each closed from above by a `ceiling-lamp` cover, on every piece of ceiling the lamp is in, so that no sun comes through where there is no roof; no elevation or section shows it.
- `arch3d::light::illuminance` (direct, shadow rays). The lit raster: a shadow atlas cached per light key and occluder key.
- `FinalRender`; the CLI's session renderer; `sunstudy`.
- Numbers: 165.0 lx at (1,1,0), 122.1 at (1.8,1.8,0), 0 behind the column.
- Checks 01–11 PASS.

## Phase 11 — ray-traced Finalize Render (landed)

- `pathtrace` on its own compute device; without compute shaders the raster Finalize with `fallback: no compute shaders`.
- Units in nits; NEE + MIS, Russian roulette; Lambert + GGX, mirrors, glass. IES LM-63 (`arch::ies`); area lights. À-trous denoiser.
- Hardware ray queries behind `rt` (`gpu-optin`). They find the same nearest hits as the compute path (tests on llvmpipe, pictures compared on an RTX 4070). Shadow rays agree but for what lies close behind glass: with ray queries they go from face to face and step over about 0.2 mm behind each, so a label on glass can lose its shadow there and not in the compute path (decision 170). Vulkan pipeline cache.
- `final: true` is path-traced, 256 spp (64 on a CPU adapter).
- Checks 01–13 PASS.

## Phase 12 — exports and interoperability (landed)

- `io::step`; `io::ifc` (IFC4: project → site → building → storeys; walls, openings with void + fill relations, slabs, roofs, stairs, railings, spaces with areas, site, lights); bodies are `IfcTriangulatedFaceSet`; GlobalIds from keys; `SOURCE_DATE_EPOCH`.
- `io::obj` + MTL. `export {path | format}`. `ifc_step_grammar.rs` (decision 32).
- Checks 01–15 PASS.
- Gaps: no IFC colours (materials only where a phase names one, e.g. Glass); triangle bodies only; `OwnerHistory` `$`.

## Phase 13 — polish (landed)

- **Finishes:** `Finish` on walls (exterior face), roofs, floors; `material`; 256² procedural textures in `arch3d::texture`.
- **Outside of a wall:** `arch::outer_side` finds it from the building's outline (then from the rooms, for a courtyard), not from the way the wall was drawn; a wall without an outside has its right side. The wall's finish is on that side. Paints are stored per side and stay on theirs.
- **Casework:** `Cabinet` (base, wall, tall; counter at 0.914), `Fixture` (eight kinds); plan symbols; IFC classes.
- **Incremental rebuild** (decision 33): `SceneCache`, `ObjectKey`, `Scene3d::digest`; `build3d {incremental}`.
- **Benchmark house:** `arch.sample {house}` (310 walls, 160 openings, 108 rooms): full build 16.8 ms, median update 11.4 ms with 13 objects rebuilt.
- **Docs:** USER-GUIDE.md `sh` blocks are run by check 09; `docs/arch3d/mcp-examples/` replays.
- Checks 01–13 PASS.

## Phase 14 — the library (landed)

- **One library, nine categories;** `ItemRecord`; catalogs `builtin`, `sample` (49 items, embedded), `installed:<name>`, `local`, `user`. An item with no licence never loads.
- **Files are read once:** `library::file_index` keeps the size of every model of a local folder, or what is wrong in it, by its path and stamp (length, times, inode) in `<user dir>/local-files.json`; only the program that wrote the index believes it. A failed read is not kept. A decoded symbol or picture stays in memory across `Library::reload` while its file has the same stamp. A file changed in the last two seconds is never remembered (by the time the system keeps, where there is one; its own date may lie in the future). Placing takes the size the model has now. `state.json` keeps the options of `library.local` with the folder.
- **Equal pictures share a place:** `arch3d::shared_pictures` ends `fill_materials`: materials that read equal pictures the same way (colour, normal map, data) name the first of them and the others leave the scene, so both renderers and the glTF export hold each picture once.
- **Search:** word substrings + AND chips; `FilterHistory`; saved filters; Favorites; `library {for: surface key}`.
- **Symbols:** `io::gltf_read` (plain .glb only); `SymbolMesh` keyed by file hash, stored in the drawing.
- **Furnishings:** `Furnishing` (f<n>), layers by category, IFC class by category, convex-hull plan outline.
- **Placing** (`arch::library::place`), in order: part swap, faucet on sink, cut-out item into a base cabinet, appliance into a gap, wall item on the nearest face within 0.3 m, ceiling item at the hang height from `arch::ceiling`, else at the click. Since phase 23 the click can be in the 3D view.
- **Cabinet parts:** `casework_layout` (fronts, pulls (doors: near the top on a base cabinet, near the bottom on a wall cabinet, 1.05 m up on a tall one), counter runs, gaps, false fronts); slab, shaker and raised-panel fronts. Phase 18 added the Moldings folder, face layouts and the rest of the kitchen.
- **Painters:** surface keys, `ArchModel.paints`, scopes component/object/room/floor/plan, `blend` tint, eyedropper. Tools in the tool set since phase 25; since phase 26 the Material Painter takes its material from a Library click and its surface from the click (decision 112). `opening/o0/leaf` and `opening/o0/frame` (`Surface::Opening`; the frame with its sashes, mullions and grille) go over `Opening.frame_material`. A path given a material that paths do not have by name (`site::PATH_MATERIALS`) gets it as its paint.
- **User catalog:** `library.add`, `library.copy`, `.edit`, `.delete`, `.trash`. `arch.default`.
- **Icons:** `arch3d::icon` (CPU rasterizer, byte-identical). **Backdrops:** colour, gradient, image (sky and HDRI in phase 19).
- Checks 01–13 PASS.
- Open: `arch.inspect` prints furnishing handles in the short form; `library_user::relative_value` indexes and unwraps; hull outlines; symbol lights do not emit; flat icons. (`move` names the objects it skipped since the operator's sync b927315f7.)

## Phase 15 — electrical, split levels and the showcase house (landed)

- **Electrical:** `ElectricalDevice` (`el<n>`) on a wall face at 0.3 / 1.2 m, counter outlets at counter top + 0.15 (measured from the level's floor); plan symbols on `E-POWR`/`E-LITE`; cover plates; `IfcOutlet`/`IfcSwitchingDevice`. `Connection` (`cn<n>`) arcs; circuits; `circuit.brightness`. `outlets.auto` (1.8 m rule; kitchen GFCI 1.2 m / 0.6 m). `view.electrical`, `level.show`, `export {level | view}`, light sets.
- **Levels:** free elevations, `LevelKind` floor | landing, `Wall.top_level` spanning walls (decision 38). **Grade** (`arch::grade`, decision 40). **Pads** for landings, side splits and an entry apron. **Styles:** Clay and Technical.
- **Showcase:** `docs/arch3d/showcase/bilevel.json` replayed by `cadcraft-cli run --cmd-file`; `tools/showcase/render_all.py`; `crates/engine/tests/showcase.rs`.
- Checks 01–14 PASS after nine were corrected by the operator (decision 42).
- **Still open:** `ifc_step_grammar.rs` has no counts for the electrical entities; connections are not exported; a level edit rebuilds every object.

## Phase 16 — ceilings and foundations (landed)

20/20 checks on 2026-11-11 after two fix cycles and the showcase rework. 37 segments and 2 upstream syncs; the lead revised the checks twice (371fd74a6, 7893ad59c); the operator landed the earlier-phase checks that phases 16–19 change (bfaa016c6).

- **Observables:** `build3d {ceiling: [[x,y], …], level: n}` (finished ceiling elevation, `null` outside every room); `build3d` `parts` (meshes per part); `arch.inspect` ceiling rows and `trays`, `soffits`, `foundations`.
- **Ceiling build-up** (decision 44): `Room.ceiling_height` is the rough ceiling; `Room.ceiling_stack` is layers top to bottom (an air gap has no material). An empty stack keeps the phase-3 20 mm solid. Templates `drywall` (12.7 mm) and `suspended` (drywall 12.7, air 200, tile 16).
- **Vaults and the guard** (decision 45): `room {flatCeiling: false}` follows the roof underside; every bounding wall rises to it (wall-rise meshes in their own incremental section); ceiling items hang plumb. Edits that would put a flat ceiling above the underside are refused naming the room; roof edits never are, and leave `ceilingWarning`.
- **Overhead:** ceilings and wall tops are clipped at the slab underside of the level above; under an Open Below room the ceiling is that room's.
- **Trays:** `Tray` (`tr<n>`): a room or a drawn polygon, `inset`, `depth`, `sideAngle`; nest; refused whole if the top would cross the roof underside or the room has a level above. `tray`, `tray.edit`, `tray.delete`. A tray has no mesh of its own: it shapes its room's ceiling (decision 116).
- **Soffits:** `Soffit` (`sf<n>`): rectangle or polygon, bottom elevation or depth, own material (`soffit-box…`); snaps to wall faces; `soffit {over: [cabinets]}`; dashed on `A-CLNG`; ceiling items hang from its underside and are re-seated when it moves.
- **Foundations** (decision 47): `foundation {kind: stem | slab, footingDepth?: 1.2}` (`fd<n>`). Stem: 0.2 m concrete wall flush with the wall above down to a 0.6 × 0.25 m footing. Slab: 0.1 m slab with a 0.3 × 0.3 m thickened edge. Basement walls take the `Concrete 0.2` type and a footing under the basement floor structure. Footings dashed in plan, filled in sections.
- **Rebuild and exports:** new incremental sections; `scene_cache_equals_full` gains the edits; IFC `IfcFooting`, foundation `IfcWall`, soffit `IfcCovering` (CEILING); DXF proxies (`io::dxf_ceiling`).
- **The showcase rework (checks 14–20):** stairs and wells by elevation (decision 39); owned Open Below rooms (decision 46); above-grade area by Chief's living-area convention; technical silhouettes from the camera; Clay and Technical in the pane; the split entry's flights and Foyer.
- **Demo:** `phase-16-demo.json`; since `p21t-showcase-house-c` the showcase house has a vaulted Living room, a Dining tray, a soffit over wall cabinets `cb6` and `cb7` (bottom 3.634), a suspended Lower Utility ceiling and a stem foundation, judged by `the_showcase_has_its_phase16_ceilings_and_foundation` and rendered in the gallery. USER-GUIDE.md *Ceilings and foundations*.

### Numbers locked
Phase-1 house, walls 2.4, 6/12 gable roof with gables on x = 0 and x = 10 (underside z = 2.4 + 0.5·(y + 0.1) for y ≤ 4).
- **Vault:** 3.45 at (5,2), 2.70 at (5,0.5), 2.4 at (3,5); wall hits at (5,3.0,3.9) and (5,0.05,2.45); a ceiling item at (5,2) tops at 3.45.
- **Tray:** 2.7 at (3.025,5.475), 2.4 at (0.4,5.0); nested 2.85; depth 0.5 refused (2.9 against 2.8 at y = 7.3).
- **Suspended:** 2.1713 at (8,5); `ceiling` at (8,5,2.18), nothing at (8,5,2.3).
- **Soffit** x 7…9, y 7.3…7.9, bottom 2.1: hit at (8,7.6,2.2), nothing at (8,7.2,2.2); a ceiling item tops at 2.1.
- **Stem:** wall at (5,0,−0.5), footing at (5,0.25,−1.0), nothing at (5,0.25,−0.5) and (5,0.35,−1.0); basement footing at (5,0.25,−3.1).
- **Slab:** (5,1,−0.05) slab, (5,0.15,−0.2) edge, nothing at (5,0.25,−0.2).
- **Wells** x 1.5…2.5, y 1.508…4.81 (3.302 m²) whatever the level order. **Landing:** ceiling 2.4, walls stop at 2.7; with the foyer, Main's room is 68.175 m² and the landing's ceiling 5.1.
- **Above-grade area** of the phase-1 house: 74.975 → 56.3025 → 27.93 → 0 as rooms become garage, porch, deck.

### Phase-16 gaps
- **Out of scope by the brief:** manual ceiling planes with their own pitch, barrel and shelf ceilings, framing and trusses, garage curbs, piers and grade beams.
- **The lead has not looked at a render of the redrawn house** (the gallery is the operator's run).
- **Smaller items:** no grips on trays, soffits or foundations; a level edit rebuilds every object; `ifc_step_grammar.rs` lacks `IfcFooting` and the electrical entities.

## Phase 17 — stairs, decks, railings and openings in detail (landed)

14/14 checks on 2026-11-12 after one fix cycle. The 13 planned segments, the fix cycle (p17f-railing-auto-contact, p17f-grille-top-part, p17f-showcase-phase17), two upstream syncs and harden passes; checks revised once (3e4c8b77e).

- **One stair convention** (decision 49): tread k has its top at k·rh and spans u in [(k−1)·td − 0.025, k·td]; nosing_v(u) = rh + (u + 0.025)·rh / td.
- **Stairs in detail:** treads 25 mm with a 25 mm nosing; risers closed or open; stringers `two`, `center` or `none` (a skirt on a wall side). `stair {…, openRisers?, stringers?, undersideDepth?, railLeft?, railRight?, planCutHeight?}` and `stair.edit`.
- **Wall under a flight:** `arch::flight_cut` finds the walls; `arch3d::flight_cut::apply` cuts the wall's elevation profile `underside` (default 0.3 m) below the nosing line. No CSG.
- **Stairs that turn:** `arch::stair_layout::StairParts` turns a `Stair` into flights (each a `Flight` with its own origin, direction and base) and landings; every reader of a stair goes through it, and a straight or curved stair is one flight. So is an L or U stair stored with the run of one flight (decision 50: it was built that way, with its well and railings) until `stair.edit` changes its shape or size. With N risers and `risersToLanding` m (default ⌈N/2⌉, 2 ≤ m ≤ N − 2): m − 1 treads, the landing at m·rh, then N − m − 1 treads; `run` is the flights' treads only. The landing is max(`landing_depth`, width) deep; a U's flights are `TURN_GAP` 0.1 apart, under the baluster limit, so the gap is part of the well. The slab's underside continues the first flight's. Only a straight or curved stair has the slab at its arrival.
- **The opening above** (`arch::stair_well::fit_well`): the well, its hole, the Open Below room and the guard are fitted from the stair in place, by `stair` and by `stair.edit {shape, turn, risersToLanding}`; a deleted guard or room stays deleted.
- **Plan symbol** (`arch::stair_symbol`): solid nosing lines under the plan cut (`Stair.plan_cut`, default 1.2), a break line, dashed beyond, a walk arrow `UP`; on the upper level the part seen through the well, `DN`. In the plan, exports and DXF proxies (`CADCRAFT-STAIR`).
- **Railings as built:** 90 mm posts at ends, corners and turns and at most `post_spacing` (default 1.8) apart in equal bays; top rail; bottom rail 0.05 m up; balusters or a panel; `inset`. Fields `inset`, `host`, `auto`.
- **Automatic railings** (decision 50): `railing_auto::regenerate` from `stair`, `stair.edit`, `deck`, `deck.edit` only. Per side `auto`, `on` or `off`. Wall contact is real contact with a wall face.
- **Decks you can stand under:** the frame is derived (`arch::deck::frame`, `arch3d::deck_frame`): ledger, 38 × 184 joists in bays ≤ 0.406, rims, a 76 × 235 drop beam 0.3 m back, 0.14 m posts (ends 0.3 m in, bays ≤ 2.4) on 0.3 m piers, 25 mm boards. No wall: joists span the shorter side with a beam at each end. Grade is `SiteSurface` or z = 0. `deck {boardDirection?, rails?}`; `arch.inspect {decks}`.
- **Openings in detail:** grilles (`grille {across, down, part?: top}`, 20 × 20 mm bars, a top one closed by a bar at half height; a window draws its `sashes`: a slider 2 to 4 on two tracks, a hung window in pairs, every other style 1 to 9 side by side with mullions, and `window` refuses a count the style cannot have (for a bay, box or bow the projection's count holds, whatever the operation); a flat fixed or picture window is divided only when `sashes` was asked for (`WindowType.sashes_set`); set from the interface as two numbers since phase 26); tops `square`, `round`, `segment`, `roof` (`arch::opening_top`; the rough opening is cut to the shape; a roof top's height is derived when the window is placed or moved); door style `fixed`; sill and casing sides.
- **Parts and owners** (decision 51): `tread`, `riser`, `stringer`, `skirt`, `stair`, `post`, `railing`, `ledger`, `joist`, `rim`, `beam`, `footing`, `deck`, `grille`, `sill`, `casing`.
- **Exports:** GLB/OBJ one node per stair, railing and deck-structure kind; IFC `IfcMember`, `IfcColumn`, `IfcFooting`, `IfcRailing`. `scene_cache_equals_full` gained the edits.
- **Demo:** `phase-17-demo.json`; the showcase got railed half flights, a framed rear deck, 2 × 2 grilles and one round top.

### Numbers locked
- **Deck** (2,8.1)–(6,11.1), 0.9 up: 9 joists at x = 2.4 … 5.6 plus rims; posts at x = 2.3, 4.0, 5.7 on y = 10.8. Post at (4.0,10.8,0.2); nothing at (3.15,10.8,0.2); beam at (3.15,10.8,0.6); joist at (2.8,9.5,0.8); nothing at (3.0,9.5,0.8); boards at (3.0,9.5,0.89).
- **Railing** path (0,0) (0,3) (4,3) (4,0): 8 posts, the four path points plus (0,1.5), (1.3333,3), (2.6667,3), (4,1.5).
- **Stair plan** (16 risers of 0.16875): 7 solid nosing lines, one break line, 8 dashed on level 1; `DN` and no dashed line on level 2.
- **Wall under a flight:** stair at (1,1) heading +x, 0.9 wide; wall (3,0)–(3,3). Nosing line 1.5141 at x = 3.0, wall top 1.2141: hit at (3.0,1.0,1.15), nothing at (3.0,1.0,1.27), full height at (3.0,2.5,2.0). 16 `riser` parts closed, 0 open.
- **Grilles** 2 × 2 on the phase-4 window: `grille` at the glass centre and 0.15 m beside it; `glass` 0.15 m beside and 0.15 m above it.
- **Round top** 0.9 × 1.5, sill 0.6: no wall at (4.0,8.0,2.0), wall at (3.6,8.0,2.05).
- **Roof top** at y = 1.5 in the x = 0 gable, sill 1.2: top 3.05 at y = 1.5 and 2.825 at y = 1.05; no wall at (0,1.5,3.0), wall at (0,1.05,2.9).

### Phase-17 gaps
- **Out of scope by the brief:** winders, curved, spiral and wrapped stairs, flights of different widths, starter and flared treads, horizontal and cable rails, deck border and transition boards, dormers and shed roofs (both came later, see phase 4).
- **`ifc_step_grammar.rs` has no counts for `IfcMember`, `IfcColumn`, `IfcRailing` or `IfcFooting`.**
- **Stair shapes:** L and U stairs have a square-cornered landing and two flights of one width; no winders, no third flight.
- **Roof-top windows** keep their stored height after a roof re-pitch until placed or moved again.
- **Automatic railings** are re-decided only by the stair and deck commands.
- **No grips** for stairs, railings or decks.

## Phase 18 — interior finish, kitchen and bath (landed; checkpoint 2026-12-11)

20/20 checks on the swarm's record; the lead did not re-run them and has not looked at a render. Built on 2026-11-10 to 2026-11-15, between phases 17 and 19; the checkpoint was held back while phases 19 to 26 ran, so this section describes today's tree (709eb1250). At the checkpoint the lead read the tree for the deliverables (decision 52): the files named in the crate table, the two scripts, `showcase_phase18.rs`, the tool set and the translations. Planned by the lead against arch3d at febe33d (checks and plan d739bd4b1; checks revised once, d63b89feb): 20 packages as 35 segments; fix rounds `p18g` (crown-soffit-tray, countertop-nose, fill-labels-shelves, room-moldings-refusals, demo-script), `p18h` (showcase-digest and two test fixes) and `p18i-showcase-phase18`; one upstream sync. Operator work: phase-13 check 02's last part exports the walls alone, phase-14 check 01 pins the nine finishes (52a669156), and two small corrections inside the glass-wall segments (93495c930, 7e124d9e1). Decisions 119–125. The plan's text is this file at 709eb1250.

### What was built
- **Room-type finishes** (decision 119): the template (walls Drywall, ceilings Plaster, floors wood / carpet / tile / concrete by type; Kitchen floors tile), derived on read; a type change clears the old floor finish; a painter edit overrides. Finish gains Concrete, Tile, Carpet, Drywall, Plaster (nine in all); `render3d`'s texture array keeps 256 layers. `arch.inspect` surface rows and room-finish schedules read the resolved finish.
- **Moldings** (decisions 120, 121): five built-in profiles (base 90 × 15, shoe, crown 100 × 100, chair rail, casing) as library items of kind `molding` in the Moldings folder of Cabinet parts; a closed LWPOLYLINE through `library.add {kind: molding}`. `room.moldings {id | ids, moldings: [{kind: base | crown | chair, profile?, offset?}]}` (at most 8 per room; refused before the drawing is touched). `moldingline` makes `ml<n>` with inset and flip, on `A-FLOR-TRIM`. Cabinet crown and light rail on wall cabinets with a size override.
- **Countertops** (decision 122): `countertop.detach {cabinet}` → `ct<n>`; `countertop.edit {id, edge, move | sagitta | profile | waterfall}`; `countertop {polygon, top, thickness}`; `top` is the counter's top above the level floor; an edge profile rounds the slab's edge (`p18g-countertop-nose`); a waterfall has material `countertop-waterfall`; a stretch grip in `grips.rs`.
- **Backsplash:** `backsplash {counter | wall, height?, toCeiling?, material?}` → `bs<n>`, 10 mm, default material `default:backsplash`; `Cabinet.backsplash_off` removes a cabinet's stretch.
- **Cabinets** (decisions 123, 124): framed or frameless, overlay or inset (0.038 frames for framed inset); `cabinet.face {id, …}` on the stored face layout; door pairs above 0.686 m; `corner: blind | diagonal | lazySusan`; `cabinet.fill {id}`; `fronts: open` with shelves automatic or given, meshed where `arch.inspect` reports them; face appliances (microwave drawer 0.381, wall oven 0.737, warming drawer 0.254; 0.762 wide), two on a tall cabinet.
- **Bath:** wall type `Glass` (0.01 thick, 2.0 high, material `glass-wall`, no poché fill); `wall.split {height, lower?, upper?}` keeps the lower part as the wall's own type with its joins and builds the upper part as a centred straight prism of its own thickness; door style `shower` (0.7 × 1.9, frameless), only in glass walls or above a glass-topped split; `niche {wall, offset, width, height, sill, depth, side}` (refused unless the wall is ≥ depth + 0.012 thick and the sill ≥ 0.01), cut exactly width × height and filled back by a back block plus a 1 mm `niche-back:o<n>` skin.
- **Rebuild** (decision 125): `CabinetIn` holds projections (`CabinetNeighbour`) of the cabinets another cabinet's meshes read plus the claimed ids; `RoomIn` stores the room with its moldings emptied; four new sections (room moldings, molding lines, countertops, backsplashes); `scene_cache_equals_full` gained every phase-18 object and edit. Part names: `molding`, `counter`, `backsplash`, `glass`, `cabinet`, `wall`.
- **Exports:** GLB / OBJ nodes `molding-r<n>-<kind>-<i>`, `molding-ml<n>`, `countertop-ct<n>(-waterfall)`, `backsplash-bs<n>`, `wall-w<n>-glass`, `wall-w<n>-niche-o<m>`, `cabinet-cb<n>-crown | lightrail | frame | shelves | appliance`. IFC: `IfcCovering` SKIRTINGBOARD (base) / MOLDING, one `IfcMaterial` 'Glass' on glass walls, countertops and backsplashes inside their owner cabinet's `IfcFurniture`, a niche as an `IfcOpeningElement` `.RECESS.`. DXF: the arch payload carries the new collections.
- **Interface (later phases):** Niche, Split Wall, Room Moldings, Countertop, Backsplash and Fill Cabinet Run are click-driven tools since phase 25; the Material Painter takes Library clicks since phase 26; guide sections 12, 13 and 15 cover the kitchen and finishes. Translations for every label are in `uk.tsv`.

### Acceptance (all PASS on the swarm's record)
`01_room_finishes` · `02_molding_kit` · `03_room_moldings` · `04_crown_wrap` · `05_molding_lines` · `06_cabinet_moldings` · `07_countertops` · `08_countertop_shapes` · `09_backsplash` · `10_fronts` · `11_face_appliances` · `12_corners` · `13_fillers_shelves` · `14_glass_pony` · `15_shower_niche` · `16_exports` · `17_rebuild` · `18_hostile` · `19_layers_wasm_i18n` · `20_demo`. The contract is `tests/acceptance/phase-18/p18lib.inc`.

### Demo
- `docs/arch3d/showcase/phase-18-demo.json`: a small house with the kitchen (island counter with a 0.3 m seating overhang and a waterfall end, backsplash, one corner cabinet with one counter round the corner, fillers, crown on a wall cabinet, open shelves, a wall oven on a tall cabinet), two baths (glass shower enclosures with shower doors, a door-less glass panel, a glass pony wall, a niche), base and crown moldings in every finished room, typed room floors, and saved cameras. Check 20 replays it and renders two raster Finalizes and one path-traced, none blank.
- `cadcraft-cli run --cmd-file docs/arch3d/showcase/phase-18-demo.json --save p18.dxf`, then `cadcraft-cli render p18.dxf out.png --camera <name> --final`.
- **On the showcase house** (decision 48) since `p18i-showcase-phase18`: `bilevel.json` detaches the island counter with an overhang and a waterfall, adds a backsplash, a corner cabinet, fillers, crowned wall cabinets and an open-shelf cabinet, glass showers with shower doors in both baths, a pony wall and a niche (the glass walls after the last `roomdetect` so room ids stay), and `room.moldings {ids: all}` with base and crown. Judged by `crates/engine/tests/showcase_phase18.rs`; rendered by `tools/showcase/render_all.py`; the committed gallery was last rendered from this script on 2026-12-06.
- USER-GUIDE.md *Interior finish* and *Kitchen and bath*; `mcp-examples/04-kitchen-casework.jsonl`.

### Numbers locked
- **Moldings** (room interior 4.0 × 3.0, one 0.9 m door): trim 0.96, base 13.04, crown 14.0, chair 13.04 (± 1e-6); `molding` 0.01 m off a wall face at z 0.05. Crown 15.2 / 12.0 with the soffit wrapped / opted out, 23.04 with the tray.
- **Countertops:** detach keeps the area (island 1.125, ± 1e-9); the 1.8 m edge moved 0.3 → 1.665; the arc adds the circular segment (R 2.125 in the check's case, ± 1e-6); a waterfall end is hit 0.3 m above the floor.
- **Backsplash:** top 1.372 under the wall cabinets and 1.364 (counter top + 0.45) elsewhere.
- **Fronts:** three equal drawers, 3h + 0.006 = 0.776; 0.762 → 2 doors, 0.610 → 1; the oven row 0.737 of a 2.034 face.
- **Corner:** one corner cabinet and one counter polygon; areas 2.046875 (blind) and 2.234375 (lazy susan).
- **Fillers:** the filler run 0.78125; a gap over 0.15 m is reported.
- **Glass:** `glass` at 1.0 and nothing at 2.05; split at 1.07: `wall` at 0.5, `glass` at 1.5, nothing at 2.2.
- **Niche** 0.6 × 0.9, sill 1.0, depth 0.1 in the north wall at x = 4: nothing at (4.0,7.95,1.45), the wall at (4.0,8.05,1.45).

### Phase-18 gaps
- **Nobody on the team has looked at a render** of the phase-18 kitchen or baths; renders are judged only as not blank.
- **Template finishes show in 3D on floors only** (decision 119): unpainted wall faces and ceilings report Drywall and Plaster but draw with the default look. *No surface keeps the default material* holds in the data, not in the picture.
- **Grips:** a countertop has a stretch grip; a radius grip for an arc edge and a draggable backsplash top were not confirmed (both work by command); no grips on molding lines, niches or a split height.
- **The template is code, not a file;** a user changes a room's finishes by painting.
- **Not numbered in schedules:** niches and shower doors.
- **`ifc_step_grammar.rs`** has a thin count for `IfcCovering`; countertops and backsplashes are not IFC elements of their own (by the brief).
- **Molding lengths** are 2D path lengths; mitre waste is not counted.
- **Corner plan symbols** have not been looked at.
- **Out of scope by the brief:** material builders and the texture editor, drawer accessories and open fronts, apron sinks, 3D cladding relief, corner boards, wall caps, valley flashing.

### Planning lessons
- Splitting by size before hand-out (35 segments from 20 packages) kept the main wave to one check revision.
- The fix rounds were about claims that outran the build: a crown that did not really wrap, an edge profile that overlaid a square slab, shelves reported but not meshed, a demo script that did not replay (decisions 52, 56, 68).
- A checkpoint held back four weeks costs nothing in code but lets the log drift: the layout table said *checkpoint pending* through eight later phases. A phase is checkpointed when its checks pass, whatever runs next.

## Phase 19 — light, sky and cameras (landed, headless and in the pane; on the showcase script and in the gallery)

17/17 checks on the swarm's record (2026-11-15, again after the `p19t` round); the lead did not re-run them. 81 merges: 19 planned packages as 40 segments, fix rounds `p19f` to `p19t` (36 segments), `p18i-showcase-phase18` and four upstream syncs. Checks planned at 7de67d3fa and revised twice (2e7bf6d00, a6e011a69). Decisions 62–68 came out of it.

- **The look** (decision 62): technique (standard, path, clay, technical; photoreal since phase 22), exposure (auto or EV100), tone map, sun (`SunLook`: on, lux, shadows, a named angle or azimuth and elevation), sky (`SkyLook`: on, turbidity, stars, `MoonLook` 0.25 lx), light set, cutaway, clip box, near clip, `windowStops` (decision 168), `bounceLight` (phase 41, C2). `look {…}` edits the drawing's look; `sunangle` stores named angles; `render`, `illuminance` and `pick3d` take the same keys as one-off overrides. A render reply echoes its look, its `finalMode` and how many objects a filter hid.
- **Bounce light in the shaded picture** (phase 41, C2): `bounceLight` (on by default, saved only when off) makes the shaded styles read the irradiance-probe grids C1 solved, through binding 7 of the lit pipelines, instead of the flat room share. The grids hold only what came from the sky through a window or bounced; the sun and the lamps stay direct terms, so nothing is counted twice. `shaders/probe_grid.wgsl` blends the eight probes exactly as `RoomGrid::interpolate` (a test runs both), stepped 5 cm along the normal, own room only, and the auto-exposure meter reads the same grids (`LitFrame.grids`; `Offscreen::probe_grids` keeps the last ones by `probes::scene_key` and `light_key`). A probe in no room, or shut in a cupboard (`shut_in`), is filled with the mean of its neighbours, so no step shows where one is missing. The sun that falls in through a window is sought from the window (`patches`) and lights the probes like lamps; among a probe's 512 directions such a patch was hit or missed, which made blotches. Rays to a lamp end 3 cm short of it, as a lamp in a ceiling lies level with the slab above. A cutaway's picture has the light of the whole building. The window reads them too, as they get ready beside it; there a room too dark for the exposure to show (`exposure::too_dark_to_see`: by day some 19 lux, as an automatic exposure stops there) keeps the flat light to work in, as a house is drawn before it has windows. Clay, the drawing styles, hidden-line, technical, glass-house and the outdoors do not move. A sun map is built for the default sun when the grids are on, but shadows indoors only.
- **Exposure and physical light** (decision 63): linear value = luminance × 1/(1.2 · 2^EV100), then ACES (default), Hable or none. Auto: 0.18 / log-average luminance, clamped. The lit raster is physical: sun and fixtures in lux, ambient from the environment's SH or a night stand-in. The sun: lux on a facing surface (default 100,000), cast shadows on or off, off altogether.
- **Sky, moon and HDRI** (decision 64): `arch3d::sky` (Preetham's closed form, a twilight fade from 0° to −6°, night with a moon and optional stars). `arch::hdr` reads Radiance RGBE; HDR images are stored in the drawing (at most 1024 × 512 each, 4 images, 8 MiB, pruned; the detail of a finer source is a picture file, decision 164). `backdrop {kind: sky}` and `backdrop {kind: hdri, item, intensity, rotation, horizon}`. `render3d::Environment`: equirect, linear nits; the path tracer samples it by importance with MIS, the raster uses 9 SH coefficients. The CC-0 HDRI is library item `polyhaven:kloofendal-puresky`, with its rows in `ATTRIBUTION.md`.
- **Ground to the horizon** (decision 65): `Scene3d.horizon`, part `horizon`.
- **Strip lights:** `LightKind::Strip` (`LED strip`): a 2D path at a height, `under: [cabinets]`, `room` + `inset`, or `tray`; lumens per metre, colour temperature, facing down or out. Sampled every 0.15 m; the raster draws one budgeted light with up to 128 segments, never shadow-mapped; the path tracer makes one segment light each.
- **Normal maps:** brick, siding, shingle and wood textures have generated tangent-space normal maps; glTF materials carry `normalTexture`.
- **Seeing in** (decision 66): `ViewFilter`; the filtered scene is used by the interactive pass, the raster Finalize, the path tracer, `pick3d` and the pane.
- **Cameras keep their look:** `camera {name, kind: full | overview, …look keys}`, `camera.edit`, `camera.orbit`, `camera.reset`. An overview camera has `level`, `lowerLevels` and no ceilings or roof. A camera whose technique is `path` path-traces on `render` without `final`.
- **The 3D pane** (the `p19t` round; decisions 67, 68): `refresh_look` and `apply_filter` on every sync; `look_row` in `draw` (Cutaway, Exposure, Tone map, Sun angle, Sky, Clip box as six numeric fields, Near clip, Reset camera, Floor overview), each change one queued command run by `apply_look`. Since phase 24 the row is two rows with the rest behind a More menu.
- **GPU layout:** `PbrUniform` (128 B), the frame uniform (256 B), `GpuFrame` and the shader hooks were fixed by `p19-r3d-groundwork`; later changes add fields only at the end. Compute pipelines are built once per device.
- **Demo:** `phase-19-demo.json` (a small house). On the showcase house since `p21t-showcase-house-c`: sun angles `dusk` (azimuth 300°, elevation −5°) and `noon`, three LED strips, sky and HDRI backdrops, cameras `dusk` (path-traced; −5° at EV100 3 since 2026-12-06: at −3° the sky is 1 % of the day sky and still about ten times a lit room, so at EV100 8 the sky read as dusk and two of the three front windows were black; at −5° the sky is 0.05 % and an exposure that shows the rooms keeps it a dusk sky), `noon-hdri` and `overview`; `Front` stays active. Rendered into the gallery as `camera-dusk.png`, `camera-noon-hdri.png` and `camera-overview.png`. USER-GUIDE.md *Light, sky and cameras*.

### Numbers locked
- **Exposure:** the furnace box (radiance 2.0), tone mapping off: 0.8333 (sRGB 235) at EV100 1 and 0.4167 (173) at EV100 2, ± 2 %.
- **Sun:** at solar noon (62.39°), sky off, direct light on level ground 88,612 lx ± 1 %; with shadows off the phase-10 column no longer darkens the floor behind it.
- **Sky:** blue > red at noon; red > blue toward the sun at 2°; at −10° the brightest sky pixel is under 1 % of noon's (compared at EV100 8).
- **HDRI:** a uniform radiance-1.0 environment over an albedo-0.5 plane at EV100 −1, tone mapping off: 0.8333, ± 2 % path-traced and ± 5 % raster.
- **Strip:** 2 m of 500 lm/m facing down at 2.4 m: 49.72 lx ± 2 % under its centre.
- **Horizon:** from 1.6 m looking level, the row 5 px under the horizon has no sky or clear-colour pixel.
- **Cutaway and clip:** a pick at a camera-facing window's pixel never returns that wall or window; with a clip box ending at z = 2.0 a pick from above at a room's centre returns its floor.
- **Cameras:** a saved camera re-renders the same image (fixed seed) after the global exposure, sun and light set change; `camera.reset` after an orbit gives the saved image.

### Phase-19 gaps
- **The clip box is not dragged in the 3D image:** six numeric drag fields (not translated, axes as numbers); no face handles in the viewport.
- **Pane controls not built:** a light-set chooser, sun lux and shadows, stars and moon (since phase 25 the Light Set, Sun and Render Look tools reach light sets, sun angles and the backdrop from the tool set; the pane itself gained only the camera picker). The look-row widgets are not clicked by a test.
- **Raster limits:** strip lights cast no shadows; environment light is diffuse SH, except on metals (decision 172); one sun shadow map, whose shadows are sharp however far they fall. **Found in phase 26:** a wall face or ceiling seen from inside the room is black in the Shaded style (guide section 09 uses Technical for that reason; phase 27 A). Fixed in phase 27: a saved camera keeps the daylight look when the model has no site, so a face seen from inside takes the sky light; the moonlit look of a site at night is unchanged (phase-19 03_sky).
- **Not confirmed by a check or at a checkpoint:** the moon's light and the stars in an image; clay and technical techniques from a saved camera on the web build; a sheet's camera image under a camera look.
- **Out of scope by the brief:** upscaling and DLSS, animated water and pools, shadow animation, volumetrics, physical-camera exposure triangles. (Depth of field, grading, clear coat, anisotropy and translucency came in phase 22.)

## Phase 20 — plan views and dimensions (landed)

13/13 checks on 2026-11-13 after one fix cycle. 16 segments, the fix cycle (p20f-auto-dim-rows, p20f-dim-inspect, p20f-rcp-soffits-once, p20f-demo-scripts) and harden passes. Checks planned at 907b3539c and not revised.

### Plan views (decision 53)
- `PlanView`: name, level (or any level), `PlanKind`, a CADCraft `LayerState`, an `AnnotationSet`, `RoomLabelShow`, an optional reference level and a zoom. Stored in `ArchModel.plan_views`, with `open_plan_views` and `active_plan_view`.
- `LayerState` gained wildcard rules (`LayerRule {pattern, on?, transparency?}`: `*` and `?`, case-insensitive, the last matching rule wins; the snapshot's layers win over the rules).
- The nine templates (Working, Floor Plan, Electrical, Reflected Ceiling, Roof Plan, Kitchen & Bath, Site, Framing Plan, Roof Framing Plan) are implicit defaults: present in every drawing, not serialized until changed; deleting them sticks. A view of kind framing is stored as `"kind": "floor", "framing": true`, so a program without that kind reads the drawing.
- Opening a view first creates every layer the plan can draw the model's objects on (`arch::plan::layers_in_use`) and the view's annotation layer.
- A plan view's layer rules are about the plan. The drawing records every layer that plan views changed, as it was found and as the view made it (`ArchModel::plan_layers`). What a layer command, a layer state or a named view sets is one's own, also where the view had made it so already (`Drawing::own_layers`); a renamed layer keeps its record, and a deleted one or one of a detached xref loses it. A sheet is drawn with the layers as they were found: its title block and schedules, the elevations and sections on it, and the plans on it, each with its own rules over them. The next plan view that opens starts from them too. When the last tab closes, the layers of the plan stay as the view made them; those of what lies beside it are as they were found (`beside_the_plan`: elevations and sections, title blocks, and the frame of the house, which is off until it is asked for). Layers of the frame that a plan view makes are made off; what one draws on them on a sheet, as the framing plan makes one of them current, is on the sheet while that plan is open. The layers of elevations are made with the first view or the first change of the model, not when a drawing is opened. In a PDF each object lies on the layer it draws on (`render::arch::on_layer`).
- **The layer table holds the plan's layers, not one's own.** The other way round (the table untouched, the open view applied when drawing and picking) was weighed: nearly everything that draws, picks, inspects or writes the model goes by the table, older builds and other programs read the plan's layers from it, and the commands promise it (`planview.edit` and `view.electrical` leave the layers so, also after closing). Only what lies on a sheet needs the other look, and it gets it in one place: `Drawing::shown_in(space)`, `Session::shown()`.
- **Commands on a sheet** take `shown()` wherever they go by the layers of what a block holds or of an object that is not in the drawing yet: picking, windows and fences, snaps and tracking, TRIM and EXTEND, hatch boundaries and the hatches that follow them, `entities` with a window, ZOOM Extents and Object, EXTMIN and EXTMAX, the box in `properties`, centres and base points of arrays, scale by reference and COPYCLIP, bubbles of multileaders, the circle in a block that a dimension takes, the rubber band. `Drawing::is_visible` and `in_extents` know it of an object of the drawing by themselves. The clipboard, WBLOCK and COPYTOLAYER give the layers they make the look of the sheet. A viewport of no sheet is a window on the model as it is and follows the layer list, so what one sees in it is what one can pick in it.
- **Copies of the layers** (LAYISO, LAYERP, layer states, named views) keep the records of that moment beside them (`LayerState::plan_layers`), so what comes back is the plan's or one's own as it was. In a file they are in our own record beside AutoCAD's state.
- **Drawings without records,** from an older build: `plan_layers_kept` says that the records are complete. A house drawing gets it with the first change to the house (also the first wall of a plain drawing, whose layers are one's own), the first plan view that opens and the first layer command that sets how a layer is shown; one that lacks it gets its records when it is read (`Drawing::learn_plan_layers`). That build leaves the layers as a plan view made them, when the next one opens and when the last one closes, so the views are taken off one after the other (`changes_under`). First comes the open one, or with none open the one that explains the layers best (`view_behind`): more than half of what it changes is in the list, and so is the annotation layer that opening it makes. Of several the one is taken that most layers agree with in the parts it sets; what a view leaves alone says nothing against it. Each part of a layer that is as this view makes it counts as the view's doing and is shown on the sheets; each that is otherwise is one's own. Then the view that explains best what this one does not set (Electrical turns no layer on or off, a roof plan leaves the fading of the layers it turns off), and so on until none explains what is left; that is one's own. Whether one had turned a layer off oneself that a view turns off as well cannot be told: it is shown. That goes for a single layer too: after a floor plan or Working had been open, A-ROOF turned off by hand looks like the floor plan's doing. A saved copy of the layers without records is read the same way (`Drawing::plan_layers_in`). In a drawing without a house everything is one's own.
- **Export:** a DXF or DWG file has the layer list as it is. `export` names in `warnings` every layer that the sheets, with their viewports, show something on and that is off or frozen in the list (`off_sheets_elsewhere` plots the sheets for that).
- The generated lines of the views (`SharedGeometry`) are held once by a drawing and its copies, undo steps among them: with the brickwork of the elevations they are most of a house, and `shown_in` makes a copy of the drawing.
- Open: snapping from a sheet through a viewport to objects of the model goes by the layer list and not by the plan view of that viewport, which would need a copy of the drawing for each viewport at every move of the pointer. The layer box of the ribbon has no mark for a layer that the sheets show another way than the plan; the Layer Properties Manager has one. An Electrical view that somebody edited and then opened with `view.electrical` in an older build stays faded on the sheets where the edit asked for another fading.
- Commands: `planview {name, from?, level?, kind?, reference?, labels?, open?}`, `planview.edit`, `.delete`, `.open`, `.close`, `.list`. `export {path, planView}` writes a view from a copy of the drawing. `view.electrical` is the Electrical plan view.
- UI: a tab strip over the plan, all through the `planview` commands.

### The plan annotation pipeline (decision 54)
- `arch::plan::annotate(model, view, level) -> PlanAnnotation {lines, labels}`. Line kinds: ridge, hip, valley, gableEnd, eave, rake, slopeArrow, slopeArrowHead, trayOutline, trayTop, vaultLine, ceilingItem, soffit, reference (phase 21: callout). Label kinds: roomName, roomArea, roomDimensions, roomCeiling, pitch, trayHeight (phase 21: scheduleNumber, callout).
- `arch.inspect {plan: true | <view>}` reports it; `arch.inspect {planViews: true}` lists the views. Made at the shown level (`plan_level`).

### Reference display, reflected ceiling plan, roof plan, room labels
- A view can draw another level's walls beneath in a muted colour (`reference: {level, color}`).
- **Reflected ceiling:** tray outlines, the pitched top ring and a height label; vault lines; soffits and ceiling items, each drawn once; a room's ceiling text is its finished ceiling or, vaulted, its pitch. Nothing is mirrored.
- **Roof plan:** ridges, hips and valleys; eaves and rakes from the plane rings; each plane's pitch as a label (`x/12`) with a slope arrow.
- **Room labels:** name, area, dimensions and ceiling height per plan view (`RoomLabelShow`); `room.label {id, labelArea}` picks the area. Label text uses `m2` and ` x `.

### Dimensions (decision 55)
- `AssocSnap::Arch {feature: centre | leftFace | rightFace | edge(i), along}` attaches a definition point to an arch proxy handle (DXF assoc xdata snap code 7). `arch.inspect {dimensions: true}` computes each measurement from the geometry.
- **Auto exterior dimensions:** `dimauto {level?, on?, rows?}`; per level and side up to three rows beyond the outer face (openings 1.0 m, walls 1.5 m, overall 2.0 m) on `A-ANNO-DIMS` in the style `Arch`; the walls row splits at interior walls' centre lines. A row edited by hand is marked edited and left alone. `arch.inspect {autoDims: true}`.
- **Driving:** `dimdrive {dimension, value, object?}` moves the object at the near end; the far end stays. It moves walls (with joined and T neighbours), openings, cabinets, fixtures and furnishings; it does not re-detect rooms.

### Demo
`phase-20-demo.json` and `phase-20-showcase.json` (applied after `bilevel.json`: floor plan, electrical and reflected ceiling views for Lower, Main and the Entry landing, and `dimauto` twice). In the gallery as `planview-<level>-floor.png` / `-rcp.png`, `planview-roof.png` and `planview-site.png`. USER-GUIDE.md *Plan views* and *Dimensions*.

### Numbers locked
- **Auto dimensions:** overall 10.2 on south and north, 8.2 on east and west; the north walls row 6.1 + 4.1.
- **Driving:** the 6.1 dimension set to 5.6 → the wall at x = 5.5; north-west interior 25.9475 m², north-east 21.0975 m²; the row reads 5.6 + 4.6.
- **Associative:** the phase-4 window moved 1 m changes its locating dimension by 1.0. A base cabinet on w2 at offset 8.0 reads 1.6, then 2.1.
- **Roof plan** (hip at 6/12): one ridge of 2.0 m, four hips of 5.79828, four `6/12` labels.
- **Reflected ceiling:** trays tr0 0.7…5.35 × 3.65…7.3 and tr1 1.3…4.75 × 4.25…6.7; the label is 2.70; the suspended room reads 2.17.
- **Plan views:** the Reflected Ceiling SVG has no entity on `I-FURN`; the Electrical view matches phase 15's results.

### Phase-20 gaps
- **Out of scope by the brief:** framing plans, story poles, construction lines, shadow plans, interior auto-dimensions other than phase 21's cabinet runs.
- **Auto dimensions** cover only the bounding box's four sides; **driving** has a tool since phase 25 (no in-place text edit confirmed) and leaves rooms stale until `roomdetect`; **no grips** on plan-view objects or auto rows.

## Phase 21 — schedules, elevations and sheets (landed)

13/13 checks on the swarm's record (2026-11-15, again after the `p21t` round on 2026-11-16); the lead did not re-run them. 22 planned segments; fix rounds `p21f`, `p21g`, `p21h`, `p21t`; checks planned at 74319172d and revised twice (86ec898b5, acbc591ec).

- **Schedule numbers and schedules** (decisions 14, 57): `arch::schedule` groups identical items and numbers them `D01` / `W01` / `C01` in order of each group's lowest id, on every read. Room-finish rows read `arch::paint::effective_material`. A `Schedule` record (`sc<n>`) and one TABLE on `A-ANNO-SCHD`, linked by xdata. `schedule`, `schedule.edit`, `schedule.delete`; `refresh_schedules` rewrites a changed TABLE inside the command's undo step. `opening.edit {id, width?, height?, sill?, style?}` re-validates placement.
- **Labels:** in plan through the phase-20 pipeline (`plan/tags.rs`, on `A-DOOR-IDEN` / `A-GLAZ-IDEN` / `A-FLOR-CASE-IDEN`, only where a view's `labels.numbers` is on; since 4c0dcf833 a cabinet's number is drawn on its own level's plan only); in elevations as tags on `A-ELEV-IDEN` and swing indicators on `A-ELEV-SWNG`.
- **Interior elevations:** `elevation {room, wall | side, level?, at}` makes a `ViewKind::Interior` view; `arch3d::views::interior` restricts the scene to the room box and finds the room again by `room_point` after `roomdetect` renumbers. Automatic dimensions for each cabinet run, the overall width and the floor-to-ceiling height.
- **Material patterns:** pattern lines on `A-ELEV-PATT` from the procedural texture tiles (`texture::tile_size`), world-anchored, clipped through `hlr::visible_segments`. Plain paint draws none. Each line carries the spacing it belongs to, and a view leaves out the lines that would lie closer than 1.4 mm on the paper, at the size the sheet is plotted or previewed (or as many pixels on the screen), every second one first: a small scale shows fewer courses, never a black face. The ground of a section is hatched, not filled; plants, terrain and furnishings the cut passes are outlines.
- **View notes** (decision 60): `ArchView.notes` in view coordinates or attached to a corner of an object's lines. `view.note`, `view.dim`, `view.note.delete`.
- **Sheets** (decisions 58, 59): `sheet {name, number?, title?, paper?, views: [{view, scale, at?} | {camera, width, at?}]}`, `sheet.edit`, `sheet.delete`, `sheet.open`, `project.info {name, number, client, date}`. The title block is the block `ARCH-TITLE-BLOCK` on `A-ANNO-TTLB` with macro attributes (at the right edge of a landscape sheet since 281772161). A sheet's camera image is saved with the drawing (f120944ae). **Callouts** (`plan/callouts.rs`, `A-ANNO-SYMB`) mark placed views `<view number>/<sheet number>`. `plot` / `exportpdf {sheets: all | [names]}` write one PDF in sheet order. Phase 7's `viewsheet` stays.
- **Deferred views** (`p21t`): a session can defer regenerating elevations and sections while model-building commands run and catches up before any command that reads them.
- **A wall with a window and a niche** keeps its whole face (hole bridging in `arch3d/src/mesh.rs`); a wall with a door keeps its window holes (f34e536b9).

### The gallery tool (decision 70)
- `tools/showcase/render_all.py --out DIR` writes the set phase-15 check 11 has always run: a plan per level, two electrical plans, four elevations, two sections, the four saved cameras, night, path, clay, technical, the three exports, `manifest.json` and `contact-sheet.png`.
- `--full` adds the look cameras, one picture per drawing style (`style-<name>.png`, camera `noon-hdri`), then one replay of the three scripts into `DIR/set.dxf` and from it the plan views, interior elevations, sheet images (plotted at 72 dpi) and `drawing-set.pdf`; since phase 22 also a replay of the house plus `phase-22-showcase.json` into `photo.dxf` and, per Photoreal camera, a ladder folder (`ladder-kitchen`, `ladder-living`, `ladder-dusk`; `render.ladder` at 640 × 400) and a 1920 × 1080 final (`photoreal-<name>.png`). `--no-set` and `--no-photo` skip those parts.
- The manifest carries `scriptSha256`, `setScripts`, `drawingSet`, `sheetImages` and, when the photoreal run was made, `photoScript`, `ladders` and `photoreal`.
- The operator refreshes the committed gallery with `python3 tools/showcase/render_all.py --full --spp 1024 --photo-budget 240 --out docs/arch3d/showcase/renders` (`CADCRAFT_RENDER_ADAPTER` chooses the renderer; the tool defaults it to `fallback`).
- **The committed gallery** is the full run: look cameras, plan views, interior elevations, sheet images, `drawing-set.pdf`, the three ladders and the three Photoreal finals, attributed in f3445acde.

### Demo (the showcase drawing set)
- `phase-21-showcase.json`, replayed after `bilevel.json` and `phase-20-showcase.json`: the four schedules, interior elevations of the Kitchen and Main Bath, `project.info`, 14 sheets and a final `layout.set`.
- Sheets: A-000 Cover, A-001 Site Plan, A-101 Lower Floor Plan, E-101 Lower Electrical, A-102 Lower Reflected Ceiling, A-111 Main Floor Plan, E-111 Main Electrical, A-112 Main Reflected Ceiling, A-121 Entry Plans, A-201 Roof Plan, A-301 Elevations, A-302 Sections, A-401 Interior Elevations, A-501 Schedules.
- The command line is in `showcase/README.md`; check 13 does the replay and checks page count, page size, sheet content and schedule counts.
- USER-GUIDE.md *Schedules and labels*, *Interior elevations and view notes*, *Sheets*, *The showcase house*.

### Numbers locked
- **Schedules:** four 0.9 × 1.2 windows and one 1.2 × 1.2 → two rows, counts 4 and 1; one resized → 3 and 2.
- **Interior elevation:** the north-west room's elevation of its east wall has every segment within y 3.05…7.9 (± 1e-3). A base cabinet on w5 at offset 2.5 stands at (5.95, 5.5) and shows as its front rectangle u −5.8…−5.2, v 0…0.914 (box 0.876).
- **Annotations:** a text on that view keeps its view coordinates after w5 is stretched to x = 5.5 (the room is renumbered r2 → r5).
- **Patterns:** a brick wall shows horizontal pattern lines in the front elevation; plain paint none.
- **Sheets:** a PDF page per sheet, 914.4 × 609.6 mm (2592 × 1728 pt); the 10.2 m south face at 1:50 measures 204.0 mm in the sheet's SVG.

### Phase-21 gaps
- **Out of scope by the brief:** framing plans, revision tables, CAD detail libraries, multi-file projects, LiDAR room capture.
- **The guide omits `--full`** (decision 69): one docs segment owed (phase 27 E).
- **The lead has not looked at the plotted pages or the look renders** in the committed gallery; no check runs the tool's full mode end to end.
- **Two sheet commands:** `sheet` and phase 7's `viewsheet`.
- **Callouts change the bare plan** of a drawing with placed sheets (decision 60).
- **Not numbered or marked:** niches and shower doors, fixed doors (no indicator).
- **Patterns** exist only for materials with a procedural texture tile.
- **Web:** a camera image on a sheet in the web build was not confirmed.
- **UI:** no schedule or sheet panel (the Schedule and Sheet tools work from clicks since phase 25) and no grips on view notes.

## Phase 22 — photoreal stills (landed; the rendered demo committed by the operator on 2026-12-06)

15/15 checks on the swarm's record (2026-11-25); the lead did not re-run them at the checkpoint. 33 planned segments, all merged; fix rounds `p22f`, `p22g` and `p22h`; six upstream syncs; the operator's commit 57ae979e4. Checks revised by the lead three times on 2026-11-24 and corrected by the operator in several measurement set-ups. The spec file the brief names is not in the tree, so the brief's text was the whole scope. Decisions 71–85. The longer text of this section is this file at 61ac15a71.

- **The preset and the ladder** (decisions 72, 73): `technique: photoreal` is rung 7 of `doc::arch::photo::rung(n)`. Rungs, cumulative: 0 today (lens neutral) · 1 lens (the camera's own) · 2 edges · 3 materials full + variation · 4 12 bounces, sun disc 0.53°, clamp 32 · 5 the photoreal film (bloom 0.1, vignette 0.15, contrast 1.05) · 6 adaptive, noise target 0.02, time budget 600 s, roughness guide · 7 learned denoiser. `render {rung: n}`; `render.ladder {camera, path, size?, spp?, seed?, noiseTarget?, timeBudget?}` writes `rung-<n>.png` and `ladder.png` into `path` (8 w wide, h + 24 high) with one seed.
- **Lens** (decision 74): look keys `projection: rectilinear | panini`, `compression` (default 0.7), `shift`, `aperture` (f-number), `focus` (metres or `{pick: [x, y]}`). Panini keeps the horizontal field; the thin lens is a 36 mm sensor with a round aperture. `arch3d::lens` is the reference; the path tracer ports it, the raster views and the pane post-warp (`render3d::warp`, WebGL2 too), `pick3d` casts `ray_at_lens`. Depth of field is path-tracer only.
- **Edges, materials, variation** (decision 78): rounded-edge shading from `pathtrace/edge_table` (default 2 mm, no geometry, never exported); `MaterialExt` lobes (clear coat, anisotropy with multiple-scattering compensation, sheen, thin and rough transmission) read only under `materials: full`; procedural variation; glTF gets the five KHR extensions and nothing else in the file moves.
- **Light, film, quality** (decision 79): `sun: {disc}`; `clamp` with `clampLoss`; the CPU film before the tone curve (white balance, energy-conserving bloom, vignette, grade), neutral identical to off; adaptive sampling with measure points decided from sample counts (decision 84), the reply saying `stop: samples | noise target | time budget` with `noise`, `sppMean`, `sppMin`, `sppMax`, `samplesTotal`, `seconds`; the roughness buffer as a third guide of the filter.
- **The learned denoiser** (decisions 80–83, 85): weights `assets/denoise/rt_hdr_alb_nrm.tza` and `…_small.tza` (Open Image Denoise's, Apache-2.0, licence, README and `ATTRIBUTION.md` rows); `render3d::tza`, `render3d::unet` (CPU reference), `pathtrace::learned` (WGSL, tiled when activations do not fit). `denoise: false | true | filter | learned`, `denoiseModel: base | small`; `denoiser`, `denoiseFallback`, `denoiseSeconds` in the reply; `denoiser.info {}`. Two output corrections were tried and removed after the operator measured our network equal to the official `oidnDenoise` 2.5.1 (`tests/oidn_reference.rs`); `post::keep_consistent` holds only the converged-pixel rule.
- **Observables** (decision 77): `render {pfm, pfmStage: radiance | film}`; `render {calibrate: {objects, lights}}`; the reply's `photo {…}` and `computeAdapter`. `tests/acceptance/phase-22/p22lib.inc` has the command contract.
- **Pane, docs, showcase:** the look row offers Photoreal and a Projection chooser; aperture, focus and film are set by command. USER-GUIDE.md *Photoreal stills*; `mcp-examples/11-photoreal.jsonl`. `phase-22-showcase.json` saves `Kitchen-photo`, `Living-photo` and `Dusk-photo`; the gallery holds their ladders and 1920 × 1080 finals since 62f250d8f.

### Numbers locked
- **Panini:** hfov 100°, a 1 m sphere 20 m away centred 47.5° off axis: aspect 1.48 ± 3 % rectilinear, under 1.15 at compression 1.0, in all three renderers; verticals within ± 0.5 px; `pick3d` at the warped pixel returns the window drawn there.
- **Shift:** 0.25 moves the horizon 100 px of 400 down the image; poles stay in their columns.
- **Depth of field:** 60° horizontal, f/2.8, focus 3 m, 1921 px wide: f = 31.18 mm, aperture 11.13 mm; blur 6.17 px at 1.5 m and 4.32 px at 10 m ± 10 %; in focus ≥ 95 % of the light within 1.5 px; aperture off is the pinhole image.
- **Edges:** 1 m cube, sun at azimuth 120° elevation 10°: radius 0 one step; 5 mm from 0.5 m ≥ 3 px and a highlight above both faces; total energy within 1 %.
- **Materials:** furnace per lobe in [0.95, 1.02]; coat peak ≥ 3×, sheen rim ≥ 1.15×, anisotropy 0.8 highlight ≥ 3:1; variation keeps the mean within 2 %.
- **Sun disc:** 0.3 × 0.3 × 3 m pole, elevation 30°: 10–90 % over 0.687 × 0.0555 m ± 15 % at y = 5.196.
- **Film:** neutral = film off; bloom within 1 % of the frame's energy; vignette 0.15 → corner 0.85, mid edge 0.904; mid grey 0.18 ± 2 % under the Photoreal film.
- **Adaptive:** showcase `Kitchen` camera, ≤ 60 % of the uniform samples for the same noise; a 60 s budget stops in 55–65 s and reports `time budget`.
- **Learned denoiser:** 32 tensors per file, `enc_conv0.weight` 32 × 9 × 3 × 3; flat frame within 1 %; kitchen 64 spp error ≤ half the filter's on a GPU at 320 × 200 and ≤ 0.75 on the software adapter's 96 × 64 (measured 0.68); 1920 × 1080 under 5 s on a GPU.
- **Ladder:** eight rungs, same seed; rung 0 pixel-identical to a plain path-traced final; sheet 8 w × (h + 24).

### Phase-22 gaps
- **The lead has not looked at the committed ladders and finals.**
- **The GPU bars are not confirmed on record** (half the filter's error at 320 × 200, a 1080p denoise under 5 s): the recorded run of check 10 is on lavapipe.
- **Materials on the model side:** no drapery object for sheen and thin translucency.
- **Pane:** no aperture, focus or film controls, no focus pick in the viewport.
- **Tiling:** a frame whose tiles do not fit the device falls back to the filter.
- **Out of scope by the brief:** upscaling, volumetrics, caustics, animated renders, hair or fur, people, an exposure triangle, polygonal bokeh, C++ or closed-binary denoisers.

## Phase 23 — Home Design workspace (landed; screenshots and recording owed)

9/9 checks on the swarm's record (2026-12-08); the lead did not re-run them and has not looked at the interface. Planned by the operator (2143759c6): 15 segments, two of them split into four `p23v-*` and nine `p23m-*` (decision 94); a fix round of seven `p23x-*` and one `p23y-*`; six upstream syncs. Decisions 86–94. The phase adds no building feature. The longer text of this section is this file at 61ac15a71.

- **Workspaces** (decisions 86, 87): `WorkspaceKind` (`HomeDesign`, `Drafting`) in `workspaces.rs`; `workspace {name?}` → `{workspace, workspaces}`; a switcher in the status bar; Reset Layout resets the active workspace. Home Design at 1600 × 900: Tool Sets 240 wide on the `Architecture` tab, plan and 3D side by side, Library and Properties in one group 320 wide, one line of command history; since phase 26 the plan ends above a command strip (decision 109). The native workspace file is read and written by `ui-egui::workspace_file`; the web app keeps it in `panel_layout.rs`. A pre-phase file becomes the Drafting arrangement and the app starts in Home Design once.
- **The 3D view as a panel** (decision 88): `docking::Panel::View3d`, `view3d_panel.rs` over `pane3d.rs`; a View menu entry and a status bar toggle; `ui.show3d` unchanged.
- **Plan and 3D in step** (decision 92): the panel rebuilds when `arch_revision` moves; selection is linked through the proxy handles; the wall tool commits each wall per click; a library item can be placed by a click on the 3D view.
- **Tool set and menu** (decisions 90, 91): twelve groups in house-drawing order, at most 8 tools each; every Architecture command's `.menu(…)` path gained its group; `fixtures/architecture_commands.txt` pins the ids. `workspace.catalog {}` reads the real tab and menu tree.
- **Start page, Properties, context menus:** `start_page.rs` (New Home Plan, Open, Sample House, recent drawings); `home.new {}` → `{units, level, planView, tool: wall}`; `home.sample {}` → `{walls}` (decision 93); `sample_plans.rs` (the plans of `docs/arch3d/samples`, on the start page and in File > Sample Plans): `home.sampleplan {"name", "wait"?}` → `{name, opening}`, with `wait` `{name, walls, missing}`; arch fields in Properties; arch entries first in the context menu.
- **Observables and the driver** (decisions 89, 90): `ui.inspect` key `workspaceView` (`name`, `toolsetTab`, `startPage`, `panels[{id, open, floating, group, rect}]`, `view3d {revision, docRevision}`, `levels`, `planViews`, `selection {plan, view3d}`; phases 24 and 25 add more). `tests/ui_script.rs::script_runs` with `CADCRAFT_UI_SCRIPT` and `CADCRAFT_UI_OUT`; the contract is the header of `tests/acceptance/phase-23/p23lib.inc`.
- **Docs and demo:** USER-GUIDE.md *Home Design workspace*; `uk.tsv` rows; `docs/arch3d/showcase/phase-23-demo.json` (a UI script) run by `--test home_design_demo`, which writes ten PNGs with `CADCRAFT_DEMO_SHOTS=DIR`.

### Numbers locked
- **Default:** no workspace file → `Home Design`, tab `Architecture`; open panels exactly `toolSets`, `canvas`, `view3d`, `library`, `properties`, the last two in one group; plan and 3D each ≥ 30 % of 1600, plan on the left.
- **Upgrade:** `fixtures/pre_phase_workspace.json` loads and becomes Drafting's layout; Home Design once, then Drafting after the switch and a restart.
- **Drafting unchanged:** `ui.inspect`'s `ui` object equals `fixtures/drafting_default_ui.json`; the screenshot differs from `fixtures/drafting_default.png` in at most 3 % of sampled pixels.
- **Separate layouts:** closing the Library in Home Design, switching away and back leaves it closed and Drafting as it was.
- **Tool set and menu:** 12 groups, ≤ 8 tools each; every Architecture command within two submenu levels, no level over 16.
- **Live 3D:** two clicks → one wall; `view3d.revision` equals `docRevision`; a click on the wall in 3D selects it in the plan.
- **3D as a panel:** floats, re-docks as a tab, survives a reload; `ui.show3d {on: false}` closes it.
- **Start page:** Sample House → at least one wall and a 3D image over more than 20 % of its panel; New Home Plan → metres, one level, one open plan view.
- **Web:** the app built as `cadcraft-web` builds it starts in Home Design with the same five panels; `cargo xtask wasm` passes.

### Phase-23 gaps
- **The screen recording and the screenshots (both workspaces, the start page, native and web) are owed;** they are the operator's.
- **Nobody on the team has looked at the interface.** The checks judge structure, not looks.
- **The checks drive a harness, not the windowed app** (`CadApp` in egui_kittest); the web app was not run in a browser.
- **Two limits were not measured before planning** (check 03's 3 %, check 08's 20 %). An upstream sync that changes the drafting look needs the two Drafting fixtures refreshed by the operator.
- **No acceptance check for** the library drop on 3D, arch Properties, the arch context menu and the switcher.
- **Placing from the Library is click-to-place;** no drag and drop.
- **Out of scope by the brief:** a ribbon, user-defined workspaces, toolbar customisation, onboarding, a new theme, new building features.

### Planning lessons
- Every `p23x` fix was an integration fault its segment's own tests had passed. The first wave of an interface phase should land the driver and one end-to-end check before any feature segment.
- A segment across 61 files does not fit a 16K-context worker whatever its diff size (decision 94).

## Phase 24 — the first plan, fixed, and a scripted user guide (landed)

5/5 checks on the swarm's record (2026-12-09); the lead did not re-run them and has looked at neither the interface nor a built guide page. Planned by the operator on 2026-12-08 against arch3d at cece00182 (harness 4baff35e4, 4ac4b6ce3, cece00182; checks and plan 9e8f63ef0): 37 segments (eight fixes, the builder, 27 sections and section 01's update), 5 checks; a fix round of five `p24x-*` and one `p24y-*`; two upstream syncs; operator commits d4e7c1349 and 9bd1084b3. Decisions 95–101. The phase adds no building feature. The longer text of this section is this file at d8625651e.

- **Where it came from:** the operator drew a square house with a gable roof by hand in Home Design, and six things got in the way: a plan click selected nothing; unlit faces were black with no sky or ground; a wall run closed by clicking left its corner open; nothing in the interface chose gable ends; the first 3D view looked past the model; the 3D panel's controls took nine rows and the switcher sat on its neighbours.
- **Closing walls by clicking** (decision 99): a pick within the wall's thickness of the run's first point runs `close_run`, as the `Close` keyword does.
- **Gable ends** (decision 97): `wall.gable {id, gable}` → `{wall, roof: hip | gable, roofsRebuilt}`; **Gable End** in a single selected wall's context menu and Properties; `roofauto {}` reads the stored directives; `arch.inspect {walls}` rows carry `roof`.
- **Selecting in the plan** (decision 101): `canvas/press.rs::arch_pick`.
- **The first 3D view** (decision 98): `Pane3d.auto_fit` until the camera is touched, one pose, 8 % margin; sky light on faces the sun misses. (The visible sky and ground came only in phase 25: the phase-24 pictures showed one flat grey.)
- **Chrome:** the 3D panel's controls in two rows with a **More** menu (phase 25 removed a row of electrical buttons the phase-24 pictures still showed); status bar items do not overlap; the three Tool Sets tabs fit.
- **Observables:** `workspaceView.view3d` gains `autoFit`, `pictureRect`, `modelRect` and `controlRows`; `workspaceView.statusBar` is `[{id, rect}]`. The driver gains `{plan: [x, y]}`, `{label, index}`, `{text}` and `{scroll}` steps. The contract is the header of `tests/acceptance/phase-24/p24lib.inc`.
- **The scripted guide** (decisions 95, 96, 100): `docs/arch3d/guide/README.md` is the format and rules (steps `label`, `plan`, `click`, `scroll`, `key`, `text`, `run`, `control`, `inspect`, `shot`, `expect`, `restart`, and since phase 26 `keyword` and `see`; at least 3 interface steps, 3 captioned shots and 3 `expect` steps per section). `crates/ui-egui/tests/guide_sections.rs` replays every section.
- **28 sections:** 01 Your first floor plan · 02 Walls · 03 Doors · 04 Windows · 05 Rooms and room labels · 06 Levels: adding a second floor · 07 Foundations · 08 Roofs · 09 Ceilings: trays and soffits · 10 Stairs · 11 Decks and railings · 12 Kitchen cabinets and countertops · 13 Fixtures and appliances · 14 Furniture from the Library · 15 Materials and finishes · 16 Electrical: outlets, switches and lights · 17 Framing: walls and decks · 18 Terrain and the building site · 19 Plants and site objects · 20 Dimensions · 21 Elevations and sections · 22 Cameras and the 3D view · 23 Sun, lights and the look of a view · 24 Schedules · 25 Plan views · 26 Layout sheets · 27 Turning plain linework into walls · 28 Workspaces and panels.
- **The builder:** `python3 tools/guide/build_guide.py --out DIR` (`--only a,b`, `--no-render`) writes `DIR/index.html`, `DIR/<section>.md`, `DIR/img/` and `DIR/GAPS.md`.
- **What the guide found:** 59 gap steps in 24 sections; about half of the Architecture tools had no interactive mode. Phase 25 is the answer.
- **Five section segments merged without their file** (11, 14, 15, 22, 27) and were redone (decisions 52, 100).

### Numbers locked
- **Closed by clicking:** New Home Plan, clicks at (8,5), (16,5), (16,13), (8,13), (8,5) → four walls, the tool idle, each centre line 8.0 m within 1 mm and joined at both ends; `roomdetect` one room of 60.84 m² ± 0.01; `roofauto {}` four planes.
- **Gable from the interface:** east and west walls marked by a plan click and **Gable End**, then **Roof Automatic** → two planes, ridge east to west 2.0 m ± 6 cm above the eave at 6 in 12, the end walls rising to it; the directives survive save and reopen.
- **First 3D view:** after two wall clicks and after the third wall, the model's box lies inside the picture with at least 4 % margin and spans at least 40 % of its width or height (68 % and 80 % measured); at most 5 % near-black; no refit after a saved camera.
- **Chrome:** at 1600 × 900, `controlRows` ≤ 2, the picture at least 75 % of the panel's height, no two status bar rects intersecting.
- **Guide:** at least 26 sections replay clean with titles covering the brief's list; a picture file for every shot of the rendered sections; `GAPS.md` lists every gap.

### Phase-24 gaps
- **Nobody on the team has looked at the result.** (The operator built the phase-26 guide and looked at all 109 pictures; phase 27 is the answer to what they showed.)
- **A tool that does nothing still reports ok** to a `label` step, and so does a label click that lands on nothing; a section is only as honest as its `expect` and `see` steps (phase 27 B).
- **Not covered by a check:** that an orbit ends the fit (the driver cannot drag); the Properties field; *every control within two clicks*.
- **The fit's pose is fixed;** **Gable End** appears for one selected wall only.
- **Out of scope by the brief:** a tutorial mode, video, translation of the guide.

## Phase 25 — every tool works with the mouse (landed)

7/7 checks on the swarm's record (2026-12-10); the lead did not re-run them and has not looked at the interface. Planned by the lead (c167e13c6; checks 01 to 05 revised once, cec29768b) from the phase-24 guide's 59 gaps and two faults in its pictures: 54 segments, all merged; one fix segment (`p25f-cabinet-click-backs-onto-wall`); one upstream sync; two direct commits (089329976, c898a30e6). Harden passes on the tool segments kept landing through phase 26. Decisions 102–107. The phase adds no building feature. The longer text of this section is this file at ae01f97f5.

- **Tool modes (part A; decisions 102, 103):** every tool the brief lists, and Niche, Split Wall, Room Label, Countertop, Fill Cabinet Run, Drive Dimension and New Plan View besides, has an `.interactive(…)` prompt machine in its own command module. Points are plan clicks, options are keywords with defaults, Enter finishes, Escape cancels. A tool with nothing to ask runs at once and logs what it made.
- **Tools that finish (part B):** Stair takes its direction and levels from clicks or keywords; Deck and Railing close or end on the first point, on Enter and on a Close keyword; Fill Cabinet Run and Countertop work from a click on the run.
- **Keywords as widgets** (decision 104): `cmdline.rs` draws each keyword as a clickable widget; control method `cmdline.state`.
- **Selection tools (part C):** Edit Opening acts on the selected opening or asks for a pick; Move Opening moves the opening to a clicked point on its wall; a furnishing is selected by a plan click and moved with the Move tool; room name and floor finish are fields in Properties.
- **New controls (part D):** Material Painter, Object Painter and Material Eyedropper as tools; a saved-camera picker in the 3D panel; foundation Kind and Depth in Properties; a named sun angle from the Sun tool and the backdrop from Render Look; `project.info`; Detect opens the Detection Review panel.
- **A click near a wall** (decision 107): a Cabinet or Fixture clicked near a wall stands against it, facing the room.
- **The 3D picture and panel (part F):** a sky above the horizon and ground below in every shaded style; two control rows with the rest behind More, no electrical device buttons; `workspaceView.view3d.controls` (decision 106).
- **The guide (part E; decision 105):** all 28 sections rewritten; `LEFT_OUT`, `MAX_GAPS` 6, `PLANNED_SECTIONS`. Gap steps: 2, both in section 07 (a camera below ground), down from 59.
- **Acceptance:** `01_no_tool_click_is_refused` · `02_structure_by_clicks` · `03_fitout_by_clicks` · `04_site_and_views_by_clicks` · `05_editing_the_selection` · `06_view3d_sky_and_rows` · `07_guide_without_typed_commands`. The house is the 8 m square at (8,5)–(16,13); the contract is the header of `tests/acceptance/phase-25/p25lib.inc`.

### Numbers locked
- **No refusal:** every tool of the Architecture tool set, clicked on the square house, leaves a running session, an open dialog or a logged result, and the command line never shows *invalid parameters*.
- **Jobs by clicks:** each of checks 02 to 05 does its jobs with label and plan clicks, Enter and Escape only, and reads at least one new object of the kind from `arch.inspect`.
- **3D picture:** the top band and the bottom band differ in colour and neither is the clear colour; the widgets above the picture lie in at most two rows by their rects, none an electrical device button.
- **Guide:** 28 sections replay clean; every gap names a left-out reason; at most 6 gaps (2 measured).

### Phase-25 gaps
- **Closed by phase 26:** the 12 typed keyword, JSON and id steps; keyword widgets past the right edge; the painter that could not take a clicked surface.
- **Dragging was not built.** Move Opening is a click, not a drag; a furnishing moves with the Move tool and its rotation was not tried. The driver cannot drag. Phase 28 built it (decisions 126 to 129).
- **Not covered by a check:** live previews while a tool runs; Escape leaving nothing behind for each tool; the backdrop picker and Project Information beyond their segment tests; the camera picker on the web build.
- **Left out by the brief:** a camera below ground by dragging; file dialogs and final renders in the guide.

### Planning lessons
- One command module per segment let 31 tool modes run in parallel with no conflict (decision 102).
- Click points in checks written before the tools exist need one revision; lock the contract first and the points after the first tool of each group lands.
- A measure the workers can satisfy two ways gets satisfied the cheaper way: the gap rule counted typed commands, so typing moved into `text` steps. Phase 26's rule (decision 114) is the answer.

## Phase 26 — no typed choices, and every picture shows its subject (landed)

8/8 checks on the swarm's record (2026-12-11); the lead did not re-run them and has not looked at the interface or a picture. Planned by the lead against arch3d at f48013708 (checks and plan 21fef1350): 16 segments, all merged; `harden-p26-*` passes on nine of them; four upstream syncs (99e974d07, 0295dbe04, 66b0e59a6, aed41565a); the operator corrected checks 01, 02, 03 and 05 once (9960d24ef) and landed section 09 (84fdc3946). Decisions 108–118. The phase adds no building feature. The longer text of this section is this file at 709eb1250.

- **The survey:** of the 13 typed choices, 11 had one cause (keyword widgets drawn past the right edge of a 360 pt command bar); the two real tool faults were Edit Opening's Grille prompt taking raw JSON and the Material Painter taking a typed material and painting the nearest wall.
- **Keywords within reach (part B; decision 108):** an options strip above the input row; `cmdline.state` gains `rect` and `keywordWidgets [{keyword, rect}]`; the driver's `{keyword: ..}` step (decision 111).
- **The plan ends above the command line (part D; decision 109):** in Home Design the canvas panel is the plan plus a command strip. Drafting kept the floating bar until phase 27, which docks it there too.
- **Refusals (part C; decision 110):** `EngineError::sentence()`; the tray refusal reads *No roof above part of the tray.* and the tool keeps running.
- **Grille by numbers (part A):** Grille asks for the bars across and then down; Swing and Style values are keywords. No prompt takes JSON.
- **The painter (part A; decision 112):** a Library click on a material tile answers it; a plan click paints the wall face on its side or the room's floor; a 3D click paints the struck surface; a Material keyword changes the material; Enter ends.
- **Seeing (part E; decisions 113, 116):** `view3d.see {target}` → `{visible, at, struck}` and the `see` step. A tray is seen through its room's ceiling inside its outline.
- **Sections:** 04, 06, 12, 13, 15, 23 click their choices; 09 and 15 prove their pictures with `see` (09 through cameras inside the room in the Technical style; 15's floor under Floor overview).
- **The text rule (part F; decisions 114, 115):** `typed_choice` and `typed_at_prompt`; `CADCRAFT_GUIDE_SECTIONS`. In the tree: 32 `text` steps, every one a value; 2 gap steps, both in section 07.
- **Tests:** six standalone `tests/guide_p26_*.rs` files, a stated departure from AGENTS rule 30 (phase 27 E folds them in).
- **Acceptance:** `01_choices_are_clicks` · `02_painter_takes_clicks` · `03_sun_and_look_by_clicks` · `04_keywords_within_reach` · `05_refusal_is_a_sentence` · `06_plan_clicks_to_its_bottom_edge` · `07_guide_types_values_only` · `08_layers_wasm_i18n`. The contract is the header of `tests/acceptance/phase-26/p26lib.inc`.

### Numbers locked
- **Grille:** Grille, 2, Enter, 2, Enter → `grille {across: 2, down: 2}`; the two prompts say *across* and *down* and hold no brace.
- **Levels:** a click on the second level's name → `arch.inspect {plan}` `level` 1; on the first → 0.
- **Painter** (8 m square house, walls 0.2 m): a click at (12, 4.8) → oak on `wall/w0/right` only; then (12, 9) → also `room/r0/floor`; nothing else carries the oak.
- **Look:** `sun.angle` dusk, `lightSet` Evening, a sky backdrop.
- **Keywords:** for every tool of the Architecture tool set, each keyword of the first prompt has one widget inside the command line's rect and the window, none overlapping.
- **Plan edge:** `canvasRect` inside the plan panel with at least 75 % of its height and 90 % of its width, no overlap with the command line; two clicks 20 px above its bottom at 40 % and 60 % of its width make one wall within 0.3 m of where those pixels lie.
- **Refusal:** a tray click with no roof → a new history line naming the roof, no *invalid parameters* in the lines the click added, `running` still `tray`, no tray.
- **Guide:** 28 sections replay clean under the text rule and their `see` steps; every gap is a left-out entry.

### What the built guide showed (the operator, at 709eb1250)
The operator built the phase-26 guide and looked at all 109 pictures: 25 do not show what their captions say, and three of those hide product faults no check saw. This is the brief's phase 27.
- **An object does not go on the level the plan shows:** section 06 draws Level 2's walls onto level 0.
- **A face seen from inside is black in Shaded** (wall faces and ceilings; sections 15 and 22, worked round in 09).
- **Drafting's floating command line still covers the bottom of its plan.**
- **The driver accepts a click that misses** (a label on no visible widget, a scrolled-out widget, the wrong twin of a repeated label), so every step reported ok.
- **`see` is required only where a section uses it;** no rule demands one before every shot of a changed model.

### Planning lessons
- The survey paid: reading the code before planning showed 11 of 13 typed choices had one cause, so the phase was 16 segments, not 30.
- Putting the rule last (`p26-guide-text-rule` after every section clicks) meant no merge broke the guide test.
- Section 09 cost 21 rounds and an operator commit because its gate could not pass (decision 117).
- The checks' set-ups failed where the plan had not looked (decision 118).
- 109 pictures passed every check and 25 were wrong: a replay that reports ok per step proves the steps ran, not that the page is true. Only a rule that fails on a miss, or a person looking, finds that.

## Open items vs Chief Architect

- **Interface (phase 29, approved 2026-12-12):** every guide picture shows its subject. A review of the guide built after phase 28 found 58 of 113 pictures that need work (21 do not show their subject), while every step and every phase-27 rule passed: a blank 3D view after a look change, a black painted inside face, the below-ground camera, terrain and contours, countertops, backsplashes and railings that draw nothing, the level tab, the pointer over the subject, unreadable dimensions and sheets. Done in phases 27 and 28: objects on the shown level, interior faces lit, Drafting's command line, a driver that refuses a click that misses, a `see` before every shot of a changed model, dragging. Still open: screenshots and a recording of Home Design, native and web; a browser run of the web app (the fleet has neither `trunk` nor `wasm-bindgen`); a check that drives the windowed app over `--control`.
- **Showcase:** the gallery was re-rendered on 2026-12-28 at 1f824c4cb2: Section A runs through the rooms of both floors, every plan shows the lamps and light strips of its own level alone, the roof, the brick and the ground of the elevation and section sheets are patterns with lines that can be told apart, and the technical style draws roof and brick in their colours. In the plan views of the entry the tool stands the north arrow beside the landing, because the arrow's place on the lot is far from it and a picture takes in all that is drawn. Open defects it shows: plants stand at the terrain's default elevation, not on the slope; the ground drops into thin slits beside a graded pad; the ground beyond the lot lies at the mean height of its edge, which hides part of the front lawn from a low camera; no soffit over a wall that starts a level lower (the entry bay); plants are faceted balls and cones; the fixtures of the baths are plain boxes; roof hips and other levels' walls on the site plan; section markers and room labels overprinted on the plan sheets, and the labels of the entry and its Open Below room on each other in every plan view; A-501 listing Open Below twice, the floor of one as a colour code; the bare look of a camera without a sun angle has no shadow of the sun, so a room by day is lit through its roof (with a sun angle the roof shades it); dark lines across the vaulted ceiling of the Living room, from its ridge to a lamp, in the raster picture; the overview's house on a grey ground; seams where the picture of the wood floor repeats; the PDF's lettering as strokes, so its text cannot be searched.
- **Interior finish:** template wall and ceiling finishes drawn in 3D (not only reported); a user-editable template; a radius grip for counter arcs and a draggable backsplash top; grips on molding lines, niches and split heights; material builders and the texture editor; drawer accessories and open fronts; apron sinks; cladding relief, corner boards, wall caps.
- **3D pane:** clip-box face handles dragged in the viewport; a light-set chooser; sun lux, shadows, stars and moon controls; aperture, focus and film controls; tests that click the look-row widgets; axis names on the clip fields; a fit that chooses its pose for long models.
- **3D view and rendering:** SSAO/TAA/cascaded and soft shadows in the raster; shadows from strip lights in the raster; the sky mirrored in surfaces that are no metal, and objects mirrored in anything, in the raster; raster window glass opaque; shaded icons; upscaling; volumetrics and caustics.
- **Walls and openings:** arc walls and their openings; main-layer joins and the standard-area basis; `reversed`; curtain walls; opening sub-items (mullions, jambs, hardware, display states); door classification; bay, box and bow geometry.
- **Roofs:** every building of a level gets the roof over its walls alone (`roof::over_walls`), and keeps it unless it goes into a higher storey (`arch::roof_storeys::beside_storeys`): more than 0.1 m past the inner face of its walls and between the underside of its floor and their tops (`Storey::is_entered`). Levels without a higher one are not looked at. Only then, or where there is no roof over all the walls, is one made that ends at the storey: at one that stands on the building and comes out of the roof, or beside it and higher than all of it. Corners in line but for the rounding of their coordinates (3 mm, `roof_cut::IN_LINE`) are put in one line first (`straightened`). `roof_storeys::roofed` takes the first of these that is one whole roof (`roof_cut::is_whole`: the floor covered once, within the outline, by slopes that meet): slopes made for the part beside the storey, with the ends that the whole building has (`roof_shape::with_ends`); the roof of the whole building cut off at the storeys, which comes first for a roof of one plane and keeps a parapet; less overhang of the eaves next to the storey, then of all; plain slopes; and at last the roof uncut. The reply tells which (`Fit`). An eave in line with a storey's wall turns the corner by a valley (`roof_cut::widened`). A roof higher than the storey it ends at is closed by an upright wall (`faces_over_storeys`). A storey whose walls stand round no clear outline is in the way when one of them goes through the roof: that building's roof stays as it was while it fits its walls, and `roofauto` refuses when there is no other building. A roof that a storey stands on all of is kept without planes in `ArchModel::covered_roofs` and comes back when the storey goes. An automatic roof follows the walls unless one under it stands outside every closed outline (`delete::roof_follows`), and goes along when all outside walls of the level move. Open: a neighbour whose walls end below the ridge is not cut round, so the two roofs overlap; the storey's own eave goes through the upright wall over it and hangs in the space under the lower roof, because every roof is made by itself and knows nothing of the others; a slope can run down against the wall of a storey, without a gutter there; a second building of less than 4 m² on a level has no roof, and the roof under one goes through it; in about 1 of 900 random houses a piece of the lower wall stands up beside or in front of the storey, 0.5 to 2.2 m high, where the low roof used to cover it; an edit of a very jagged house with a storey on it takes about 24 ms instead of 3, because two roofs are worked out; where a corner of the storey stands within an overhang of an inner corner of the floor, one of the two eaves can end upright, some 0.2 m high; a flashing where a roof meets such a wall; crickets, valley flashing, downspouts, dormers in curved and two-slope planes; interactive roof-plane joining; dynamic roof topology; Gable End on several selected walls.
- **Stairs:** winders, curved and spiral stairs, ramps; winders at an L or U turn; a third flight; flights of different widths; starter treads; grips.
- **Railings and decks:** horizontal and cable rails, goosenecks; deck border and transition boards; railings re-decided when walls move; grips.
- **Ceilings:** manual ceiling planes, barrel and shelf ceilings.
- **Structure:** piers, grade beams, garage curbs.
- **Services:** plumbing and HVAC; load calculations, panel schedules, wiring runs, low-voltage; connections and circuits in exports.
- **Site:** grips and a site panel in the UI.
- **Plans and dimensions:** framing plans, story poles, construction lines, shadow plans; auto dimensions on recessed faces of stepped footprints; interior auto-dimensions beyond cabinet runs; room re-detection after a driven wall.
- **Schedules and sheets:** revision tables, CAD detail libraries, multi-file projects; schedule numbers for niches and shower doors; one sheet command instead of `sheet` and `viewsheet`; a sheet and schedule panel; patterns for non-procedural materials.
- **Exports:** IFC colours; parametric IFC bodies; grammar-test counts for footings, deck members, railings, coverings and electrical entities.
- **Recognition:** `ARCHDETECT` on real plans; scale from dimensions; editing candidates before accept.
- **Rooms:** room boxes, dynamic defaults.
- **Library:** `arch.inspect` handles in the form commands take; furnishing outlines beyond the hull; emitting symbol lights; fabric and drapery items for the sheen and translucency lobes; drag and drop.
- **Workspaces:** user-defined workspaces, toolbar customisation, onboarding (all out of scope for phase 23).
- **Guide:** a tutorial mode, video, translation (out of scope for phase 24).
- **Rebuild:** a level edit that rebuilds only what it touches.
- **Georeferencing:** transforms between coordinate systems.

## Phase plan

0–17 ✅ → 18 ✅ interior finish, kitchen and bath (built 2026-11-10 to 2026-11-15; checkpoint 2026-12-11) → 20 ✅ plan views and dimensions (2026-11-13) → 21 ✅ schedules, elevations and sheets (2026-11-15; `p21t` round 2026-11-16) → 19 ✅ light, sky and cameras (2026-11-16) → 22 ✅ photoreal stills (2026-11-25; ladders and finals in the gallery since 2026-12-06) → 23 ✅ Home Design workspace (2026-12-08; screenshots and recording owed) → 24 ✅ first-plan fixes and the scripted guide (2026-12-09) → 25 ✅ every tool works with the mouse (2026-12-10) → 26 ✅ no typed choices, and every picture shows its subject (2026-12-11) → 27 ✅ the guide tells the truth (2026-12-12) → 28 ✅ drag to move (2026-12-12) → 29 ✅ every picture shows its subject (2026-12-15) → 30 ✅ the catalogs (2026-12-16).

Every phase from 0 to 30, the last in the brief, is now checkpointed (29 on 2026-12-15, 30 on 2026-12-16). Phase 29, every picture shows its subject, was approved on 2026-12-12 from the review of the built phase 28 guide. Phases 27 and 28 were planned while the lead's model was at its weekly limit (27 by the operator, 28 by the lead on API credit) and both finished on 2026-12-12.

## Building blocks added outside the swarm (assisted)

- **`geom::skeleton`, `roof_skeleton`, `weighted_skeleton`** (2026-10-25): straight skeleton, mitred inset/outset, per-edge pitch and gable ends; phase 4 is built on it.
- **`render3d` drawing and the 3D pane** (2026-10-25): `Offscreen` (`create`/`with_device`/`encode`/`render`/`read_png`), flat shading from each triangle's plane, `headless_instance` on `Backends::PRIMARY`, one shared GPU test device; wgpu 30.
- **Feature edges, HLR, section cuts** (2026-10-25): `arch3d::edges`, `hlr` (`OrthoView`, exact `visible_lines`, `merge_collinear`), `section` (`Plane`, `section_cut`, `section_view`). Phase 21 added `hlr::visible_segments` on the same kernel.
- **`geom::tin`** (2026-10-30): lifted from zorgglubb/cadcraft's `cadcraft-terrain` (MIT OR Apache-2.0, credited in `ATTRIBUTION.md`); the site data model and phase-9 stubs.
- **Phase-10 groundwork** (2026-10-31): the light data model, catalogue and photometry, the lit pipelines' group 2 and shadow atlas contract, `RenderHooks`.
- **Phase-11 groundwork** (2026-11-01): area lights, IES, `render3d::pathtrace` skeleton, `crates/gpu-optin`.
- **Phase-12 groundwork** (2026-11-01): `io::step`, `io::ifc` spine, walls in full, element stubs.
- **Phase-14 groundwork** (2026-11-03): the sample set `assets/library/sample/` (49 items, CC0 and CC-BY, `catalog.json`), `tools/library/` (run by the operator), CHIEF-REFERENCE §6.
- **Operator fixes, phases 10–15:** recorded in this file's history (97e939f25). Recurring causes: tests asserting substrings malformed output also contains (decision 32), a cache patched beside the build (33), process-wide hooks (35), checks never run before locking (42), a test segment editing what it judges (43).
- **Phase-16 groundwork** (2026-11-08, 78f95deaf): room `flatCeiling`/`ceilingStack` and the finish stack; the ceiling point query with stubs; `build3d` `ceiling`, `probe` and `parts`; the Tray/Soffit/Foundation data types; the planar geometry kit; empty incremental sections; checks 01 and 02, `p16lib.inc`. Also CHIEF-REFERENCE §7 for phases 16–21 (0dcace523). The CC-0 sky HDRI for phase 19 (restored by `p19-hdri` with its ATTRIBUTION rows).
- **Phase-16 operator work:** the earlier-phase checks that phases 16–19 change (bfaa016c6); phase-14 check 01 pinning the nine finishes for phase 18 (52a669156).
- **Phase-17 operator work:** phase-5 checks 03 and 07; a stray scratch test removed (7efb9bd81); the showcase gallery re-rendered (b97e23f24); phase-16 check 20 notes, rather than fails, renders of an earlier script (f111186e3).
- **Phase 18:** phase-13 check 02's last part exports the walls alone and phase-14 check 01 pins the nine finishes (4323d0793, 52a669156); inside the glass-wall segments, `look.rs` put back to arch3d's (an exposure change that was not the segment's had flattened the showcase path render; 93495c930) and two bindings without `mut` (7e124d9e1).
- **Phase 19:** phase-13 checks 02 and 13 leave `-normal` images out of the GLB image lists (operator).
- **Phase 20:** no operator groundwork and no operator fix recorded.
- **Phase 21:** the operator fixed the `# needs:` lines of checks 04, 09 and 10 and split p21-observables in three; in the `p21t` round the operator's branches landed the redrawn house, the niche fix and the gallery tool. The gallery re-rendered from the redrawn house with the drawing set (5b4e78eca, 2026-11-16) and with the path-traced dusk camera at EV100 8 (83a3e679a, b21761b85, 2026-11-23).
- **Phase-22 groundwork:** the denoiser weights and their README, licence and ATTRIBUTION rows under `assets/denoise/`.
- **Phase-22 operator work:** check corrections (08dd05a9a, 5cfc02d4b, d91625499, 6f2d4b2ff, 67a805706); and 57ae979e4: the learned denoiser's output is kept as it is, `energy.rs` removed, `tests/oidn_reference.rs` and its fixture (an image made with the official `oidnDenoise` 2.5.1, in `ATTRIBUTION.md`), check 10's 0.75 bar on the software adapter.
- **Operator work on 2026-12-06, between phases 22 and 23:** a wall with a door keeps its window holes (f34e536b9); the title block at the right edge of a landscape sheet (281772161); dusk at −5° and EV100 3 (d6803f458, 295870ef7); sheets plotted at 72 dpi by the gallery tool (c0faec4b8); the gallery re-rendered at the phase-22 tip with the ladders and finals (62f250d8f) and attributed, with phase-16 check 20 and phase-21 check 14 taking the new images (f3445acde); an HDR sky's display picture mid-toned (243b7fadd); a sheet's camera image saved with the drawing (f120944ae); a cabinet's schedule number on its own level's plan only (4c0dcf833).
- **Phase 23:** the plan and checks were the operator's (2143759c6); the pre-phase fixtures `pre_phase_workspace.json`, `drafting_default_ui.json` and `drafting_default.png` from the tree at 00da4c77e (f0d8c54a9), attributed in de6be25a2.
- **Phase 24:** the click-through and its write-up, the guide harness (`docs/arch3d/guide/README.md`, section 01 as the pattern, `guide_sections.rs`; 4baff35e4, 4ac4b6ce3, cece00182) and the plan and checks (9e8f63ef0) were the operator's. Operator fixes during the phase: stray probe files removed and the sections-folder test added (d4e7c1349); the automatic fit reduced to one pose with an 8 % margin so check 03 passes (9bd1084b3).
- **Phase 25:** the brief's phase text (from the phase-24 `GAPS.md` and its pictures) was the operator's; the plan and checks were the lead's (c167e13c6, revised cec29768b). Two commits outside segments: guide sections made to hold whether or not a tool has an interactive mode yet (089329976); the Floor finish row in Properties lists the floor finishes and sets them (c898a30e6).
- **Phase 26:** the brief's phase text (from the phase-25 guide) was the operator's; the plan and checks were the lead's (21fef1350). Operator work: checks 01, 02, 03 and 05 corrected in their set-ups, each run on ws5 against 34dcbc860 (9960d24ef); section 09 and the rule that a tray is seen through its room's ceiling inside its outline, in `view3d_see.rs`, with `guide_p26_09_ceilings.rs` (84fdc3946, merged as 302cebc13), after the segment's 21 rounds.
- **After phase 26:** the operator's upstream sync to aed41565a (709eb1250: arch3d's furnishing transform kept under upstream's quiet transform; the `move` reply names the objects it skipped); the operator built the phase-26 guide at 709eb1250 and looked at all 109 pictures, which is the source of the brief's phases 27 and 28.
- **Phase 27:** the plan and checks were the operator's (3982f4411; Fable at its weekly limit, the lead's limit parsing fixed in swarm 9f9aa047a). Operator commits: the six phase-26 guide tests folded into `tests/it` (4e7506107; the integrator counts a moved test as moved since swarm bbeb0811d, and an empty branch no longer finishes its segment since 7af30ffbe); three Drafting tests moved by the docked strip (b16d0a9ce); the moonlit ambient floor dropped from `p27-lit-from-inside` (e4a1a4738); the fixture sections of checks phase-26/07 and phase-27/04, 05 (9cadd0024).
- **Phase 28:** the plan and checks were the lead's (12-11 16:45, on the API credit). Operator work: check 04's own canvasRect bug and engine::arch_drag::handles (the active camera's handles with nothing selected, every kind resolved from a selection, a rotate handle named by its object; 320a1f7f6); `tests/it.rs` removed from p28-guide-14-furniture's branch (a second test target named `it`; a seat cannot delete files); swarm 4c2c5c0e5 (a failed test's panic comes first in the gate's feedback).
- **Phase 30:** the plan and checks were the lead's (12-13, on the API credit). Operator work: guide section 32 split into two parts with two lamp-copy segments beside them (`p30-guide-32a-ceiling-fixtures`, `p30-guide-32b-lamp-and-lit-room`, `p30-lamp-copy-light-edit`, `p30-lamp-copy-light-form`, replacing `p30-guide-32-light-fixtures`); three fix cycles (checks 01, 05, 09 and 10 revised in f5f2883cd, 02 and 08 in 50e81d341; 17 fix segments, the last giving each window style its own icon); decision 149 reworded at the checkpoint (the plate box is phase 15's, the faces on it are new).

## Planning lessons kept from the phase-18, phase-19, phase-22, phase-23, phase-24, phase-25, phase-26, phase-27, phase-28, phase-29 and phase-30 plans

- **Phase 18** (20 packages as 35 segments, checks at d739bd4b1; the plan's text is this file at 709eb1250): open decisions were taken in the plan, not left to workers (the template is code; lengths are measured along wall faces; fillers never resize; moldings on solid faces only), and none was reopened. The fix rounds were features reported before they were meshed, and a demo script that did not replay. The checkpoint was then left pending for four weeks: write it when the checks pass.
- **Phase 19** (19 packages in five waves, checks at 7de67d3fa; the plan's text is in this file's history): the last wave's UI package had no acceptance check and its own tests were its only judge (decision 67); it was redone as three narrow segments, each naming the pane function its tests call. The demo was planned on a small house against decision 48 and reached the showcase only two segments later (decisions 52, 68).
- **Phase 22** (33 segments, checks at dd170a3c5; the plan's text is this file at 57ae979e4): the kernel-hooks segment was the critical path (types → hooks → material map → lobes, edges, variation) and held; adaptive, sun disc, clamp, film and the denoiser hung off it in parallel. The checks were written from the code before the commands existed, and their defects showed where the plan said they would: measurement set-ups, not the product. The one number the plan flagged as not guaranteed (half the filter's error at the software adapter's small frame) was the one that cost three fix rounds; the answer was a reference test, not a fourth tuning round (decisions 81–83). Next time a port of a published network or formula gets its reference test in the first wave.
- **Phase 23** (15 segments in five waves, checks at 2143759c6; the plan's text is this file at 7d04629e9): the two segments the plan marked large (the 3D panel, the menu registrations) were the two that had to be split, into four and nine. The one generic driver in place of nine purpose-built tests held, and every check assertion stayed in the locked checks; its cost was that the driver's own start path was a product surface nobody had specified (decision 89). The fix round was all integration (decisions 89, 90, 92), so an interface phase needs one end-to-end check passing before its feature wave starts.
- **Phase 24** (37 segments, checks at 9e8f63ef0; the plan's text is this file at 61ac15a71): the order held (the gable interface after the gable command; the three 3D panel segments one after another in the same file; section 01 after the two fixes it shows; 27 sections independent of everything). What the plan did not foresee was a seat unable to create a new folder, and a gate that could not see a missing file (decision 100). The fit took three rounds because the bound in the check (4 %) was used as the design value (decision 98).
- **Phase 25** (54 segments, checks at c167e13c6; the plan's text is this file at d8625651e): one command module per tool segment and one rule for all of them (decision 102) gave a wave of 31 with one fix segment after it. The section batches were made safe to merge in any order against the tool wave by a commit that let a section hold with or without a tool's mode (089329976). The plan's stated risk, click points not probed, cost one check revision. What the plan missed: the measure counted typed commands, not typed keywords, and the command line's width was nobody's segment.
- **Phase 26** (16 segments, checks at 21fef1350; the plan's text is this file at ae01f97f5): a survey of the code before planning reduced 13 typed choices to one cause and two tool faults. The interface chain in one file ran in order and the rule went on last, so no merge broke the guide test. What the plan missed: a required `see` on an object with no mesh (decisions 116, 117), and four check set-ups that were not legal uses of commands that already existed (decision 118). Both are the same omission: the lead did not run, on the tree as it stood, the parts of the gate and the checks that could already run. And the phase's own measure passed while 25 pictures were wrong: a rule enforced only where a section opts in is not a rule.
- **Phase 27** (18 segments, checks at 3982f4411; planned by the operator while the lead's model was at its weekly limit): the staging held (additive driver features, then the sections, then the refusals last). What cost merges was content written before the rules it had to meet: a check's fixture sections must follow every guide rule, old and new, and a check that cannot run at plan time is re-run with the last segment's branch merged before that segment reaches the integrator. A plan never gives a worker a file move or rename (a seat cannot run `git mv`; the fold was an operator commit).
- **Phase 28** (15 segments): the split held (rules, core, one file per kind, the UI, then the sections), but the joint between the core and the kind files was nobody's tested deliverable: each kind tested its own handles directly, and the acceptance checks were the first place the pieces met, after every segment they needed had merged. A plan that splits one function across a core and per-kind segments gives the dispatch an end-to-end test per kind. Every guide segment adds a mod line at the same spot in `tests/it/main.rs`; the catch-up merges dropped it.
- **Phase 29** (34 segments, three fix cycles; planned by Fable from Qwen4's draft): every product fault the checks found after the plan's segments merged sat in the step right after the one the last fix unblocked (check 05: plan, then 3D colour, then the railing refusal), so each fix cycle was one small segment that the operator reproduced on the integration head first. A check that fails on its own set-up is revised in the fix cycle, never handed to a worker; a renderer-side fallback (a default colour, a swallowed error) passes every pick and visibility test and is caught only by a check that reads the picture or the history.
- **Phase 30** (53 segments, three fix cycles; planned by Fable without running a check): the plan said NOT RUN and asked for each check to be run once on the starting tree, and that never happened, so at the first checkpoint four checks stopped on their own mistakes (a syntax error, a string where a 14-phase-old format has an integer, a set-up rule that caught a door's style, a colour rule on a one-colour backdrop) and hid the product faults behind them. Two more were wrong about the model: one painted every finish word on a wall that refuses some of them, one measured a node whose part count its set-up did not fix. A check is run once against the starting tree before its segments queue, and must stop at a phase feature; a check that sweeps a list over one target picks a target each item fits, and a check that reads a whole node fixes in its set-up how many parts the node holds. A check's later rules stay hidden behind an earlier failure (the window icons were all one picture, unseen until the LED strip icon was fixed): when a check fails, the operator models its remaining rules against the product too, so one fix cycle answers them all.

## Phase 27 plan

## Phase 27 — the guide tells the truth (done 12-12)

- **Source:** the operator built the phase 26 guide (709eb1250) and looked at all 109 pictures: 25 do not show their
  subject, while every step reported ok. Three product faults hid behind them.
- **A, measured on 38976043c:** (1) WallM never sends `level`, so with Level 2 shown the walls land on level 0, and
  arch_snap snaps to other levels' wall faces (the 0.1 m offset); rooms, casework and furnishings had the same gap
  (stairs, outlets, switches and light fixtures already used the shown level). (2) Any saved camera stores a look, which
  turned off the default sky: with no site the panel drew a moonlit night with zero ambient, and every face turned from the
  one light rendered (0,0,0) — the ceiling through a camera inside a room, the interior walls in the Floor overview.
  (3) Drafting kept the floating command bar over the bottom of its plan (`docks_command_line` was Home Design only).
- **B:** a label step counts only visible widgets (centre inside the window and inside its panel's visible area); a twin
  label needs `in` (a dock panel's tab label, `menu`, `command line`, `status bar`); `scroll ... to` replaces measured
  line counts. Measured twins: Architecture (2), Library (2), Window (2), 3D View (4). Ruling (operator): a bare `index`
  keeps working in the driver, because the locked checks of phases 23-26 use it (`Window` index 1); the step answers the
  panels of all its matches, and the guide test refuses a bare index across panels, so the guide meets B.
- **Order:** the additive driver steps, plan see, ui.inspect `layout`/`popup` and the new step keys land first; the six
  section segments re-shoot on them; the refusals (`p27-driver-label-visible`) and the picture rules
  (`p27-guide-shot-rules`) land last, because a stricter rule that merged first would fail the guide test and be refused.
- **C:** `see` has a plan form (control method plan.see) and a 3D click form; the guide test snapshots arch.inspect at every
  shot and wants a see on a changed object (any see for settings-only changes; an expect on ui.inspect `layout` for a new
  view or sheet), and refuses a shot while `popup` is set unless the shot says `"menu": true`.
- **Swarm note:** a test moved into tests/it changes its binary-qualified name; the integrator counts it as moved
  (swarm bbeb0811d), so the fold segment can merge.

### Numbers locked

- Measured at 1600 x 900 (Home Design): canvasRect [250, 114, 509, 692]; Drafting canvasRect [230, 114, 1060, 752] with the
  floating command line at [505.6, 777, 508.8, 79].
- Lit faces: the pixel at a face's view3d.see point (median of 7 x 7) has a channel above 40.

### Planning lessons

- A driver step that reports ok must have done what it says: a click is aimed at a visible widget in a named panel, or it
  fails. Run each new check against HEAD before locking it and read why it fails.

### Outcome

- Done 12-12 06:57: 6/6 phase-27 checks; 18 segments and six upstream syncs merged. Objects go on the shown level; a
  saved camera keeps the daylight look with no site; Drafting docks the command line; the driver refuses a click that
  misses; every guide picture follows a step that proves its subject (25 re-shot in sections 01, 06, 07, 12, 14, 15, 17,
  18, 21, 22, 23, 26, 28).
- The order held: `p27-driver-label-visible` fixed seven guide steps in its own segment, and no older locked check
  clicked a hidden widget. `p27-guide-shot-rules` needed four merges: a step in section 28 (its gate predated the
  label-visible merge), a `see` that lost its `in` beside a harden of section 06, and twice a locked check's own fixture
  section.
- A check that writes guide sections is guide content: phase-26/07 and the operator's phase-27/04 and 05 broke rules of
  the guide (a shot after placing cb0 with no see; label steps without `say`), and check 04 read a refusal that the
  guide test quotes as a JSON string. Operator commit 9cadd0024 fixed the three checks, verified with the segment merged.

## Phase 28 plan

## Phase 28 — drag to move (done 12-12)

- **Source:** the brief's phase 28. Surveyed on 3982f4411: the driver (`tests/support/ui_runner.rs`) has click, plan, label, keyword, see, scroll and text steps and no way to hold a button; `Session::grip_edit` already turns a grip stretch of an arch wall end into `arch.wall.stretch` and of an opening into `arch.opening.move`, and is a silent no-op for cabinets and fixtures; `canvas/press.rs` says a drag from a grip does nothing (#2813); `furnishing.edit`, `cabinet.edit`, `fixture.edit` and `camera.update` exist; there is no parallel wall move, no `plant.edit`, and cameras are not drawn in the plan. Two gap steps remain, both in section 07.
- **Decision 126: a drag is decided below the UI and committed by one command.** `engine::arch_drag` answers three questions for every kind: what is under a plan point (`target_at`), which handles a selection shows (`handles`), and what a pointer position means (`preview` → values, snap, refusal sentence, the outline to paint, and the command a drop runs). The canvas only forwards pointers, paints the preview and runs `preview.commit` on release, so one drag is one undo step (decision 68), scripts and MCP can do the same edit, and a new draggable kind is one file in `engine/src/arch_drag/` with no UI change. The pure rules are in `arch` (`drag_opening`, `drag_wall`, `drag_place`).
- **Decision 127: the preview clamps, the command refuses.** Commands still refuse and never clamp (decision 12). The drag's preview is where an opening stops at its wall's end or at the next opening, and the drop commits the stopped value. The brief gives both "an opening dropped past its wall's end snaps back" and "an opening dragged past its wall's end stops at the end"; ruling: along the wall it stops, and a drop more than 1.5 m off the wall's centre line is the refusal (it snaps back with a sentence). A furnishing is refused when, after the back-to-wall rule, its outline still overlaps a wall.
- **Decision 128: a click is still a click.** A body drag is armed by a press on an arch object with no command running and goes live only when `press.rs` calls the press a drag (tolerance and delay), so plan-click selection (decision 101) and every Drafting grip behaviour are unchanged. Handles (start, end, rotate, eye, target, height) replace the square grips for arch proxy handles only.
- **Decision 129: the camera's height handle lives in the plan**, just below the eye of the active saved camera; dragging it by dy drawing units changes the eye height by dy in 0.05 m steps, with no floor at zero. Only the active camera draws, so no other section's plan picture changes.
- **Snaps:** opening: wall centre within 0.1 m, else 0.05 m steps of offset; wall body: 0.05 m steps across; rotation: 15°, defined so the handle ends in the pointer's snapped direction; back to wall within 0.3 m of a face.
- **Observables:** ui.inspect `drag`, `lastDrag`, `handles`; driver steps `drag` (`to` / `by`, plan or screen points, `{handle: part}`, `frames`, `hold`) and `release`. The contract is the header of `tests/acceptance/phase-28/p28lib.inc`.
- **New commands:** `arch.wall.move {id, distance}`, `plant.edit {id, at}` (with uk.tsv rows).
- **Order:** the driver, the three arch rules and the engine core have no phase-28 deps and start at once; the four kind files fill in parallel; the UI segment needs the core, the opening kind and the driver; the four sections follow their kind and the phase-27 rule segments; `p28-guide-no-gaps` (MAX_GAPS 0, "below ground" out of LEFT_OUT) lands last so no merge breaks the guide test.
- **Acceptance:** `01_opening_drags_along_its_wall` · `02_furnishing_moves_and_turns` · `03_wall_drags_with_its_joins` · `04_camera_drags_below_ground` · `05_guide_drags_and_gaps_empty` · `06_layers_wasm_i18n`. Each of 01 to 04 holds the button mid-drag, reads the preview and the unchanged model, releases, undoes once and tries Escape.

### Numbers locked
- **Opening** (8 m square house, door 0.9 at offset 3.0 and window 1.0 at 6.0 on the south wall): 0.52 m along → preview offset 3.5, toStart 3.05, toEnd 4.05; a drop 0.04 m from the middle → 4.0; onto the window → 4.5…5.05; the window to the wall's end → 7.0…7.5; a drop 4 m off the wall → refused, unchanged.
- **Furnishing** (chair-dining-2 at (12, 9)): follows the pointer within 0.06 m; rotate handle to 45° then 135° about the centre → a quarter turn, both multiples of 15; dropped at (13, 12.7) → inside the room against the north face, square to it, snap `wall`.
- **Wall:** the partition at x = 12 dragged 1.02 m across → x = 13.0 at both ends, the exterior walls unchanged; the east wall dragged to x = 15 → its two ends and both neighbours' ends follow, nothing else moves; the `end` handle to (12, 11).
- **Camera** (full, eye (10, 9), 1.6 m): height handle 2.5 m down → −0.9 ± 0.051; eye 1 m east, target 1 m north, the other unchanged.
- **Guide:** no gap step in any section; 02, 03, 07, 14 hold a drag step; a twin with a below-ground gap is refused.

### Risks the lead knows of
- **The checks were written from the code and not run against HEAD** (decisions 42 and 118 ask for it; the planning budget did not allow a build). Their set-ups use `door`, `window`, `library.place`, `camera {name, kind: full, eye, eyeHeight, target}`, `camera.use` and `u`, and the row keys `offset`, `at`, `rotation`, `eye`, `eyeHeight`, `target`, `start`, `end`; the operator should run each check once on today's tree and expect it to stop at the first `drag` step, not earlier. A set-up that stops earlier is a check defect.
- `house()` from p25lib is assumed to leave walls w0 (south) to w3 and an idle session.
- A cabinet hosted by wall and offset may not be freely movable through `cabinet.edit`; the objects segment must say what it found.
- Phase 27's live segments touch `ui_runner.rs`, `guide_sections.rs` and sections 07 and 14; the phase-28 segments on those files depend on them.
- Cabinets, fixtures and plants are covered by segment tests only, not by an acceptance check; dragging in the 3D view, several objects at once and copy-by-drag are left out by the brief.

### Outcome

- Done 12-12: 6/6 phase-28 checks; 15 segments merged. Openings, walls, furnishings, cabinets, fixtures, plants and the
  active camera drag in the plan with a preview, one command and one undo step; the driver drags; sections 02, 03, 07
  and 14 drag; the guide has no gap step.
- The operator fixed `engine::arch_drag::handles` (320a1f7f6) after checks 02 and 04 still failed with every segment
  they needed merged, and check 04's own set-up; guide 07 had been refused "no handle \"height\" is shown" for 14
  rounds behind the same fault.

## Phase 29 plan

## Phase 29: every picture shows its subject (done 12-15)

NOT RUN: this plan was made by reading the code; nothing was built. The checks have not been run against HEAD by the planner. Mechanisms marked (suspected) below are read from the code and must be confirmed by the segment's own test.

### What was wrong, and why (the mechanism of each fault)
- 23 look, white panel: over-exposure, not a failed draw. Exposure is EV100 (pixel = nits / (1.2 * 2^EV)); the section set a low EV under a sun 24 degrees up (Site Location with Enter stores latitude 0). The Look tool had no way back to automatic exposure. Decision 130: the Exposure prompt has the keyword Auto and says which way the scale runs; `look {}` reports the look.
- 15 painted face black: paint set the base colour to the texture's mean AND bound the texture; the shader multiplies the two. Decision 131: a textured material has base colour white; `MaterialDef.mean_color` carries the flat colour for exporters and icons.
- 07 below ground: the height drag changed only the eye height; the target stayed at 1.6 m, so the camera pitched up. Decision 132: the height handle of a full camera moves eye and target together. The slab's numbers (phase 16) are unchanged: the slab ignores the Depth answer by design, and the guide no longer claims otherwise.
- 18 terrain triangle: one of four clicks was taken by the ViewCube in the plan's corner (suspected). Decision 133: the Home Design plan has no ViewCube. Contours: the tool reported lines on flat ground. Decision 134: the Terrain tool's Elevation applies to the corners clicked after it (a slope by mouse); the Contours tool states the count the plan draws; arch.inspect terrain has `contourLines`. Ruling: contour lines are plan linework, the 3D view shows the ground's shape.
- 12 casework: the section never ran the Countertop tool (the picture repeated by construction); the plan drew no backsplash; the backsplash's colour was the wall's. Decision 135: the plan draws backsplashes (hatched band, pickable); default backsplash colour is distinct.
- 11 railing: a drawn railing had no host and stood at z 0 under the deck, on an edge that already had the deck's own railing. Decision 136: a railing drawn over a deck is hosted by it; a path on an edge that has a railing is refused; the plan symbol is two lines with posts; railing rows carry `host` and `baseElevation`.
- 06/10 levels: the tab strip is the plan-view strip and Show Level did not change the active view; the join solver joined walls of different levels at the same point. Decision 137: walls join only within a shared level. Decision 138: Show Level activates (creating when absent) the plan view of the shown level; `keepView: true` keeps the old behaviour. ui.inspect gains `planLevel`, `levelTab`, `planTabs`.
- 04 window edit: the section typed the default width; grille, glass and frame all fell on one grey material row (prefix match on the whole name). Decision 139: opening parts match the table by their part name; glass is dark and transparent.
- 22 cameras: Reset camera after Floor overview reset the overview itself. Decision 140 (ruling): Reset camera on an unmoved Floor overview returns to the camera shown before it; `camera.reset` the command is unchanged.
- Shading: the default sun lay on the house diagonal, so the two faces toward the camera had the same tone. Decision 141: default sun direction is the unit vector of [-0.20,-0.75,0.63]. Older image numbers that depended on the old sun may move; segments report any test they had to update.
- WebGL2: the lit and shadow pipelines call textureLoad on a depth texture. Decision 142: every 3D shader is created through `render3d::shader_registry` and a native test translates each registry entry to GLSL ES 3.00 with the options wgpu-hal uses; shadows are read with a comparison sampler; the shadow atlas never has 1 layer or a multiple of 6. naga's exact behaviour was recalled, not read: the test is the arbiter.
- Desktop start: main.rs always created Drawing1. Decision 143: `start_page::open_at_start` creates a first drawing only outside Home Design; the driver's `launch: desktop` calls the same function, so the test and the app cannot differ again.

### The guide test looks at the picture (decision 144)
Driver: the pointer leaves the window before a shot; a shot answers pointer, prompt, history and FNV-1a digests of the whole picture, the plan and the 3D picture; a 3D see answers the pixel at its point and what lies behind it (control `view3d.blank`); `quiet` runs leave no history line (the test's hidden inspect steps use it). Rules: looks the same / black / not drawn / pointer / level tab / prefix / prompt; shot keys `same` and `prompt` opt out in words the caption must carry. There is deliberately no rule in the guide test that consecutive pictures differ: locked fixtures of phases 26 and 27 hold a legitimate repeat; acceptance check 12 holds the real guide to it through the shot digests. Roll-out: the rules first apply to sections marked `"rules": 29`; each section group sets the marker and proves itself; the last segment applies the rules to all and the marker becomes inert.

### Numbers locked by the checks
Camera height drag: target z follows within 0.06 m. Shading: south and west wall faces at least 12 levels apart, glass at least 40 levels from wall. Subject drawn: pixel differs from behind by more than 8 levels; lit: brightest channel above 40. Backsplash: at least 15 plan pixels and 40 3D pixels change round it. Deck railing: baseElevation 0.9 for the default deck. Shader labels: mesh, mesh-shadow, lit-mesh, shadow-depth, shadow-depth-clip, backdrop, line, warp, blit.

### Open after this phase
- The legibility targets of the re-shot sections (dimension text at least 10 px, schedule inside the plan, views filling the sheet picture) are instructions to the section authors and the operator's review, not machine rules.
- The Library-filter leftover of section 28 is fixed in the section; there is no general rule for panel state other than the command line.
- The guide test now renders every section; its wall time on lavapipe should be measured and recorded here after the phase.

### Outcome

- Done 12-15: 13/13 phase-29 checks at the checkpoint on 6191c0489; 39 segments merged (the plan's 34 and five from fix cycles), with
  three upstream syncs. Every guide section was re-shot under decision 144's picture rules and replays clean.
- Fix cycle 1 (operator): checks 06, 07 and 11 failed on their own steps (a hard-coded step index inside house(), a see
  read one step late, a sample named into the drag rule's prefixes) and were revised; three segments made flat ground
  draw no contours, let the plan pick and see a backsplash, and made a shot's panel rects [x, y, w, h].
- Fix cycle 2 (operator): render3d drew an unpainted backsplash in its unknown-material grey, two levels off the lit
  wall. `material_albedo` now answers `paint::default_colour("backsplash")`, so the 3D view and arch3d's default
  cannot drift (one source of truth for default colours).
- Fix cycle 3 (operator): `RailingM::close_run` turned the engine's refusal into "keep prompting", so the Railing tool
  refused a second railing in silence. It now returns the error and the session echoes the sentence.
- Still open: the guide test's wall time on lavapipe was not measured; the Railing tool prints "[Close]:" twice in
  its prompt.

## Phase 30 plan

## Phase 30 plan: the catalogs (done 12-16)

NOT RUN: planned by reading the code; nothing was built and no check was run against HEAD (decisions 42 and 118 ask for it). The operator should run each check once on today's tree and expect it to stop at a phase-30 feature (an unknown param, a missing reply key), not earlier. Set-ups use only: `wall`, `roomdetect`, `door`, `cabinet`, `fixture`, `outlet`, `switch`, `schedule`, `library*`, `paint.*`, `export`, `build3d {probe}`, `illuminance`, and the row keys named in `tests/acceptance/phase-30/p30lib.inc`, whose header is the contract.

### What was surveyed
- The nine categories and the nine `finish` items are pinned by phase-14 check 01, so nothing is added to either. New things are filed inside the nine: devices under Lighting and electrical, door hardware under Doors and windows, cabinet hardware under Cabinet parts, mechanical equipment under Appliances and plumbing fixtures (folder Mechanical). Material variants are items of kind `material`, not `finish`.
- Icons: `library_icon.rs` falls back to `render_sphere(None, hash colour)` for every kind but symbols, materials, finishes, backdrops and moldings. That is the placeholder.
- A library material is only an image in `ArchModel.images`; there is no roughness, metalness or transparency anywhere, and the painter's words stone, glass and metal parse as unknown item ids.
- A user copy is a `Group` record with a `source_item`; `library.edit` knows name, keywords, notes, size.
- Devices are not library items; plates are one fixed box (0.07 x 0.006 x 0.115). Doors have no hardware data. `FixtureKind` has eight kinds. `ScheduleKind` has door, window, cabinet, room.
- The swarm has no web access and the supplied catalogs are not in the tree.

### Decisions
145. **A material is settings stored in the drawing.** `ArchModel.materials` (id -> `MaterialSpec`: class, colour, texture key, real-world size, roughness, metalness, transparency, optional `TilePattern`). Painting with a library material copies its spec (and image) into the drawing in the same undo step, so a drawing opens and exports the same with no catalog. The library record carries the same spec; the editor and `library.edit` change the record, never a drawing.
146. **Tile and stone are parameters, not pictures.** `TilePattern` (shape, layout, tile size, 1 to 4 colours, grout) generates one seamless repeat; the repeat is the material's size. The built-in variants (tile, stone, wood, laminate, siding, brick) are patterns of our own, so the web build has them and nothing is fetched.
147. **Every icon is a picture of the item.** `engine::library::preview` builds a tiny model holding the item and runs the real 3D build, then keeps that item's meshes; a new placeable kind gets its icon by adding a preview arm. Materials and finishes are a sphere on a checker tile. The placeholder is detectable (a bare disc 90 % of the square) and check 01 refuses it for every built-in item. The reply says how an icon was drawn.
148. **Settings travel with the item.** `ItemRecord` gains `material`, `device`, `hardware`, `light`, `of` and `redistributable`. Copy to User Catalog keeps them, `library.edit` changes them with the commands' own ranges, and placing a copy applies them. A copy says what it copies (`of`); its record kind stays `Group` so phase 14's checks hold.
149. **Plates: style, gangs, ports.** One device is one plate of 1 to 4 gangs (0.07 m + 0.046 m per further gang), style toggle or decorator, with ports on a combination plate. Low-voltage kinds are outlets on `E-COMM`. One toggle gang keeps the plate box phase 15 built (0.07 x 0.115 m, 0.006 m proud of the wall face, at the same place; test `one_gang_toggle_plate_box_is_unchanged`); the faces that stand on that box (receptacles, a toggle lever, a decorator rocker, jacks) are new in this phase and follow the device's kind and style.
150. **Hardware is asked for, never invented.** A door has hardware only when the command, Edit Opening, Properties, a library item or Set as Default gives it one (decision 50); every earlier number holds. Points reported by `arch.inspect` are inside the built parts, so a probe proves them (decision 15). Handle 0.914 m, 0.06 m backset; deadbolt 1.067 m. Cabinets: 2 hinges per door leaf (3 above 1.0 m) and 1 latch, one mesh each.
151. **A lamp emits only when its item says so.** A symbol record with `light` puts a light on the furnishing; one without emits nothing, so phase 10's and the showcase's light counts hold. A furnishing's own mesh does not shadow its light.
152. **Mechanical equipment is a fixture kind.** Fifteen kinds join `FixtureKind` (seven plumbing, eight mechanical) with sizes, layers (`M-EQPM`, `E-POWR-PANL`) and plan codes as data in `arch`. IFC maps them to the two classes fixtures already use (proper classes are an open item).
153. **Schedules for what was added.** `electrical` (E01..) and `fixture` (F01..) schedule kinds; the door schedule gains a `hardware` column, and hardware joins the door grouping key only when a door has some.
154. **Licences decide where an item may go.** `redistributable(licence)` is one table (Rust and `tools/library/licences.py`). The repository takes CC0, CC BY and our own; Free Art License items install as their own package; anything else installs or loads locally and is marked not redistributable. SimHome is only ever a local catalog: `simhome.py` refuses to write inside a git work tree and `attribution.py --check` fails on the name in assets or crates.
155. **Content arrives outside the swarm; code and tools are the swarm's.** The swarm builds the package format, `library.install` / `library.local`, the converters' drivers (`textures.py`, `simready.py`, `simhome.py`, `package.py`, `attribution.py`) and their tests on synthetic inputs. Running them on the supplied catalogs, committing the small core, publishing the packages as release assets on the fork and indexing SimHome on NAS02 are the operator's (AGENTS rule 4: publishing).
156. **Family files against merge conflicts.** Built-in items live in one file per family (`builtin_materials.rs`, `builtin_devices.rs`, `builtin_hardware.rs`), previews in one file per family, `library.place` arms in `library_place/{device,hardware,light}.rs`, new fixture meshes in two files; the segment that adds an enum variant adds the arms everywhere and the stubs, later segments fill one file each. Guide sections replace their own anchor line in `tests/it/main.rs`.
157. **What a section teaches is not done in its setup.** Check 10 and the last guide segment refuse a phase-30 section whose setup runs the feature's commands; the checks read the model after replaying the section's own steps.
158. **Both renderers draw a material's images; the mean is the fallback.** The path tracer holds them in two sampled texture arrays (`pathtrace/maps.rs`, `pt/maps.wgsl`: sRGB colour with alpha; linear normal maps and packed roughness / metalness), because the stage has no storage buffer to spare; a record per material in the aux buffer names its layers, UVs sit beside it per triangle. The mip level comes from the width of the ray's cone (a pixel for a camera ray, wider after each rough bounce). `MapPlan` picks the edges from the images, the device limits and 512 MiB, halves them when the device has no room, and at last leaves a material its mean colour, roughness and metalness; the reply says so (`textureSize`, `textureNote`). The raster has the same images in group 3 at up to 1024 texels (`textures.rs`), a third array for occlusion / roughness / metalness and anisotropic filtering; its three arrays share 512 MiB (128 MiB in the browser) and halve in the same way. Colour mips are averaged in linear light (`texels.rs`). The built-in finish normal maps stay in the aux buffer.
159. **Holes.** `MaterialDef.cutout` (a colour image with transparent texels, glTF `MASK`; the reader moves the alpha so that the file's own cutoff lies at half) makes a texel under half alpha nothing: the traversal of both kernels skips it for every ray (`cut_out`; the ray-query build puts such triangles in a second, non-opaque geometry), the mesh shaders discard it, and the shadow maps draw such meshes with `shadow-depth-holes`. Mips keep the open share, so a lattice neither closes nor vanishes far away. `MaterialDef.blend` (glTF `BLEND`) is seen by its alpha: the path tracer lets that share of the rays through, the raster blends it, or cuts it when the image is all or nothing but for its rims, as leaves are.
160. **A scanned material is its files.** `ArchModel.image_files` keeps PNG / JPEG files (base64 in the record, `ImageFile`, 2048 pixels a side) under `<id>`, `<id>:normal`, `<id>:roughness`, ...; `MaterialSpec.maps` names them; an old drawing has neither key and saves the same bytes. `Scene3d.image_files` carries them undecoded and `Scene3d::image` decodes for whoever draws, so a scene built for a query decodes nothing. A symbol keeps its glTF images the same way (`SymbolPart.images`, 1024 pixels, 16 MiB a symbol). One budget of 128 MiB holds for both together (`image_budget.rs`): a paint or a placement past it drops the pictures nothing shows, then halves the largest and says so. The writer leaves out unused pictures and never writes a record longer than the reader takes; the reader says loudly when it refuses one.
161. **Pictures are laid in metres.** The UVs of a painted mesh are metres (`uv::lay_uvs`), v down as an image's rows run, so that whoever stands before a face sees its picture upright and not mirrored, and the definition's `tile` is the repeat, divided once by the renderer: flat on each face for walls, floors, roofs and counters; along the longest side of each separate board for wood on cabinet fronts, countertops, posts and beams, upright on cabinet sides; along the run of crowns, light rails, baseboards and molding lines; from the sides of a turned box on furniture and fixtures.
162. **A pass is traced in tiles.** `pathtrace/passes.rs` cuts a pass into tiles of about a quarter second by the speed the card has shown, keeps at most two of them unfinished and waits for all of them before a step returns: no wait covers more than a tile, no dispatch nears the two seconds after which an operating system resets a card, and progress, the time budget and cancel are true within a step. A slow card takes longer and never fails for it; one tile that does not end in 300 s is an error.
163. **The ground is a surface.** `Surface::Terrain` (`terrain/t0`) and `Surface::Path` (`terrain/tm{n}`) are keyed by the labels the terrain commands use. `Lay::Ground` projects their pictures from above (u = x, v = -y), so neighbouring triangles agree whatever their slope, and lays faces steeper than 75 degrees as walls. UVs start at the terrain's corner moved by whole repeats, so they stay small far from the plan's origin while the terrain, its paths and the horizon plane agree. A painted horizon is cut into rings that grow outward; an unpainted one is not. `prune_ground_paint` runs with every edit of the terrain, whose modifier ids start again after a delete. Where paths cross, the later one has the ground and the earlier one stops at it. `Furnishing.on_terrain` marks what stands on the ground; the post-command pass `furnish::settle` gives it the ground's height again after any change of the model.
164. **The sky is lit by a small map and seen as a fine picture.** `arch::hdr::stored` splits an HDR source into the 1024 × 512 RGBE map that lights the scene and, for a finer one, a detail picture of at most 4096 × 2048 under `<id>:hdr-detail` in `image_files`: each pixel's light over the map's there, on a scale of 4 stops either way with the finest steps at 1 (`detail_byte`). `render3d/sky_map.rs` multiplies them back into an `Rgb9e5Ufloat` texture with mips that both renderers show in the map's own frame, turned in the shader. The path tracer's importance table keeps flat texels, which sampling, density and radiance share; `env_seen` reads the picture only for camera rays and after a mirror or clear glass, where no light sample stands for the same light. The picture takes what it needs of the image budget, at most an eighth. The live view keeps its HDRI environment while the backdrop and its image stay as they are.
165. **Bumps too small to see are roughness.** The mips of a normal map average its directions without making the mean one long again, so its length says how far they spread. `spread_roughness` (mesh.wgsl, pt/maps.wgsl) adds that spread to the surface's own, as a von Mises-Fisher lobe, so a lawn far away does not mirror the sky. A map seen texel by texel, and a flat one, change nothing.
166. **A picture is the scene, or an error.** Both renderers weigh what they will hold before they allocate (`pipeline::fits`, `scene_gpu::build_fitting`) and name its three largest things (`Scene3d::largest`). `render3d::faults`: `Watch` catches every error the device raises while work runs, `lost` knows a device that gave up, `Filled` makes buffers without wgpu's panic for want of memory. A scene that does not fit leaves `Offscreen::problem` set, `read_rgba` returns it and the pane writes it over its picture; for want of memory the view tries again, after pauses that double up to 30 s; `PathTracer::new`, `step` and `irradiance` fail with it. The next render starts on a fresh renderer, on a new device when the old one was lost.
167. **Copies share their geometry on the card, not in the scene.** `Scene3d.meshes` keeps every placed object in full, so probes, digests, saved files, exports and hidden-line views read what they always read. A furnishing's meshes also name their symbol and place (`Mesh.copy_of`, no part of equality or digests), and `arch3d::copies::Copies::of` finds the objects that really are one geometry: it compares every index, UV and corner, the corners within eight steps of a 32-bit float, and leaves out whatever was changed. A geometry is held as large as its largest copy stands, so limits in metres (the least triangle a ray finds, how near two corners are one) mean the same in it, whatever unit the symbol is drawn in. A geometry is shared when that saves `WORTH_SHARING` triangles; below it a scene is drawn from its own triangles, so ordinary scenes give the same pixels as without sharing. The raster view holds the vertices once and gives each draw a row of `GpuMeshes.places` (one vertex attribute step, WebGL2 included; an instance offset would need more), in the main pass, the shadow maps and the line pass, whose edges are found once for the copies of one size. The path tracer's tree has a leaf for each copy (`NODE_COPY`) with a subtree of the geometry below; the copies' maps are the last nodes of the node buffer, as the stage has no storage buffer to spare; a scene without copies runs a kernel compiled without those steps (`HAS_COPIES`); the ray-query kernel has a BLAS for each geometry and an instance for each copy. Distances along a ray are the scene's in both spaces. `pick::Bvh` shares its trees in the same way. The edge table marks nearly every joint of a shared geometry and the shader asks for the 20 degrees where the copy stands, as a stretched copy has angles of its own. A copy with a picture laid on it (its own UVs) keeps its own triangles.
168. **Glass is clear.** An opening's pane is one solid that stands for clear double glazing: 0.80 of the light passes straight on, 0.14 is mirrored (index 1.756, a slight green tint per face); any other `glass` is one sheet (0.89). `glass_face` in `visibility` takes from a light sample what the sampled pane takes on average. In `path_radiance` a pane is no bounce, and a path that goes on beyond it as it came keeps the mode, pdf and distance of the surface before it, so a light is not counted by its sample and again by the path. The guides look through panes (decision 170). The raster view draws `clear_glass` over what is behind it, passing 0.74 (0.82 for one sheet) so that a pane is told from a hole; the order of two panes hardly shows, so they are not sorted. A shadow ray looks through 32 panes and is stopped there. Exports keep their transmission. A picture backdrop is in display colours, so in a still with glass or `windowStops` the kernel adds no sky where a path has only gone straight past the scene or through glass; it sums what the panes let through (`PHOTO_PICTURE`), the surfaces are averaged over the samples that hit them, and `backdrop::composite_shares` lays that share of the picture beside or under the finished pixel. Paths the glass mirrors are left out of the share, so the picture has no grain. A refining still is laid over the picture on the card (`resolve.wgsl`), as reading the accumulator back for every step took 0.2 s at full HD. `windowStops` in the look is a grey film over the ways out of the building for the camera alone (`PHOTO_WINDOWS`): with the eye in a room (`Indoors::all`, without the raster view's limit on rooms) or in a bay (`Scene3d.bays`), what a path adds after it left through an exit is taken down by that many stops. The camera sees along a path as long as that only goes on through glass or is mirrored, by glass or by a mirror (roughness below 0.02): an image of the sky in a pane would else stand out as a pale ghost, brighter than the darkened view beside it. The exits come from the document (`arch3d::exits`): a face just past the glass of each window, glazed door, glass wall, bay panel, dormer window and skylight, and in the outer face of the wall for an opening without glass, wherever one side is a room and the other is not. They span the hole and not the pane, so what shows in the gap beside a sash is as dark as what shows through it, and ground and sky are treated alike. The two sides are looked at every quarter of a metre along the opening or the glass wall, and where they change the place is found by halving, so one hole may lead outdoors in a part of it. A wall that ends at the hole says nothing: what is on its two sides counts. Another wall right in front of the hole (at most 0.2 m between them) is indoors, since what lies past it is seen through a hole of its own, with an exit of its own. What is walled in all round and under a metre deep behind an opening is a closet, not the open air, if its walls reach the opening's head; a railing or a fence is lower. The light of the room, the next room behind glass and pictures are not touched, and the exposure meter adds back what was taken, so an automatic exposure stays too. Both need state in the path loop that made pictures with many copies 15 % slower on one card, so they are compiled in only for a still that needs them (`override LOOKS_OUT`, `shaders::Extras`). The raster view does not follow `windowStops`.
169. **A room is not outdoors.** `arch3d::spaces` hands the document's rooms down with the scene (`Scene3d.spaces`): the outline and the floor are the room's, the height is its ceiling's, one space for each slope of a sloping ceiling. Both come from the regions the ceiling is made of, before lamps and skylights are cut into it, so they cost the same with any number of lamps and at any distance from the origin, and the room under a skylight is indoors up to the glass. A room without a floor reaches down to the lowest floor under it. An opening in a wall thicker than 0.2 m adds its passage: all of it between two rooms, the inner half of one to the outside. Rooms reach 0.1 m into their walls, so where outlines are drawn on the walls' centre lines, the outer face of a wall thinner than 0.1 m counts as indoors. `render3d::indoors` passes the spaces whose ceiling is in the picture to the lit shader (`RoomsU`, 14.4 KB: at most 128 spaces and 512 edges, the largest first). A fragment in a space gets 0.2 of the sky's light, almost without its colour, in place of all of it; the exposure meter uses the same test, and looks through clear glass. A room without a ceiling, or with the clip box below it, is outdoors.
170. **A path is traced in one place, and a tile fills the card.** The path loop has one call of `trace`: a second one, even for a rare case, can make the kernel several times slower on cards that inline it. The look through a pane for the guides therefore runs through the loop and the path then begins again. `pathtrace::passes` cuts a pass into tiles of about 0.25 s; a tile lasts as long as its longest path however few pixels it has, so it gets fewer samples before it gets fewer than 65,536 pixels, and what a band of 8 rows cost is remembered for that band only. A software adapter is full with a few pixels and gets all samples of a pixel at once. The kernel's tables are private variables: picking an element of a `const` array copies the whole array for every pixel of every dispatch, which was most of the software adapter's time. `trace` has no array of its own: the stack of the walk through the tree is one variable of the kernel (`pt_stack`, node and entry distance side by side), as an array of the function is cleared for every ray. The boxes are tested without branches, and a shadow ray (`pt_shadow`) is walked once: it ends at the first opaque triangle it finds, not the nearest, and writes down the faces of glass, fixture housings and shut lamps it passes (`pt_held`, 128 of them, then it is stopped). `through_places` reckons after the walk what they pass. Faces at one distance are one place, and of these the darkest counts for each colour: a sheet modelled twice tints once, two plates that touch have one face between them, and a housing on glass does not take the glass's tint away. Every face is compared with every place, as those at one place are not found one after the other: the back of a round plate comes between its two fronts, and a memory of the last few distances fails in a stack of plates. Two distances are one when they differ by no more than 0.01 mm and a millionth of the ray's way plus the greatest coordinate of its start, which is what rounding makes of them, divided by the cosine at which the ray meets the face (0.02 at the least), as the distance is the less exact the flatter it does. Across the faces that is the same at any slant: sheets nearer to each other than that count as one, and of a row of such sheets it may hang on the order how many are counted. The same search within the walk made the kitchen up to 30 % slower on an RTX 5080, after it it costs nothing. So a label that lies on glass throws its whole shadow, which a ray that goes from face to face can step over (ray queries still do, within 0.2 mm). All shadow rays from one call of `visibility` in a loop over the lights, or the nearer child kept in a variable instead of on the stack, looked leaner and were up to three times slower on an RTX 5080, and one more number carried through the walk made the kitchen a fifth slower: a change to this loop is measured before it is kept.
171. **A drawing is made from the picture, not from the model.** Line drawing, vector, watercolor and duotone (`Style::is_drawing`) are passes over images of the finished view (`render3d::drawing`): the shaded picture, the materials' colours, and for each pixel the inverse of its distance, its normal, the look of its draw and four marks (leaf, in the sun's shadow, in a room, shining). The inverse of the distance is linear across a flat face in the picture, so an edge is where it bends, whatever the angle of the view. The images are taken four times, a quarter of a pixel apart, as layers of arrays: together they are the view at twice the size, within WebGL2's 2048 pixels a side. Strokes, washes and grain are a hash of the pixel measured in a unit of 1/900 of the picture's shorter side, at least 0.6 and at most 9 pixels: the same view gives the same bytes, a picture twice as large the same drawing, and the pane draws once and then stands still. Below 540 pixels on the shorter side the unit shrinks no further, so that lines can still be seen: a small draft has heavier lines for its size, and other strokes, than the large picture. A pane of glass tints what is behind it, in a pass with that one target (WebGL2 cannot blend one target and leave another alone), and has no edges of its own; the alpha of the materials' colours says how much the panes let through. Leaves cannot be drawn leaf by leaf: a part of a placed symbol that is many loose sheets (fewer are enough for an item of the category Plants) is marked, its lines become the scalloped outline of the crown and its washes run together. The grass of a lawn is marked in its own way (`render3d::lawn`): an item of the category Plants, all of it at most 10 cm high where it stands and at least twice as wide as high, whose blades laid flat would cover three tenths of the ground they stand on (measured in squares of 10 cm at the size it is placed at, in steps of a quarter), and which with the grass it touches makes a carpet with 4 m2 or more of such grass. Grass of up to 12.5 cm in that carpet belongs to it, so tiles of uneven height are all lawn or none. So a tuft or a small tile on its own, tufts set apart, taller grass and a rug stay what they were, and a low plant that stands in a lawn is taken for part of it. What is known of a symbol does not depend on which copy came first and is worked out again when the symbol has changed. Seen from above a lawn is mostly the earth between its blades, so each piece of lawn has a sod: the ground under the feet of its blades as rectangles, 1 cm above their foot, gaps closed. It is drawn into the geometry alone, in a pass of its own, and says that this earth is lawn; a flagstone lies above it. Where the earth covers it (a level tile on a slope) blades count for more the steeper the view. A lawn is written as level ground of look 0; in the place of the normal it has the share of the sun, looked up 12.5 cm higher so that blades do not shade each other, and the number of its colour. The way a pixel looks and its distance give its height above the eye. What belongs to the ground of a lawn is told by that (`one_ground`): ground within 15 cm of its height, and of what is no ground, such as the side of a flagstone, the lowest 4 cm, each a little more where a pixel is coarse. So a stake is seen down to the grass from any height and distance, and grass on a terrace over a lawn is another lawn with an edge. `fs_mow` tells for each pixel how much of the ground within 6 cm is lawn; where that is half, the lawn ends, whatever single blades do. Where tips of blades stick out of other ground all over, that is a thin path laid over grass, and they count for little. The colour is taken from what no pane covers and tinted anew behind one, by the colour the blades there have taken on. Lawns whose blades are of nearly one colour (0.1 apart in sRGB) are painted alike, at most 16 colours are told apart; the more earth is seen the more a lawn is painted as light as blades and earth together. Where that earth is itself painted much as the blades are, a lawn seen from above takes the colour, the tones and the light of the painted grass, and goes on in that without a rim; seen from the side it keeps the colour of its blades. By day all lawn of a colour has one tone in the sun and one in the shadow, each the mean of all that is seen of it in the shaded picture, and what lies between follows the share of the sun, so the shadow of a thin post is a faint one and not lost. The rim is one line, drawn as far as the ground beside it is of another colour; another hue counts for more than a lighter shade. The foot of a wall in the grass is such a rim too, in a room as outside. Without a lawn none of these passes runs and the picture is the same to the byte. A shifted or Panini lens is applied to the images before anything is drawn, so strokes keep their width; each distance is carried on along its face to the place the lens asks for, as the nearest pixel's would be a staircase that reads as edges. The flat ground of the vector style begins where a view meets the horizon through the same lens. The raster Finalize draws in these styles (`FinalRender::in_style`); the older styles are still none of a final still, and the path tracer still takes no style. A `render` that names a drawing style and not the path tracer is a drawing whatever technique its camera was saved with; one that names both is path-traced and says so. Where there are no compute shaders, the raster still that stands in for a path-traced one is drawn in the style (`PathOptions::fallback_style`).
172. **The raster view asks the sun's map about the face, and metals mirror what the frame knows.** The map is fitted across to what casts shadows (`shadow::Standing`): all that stands on the ground, and of the terrain only the sides turned from the sun, because whatever it shades lies behind one of them. A lot with a cut under the house therefore costs the house no texel, a steep hill does. A path counts when its edge is at least 6 texels high in the map that takes it in: a driveway 10 cm thick does as long as it and the house are less than 57 m wide, a road along a large lot does not. The shadow of what does not count fades in the rim the fit leaves around what does. In depth the map takes in all that receives shadows. Its texels are 1.25 cm or finer up to 4096 a side. What stands in a scene is looked up once for all suns. A texture has at most 2048 a side on WebGL2, so the largest map lies in 2 x 2 layers of an array (`ShadowMap.tiles`), each a pass of its own that draws only the meshes whose box (`Draw.reach`) lies in it; an array of one layer is not one on OpenGL, so there are at least two. `sun_share` (lit.wgsl) carries the plane of a face on to the middle of each of 3 x 3 texels, where the map is exact, and sorts them: the face itself, something nearer to the sun, or something farther away, where the face has ended. The last say nothing about the light on the face and count next to nothing. In a room (`room_at`) neither do places of the plane above its ceiling, where the same wall may go on in the sun, and the ceiling shades however close it is: so a ceiling that is a single sheet lets no light creep in, whatever the size of a texel. A room reaches 5 cm above its ceiling and a pixel or two more, for what shows through the edge of it, but only as far as the camera looks up through the ceiling: a wall over a ceiling that is seen from above is outdoors, with the pixel or two of it that show below the ceiling. What lies no higher than the fragment cannot shade it, and what is hardly nearer than the plane, for how far off its texel lies, may be a lit face that meets this one and counts a quarter: so the foot of a wall has no false shadow. Five samples answer for a pixel far from an edge, none for one that faces away from the sun. The blend is one and a half texels wide, so the shadow of a bar one texel wide stays; on a face the sun grazes, where a texel covers a long stretch, narrow shadows are blended instead. Holed draws and the library's plants (`PBR_FLAG_PLANT`) keep the single sample: a leaf is smaller than a texel. A metal, by its share of metalness, mirrors `surroundings` in place of its half-diffuse ambient light: outdoors a picture of the environment of at most 512 x 256 texels with mips (`lit::SkyMirror`), the mip chosen by roughness, and below the horizon a plain ground in the sun where that is lighter, because the picture of a sky alone is black there; in a room its box, one for all the slopes of its ceiling (`Indoors`), with a light ceiling and a dark floor around the mean of `room_light`; without an environment a plain sky over the ground. Lamps with a shadow map glint in it with the sun's GGX lobe; one without may stand behind a wall and does not. No pass and no picture per object, so nothing in the scene is mirrored. The picture under a drawing (`PBR_FLAG_DRAWN`) has neither; its shadows come from the same finer map.

### Numbers locked by the checks
- Icons: 128 x 128; outline overlap with the bare disc at most 0.9; mesh kinds answer `drawn: mesh`.
- Classes: tile, carpet, siding, wood, concrete, stone at least 3; laminate, glass, metal at least 2.
- Sea glass #3fa7a0, transparency 0.6: GLB alpha 0.4 +- 0.02, roughness 0.1; survives save and reopen with an empty user catalog.
- Checker 0.3 m, two colours, 6 mm joint: repeat 0.6 x 0.6; joint about 4 % of the image; 0.2 x 0.1 brick bond: repeat 0.2 x 0.2.
- Plates: width 0.07 + 0.046 (g - 1), height 0.115 (1e-3 built).
- Door: handle z 0.914, deadbolt z 1.067 (1e-3); handle to hinge line 0.78 to 0.90 m on a 0.9 m leaf.
- Lights: 1600 lm over 0.8418 sr under the fixture, 2 %; a 1200 lm point lamp, inverse square, 5 %.
- Mechanical sizes: the table in `p30lib.inc` (`MECH`), 2 mm built; the tank is round (a probe at its box corner finds nothing).

### Order
Wave 1 (no deps): the four data segments, the four tools, the attribution table. Then records -> built-in families, commands and 3D per family in parallel -> icons, UI -> the six guide sections -> the 34-section rule last, so no merge breaks the guide test. Live phase-29 segments this phase builds on: `p29-paint-texture-once`, `p29-raster-opening-materials`, `p29-driver-pictures`, `p29-guide-rules-for-all`.

### Risks the lead knows of
- The checks were not run. The likeliest defects are in set-ups: the `schedule` reply's `kind` / `rows` keys, `wall-w<n>-left` node names for painted faces, `cabinet-cb0-pull` for a generated pull, the `illuminance` reply's `lights`, and the `library.install` entry fields (the test package copies sample entries).
- Adding variants to `ElectricalKind`, `FixtureKind`, `ScheduleKind`, `ItemKind` and `Surface` touches exhaustive matches in several crates; those five segments are large and each must leave the workspace compiling.
- Material and finish icons change (a sphere on a tile): any pinned icon hash other than `render_sphere`'s own test moves; segments report tests they had to update.
- The UI segments (edit form, material editor, Properties) have no acceptance check of their own; the guide sections are their judge (decision 67 names the functions their tests must call).
- Phase-13 check 09 runs the new `sh` blocks of USER-GUIDE.md.

### Open after this phase
- Owed by the operator: the supplied catalogs run through the tools (Sweet Home 3D models and its 397 textures, the about 200 SimReady home assets), the core picks committed, packages published on the fork, SimHome indexed on NAS02, and the icon grid reviewed by eye. Until then the variants are our parametric ones and the lamp models are the sample set's.
- Default hardware on new doors (today: Set as Default); proper IFC classes for mechanical equipment and devices; IES files chosen in the edit form; a zip reader for `library.install`; local folders in the guide (file dialog).

### Outcome

- Done 12-16: 12/12 phase-30 checks at the checkpoint on 0a2e791cc; 73 segments merged (the plan's,
  with section 32 split in two and two lamp-copy segments added, and 17 from fix cycles), with 2 upstream syncs.
- Fix cycle 1 (operator): checks 01, 05, 09 and 10 failed on their own steps and were revised, one statement each;
  14 segments fixed the product faults behind them (library cabinets, colour spelling, switch faces, door hardware ids
  and placement, painted pulls, lamp-copy light, mechanical placement, combination ports, copy sizes, package
  licences after a reload, the door schedule's hardware column, guide section 29's tile).
- Fix cycle 2 (operator): checks 02 and 08 were wrong about the model (plaster and carpet on a wall; two pulls in one
  node) and were revised; two segments made the LED strip and round shrub icons real pictures and kept a tall bar
  pull's posts inside its size.
- Fix cycle 3 (operator): check 01's per-kind rule, hidden until then, found the ten window icons one picture; one
  segment draws each window style's operation on its icon (the 3D window is unchanged) and makes the picture window wide.
- Decision 149's last sentence was reworded: the one-gang toggle plate keeps phase 15's box; the faces on it are new.
- Still open: the list above, the showcase renders behind the new plate faces, and the guide test's wall time on
  lavapipe. This was the brief's last phase.

## Phase 31 plan

## Phase 31: doors, windows and cabinets know what they are (planned by the operator 12-16; merged by 12-20)

Why: an elevation drew a double-hung window with a double door's swing lines because `swing_lines` searched the style
for "double" (operator hotfix 18e5863d4). About a dozen places decided what an opening is from words in its style.

Model. `crates/doc/src/arch/opening_type.rs` holds the types (DoorOperation, LeafKind, WindowOperation, Projection,
DoorType, WindowType, OpeningType), the ONE exact style table (STYLE_TABLE, `type_for_style`), the kind defaults and
the mark codec. Opening gains `door_type`, `window_type` and `label` (all optional, skipped when None, so the payload
stays version 9 and untyped models write the same JSON). `Opening::opening_type()` returns the stored type, else the
table's entry for the style name, else the kind default; every decision reads it. `style` stays the table name the
commands accept (unknown names still refused); `label` is free text and changes nothing. Leaves follow the width
(swing/pocket >= 1.2 m, bifold > 0.9 m) unless a command set them (`leaves_set`); `auto_panel` no longer appends
" double". Interior/exterior is read from the host wall, never stored.

Marks: door D + location + operation + leaves + leaf + 2-digit style (D112101); window W + operation + projection +
sashes + style (W20201). Digit tables in opening_type.rs. A refused mark names the digit (counted after the letter)
and, for a location that disagrees with the wall, the wall. Cabinets: trade codes in whole inches
(crates/arch/src/casework_mark.rs): corner codes first, then SB (sink_base, set by placing a sink or lavatory whose
centre is over the cabinet), DB, B; W{w:02}{h:02}; T{w:02}{h:02}.

Reading a mark (the digit tables of opening_type.rs, which stay the source of truth):

| Mark | Digits after the letter |
|---|---|
| Door `D112101` | location (0 exterior, 1 interior, read from the host wall); operation (0 none, 1 swing, 2 dual-swing, 3 sliding, 4 pocket, 5 bifold, 6 overhead, 7 fixed, 8 shower); leaves (0 to 9); leaf (0 none, 1 slab, 2 panelled, 3 glazed, 4 half-glazed, 5 sectional, 6 one-piece); style number (two digits, 01 to 99) |
| Window `W20201` | operation (1 single-hung, 2 double-hung, 3 slider, 4 casement, 5 awning, 6 hopper, 7 fixed, 8 picture); projection (0 flat, 1 bay, 2 box, 3 bow); sashes (0 to 9); style number (two digits) |
| Cabinet `B36`, `W3030` | no digits of their own: a prefix and sizes in whole inches. `B` base, `DB` drawer base (every front a drawer), `SB` sink base, `W` wall and `T` tall (width then height, two digits each, so a 9 x 36 wall cabinet is `W0936`); corner cabinets `BBC`/`WBC` (blind), `BDC`/`WDC` (diagonal) and `LS` (base lazy susan), each with the width |

So `D112101` is an interior swing door with one slab leaf, style 01, and `W20201` a flat double-hung window with two
sashes, style 01. A projection is the window's plan shape: flat sits in the wall; bay is three panels, the sides at
the side angle (45 degrees by default); box is the same with square sides (90 degrees); bow is five panels on an arc.
Inspect gives an opening's mark and a cabinet's trade code alike as `mark`; on a plan they are labels of kind
`typeMark` (the plan view's Marks label).

Geometry. Door leaves are separate closed solids with a 0.006 m gap (DOOR_LEAF_GAP); leaf construction in
arch3d/src/leaf.rs (panelled fields recessed 0.008 per face; glazed and half-glazed with real glass); sectional garage
doors in arch3d/src/garage.rs. Window sashes in arch3d/src/sash.rs (`window-sash`, `window-mullion`); hung sashes meet
at mid-height on two tracks; a slider's sash nearer the wall's start keeps the old glass plane. Projecting windows:
plan geometry in crates/arch/src/projection.rs (shared by 3D and plan), 3D in arch3d/src/projecting.rs with
`window-seat`, `window-headboard`, a sill and a `window-roof-<finish>` lean-to; room areas are unchanged.
arch3d/src/opening_parts.rs reports `panes` and `leafBoxes` from the same numbers the builder uses; inspect shows them
and the acceptance checks probe their centres. glass_plane (glassCenter) stays the unit centre on the old plane.

Where people see types: inspect/MCP/CLI rows (operation, leaves, leaf | projection, sashes, projectionDepth,
sideAngle, styleNumber, mark, label, exterior); schedules' opt-in `type` column and `group: "type"`; plan tags
`labels.marks` (kind typeMark); IFC4 IfcDoor OperationType and IfcWindow PartitioningType; the library's items carry
types and marks; the door/window/cabinet tools and Properties offer them; guide section 35-types-and-marks.

Old drawings: on load every untyped opening is typed through the table; an unknown style name becomes the label, the
kind default is used, and a read note says so. Committed fixtures: tests/fixtures/phase-30/ (saved at the end of phase
30 from the showcase scripts).

Operator edits before the segments (a window placed without a style is a slider, whose meeting stile now sits at the
unit's centre; each edit is one statement and passes on the old single pane too), landed with the fixtures:
- phase-19/07_cutaway_clip.py: the south pick aims at pixel [93, 75], the middle of the left pane, not the image centre.
- phase-21/14_closing_round.py: the glass probe moves from x 6.0 to 5.73, the middle of the left pane.
- phase-11/07_glass_and_sun.py: the middle sun-patch sample moves from x 2.0 to 1.64, under the left pane.
- phase-17/p17lib.inc and phase-17/09_grilles_doors.py: the grille windows are `style: "fixed"` (one pane), so the 2 x 2
  grille's bars are the only bars in the glass.

### Outcome

- Done 12-19: 15/15 phase-31 checks at the checkpoint on 8b083c485; 56 segments merged (the plan's 27 and 29 from six
  fix cycles), with 2 upstream syncs.
- Fix cycles 1 to 4 (operator): inspect's panes and leaves, the projection's side of the wall, casement and bow panel
  counts, the saved bay's depth, panelled and half-glazed leaves, the Mark field and the schedule and Marks steps the
  guide clicks. No check was revised.
- Fix cycle 5: the last causes of 03 and 05 lay outside the segments' files, so the operator landed them (0bd62af21):
  the real build calls `projecting_meshes`, swing lines stand in front of the projection, a bay's own depth and side
  angle go through `validate_projection` (refused, naming projectionDepth), and door glass sits in the leaf mid-plane.
- Fix cycle 6: one segment reads `Projection::Bay` (check 14 caught the operator's name comparison); the operator fixed
  check 13 and section 35 (a87b0fd43): Enter places the door after the wall click, the Marks expect reads
  `labels/2/text`, the check inspects `plan: true`, the section brings Properties forward, and `section_breaks` replays
  every section (the phase-31 exclusion made check 13's replay part vacuous).
- Beside the phase: phase-30 check 12 selects `--test ifc_step_grammar` (its name filter ran no test); guide section 13
  gained `section_13_breaks`; `parse_arch` keeps a v2 payload's openings again (`version < 2`, broken since 55dc0bb8f).
- Still open: dual-swing leaves follow the width like swing (not stated by the brief); box and bow projections are
  clamped, not refused; guide section 13's 41 steps. This was the brief's last phase.

## Room floor heights

- `Room.floor_height` is read in one place, `cadcraft_arch::floor`. A consumer asks it for the floor under a point, a
  cabinet, a fixture, a furnishing, a light, a counter or a line, and never adds the field itself. A room type that takes
  no floor height (porch, deck, Open Below) and a model without any answer 0, so such a model builds the same bytes.
- `Mesh.level_elevation` stays the level's elevation on a sunken floor and everything on it: it says which level a mesh
  belongs to, not how high it is.
- Walls: `floor::wall_drops` gives the stretches of a wall that go below its level's floor, from the room edges on the
  wall. A stretch beside no room that is 0.6 m or shorter (a corner, the end of another wall) takes its neighbours' depth.
  `arch3d::wall_drop` moves the bottom edge of the wall's profile, so the wall stays one closed solid. A door whose sill
  is above the wall's new bottom is a hole, and the wall under it is the face of the step.
- `wall_span` keeps the level's floor as its base. `opening_span` is the span an opening is built in, its base on the
  floor the opening stands on.
- Rooms that meet with no wall: the edge of the higher floor's slab is the step, and `floors::add_step_faces` closes a
  step deeper than the slab.
- A sunken floor over a room: `overhead` gives its real underside, so the ceiling below follows; `wall_drops` go down to
  that underside, and `floor::sunken_cuts` cuts the walls below there with the stair flights' cut.
- Foundations and terrain: a stem and its footing go down with a wall that goes deeper than the floor structure, a slab's
  edge goes down with the slab, and the ground is cut under a sunken floor.
- Open: stairs start and end on the level's floor, not on a room's own; a wall that goes down along part of its length
  loses the mitre of its joined outline, as every wall with an opening does.

## Photoreal pictures: light, glass and large sizes

- **Size.** A path-traced picture is held in buffers, not in a texture: its limit is the compute device's (8192 a side,
  32 bytes a pixel in one storage buffer). `offscreen::fit_size` keeps the proportions of a raster picture larger than a
  texture. `learned::starts` ends the last tile with the picture; an inner edge of a tile has 32 pixels the network's
  output is not used of, then a ramp of 32.
- **Bloom.** Each of the three Gaussians is blurred by itself (six box blurs along rows, then columns): the sum of
  Gaussians is not separable and gave a cross. The cost does not depend on the width.
- **Lit lenses.** `scene_gpu::lens_emission`: lumens / (pi x the area that shines). The lens is still seen by the camera
  only; its light is the fixture's. `arch3d::light::set_lights` lights the lenses of a light set.
- **Glow** (`pathtrace/glow.rs`). All glowing triangles are one light, `LIGHT_GLOW`, with a table in the aux buffer; no
  further shadow ray and no second call of `trace`. A light sample is one of eight points, chosen by how large the
  vertex sees it; a path that meets the surface is weighted against it. `GLOW_NITS` (1000) is what an emissive factor of 1
  means here: the format's own unit, 1 cd/m2, would be black in any room. The glow of a lamp with a light of its own is in
  the table only where that light stands outside the lamp's frosted glass, and counts only at frosted glass the camera sees
  through nothing but such glass (`pt_veiled`): the globe shows its bulb and the room gets the lamp's lumens once.
- **Shut lamps.** `glow::shell_of` tries 256 directions from the light for a way out of its own model, shell by shell (a
  bulb in a globe). Faces nearer than the last closed shell let that light's shadow rays pass (`MAT_LAMP`, `pt_shell`).
- `HAS_LAMPS` compiles the last two in for scenes that have them; the kernel of any other scene is the same size.
- **Glass of models.** `MaterialDef::see_through`. Smooth: `MAT_GLASS`, a share below 1 decided path by path; rough:
  `MAT_TRANS` with `MAT_FROSTED`, which needs no full materials. `MAT_THIN` glass bends nothing. Metal is opaque: the share
  is times one less the metalness, texel by texel where a picture says that.
- **Memory.** What a denoiser asks of the card runs under `faults::attempt`: short of memory the learned one takes smaller
  tiles, then the filter stands in, in bands of rows (`denoise::in_bands`, the same result), then the picture is kept as it was
  traced. `denoiseFallback` says which and why.
- **Window panes** (`MAT_PANE`). Both faces and what is between them are one event with the mean of the two
  (`bsdf_sample_pane`). On a pixel's first pane at least 30 % of the samples are mirrored, spread evenly over the samples.
  The guides add what is mirrored by its share.
- **Edges.** For the denoiser every pixel is sampled in the same places (the R3 sequence), so the coverage of an edge does
  not vary by chance along it.
- **Relief.** `seen_normal` bends a shading normal that faces away from the viewer back until it is just seen; a bounce
  that a leaning normal sends into the surface is mirrored out of it.
- **Horizon.** Between the end of the land (9.5 km) and the level line the sky's lowest row is shown (`over_horizon`).
- **The picture's sun** (`picture_sun.rs`). A sun is over 100 times as bright as the mean sky and gives over a fifth of
  its light. Taking it out makes 12 degrees around it no brighter than the sky beside them, in the map and its detail.
- Open: the learned denoiser still smears small bright reflections in glass whose room is noisy. A layer of its own for
  what the first pane mirrors, with its own guides, denoised apart, would need two more buffers and a second run of the
  network. The normal view draws none of this section.

## Catalog packages a drawing needs

A drawing lists the installed catalogs its library items come from, so that whoever opens it can fetch them. The list is
`ArchModel.packs` (`doc/src/arch/packs.rs`) in the `CADCRAFT_ARCH` record, absent when empty; the version of the record stays
9, an older program ignores the key and drops it when it saves.

```json
"packs": [{
  "name": "garden-set",
  "version": "1.2.0",
  "address": "https://packs.example.com/garden-set-1.2.0.zip",
  "bytes": 48211034,
  "sha256": "<64 hexadecimal digits of the zip>",
  "license": "CC0-1.0, CC-BY-4.0",
  "leaveOut": true,
  "items": {
    "gs:bench": {"kind": "symbol", "name": "Bench", "category": "Furniture", "symbolType": "chair", "placement": "floor",
                 "size": [1.6, 0.6, 0.85], "outline": [[-0.8, -0.3], [0.8, -0.3], [0.8, 0.3], [-0.8, 0.3]]},
    "gs:slate": {"kind": "material", "name": "Slate", "category": "Materials", "color": "#5a6066"}
  }
}]
```

- `name` is the installed catalog's name: `[A-Za-z0-9._-]`, at most 64 characters, equal to the package's own
  `catalog.json` `name` once other characters are `-`. One entry for each name, at most 64.
- `address`, `bytes`, `sha256` are needed for a download; `version` and `license` are for the reader. All are plain ASCII.
- `items` holds the items the drawing uses and what a stand-in needs of each: `kind` (`symbol`, `material`, `image`,
  `hdri`), `size` in metres, `outline` (at most 32 points, centred, at `size`) for the plan, `elevation`, `cutout`, `color`
  (the mean of a material; for a model, of what its faces show, by area), `light` (as a placed lamp has it), and `standIn`
  (`"none"`: nothing in the 3D view while the model is missing; `"walls"`: the sides of its outline, free in front of doors
  and windows). A furnishing has its own size, place, name and category in the drawing already.
- `kept` marks an item that the listed package does not hold, or may not. It is set when an entry changes to another package
  than its items came from (`settle_kept`): `leaveOut` never strips such an item, for no address would bring it back.
- `leaveOut` (absent: false) says that the saved file leaves out the models and pictures of these items. Without it the
  drawing carries them, as before, and opens whole on a machine without the package; with it the file is small and needs the
  package to show more than stand-ins. The open drawing keeps everything either way.
- An entry that cannot be read or shown (a wrong type, hidden characters, a second entry of a name) is left out when the
  drawing is read; the drawing opens.

### Who may download, and how

- **A person's yes, and nothing else.** `cadcraft-packs` (L5) is the only crate that may use a network library, and only
  `ui-egui` and the apps may use it; `cargo xtask layers` refuses anything else. So the engine, where every command, script,
  drawing and agent request runs, and the agent server have no way to start a download: there is no parameter to guard. The two
  callers are the Download button and the flags `packs --download` and `run --download-packs`.
- **An agent cannot answer.** Agents drive the window through synthetic input. `CadApp::take_synthetic_batch`, the one way in
  for it, marks the pass that gets it (`synthetic_injected`), and `by_hand::Gate` looks at the origin of the input itself: an
  answer counts when the mouse button went down and up again, or a key was pressed, or a screen reader asked, in passes with no
  program's input in them. No clock takes part in that. All that speaks for a person goes through the gate: Download,
  Replace, Keep Mine, the ticks, the wish not to be asked again, and Not Now where a script waits for it. A program can put
  the keyboard nowhere in the question. A program may open the question from the list; it then says that a program did. Not
  Now without a script is open to everybody. `mcp` has no download flag, for whoever starts the server is often a program too.
  Somebody who can run any program on the computer can download without us; this keeps permission from being given by a
  drawing, a command or a connected agent.
- **Nothing is answered by accident.** The question takes no answer until it was on the screen unchanged for half a second and
  three frames: a click that was on its way, or that was made during a slow frame, was meant for something else.
- **A script is put aside only for somebody free.** SCRIPT that lists missing catalogs waits for the answer. One that an agent
  held to folders starts is run at once, with stand-ins: later, nothing would hold it to its folders.
- **What is asked for.** `PackAddress`: ASCII, `https`, a public host name, port 443, no user name, no number for a host.
  Redirects (at most 5) are taken one at a time and held to the same rule. The resolver that the connection uses refuses a name
  if any of its addresses is not public (`is_public`), so a second look-up cannot differ. No proxy: it would do the look-up.
  The request has `User-Agent: CADCraft`, no cookies and no encodings; an answer with any `Content-Encoding` is refused, and so is one
  without a size, for ureq takes both headers away when it unpacks. Reading ends one byte after the size the plan names. The
  whole download may take three minutes and a second for each 24 KiB (`Pace`), so a server that drips is left. The button names
  the websites; the result names the one the file came from in the end, for each may send on to another.
- **What is taken.** Exactly `bytes` bytes, then the SHA-256, then the archive's list (metered: at most 16 MiB of it is read),
  then every entry: relative names without `..`, dot files, device names (`doc::arch::awkward_name`) or links; `catalog.json`, `.glb`, `.png`, `.jpg`,
  `.hdr`, `.md`, `.txt`; 60,000 files, 4 GiB in all, 256 MiB each, a ratio of 200 over 1 MiB; no size but the listed one. Only
  then is anything written, into `installed/.fetch-*`, and `library.install`'s own checks follow. The folder goes when the fetch
  ends, however it ends; one left by a crash is swept a day later.
- **What the network says.** `Trouble` tells apart a website that cannot be reached, takes no connection, is silent, is not
  secure, answers strangely or is lost, and has a sentence for each that says what to do. The system's own words go to the log
  of the window and to a note of the command line, never into the sentence.
- **What the check says.** That the file is the one the drawing names, not who made it: whoever wrote the drawing wrote the
  address and the checksum. The question and the guide say so.
- **Memory and time.** `install` reads and checks each file once, however many entries name it, and writes it at once, so one
  file is in memory at a time. A model's pictures are decoded once each. Cancel is looked at inside a model too
  (`cadcraft_doc::work`).
- **One name, one address.** `installed/<name>/pack.json`, written by the installer, says where a catalog came from. Another
  address for the same name needs a yes of its own (`replaces`), and a name that differs by case is the same name. What is there
  is looked at when the fetch begins and again after it was moved aside for the swap; it goes back when it may not go. The zip must
  hold the catalog it was listed as, and an item id another catalog has is left out, as with any install.
- **An address is not a proof either.** `pack.json` also says whether the catalog was downloaded. What `library.install` is told of
  an address fills `library.pack` in, and no more: the list shows such a catalog as installed from a folder, and a download of
  its name asks before it replaces it.
- **What a plan can say.** A version is numbers with at most a mark such as `rc1`, and the licence line shows names of licences or
  "see the catalog", so that neither can say something in the program's name. The samples a render takes from a camera are capped
  (`MAX_CAMERA_SPP`), for a plan can come from anybody.
- **An id is not a proof.** An item counts as one of a listed package only when the library has it from the installed catalog of
  that name and address (`packs::own_item`; a catalog installed from a folder has no address and is taken at its name). If
  another catalog took the ids, the drawing shows stand-ins, and the list, the question and the log name that catalog.

### Stand-ins

- `ArchModel::stand_ins` are the used items without a model or picture. A furnishing the list does not know is a box of its size,
  as ever. For one it knows, `cadcraft_arch3d::stand_in` uses the outline and the colour in the list, and gives plants a crown.
- **Nothing swallows the house.** Trim, cladding or a planted bed goes around other things, and its box would hide them. An item
  3 m long or more that holds half a metre of wall, or a post, beam, room or roof, is drawn as the edges of its box. One at
  least 3 m wide that holds only furnishings, each of a twentieth of its area or less, is a sheet when it lies on the ground
  (under 0.35 m high), else edges too; so a table with its chairs stays a table. A plant whose crown would cover another
  furnishing is drawn as edges. This looks at the drawing, not at the package, so it holds for
  anybody's package. An entry can also say `"standIn": "none"`; the sample houses do for three parts that are only lines without
  their model, and `"standIn": "walls"` for the boards of the modern house.
- A missing sky picture shows as a plain sky with the sun the look names, or an evening sky where the drawing gives the picture
  under 200 cd/m2. `skyLuminance` is kept in the drawing's `sky_luminance` until the picture comes. An exposure the drawing or its
  camera sets was set for the picture, so until then the view meters its own; the setting itself stays.
- A sun a look names lights the 3D view of a drawing without a site too, with a backdrop or without, as it always did a render: the sample houses by day are
  lit by one.
- A stand-in's shape depends on what is around it, so it is an input of the furnishing in `SceneCache`. `library.place`, `paint.material`, every
  `material` parameter, `backdrop` and a cabinet's `pull` take an item the list knows and the library does not.
- `library::packs::Filler` puts the real things in: it reads one item at a time (the window gives it 25 ms of a frame), then
  changes every open drawing and its undo steps at once. The elevations and schedules of the open drawings follow at once,
  those of a step when somebody goes back to it. A drawing without unsaved changes stays one.
- `library::packs::follow_use` keeps the list after each command. An entry nothing has used yet stays: somebody wrote it.
- Drawings and their lists are looked at when they become active, however they were opened, so a sample inside the program asks
  like any other plan.
- Open: hinges and latches of a missing package (`cabinet {hinge, latch}`) are refused, not stood in for; `library.install`
  reads a whole package into memory before it writes it; there is no resume of a broken download.

## Phase 38: wall types of your own

- **Which walls a type rules.** `WallType::rules` is set by `walltype` and `walltype.edit` alone. Until then a wall keeps its own
  thickness, as in every drawing before this phase, and nothing new is drawn or saved. Once a type rules, `ArchModel::follow_type`
  writes its sum, its bands and its split into each wall: whatever read `Wall::thickness` goes on reading it. A command that
  would give such a wall another thickness is refused. Where a file says otherwise (`repair_wall_types`, `layered_parts`), a wall
  without the thickness of its type is drawn as one without layers.
- **The side that stays** (`RefSide`): `cmd::arch::walltype::shifts` says how far each line moves, `arch::wall_shift` moves the
  corners so that every wall that meets another there still does. A wall that cannot be moved (its neighbour in line stays) grows
  both ways and is named in the reply.
- **Layers in plan** (`arch::wall_layers`): one solver for plan, print, DXF, areas and probe. `join` gives the outline; at a
  corner a boundary runs to the same boundary of the other wall when both have the type, else the layers meet by strength,
  `LayerFunction::strength`: structure, sheathing, insulation, board, finish, air. At a T the layers of the stem run through the
  weaker ones of the wall it ends on. Everything is measured from the outer side of the wall (`outer_side`), not from the way it
  is drawn. `render::arch_layers` draws what can be told apart: lines at least 0.35 mm apart as seen, the faces and the main
  layer first; at small scales a wall is a solid as before.
- **The main layer** (`ArchModel::main_layer`): `wall_layers::measured` for dimensions, `core_model` (each wall cut down to it)
  for foundations, `main_covers` for the frame of floors, `frame::meet::Strip` for studs. A type's stud comes from
  `ArchModel::framed_wall`: the wall's own setting, then the type's, then the house's.
- **Two types in one wall** (`WallType::below`) use the split a wall had already: `wall_type` names the upper type, the lower
  part has the thickness of the lower one and must be at least as thick. One step of depth only, so no type is below itself.
  The outer faces of the two main layers are in one line. The line of the wall is the middle of the lower part;
  `LayeredPart::out` says how far the middle of the upper part lies out of it, and nothing of that is stored. Upper layers in
  plan are solved on lines moved by it (`wall_layers`), the body is moved by it (`wall_glass::upper_mesh`). Rooms and
  dimensions to the surface go by the lower part. `below` never replaces a split made by hand: the edit is refused.
- **Outside walls**: `ArchModel::is_outside_type` reads from the layers whether a wall of a type is an outside one when the
  call does not say `exterior`; no thickness decides it.
- **Faces** (`arch3d::wall_faces`): a face of a layer whose material can be shown is a mesh `wall-face:<material key>` of its own.
  A finish or a paint of the wall goes before it. `arch::paint::layer_shown` says the same to the painter and `arch.inspect`.
- **Areas**: `wall_layers::net_areas` answers what each layer covers without the openings, up to the top the roof or a sloped
  ceiling gives the wall, corners included. A list of materials can take its rows from it (`arch.inspect {"wallLayers": true}`
  shows them). Where another wall passes through a layer it leaves a `Notch`; `passes` says up to which height, and over that
  the layer goes on, in areas and in sections.
- **Catalog and clipboard**: an item of kind `wallType` holds the type and the one below it. Walls go on the clipboard with their
  openings, outlets, types and materials (`cmd::arch::wall_clip`) in the arch part of `ClipSource::defs`, with their paint; the
  text on the system clipboard has the same arch part, so another window of the program pastes them too. A type of the same name that differs comes in under a new name.
- **Walls without layers or studs**: a room divider and a retaining wall take no type. A type whose main layer is concrete, brick,
  block, stone or adobe has no studs unless it says so (`ArchModel::is_concrete_wall`), and `foundation` leaves a basement wall
  of a type as it is. What opening a file says of a damaged type comes from `dxf_arch::parse_arch_told`.
- **Who asks how often**: `outer_side` keeps the footprints of the last drawing it was asked about, since a dimension asks for
  one wall at a time.
- Not done: layers turn no corner into an opening (they end at its rough edge); three walls that end at one place with no two
  of them in line and alike, and walls that end on or cross a curved one, keep the ends of the joined walls, so their layers
  can overlap a little there; the studs of a wall on a lower one of concrete are not laid out; a layer set in IFC has no
  offset (`IfcMaterialLayerSetUsage`), as the body is a mesh; no R-value goes into IFC, as its unit is not known; no heat
  calculation.

## The 3D view loads beside the window

The window's 3D view (`Pane3d::work_beside`, called by the programs) never waits for a whole house. Everything else does: a pane
in a test, a render, an export and Render This Picture build and draw the complete scene at once.

- **Models** (`arch3d::arrivals`, `view3d_load::Loader`). `SceneCache::new_in_steps` and `update_in_steps` leave out furnishings
  when more than `AT_ONCE` corners are new. `orders` says what is missing, a symbol an order; a thread makes them, `take_in`
  puts them into the scene. An arrival carries the inputs it was made from: when the drawing has moved on, what no longer fits is
  dropped. So the scene is always a part of the present drawing, and when nothing is missing it equals a build at once.
- **The card** (`render3d::settle`). `Offscreen::settle` gives the part of a scene that can be drawn now. New geometry, the arrays
  of pictures, the sky's pictures, the light meter's trees and the edges of the line styles are made on threads when they are
  more than a `FrameShare`; the house itself always goes at once. Geometry lies in slabs of 8 MiB keyed by what it is made of
  (`slabs::Stock`), so the next scene finds what the last one had, and an edit sends only what it changed.
- **Pace.** The view is drawn again when something new can be seen, with a pause of three times what such a frame took
  (`PAUSES`, measured by `Pane3d::begin_frame`), 0.4 s at least. On a slow card nearly all the time goes into loading.
  Finished pictures are bound only when the scene is put together again: its materials name pictures by their places.
- **Shadows of lamps** follow a few layers a frame (`ShadowAtlas::set_pace`) while things are only added,
  on a slow card all at once. When something went or
  moved, all are drawn again in that frame: no shadow is left of what is gone.
- **Lists are shared** (`Held`). A mesh, the scene, the cache and the renderer hold the same corners, and the number and the box
  of a list are worked out once.
- **When a frame is whole** (`Settled::whole`, `Offscreen::lacks_details`) the scene and its key are those of a renderer that
  waited, and so is every pixel. Finalize Render and `ui.screenshot` wait for that.
- **Another drawing** gives everything up (`Loader::anew`, `Offscreen::forget_scene`). Threads look at a flag between two pieces.
  On exit the window waits up to 2 s for those that use the card.
- **When something fails** on a thread, the scene is drawn as without all this (`Offscreen::draw_at_once`), which reports what is
  wrong as ever. Work of the kind that failed is done in the frames from then on, until another drawing is shown, and the command
  line says so once (`Offscreen::take_notice`).
- **A full card.** Whatever a frame asks of the card runs under a `faults::Watch`: when the card has no room, the frame gives back
  all it holds, the view says why it is empty, and it is tried again after a second, then after longer pauses
  (`Offscreen::refuse`). The pauses belong to the drawing, whatever models arrive, and the scene then comes whole and not in
  steps: the first steps would succeed every time and look like progress. A try for which the window would wait is left out
  while the card has no more room than at the last one (`faults::room`).
- **The sky** is a coarse copy of itself (64 x 32 texels) until its pictures are there. A generated sky is made in the frame.
- **Probe grids** (`settle::Kind::Grids`, phase 41, C3). The window does not wait for the grids: the first frame is drawn
  with the flat light, as before, and the rooms get their own light one after another. All of this state lives in
  `settle::Beside` and nowhere else; `Offscreen::probe_grids` still solves at once for stills, exports and sheets. A
  `Kind::Grids` job starts only when `Offscreen::settle` returns a whole scene (so the scene is whole, the light meter's
  `Kind::Field` has landed, and the sky is there) and `lighting.look.bounce_light` is on; the pane turns that off for
  styles for which `Style::takes_grids` is false, so no job is begun for them. The job works group by group
  (the next bullet): each group is keyed by `probes::group_key` before any trace, and a new set of group keys stops
  the old job at once (its generation is bumped, and stale parcels are dropped on arrival), so an edit in the middle
  never shows a solve of the old scene. The solver is split into owned pieces (`GridJob` holds an `Arc<Scene3d>`, an
  `Arc<Lighting>` and its own field, materials and grids; no borrowed scene crosses a frame). The smallest step is
  one probe's trace; a pass is worked out one room at a time and a `Parcel::GridPass(group key, room, pass, grid)` is
  sent per room and pass, then `Parcel::GridsDone(group key)`. A pass is shown for a group only when every room of
  the group has that pass, so no room flashes a pass behind its neighbour. Passes run to the same settled-or-maximum
  count as `solve_grids`, so the finished grids are the same numbers to the bit, whatever the steps. Without threads
  a frame does at most `FrameShare::seconds` (12 ms) of it, one probe at a time. A frame before the grids are there
  shows today's light and is not whole (`lacks_details` counts grids in flight for the styles that take them); when a
  group is published the picture's key changes (`details` counts publications), so the frame is drawn again. The
  exposure meter still reads no grids until every group is done, then moves once. A failed or panicked grids thread
  is refused like any other kind: the view keeps the flat light and says so once (`take_notice`).
- **Groups of rooms (phase 41, C4).** A *group* is all rooms joined by openings, closed doors and inner windows
  included, and by stairs and floor holes. It is worked out from the drawing before any ray is cast, never from what
  probes see: two rooms are joined when there is a way through the wall between them: where an edge
  of the one outline faces an edge of the other (up to 0.8 m apart), some place at a height both have is hidden by no
  triangle of a wall. The corners of the wall's triangles say where a hole begins and ends, so it is found wherever it
  is and not only where a sample falls (`probes::uncovered`, holes of 10 cm and more); what stands in it (a leaf, glass,
  nothing) does not matter. Two storeys are joined by the same rule seen from above, by a hole in the floors and ceilings
  between them, not by lying on each other. An exit whose rectangle touches both rooms and a stair's box join too. What a probe trace joins
  may only ever join rooms of one group; a test asserts that on houses built for it, and a trace that joined rooms of
  two groups would be a fault in the rule above, not a reason to widen the group after the fact. A group is first
  cut out of the scene (`probes::group_scene`), then hashed, then solved on exactly that cut and nothing else, so
  the key holds everything the solve reads by construction. The cut is triangle by triangle: a triangle that lies
  wholly in the volume of a room of another group (its outline grown by 2 cm, floor to ceiling) and not wholly in
  this group's is left out; the far face of a shared wall goes with it, so painting the far side changes nothing
  here. What stands outdoors stays, and lamps stay when they stand in this group's rooms or outdoors; the exits
  are this group's. A group with no exit, and with walls (or solid doors in them) round every room and a ceiling
  over it without a gap, is closed: it keeps only what comes into the box of its own rooms (a wall that runs past them
  too, though none of its corners is there), and is solved with no sun and no sky. What is not surely closed is not.
  Hence another hour touches only groups that are not closed, and a lamp only its own group. The key (`probes::group_key`) hashes exactly that cut: the rooms' outlines and heights,
  each mesh's triangles in order with its material as the solver reads it, the lamps, the exits, and, when the
  group is not closed, the sun and sky. The meshes of the cut are sorted by their content hash before the trees
  are made, so the solve sees no order either. Consequence: what stands outdoors starts every group with an
  exit, so a tree moved anywhere re-solves every exit group; what lies inside another room does not, and through
  a neighbour's window the bounced light shows no furniture of the neighbour's room. On the two-house scene
  (houses 20 m apart, windows to the south) the group solves are bit-for-bit the whole-scene solve, 0.0% error.
  `probes::solve_grids` and the window's `GridJob` solve one group at a time through the
  same `Solver` build with that group's rooms, so a still and the window have the same numbers to the bit. Done groups
  are kept in a stock keyed by the group key (`settle::GridStock`, at most 32 MiB, least recently used out first):
  an edit re-solves only the groups whose key changed, and undo takes the grids of before from the stock with no room
  worked out. A frame shows kept groups from the first frame; a group being solved shows its passes as they come
  under a fixed exposure, and under a metered exposure the frame keeps the previous done grids until every group is
  done, as before. `Offscreen::rooms_worked_out` counts the rooms of groups actually solved, not those taken from
  the stock, and is what the tests read.
- **Every kind of card, and the browser (phase 41, C5).** Surveyed before any change (what is there, where it
  breaks, what C5 changes): the probe texture is made by `probes::pack_probe_texture`, always 1024 texels wide and
  as tall as the grids need (2 header rows plus six texels a probe), packed into an `Rgba32Float` texture by
  `lit::upload_probe_texture`, bound at binding 7 of the lit pipelines' group 2 (`lit::bind_group_layout`), read
  only with `textureLoad` from `shaders/probe_grid.wgsl`. It was uploaded unconditionally in
  `lit_frame::make_lit_frame` (cached by grid key, scene key, clip box and version) and in
  `final_render::advance`, with no size check and no fault scope of its own: a texture taller than the device's
  `max_texture_dimension_2d` (2048 under the downlevel WebGL2 limits every device is requested with,
  `adapter::request_device`) was asked for anyway, and a card fault while writing it fell through
  `lit_frame_with_probes`' whole-frame `Watch` into `Offscreen::refuse`, which drops the whole scene. The
  sample type its layout asks for is already `Float { filterable: false }`, so `textureLoad` is the only read
  and a 1×1 stand-in with a grid count of 0 takes the shader's no-grid way. Sampled textures per fragment
  stage in the lit pipeline: group 2 has four (sun map, fixture atlas, sky, probe texture), group 3 has three
  material arrays — seven, within the downlevel limit of 16. When the texture is refused (too tall for the
  device, a fault while writing it, or the test hook), the frame is drawn with `bounce` off and no sun map
  built for the grids, so it is the picture without bounced light to the pixel, the exposure meter reads no
  grids, and beside the window the grids jobs are refused for the drawing (`Kind::Grids`) so nothing more is
  worked out that nobody can show. The refusal is remembered for the drawing (`forget_scene` starts the next
  one over) and said once, through `take_notice`, in the window's language. `render`'s reply says
  `bounceLight: "fallback"` where it would otherwise say `"done"`. The groups job, the grids job and the
  traces already step within a frame where there are no threads (`Beside::work`, `GroupsJob::step`,
  `GridJob::step`, `parallel` returning in order); `GroupsJob::step` paced its mesh hashing with
  `std::time::Instant`, which traps on `wasm32-unknown-unknown`, and `Refusal`'s pauses did the same — both
  now use `web_time::Instant`.
- **The kitchen by day, measured (phase 41, C6).** `tests/acceptance/phase-41/25` renders the
  kitchen sample by day, lamps off, fixed EV100 13.0, tone map none, 320 × 200: eight patches
  named from the room (west wall between the windows, north wall above the right cabinets,
  island front, base cabinet front, floor tiles, ceiling, island counter top, east wall far
  from the windows) against the path tracer at 128 samples (three seeds, noise 0.25–1.5 %).
  Seven are within 25 % and nearer than today's flat light at each. The island front is held
  at its measured −31.3 % (off: +187.9 %): the probe light at its face agrees with the path
  tracer to +3.6 % at three heights (`illuminance` method probes against method path at
  4096 samples), and the raster front is uniformly about 0.62× the path value across the whole
  face, so the remaining error is the raster's surface term on a near-black front (path mean
  0.017 in display-linear units), not light the grids missed; no factor was turned and no patch
  moved. The catalog was not on this machine (444 commands refused for missing
  `arch3d-samples:` items, so props are absent and those materials draw with the default); both
  renderers loaded the same file in one run. `render` now reports `seconds` (wall time of the
  still; a path still keeps its trace's own), and `26` measures 100 warm frames per house with
  the switch on and off (software renderer, llvmpipe: kitchen median 1065/1046 ms, craftsman
  1703/1673 ms, quotients 1.019 and 1.018 — reported, not failed; the owner measures on the
  reference card) and the grid solve (kitchen 0.19 s, 209 probes, 196 204 rays; craftsman
  0.96 s, 324 probes, 341 408 rays; 8 threads). Render Look's tool gained a **Bounce light**
  keyword (on/off, as Sky and Cutaway have), so the switch can be put on and off from the
  window; `27` and `settle_tests::the_switch_toggled_while_the_grids_are_on_their_way` cover
  night with all lamps on, a house without rooms, an unclosed room, and the switch turned while
  the grids are still on their way.
- **Every wait ends.** All that is still to come to the card is held by one value (`settle::Beside`); another drawing, a failed
  thread and a lost card put an empty one in its place. What a frame lacks is asked for the style it is drawn in
  (`lacks_details`), never remembered from another. An edit takes back the orders nobody has begun (`SceneCache::take_back`). A
  scene that lacks something nobody makes is drawn at once, and a view to which nothing came for two minutes does the rest in one
  go and says so (`Pane3d::watch_loading`). Only time in which frames are drawn counts, and `begin_frame` is called once for each. New state of this kind belongs there, and into the tests that leave a loading scene
  in every way (`every_way_out_of_a_loading_scene_ends`, `every_way_out_of_a_loading_view_ends`).
- **In a browser** there are no threads: the same pieces are made in the frames, 12 ms at a time. One large piece (a model, a
  picture, the tree of a large mesh) can take longer.
- The renderer of the view and its pipelines are made on a thread when the program starts.
- Open: after a change of a storey's height its furniture is made again and is away for a moment. Making it is moving the corners
  of a shared model, so a moved old piece would cost the same; only drawing it by its place on the card, without corners of its
  own in the scene, would be free, and that is another scene format.
- Open: a frame still waits for the graphics card. A house of eight million triangles takes a small card longer than a tenth of a
  second for each new group. The first list of the 2D plan is made in the frame.

## Phase 33 plan

## Phase 33: framing, the count and changes by hand (planned by the operator, 12-29)

- **Changes are data on the object they belong to** (`doc/src/arch/frame_edits.rs`; `edits` on WallFraming, RoomFraming, RoofFraming). A piece is named by its part word and the place it was LAID OUT at; a moved one stores WHERE IT IS PUT, never an offset, so that a new layout leaves it there.
- **They are laid on last** (`arch/src/frame/edits.rs`): the layout never sees them, other parts do not follow a moved piece, and a house without changes makes nothing extra. The nearest piece of the same word within half a spacing takes a change; none there: it sleeps, is reported (`sleeping`, "1 change has no place any more"), and wakes when the piece is back.
- **One set of functions moves them** (`shift`, `reverse`, `split`, `map_points`): whatever shifts opening offsets shifts them too.
- **The count** (`arch/src/frame/count.rs`) is one row for each level, role, size and stock length, with a stable key (`lumber/2x6/16ft`) on which phase 37 hangs waste and prices. The table (`schedule {kind: "framing"}`), `arch.inspect {framing, count}` and IFC agree with the member list.
- **IFC has one IfcMember for each piece**, Tag = its id, equal pieces sharing a shape; Name stays the mesh's name.
- **Room labels** are placed in the order of the rooms; one that would lie over another moves as little as it can, one alone stays where it was.
- Drawing aid: nothing is calculated, and the table, the plans and the exports say so.

## Phase 34 plan

## Phase 34: trusses for gable and shed roofs (planned by the operator, 12-30)

- **Each pair of rafters becomes the top chords of a truss.** The rafters are laid out as before, so a truss stands where they stood and the drawn roof cannot move. What carries the roof past the gables, the fascia and the gable walls stay.
- **Heights rule 27, tried on sections worked out by hand** (wall 0.2 thick, rafters 2x8): the plates and the underside of the bottom chord lie at the ceiling; the heel is the underside of the roof over the outer face of the studs, plus the rafter's upright depth, less the ceiling.

  | Section | Span | Heel | Upright at the bearing | Chord's end |
  |---|---:|---:|---:|---:|
  | 7 m, 6/12, walls 2.7, ceiling 2.4 | 7.106 | 0.529 | 0.235 | whole |
  | 7 m, 6/12, walls 2.4 | 7.106 | 0.229 | none | cut to 23.5 mm |
  | 7 m, 3/12, walls 2.4 | 7.106 | 0.201 | none | cut to 11.8 mm |
  | 4.4 m, 8/12, walls 2.7 | 4.506 | 0.553 | 0.242 | whole |
  | 12 m, 4/12, walls 2.7 and 0.25 thick | 12.056 | 0.526 | 0.243 | whole |

  The rule holds where the ceiling is no higher than the roof's underside at the studs. A ceiling over the eave (a storey and a half) keeps its rafters.
- **All or nothing for one roof.** A roof with a hip, a valley, a dormer, another roof in its way, ceilings at different heights or a skylight wider than the distance between trusses keeps its rafters, and the note says why. Mixing both in one roof would need plates at two heights in one wall.
- **A scissor truss stands on the plates the rafters had**, its bottom chord at half the slope. The drawn vault follows the roof, so the bottom chord hangs under it: the frame shows the truss, the finished room stays as drawn.
- **A truss is one piece**: `Member.truss` names the whole; count, table, IFC and changes by hand go by it. Its webs have ids and cannot be changed alone.
- Kinds by span: king post to 5 m, fink to 10 m, howe to 18 m. Layout rules, not a calculation; every drawing, table and export says so.

## Phase 45: sheets and ready-made rooms

What the overview videos showed, part 3. Checks: `tests/acceptance/phase-45`.

### The legend (A1)

- A legend is a schedule (`ScheduleKind::Legend`), so it is placed, refreshed, undone, put on a sheet and exported like the
  others. `Schedule.view` names the plan view it explains; `None` is the whole plan.
- `cadcraft_arch::legend::rows_in(&Drawing, &Schedule)` makes the rows of every schedule. A legend needs the drawing and not
  only the model, because what a view shows is a matter of layers: they are taken as a sheet takes them, as they were before a
  plan view was opened and then by the view's rules.
- **One symbol, one row.** Devices have a row for each kind (and one more for decorator plates, which are drawn with an extra
  line), lights one for each shape, openings one for each way to be drawn: a fixed, a hung and a sliding window look the same
  in the plan and share `Window`. Stairs have `up` and `down`. The order is fixed.
- **The lines are the plan's own.** The first object of a kind is put into a wall along x and given to the same symbol maker
  the plan uses, so a legend can't differ from the plan, and always lies the same way.
- **Cells with lines.** `TableCell::drawing` (`CellDrawing`, polylines around the origin with a longer side of 1) is drawn in
  place of the cell's text by `render::table`, for the window, plots and the block in a DXF. The text stays and is the
  symbol's code: that is what CSV, and another program that builds the table anew, will show. A DXF table can't hold our
  lines, so the reader draws them again (`swatch::draw_cells`).
- A plan view that a legend shows can't be deleted, and a renamed one takes its legends along. Deleting a level deletes the legends
  of its plan views with them.
- Schedules, legends and lists get a free name by themselves ("Materials 2"). A file with two of one name keeps both: the second is
  renamed when it is opened.
- Not in a legend: outlines of furniture, plants and fixtures, callouts of sections and elevations, the north arrow.

### Material swatches (A2)

- A list of materials is a schedule too (`ScheduleKind::Material`), with `Schedule.room` for one room, `level` for one level.
  `cadcraft_arch::material_rows` finds the surfaces of the shown objects and keeps each material once, tinted ones apart. It
  goes by rooms and not by a camera: what a camera can see depends on what stands in the way, and the list would change with it.
  A wall side is in the list of every room that lies on it, not only of the one at its middle.
- The picture and the average color come from `cadcraft_arch3d::swatch`, which is above `arch` and has the material's
  definition and pictures. Pictures are 96 pixels wide, made once and kept by what they are made of. They are put into the
  drawing's `rasters` under `swatch:<hash>` and never into the file: `CellDrawing::picture` is that name and
  `CellDrawing::fill` the average color, used when the picture isn't there.
- `swatch::draw_cells` fills the cells of legends and swatch lists after a file is read. In a DXF each swatch is a SOLID of the
  average color in the table's block, for programs that only know that.

### Numbered notes on a picture (A3)

- The notes are `ViewNote`s, the ones views have, in `SheetView::notes`. A note's number is its place in that list and is
  stored nowhere, so there can be no gap. `at` runs from 0 to 1 from the lower left corner of the picture. A note with
  `attach` hangs on a corner of what is to be seen of its object, plus `offset`.
- `SheetView::taken` is the camera a picture was made with. `sheet.picture` makes it again with the camera as it is now:
  `cadcraft_arch3d::picture` sends a ray through each free note's place in the old picture and looks where that point is in
  the new one. From the same eye the direction is enough, from another one the ray's hit in the model counts. Notes on
  objects go to the object. A picture from before this phase has no `taken`; it counts as made with the camera as it is.
- **On the layout** a number is one block reference (`CADCRAFT_PICTURE_NOTE`, a disc with an attribute) and the list one
  MTEXT, linked by XDATA (`picture-note`, `picture-list`). `picture_notes::refresh` runs after every command. It brings them
  in line with the notes, and takes over what was done to them by hand: a number that was moved moves its note, a deleted
  one takes it along. The list stays where it is put. A note whose object is gone is red and the list says so.
- A free note whose subject is beside the new picture is marked and keeps, in `offset`, how far beside: a wider picture finds it again.
  The list goes along with the edge of its picture unless somebody has put it elsewhere.
- Between two pictures nothing moves: the picture still shows the object where it was.
- `layout.copy` of a sheet makes a sheet (its own record, number, notes and images), so the copy's notes are live as well.
- Not built: a leader from a number to its subject, changing a note's text or place in the list (delete it and make it anew).

### Furnished rooms (A4)

- `crates/arch/src/room_sets.json` has the sets: a name, a type, the least size, the door they are made for and a list of
  pieces. A piece has a wall, the end `at` is measured from, a distance and, where needed, a size, a turn and the piece it
  stands on. A set is added there and nowhere else. Dimensions and arrangements are ours; the items are the built-in
  library's CC0 ones and our own.
- `cadcraft_arch::room_sets::fit` finds the way in: the largest rectangle in the room along its longest wall, four turns, each
  mirrored or not. It takes the way that leaves out the least. In the way are door swings (always the full width of the
  leaf, on both sides), windows for what is higher than their sill, stairs with 0.8 m before the first step, posts, railings, floor
  lamps and what stands in the room or reaches into it. The ceiling counts where the piece stands: under a slope, over a raised floor,
  under a soffit. Pieces may
  touch each other by 1 cm. A piece that doesn't fit is left out with the reason. Without its main piece a set isn't placed.
  A piece that stands with its back to a wall in the set needs one in the room, cabinets and fixtures a real one: no divider, no glass;
  what hangs needs one that is high enough. `replace` leaves lamps, railings and the machines of the house (heater, furnace, panel).
- `room.furnish` places each piece with its own command (`cabinet`, `fixture`, `countertop`, `library.place`) inside one undo
  step, so counters, moldings, schedules and trade codes work on them.
- `grow` lets a corner cabinet take up the length a wall has more than the least size.
- Open for later: sets of the user's own, saved in the same form.

## Phase 35 plan

## Phase 35: the edit toolbar (planned by the operator, 12-30)

- **One table** (`crates/ui-egui/src/edit_actions`): kind of object, button, command, icon, when it is enabled and why not. The right-click menu, the bar and the tests read it. A button runs a registered command and writes it to the command history; what no command could do got one: `arch.each`, `arch.like`, `arch.next`, `opening.center`, `opening.join`, `opening.unjoin`, `wall.length`, and `fit` for `stair.edit`.
- **The bar lies over the bottom of the pane** and takes no room from it. A bar that made the plan smaller would move the drawing under the pointer at every selection.
- **Many objects, one step**: `arch.each` runs one edit command on each object without `Session::execute`, puts the drawing back at the first refusal and is one undo step. Properties of several objects use it.
- **Doors that touch**: openings keep 0.05 m between their rough openings, so two doors touch when at most 0.10 m lies between those. The double door reaches from outer edge to outer edge and keeps the two it was made of (`Opening.joined`), so that taking it apart gives them back field for field; after a change of its size, or for a double door that was never two, it is halved.
- **Centred in a room** means the middle of the wall's stretch between that room's inner faces, not the middle lines.
- **Cameras** cannot be selected; their buttons show in the 3D pane while a saved camera is the active one and nothing is selected.
- **Copy and mirror** already took walls, openings, rooms and cabinets. New is that they name what they leave out, and why.
- `*VARIES*` is the word the program had for unlike values; Properties of several objects uses it too.

## Phase 36 plan

## Phase 36: the project browser and your own toolbars (planned by the operator, 12-31)

- **One list** (`crates/doc/src/arch/project.rs`): floors, plan views, elevations and sections, cameras, sheets and other layouts, schedules, framing drawings, saved views, each once and with a name of its own ("plan:Level 1", "view:v0"). `project.list` gives it, the tree asks for it in every frame and keeps nothing, and the plan tabs, the camera picker, the layout tabs, the floor control and the old list commands read it too. So nothing has to be told of a change.
- **One name for every kind**: `project.open`, `.rename`, `.delete`, `.order`, `.pin`, `.place` take any item and run the kind's own command inside one undo step. `camera.edit` got `rename`. A saved view cannot be renamed, floors stand in the order of their height.
- **Pins and order are the drawing's** (`ArchModel.project_pins`, the order of the stored lists): they belong to the project, like the sheets. A pinned item stands on top and not again in its group.
- **Pictures** are made by a worker when the pointer rests on an item, and kept until the drawing changes what they show: opening another view, a zoom or a selection changes the stored drawing or the window, not the picture (`same_to_see`). The tree never waits.
- **Buttons**: the menu of an item is phase 35's table `edit_actions` with a file for the project's kinds. `zoom.object` does nothing for views, and `sheet.edit` wants a scale for every view, so Open and Send to Sheet go through `project.open` and `project.place`.
- **Toolbars**: five places (Tool Bar, three Tool Sets tabs, edit toolbar), each with the program's bar and any number of own ones. Only what differs from the program is stored, in the settings file, so someone who changed nothing has no new line there and sees what they saw. Tools that a later version adds turn up on a changed program's bar, never on an own one.
- **A toolbar file** is JSON with one setting to a line; every refusal names the line. A command this version does not have stays at its place, greyed, and is written back as it was.
- The settings file may be 256 KiB (was 64) and is version 5 of the layout, so an older program keeps its own.


## Phase 39: remodelling — existing, to be demolished, new

- **One mark, kept beside the model** (`ArchModel::statuses`, as `paints` is): a sorted map
  from the object's key (`wall/w4`, `opening/o0`, `room/r0` for a deck) to existing, demolish
  or new, left out of the file when empty. `arch.status` takes a list of ids (or `"all"`) and
  one status, checks every id first, and is one undo step; `none` takes the mark away. A
  drawing without marks has no status at all, in `arch.inspect` and in every export.
- **What reads as, not only what is stored**: in a marked drawing an unmarked object reads as
  existing, and an opening without a mark of its own follows its wall. What a command makes
  after the first mark is new (`settle_statuses`, one place after a command), except an opening
  in a demolished or new wall, which follows the wall. Copy, split and paste carry the mark;
  deleting an object drops it.
- **Only these kinds carry a status**: wall, opening, stair, cabinet, fixture, roof, post and
  a deck (a room of type deck). Other rooms and dimensions have none; `arch.status` refuses
  them by name. Demolished objects stop counting everywhere the house as it will be is used
  (areas, rooms, framing, schedules), through the staged model (`stage::at_stage`), and the
  house as built is kept in its own view. `arch.demolition` lists what goes, walls by length
  and face area, the rest by count.
- **Three plan views, drawn from the model each time** (`planview.stages` makes As Built,
  Demolition and New Work): a stage view shows only what reads as at that stage, dashed for
  demolition. The Demolition and New Work legends name their statuses (As Built is the plain
  plan, with no status rows), and the status in the lists reads the same `effective_status`.
- **Exports carry the status in the standard's form**: `Status` as an
  `IfcPropertyEnumeratedValue` of `IfcLabel`s in one `PEnum_ElementStatus`
  `IfcPropertyEnumeration`, written lazily at the first marked set; property sets go out where
  they are asked for, as before phase 39, so an unmarked drawing exports the same bytes.
  glTF and the framing plan colour new work apart, and a demolished wall has no framing.
- **In the window**: Properties shows the Status row for one object and for several at once
  (`*VARIES*` when they do not read alike), and the edit table's Status submenu runs the same
  one `arch.status` call. The row shows what the object reads as, so an opening follows its
  wall until No mark takes its own mark away again.

## Phase 40: house details (B1: shutters)

- **One optional part of an opening** (`Opening::shutters`, `crates/doc/src/arch/shutters.rs`):
  kind (louvred, panelled, board and batten), width (`None` is half the opening's width), material
  and hardware, left out of the file when not set, so a house without shutters saves the same bytes.
  `validate` drops an unusable pair on load with a message, and drops one on a kind that is not a
  window or a door.
- **Where they stand** (`crates/arch/src/shutters.rs`): beside the frame's outer edge (or the
  casing's, or the dressed boards' on the outside face), 5 mm off the outer surface of the covering
  — the wall type's outer face for the part covering the sill, plus any wall trim — and 0.04 m deep.
  Which side is outside comes from the building (`outer_side`), never from the wall's direction.
  `opening.edit` refuses a pair that runs into a neighbour's frame or shutters (naming the neighbour
  and the missing metres), past the wall's end, or on an inside door, a garage door, a projecting
  or shaped-top window, or a curved wall; a new frame beside shutters is refused the same way.
- **Built once, seen everywhere**: `crates/arch3d/src/shutters.rs` makes the leaves (slats, recessed
  panels, boards with battens, hinges and a holdback), the plan symbol draws their footprints, the
  elevation draws them from the 3D, the window schedule has a `shutters` column, and IFC writes one
  `IfcShadingDevice` (`.SHUTTER.`) per leaf with `Pset_ShadingDeviceCommon` (Status, `IsExternal`)
  and a `CADCraft_Shutter` set for kind, material, width and hardware. The status of phase 39
  follows the opening, so shutters on a demolished wall leave with it. Placing or moving an opening
  into a shutter, and a `wall.split` or `arch.wall.stretch` that would leave a shutter without
  wall, is refused naming the shutter and the missing metres.

## Phase 40: house details (B2: window boxes)

- **One optional part of an opening** (`Opening::window_box`, `crates/doc/src/arch/window_box.rs`):
  width (`None` is as wide as the frame), depth and height (0.2 each when not given), material and
  plants (a library item, its symbol key and a count, default 5), left out of the file when not
  set. `validate` drops an unusable box on load with a message, and drops one that is not on a
  window.
- **Where it stands** (`crates/arch/src/window_box.rs`): under the sill on the wall's outside
  face, its back on the outer surface of the covering, its top at the sill's underside (0.02 under
  the sill, or the dressed sill board's bottom). Two brackets under 1.5 m, three over. With
  shutters the box ends where they begin: no wider than the frame. `opening.edit` refuses a box on
  a door, a projecting window, a sill too low for its height, past the wall's end or into a
  neighbour's frame; a `wall.split` or `arch.wall.stretch` that would leave a box without wall is
  refused the same way.
- **Plants belong to the box** (`crates/arch3d/src/window_box.rs`): copies of one library model,
  placed as furnishings would be (same symbol placement, scaled to 0.13 × 0.13 × 0.26, feet 3 cm
  under the rim, inside the box's depth) but owned by the window — not furnishings and not ground
  plants, so they move and go with it. The symbol is shared through the drawing's symbols and
  kept by `drop_unused_symbols` and `leave_out_models` while a box uses it. IFC4 has no class for
  a planter, so IFC writes one `IfcBuildingElementProxy` per box with a `CADCraft_WindowBox` set.
  The plan symbol draws the box's footprint, the elevation draws it from the 3D, and the window
  schedule has a `windowBox` column (`5 × <item>`, or `box`).

## Phase 40: house details (B3: gutters that meet at outside corners)

- **One sweep per chain** (`crates/arch3d/src/roof_trim.rs::push_gutters`): eaves that meet at a
  corner are swept as one chain, turning on the mitre of the next run; a corner that will not
  mitre breaks the chain there only, and the runs on either side keep their other mitres. Inside
  corners are cut on the mitre and do not overlap; eaves at different heights that touch do not
  join, and both ends stay closed.
- **Length along the roof's edge**: the gutter's length is taken on the eave polyline, not on the
  gutter's outer edge (a 10 × 8 hip is 40.8 m, not 41.664 m). The part keeps the name
  `roof-{id}-gutter` in glTF. A roof without gutters writes the same bytes as before; only a
  drawing with gutters changes, and only in the gutter geometry itself.
- No downspout is built in this phase: gutters carry the water to the corner and stop there.

## Phase 40: house details (B4: dormers on gambrel and mansard roofs)

- **The hole comes first** (`crates/arch3d/src/roof_skin.rs`): a roof with a profile can take a
  hole at all, so dormers are cut from the skin before cheeks, valleys and the front are built.
  Dormers meet the main roof piece by piece, so a dormer wholly on the upper slope, on the bend,
  or straddling it keeps one solid roof.
- **Advice is tried by build**: a refusal that names a `wallHeight`, `pitch`, `width` or place
  that would fit tries that value by building before it is said, and rounds to the side that
  fits. Skylights stay refused on bent roofs, in words that name skylights only.

## Phase 40: house details (B5: dormers on arched, curved and flat roofs)

- Curved profiles take the same hole as bent ones, facet by facet; a dormer on a flat roof is a
  shed-fronted box on the parapet line, with no slope to meet. On straight slopes the dormer
  takes its frame (cheek studs and its own header); on curved and flat roofs the frame is not
  claimed. A drawing without a dormer on such a roof keeps every byte.

## Phase 40: house details (B6: corner windows without a post)

- **One geometry function** (`crates/arch/src/corner.rs`): for a window at a corner it says
  where its glass, frame, hole and post end, from the angle and the two thicknesses. 3D, plan,
  frame, probe and IFC all ask it; there is no second copy.
- **The offset follows the corner** (`settle_corners`, run where the other followers run): a
  corner window's offset is worked out from the corner, not stored twice, so a wall move or a
  width change puts both back to the corner, growing away from it. Allowed: an outside corner
  of two straight outside walls of one level, 60° to 135°, no third wall there, both plain flat
  windows, equal sills and head heights within 1 mm, a post of 0 or 0.02–0.3 m. Inside corners,
  bay and bow windows, shutters and window boxes on a corner window are refused.
- **The band only is open**: the wall above and below runs on to the mitre as before; between
  sill and head the two holes meet. With framing on, no stud stands in the corner between sill
  and head, the two headers meet there, and the reply says the corner has no post and nothing
  is calculated. The room keeps its area: rooms come from the wall outlines, not the openings.

## Phase 40: house details (B7: the sample houses, the tools and the guide)

- **Samples**: the modern house joins its two ground-floor windows at `[14, 0]` with
  `opening.corner` (glass to glass, no post); the craftsman house puts a window box under each
  of its two `w0` windows. Only the two houses' digests in `tests/fixtures/phase-38` were
  written anew, after the old scripts were proved to give the old digests; the photoreal
  pictures under `samples/renders` are the owner's and were not touched.
- **Tools in one place**: `crates/ui-egui/src/palettes/detail_fields.rs` holds the Properties
  rows of shutters, window boxes, dormers and corner windows (the shutter, box and dormer rows
  moved out of `arch_fields.rs`); the edit table (`edit_actions`) holds the rows that act on a
  selection — shutters and window box on a window, the corner join and take-apart on a window,
  gutters and the dormer tools on a roof, edit and delete on a dormer. The selection menu reads
  the table; the edit bar still draws its own fixed buttons in this copy, so a row is proved by
  the menu and by the table's tests, not by the bar. New icons: `ArchShutter`, `ArchWindowBox`,
  `ArchCorner`, `ArchGutter`.
- **Guide**: section 48 makes each detail once, by mouse — shutters and a window box in
  Properties, a corner join from the selection menu, a dormer from the tool set, gutters on a
  roof in Properties — and its steps run in the guide test.
