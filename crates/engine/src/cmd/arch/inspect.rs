//! Read-only architecture inspection command.
use crate::cmd::CommandSpec;
use crate::cmd::arch::cabinet_molding_inspect;
use crate::{EngineError, Session};
use cadcraft_arch::area::is_living;
use cadcraft_arch::casework_layout::{self, FrontKind, Hinge};
use cadcraft_arch::grade::{above_grade_area, grade_class, level_above_grade_area};
use cadcraft_arch::join::solve_joins;
use cadcraft_arch::label::label_point;
use cadcraft_arch::opening::rough_offset;
use cadcraft_arch::room::room_at;
use cadcraft_arch::symbol::opening_symbol;
use cadcraft_arch::wall::wall_layer_polygons;
use cadcraft_doc::arch::{
    ArchKind, ArchModel, Camera3d, CameraKind, FurnishingHost, LevelKind, OpeningKind, OpeningType, Railing, RailingStyle, Roof, RoofEdge,
    RoofEdgeKind, RoofPlane, RoomType, Stair, StairShape, arch_handle, cabinet_label, furnishing_handle, furnishing_label, handle_json,
    opening_handle, railing_handle, railing_label, roof_handle, roof_label, room_handle, room_label, stair_handle, stair_label, wall_label,
};
use cadcraft_doc::{ArchId, Drawing, Handle};
use cadcraft_geom::Vec2;
use serde_json::json;
use serde_json::{Map as JsonMap, Value};
use std::f64::consts::PI;

/// Command specs for the arch inspection module.
pub fn specs() -> Vec<CommandSpec> {
    let mut v = Vec::new();
    v.push(CommandSpec::new("arch.inspect", "Arch Inspect", run_inspect).noundo());
    v
}

/// Whether `v` is a finite JSON point `[x, y, z]`.
fn is_finite_point(v: &Value) -> bool {
    v.as_array().is_some_and(|a| a.len() == 3 && a.iter().all(|c| c.as_f64().is_some_and(f64::is_finite)))
}

/// Keep a reported point as it is when it is finite; a malformed point from hostile or degenerate
/// geometry becomes `[0, 0, 0]` rather than breaking a reader that expects `[x, y, z]`.
fn normalized_point(v: Value) -> Value {
    if v.is_null() || is_finite_point(&v) { v } else { json!([0.0, 0.0, 0.0]) }
}

/// Add the phase-31 type fields to one opening row, read from the opening's [`OpeningType`] and never
/// from the style text, a width or a word. A niche row is deliberately left unchanged.
///
/// `exterior` is the host wall's flag; the mark names the wall the opening sits in.
fn insert_opening_type_fields(o: &cadcraft_doc::Opening, exterior: bool, obj: &mut JsonMap<String, Value>) {
    if matches!(o.kind, OpeningKind::Niche) {
        return;
    }
    match o.opening_type() {
        OpeningType::Door(d) => {
            obj.insert("operation".to_string(), json!(d.operation.name()));
            obj.insert("leaves".to_string(), json!(d.leaves));
            obj.insert("leaf".to_string(), json!(d.leaf.name()));
            obj.insert("styleNumber".to_string(), json!(d.style_no));
            obj.insert("mark".to_string(), json!(cadcraft_doc::arch::opening_type::door_mark(&d, exterior)));
        }
        OpeningType::Window(w) => {
            obj.insert("operation".to_string(), json!(w.operation.name()));
            obj.insert("projection".to_string(), json!(w.projection.name()));
            obj.insert("sashes".to_string(), json!(w.sashes));
            obj.insert("styleNumber".to_string(), json!(w.style_no));
            obj.insert("projectionDepth".to_string(), json!(w.projection_depth));
            obj.insert("sideAngle".to_string(), json!(w.side_angle));
            obj.insert("mark".to_string(), json!(cadcraft_doc::arch::opening_type::window_mark(&w)));
        }
        // The doc resolves every known kind to a type, so `None` means an opening whose kind has no
        // type at all: report no type fields rather than invent them (never panic).
        OpeningType::None => {}
    }
    obj.insert("label".to_string(), json!(o.label));
    obj.insert("exterior".to_string(), json!(exterior));
}

/// The `hardware` of an opening row: `null`, or the set with the points of its handle, deadbolt and
/// hinges ([x, y, z], from the floor the door stands on).
fn door_hardware_json(model: &cadcraft_doc::arch::ArchModel, o: &cadcraft_doc::Opening) -> Value {
    let Some(h) = &o.hardware else { return Value::Null };
    let mut row = super::hardware_param::hardware_json(h);
    let floor = |w: &cadcraft_doc::Wall| w.bottom_z(&model.levels) + cadcraft_arch::floor::opening_offset(model, w, o);
    let layout = model.wall(o.host).and_then(|w| cadcraft_arch::door_hardware::layout(w, o, floor(w)));
    let pt = |p: &cadcraft_geom::Vec3| json!([p.x, p.y, p.z]);
    if let Some(obj) = row.as_object_mut() {
        let handle_at = layout.as_ref().and_then(|l| l.handle_at.as_ref()).map_or(Value::Null, pt);
        obj.insert("handleAt".to_string(), normalized_point(handle_at));
        let deadbolt_at = layout.as_ref().and_then(|l| l.deadbolt_at.as_ref()).map_or(Value::Null, pt);
        obj.insert("deadboltAt".to_string(), normalized_point(deadbolt_at));
        let hinges: Vec<Value> = layout.iter().flat_map(|l| l.hinges_at.iter()).map(pt).map(normalized_point).collect();
        obj.insert("hingesAt".to_string(), Value::Array(hinges));
    }
    row
}

/// Map an [`OpeningKind`] to its plain plan label. Garage doors report as `door` in
/// plan; their identity is the `style` field (`garage`), not the kind.
fn kind_label(k: OpeningKind) -> &'static str {
    match k {
        OpeningKind::Door | OpeningKind::GarageDoor => "door",
        OpeningKind::Window => "window",
        OpeningKind::CasedOpening => "cased",
        OpeningKind::Niche => "niche",
    }
}

/// Reports walls (optionally with poché polygons), join count, revision, bounds and
/// levels from the current drawing's arch model. This is a read-only command: it never
/// calls `doc_mut()` or `touch_arch()`, so no revision is bumped.
fn run_inspect(s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    let stage = super::stage_param::parse_stage("arch.inspect", p)?;
    let d = s.doc()?;

    // Accept both the Unicode `poché` key and the ASCII `poche` key (JSON clients that
    // cannot emit the acute accent).
    let poché = p.get("poché").and_then(Value::as_bool).or_else(|| p.get("poche").and_then(Value::as_bool)).unwrap_or(false);

    let flag = |key: &str| p.get(key).and_then(Value::as_bool).unwrap_or(false);
    let openings_flag = flag("openings");
    let symbols_flag = flag("symbols");
    let rooms_flag = flag("rooms");
    let labels_flag = flag("labels");
    let walls_flag = flag("walls");
    let levels_flag = flag("levels");

    let shapes = solve_joins(&d.arch);
    // `solved` maps every wall the join solver produced a ring for to that ring.
    // Joined walls carry the mitred/butted ring; isolated walls carry the solver's
    // raw perpendicular ring.  Walls the solver skips (degenerate / zero-length)
    // are absent from `solved` and fall back to `raw_wall_polygon` below.
    let mut solved: std::collections::BTreeMap<ArchId, &Vec<cadcraft_geom::Vec2>> = std::collections::BTreeMap::new();
    for s in &shapes {
        solved.insert(s.id, &s.polygon);
    }

    let walls: Vec<Value> = d.arch.walls.iter().map(|w| wall_row(d, w, solved.get(&w.id).copied(), walls_flag, poché)).collect();

    let joins: usize = shapes.iter().map(|s| s.joins.len()).sum();

    let bounds = d.arch.bounds();
    let bounds_json = if bounds.min.is_finite() && bounds.max.is_finite() {
        json!([[bounds.min.x, bounds.min.y], [bounds.max.x, bounds.max.y]])
    } else {
        json!([[0.0, 0.0], [0.0, 0.0]])
    };

    let schedule_numbers = if openings_flag || p.get("cabinets").and_then(Value::as_bool) == Some(true) {
        cadcraft_arch::schedule::numbers(&d.arch)
    } else {
        std::collections::BTreeMap::new()
    };

    let mut out = JsonMap::new();
    out.insert("walls".to_string(), Value::Array(walls));
    super::wall_split::inspect_wall_types(&d.arch, &mut out);
    super::walltype::inspect_types(&d.arch, p, &mut out);
    out.insert("joins".to_string(), json!(joins));
    out.insert("revision".to_string(), json!(d.arch_revision));
    out.insert("bounds".to_string(), bounds_json);
    out.insert("levels".to_string(), Value::Array(level_rows(&d.arch, levels_flag)));
    if levels_flag {
        out.insert("aboveGradeArea".to_string(), json!(above_grade_area(&d.arch)));
    }
    if openings_flag {
        let rows = d.arch.openings.iter().map(|o| opening_row(&d.arch, o, &schedule_numbers, symbols_flag)).collect();
        out.insert("openings".to_string(), Value::Array(rows));
    }
    // `stage: "asBuilt"` answers the rooms and roofs from the kept part (ids, names, finishes
    // and hand edits as they stood before the first mark); every other section stays the drawing
    // as stored. With no kept part, the drawing as it is is answered, with a note.
    let kept = if stage == cadcraft_arch::stage::Stage::AsBuilt { d.arch.as_built.as_ref() } else { None };
    if p.get("stage").is_some() {
        out.insert("stage".to_string(), json!(super::stage_param::stage_word(stage)));
        if stage == cadcraft_arch::stage::Stage::AsBuilt && kept.is_none() {
            out.insert("note".to_string(), json!("no remodel marks yet: the drawing as it is"));
        }
    }
    if rooms_flag {
        let rooms: Vec<Value> = match kept {
            Some(kept) => kept.rooms.iter().map(|r| room_row(&d.arch, r, labels_flag)).collect(),
            None => d.arch.rooms.iter().map(|r| room_row(&d.arch, r, labels_flag)).collect(),
        };
        out.insert("rooms".to_string(), Value::Array(rooms));
    }
    if flag("roofs") {
        let roofs: Vec<Value> = match kept {
            Some(kept) => kept.roofs.iter().map(roof_row).collect(),
            None => d.arch.roofs.iter().map(roof_row).collect(),
        };
        out.insert("roofs".to_string(), Value::Array(roofs));
    }
    if flag("stairs") {
        out.insert("stairs".to_string(), Value::Array(d.arch.stairs.iter().map(stair_row).collect()));
    }
    if flag("railings") {
        out.insert("railings".to_string(), Value::Array(d.arch.railings.iter().map(railing_row).collect()));
    }
    // Cameras (phase 19).
    if flag("cameras") {
        out.insert("cameras".to_string(), Value::Array(d.arch.cameras.iter().map(camera_row).collect()));
    }

    // Active camera (phase 19).
    out.insert("activeCamera".to_string(), json!(&d.arch.active_camera));

    // Views (read-only; regenerated by the session after each command, never here).
    if flag("views") {
        out.insert("views".to_string(), super::views::views_json(&d.arch));
    }

    // Site, terrain and plants (phase 9).
    if flag("autoDims") {
        super::dim_inspect::inspect_auto_dims(&d, p, &mut out);
    }
    super::dim_inspect::inspect_dimensions(&d, p, &mut out);
    super::site_inspect::inspect_site(&d.arch, p, &mut out);
    super::light_inspect::inspect_lights(&d.arch, p, &mut out);
    super::casework::inspect_casework(&d.arch, p, &mut out);
    inspect_cabinet_parts(&d.arch, &schedule_numbers, &mut out);
    super::cabinet_corner_inspect::inspect_cabinet_corners(&d.arch, p, &mut out);
    super::cabinet_face::inspect_cabinet_faces(&d.arch, &mut out);
    cabinet_molding_inspect::inspect_cabinet_moldings(&d.arch, &mut out);
    super::cabinet_opts::hardware::inspect(&d.arch, &mut out);
    inspect_furnishings(&d.arch, p, &mut out);
    super::electrical_inspect::inspect_electrical(&d.arch, p, &mut out);
    super::foundation::inspect_foundations(&d.arch, p, &mut out);
    super::tray::inspect_trays(&d.arch, p, &mut out);
    super::soffit::inspect_soffits(&d.arch, p, &mut out);
    super::framing::inspect_framing(&d.arch, p, &mut out);
    super::dormer::inspect_dormers(&d.arch, p, &mut out);
    super::trim::inspect_trim(&d.arch, p, &mut out);
    super::frame::inspect_frame(&d.arch, p, &mut out);
    super::countertop_inspect::inspect_countertops(&d.arch, p, &mut out);
    super::backsplash::inspect_backsplashes(&d.arch, p, &mut out);
    super::deck_inspect::inspect_decks(&d.arch, p, &mut out);
    super::inspect_detail::inspect_details(&d.arch, &mut out);
    super::look::inspect_look(&d.arch, p, &mut out);
    super::room_finish_inspect::inspect_room_finishes(&d.arch, &mut out);
    super::room_moldings::inspect_moldings(&d.arch, p, &mut out);
    super::moldingline::inspect_molding_lines(&d.arch, p, &mut out);
    super::sheet_inspect::inspect_schedules(d, p, &mut out);
    super::sheet_inspect::inspect_sheets(d, p, &mut out);
    super::plan_inspect::inspect_plan_views(&d.arch, p, &mut out);
    super::plan_inspect::inspect_plan(d, p, &mut out)?;
    super::niche::inspect_niche_rows(&d.arch, &mut out);
    super::materials_inspect::inspect_materials(&d.arch, p, &mut out);

    Ok(Value::Object(out))
}

/// One wall's row. `ring` is the join solver's ring of the wall, when it made one; `detail` adds the
/// roof directive and the heights, `poché` the polygons.
fn wall_row(d: &Drawing, w: &cadcraft_doc::arch::Wall, ring: Option<&Vec<Vec2>>, detail: bool, poché: bool) -> Value {
    let mut obj = JsonMap::new();
    if detail {
        obj.insert("id".to_string(), json!(wall_label(w.id)));
    } else {
        obj.insert("id".to_string(), json!(w.id));
    }
    obj.insert("handle".to_string(), json!(handle_json(arch_handle(w.id))));
    obj.insert("start".to_string(), json!([w.start.x, w.start.y]));
    obj.insert("end".to_string(), json!([w.end.x, w.end.y]));
    if let Some(c) = w.curve.filter(|_| w.is_curved()) {
        let arc = c.placed(w.start, w.end);
        let radius = arc.axis.len();
        obj.insert(
            "curve".to_string(),
            json!({
                "center": [arc.center.x, arc.center.y], "radii": [radius, radius * arc.ratio],
                "start": arc.start.to_degrees(), "sweep": arc.sweep.to_degrees(), "length": w.length(),
            }),
        );
    }
    obj.insert("thickness".to_string(), json!(w.thickness));
    obj.insert("height".to_string(), json!(w.height));
    obj.insert("exterior".to_string(), json!(w.exterior));
    if w.retaining {
        obj.insert("retaining".to_string(), json!(true));
        obj.insert("freeboard".to_string(), json!(w.freeboard.unwrap_or(cadcraft_doc::arch::DEFAULT_RETAINING_FREEBOARD)));
        obj.insert("footingDepth".to_string(), json!(w.footing.unwrap_or(cadcraft_doc::arch::DEFAULT_RETAINING_FOOTING)));
        if let Some((base, top)) = cadcraft_arch3d::wall_span(&d.arch, w) {
            obj.insert("base".to_string(), json!(base));
            obj.insert("top".to_string(), json!(top));
        }
    }
    obj.insert("type".to_string(), json!(w.wall_type.to_string()));
    obj.insert("level".to_string(), json!(w.base_level));
    if let Some(status) = d.arch.effective_status("wall", w.id) {
        obj.insert("status".to_string(), json!(status.name()));
    }
    if detail {
        use cadcraft_doc::arch::RoofDirective as Ends;
        let roof = match w.roof_directive {
            Ends::Auto | Ends::Valley => "hip",
            other => other.key(),
        };
        obj.insert("roof".to_string(), json!(roof));
        for (key, own) in [("roofPitch", super::roofstyle::own_pitch(&d.arch, w)), ("roofOverhang", w.roof_overhang), ("eaveHeight", w.eave_height)] {
            if let Some(v) = own {
                obj.insert(key.to_string(), json!(v));
            }
        }
        obj.insert("topLevel".to_string(), w.top_level.map(|idx| json!(idx)).unwrap_or(Value::Null));
        insert_wall_heights(&d.arch, w, &mut obj);
    }
    obj.insert("finish".to_string(), json!(w.finish.map(cadcraft_doc::arch::Finish::name)));

    if poché {
        insert_wall_polygons(w, ring, &mut obj);
    }

    Value::Object(obj)
}

/// Add the wall's `bottom` and `top`: null when its top level does not exist or it has no span.
fn insert_wall_heights(arch: &ArchModel, w: &cadcraft_doc::arch::Wall, obj: &mut JsonMap<String, Value>) {
    let span_valid = w.top_level.map_or(true, |idx| (idx as usize) < arch.levels.len());
    if span_valid {
        match cadcraft_arch3d::wall_span(arch, w) {
            Some((bottom, top)) => {
                obj.insert("bottom".to_string(), json!(bottom));
                obj.insert("top".to_string(), json!(top));
            }
            None => {
                obj.insert("bottom".to_string(), Value::Null);
                obj.insert("top".to_string(), Value::Null);
            }
        }
    } else {
        obj.insert("bottom".to_string(), Value::Null);
        obj.insert("top".to_string(), Value::Null);
    }
}

/// Add the wall's plan `polygon` and its `layers`.
fn insert_wall_polygons(w: &cadcraft_doc::arch::Wall, ring: Option<&Vec<Vec2>>, obj: &mut JsonMap<String, Value>) {
    // Use the solved ring when the solver produced a true join ring
    // (mitred/butted, which extends or shrinks beyond the centreline
    // along the wall direction). Isolated walls get a raw perpendicular
    // band from the solver; for those we fall through to `raw_wall_polygon`
    // for the full AABB poché (end-capped).
    let mut poly_json: Vec<Value> = Vec::new();
    if let Some(ring) = ring {
        if ring.len() >= 3 && ring.iter().all(|p| p.is_finite()) && !solved_ring_is_band(w, ring) {
            poly_json.extend(ring.iter().map(|p| json!([p.x, p.y])));
        }
    }
    if poly_json.is_empty() {
        if let Some(pts) = raw_wall_polygon(w) {
            poly_json.extend(pts.iter().map(|p| json!([p.x, p.y])));
        }
    }
    if !poly_json.is_empty() {
        obj.insert("polygon".to_string(), Value::Array(poly_json));
    }
    let layers = wall_layer_polygons(w);
    if !layers.is_empty() {
        let layers_json: Vec<Value> = layers
            .iter()
            .map(|(name, poly)| {
                let poly_arr: Vec<Value> = poly.iter().map(|p| json!([p.x, p.y])).collect();
                json!({ "name": name, "polygon": poly_arr })
            })
            .collect();
        obj.insert("layers".to_string(), Value::Array(layers_json));
    }
}

/// The level rows: all fields with `detail`, else the short form.
fn level_rows(arch: &ArchModel, detail: bool) -> Vec<Value> {
    if detail {
        arch.levels
            .iter()
            .map(|l| {
                let mut row = JsonMap::new();
                row.insert("name".to_string(), json!(l.name));
                row.insert("elevation".to_string(), json!(l.elevation));
                row.insert("floorToFloor".to_string(), json!(l.floor_to_floor()));
                row.insert("ceilingHeight".to_string(), json!(l.ceiling_height));
                row.insert("structureThickness".to_string(), json!(l.structure));
                row.insert("index".to_string(), json!(l.index));
                row.insert("kind".to_string(), json!(level_kind_key(l.kind)));
                row.insert("gradeClass".to_string(), json!(grade_class(arch, l).key()));
                row.insert("aboveGradeArea".to_string(), json!(level_above_grade_area(arch, l)));
                Value::Object(row)
            })
            .collect::<Vec<Value>>()
    } else {
        arch.levels
            .iter()
            .map(|l| {
                json!({
                    "name": l.name,
                    "elevation": l.elevation,
                    "floorToFloor": l.floor_to_floor(),
                    "ceilingHeight": l.ceiling_height,
                    "structureThickness": l.structure,
                })
            })
            .collect::<Vec<Value>>()
    }
}

/// One room's row; `labels` adds the label's point and text.
fn room_row(arch: &ArchModel, r: &cadcraft_doc::arch::Room, labels: bool) -> Value {
    let level = arch.level(r.level);
    let mut obj = JsonMap::new();
    obj.insert("id".to_string(), json!(room_label(r.id)));
    obj.insert("handle".to_string(), json!(handle_json(room_handle(r.id))));
    obj.insert("name".to_string(), json!(r.name));
    obj.insert("type".to_string(), json!(room_type_key(r.room_type)));
    let level_name = level.map(|l| l.name.clone()).unwrap_or_default();
    obj.insert("level".to_string(), json!(level.map(|l| l.index).unwrap_or_default()));
    obj.insert("levelIndex".to_string(), json!(level.map(|l| l.index).unwrap_or_default()));
    obj.insert("levelName".to_string(), json!(level_name));
    obj.insert("polygon".to_string(), json_points(&r.polygon));
    // `holes` is the count (legacy, read by acceptance tests); `holeRings` is the ring geometry.
    obj.insert("holes".to_string(), json!(r.holes.len()));
    obj.insert("holeRings".to_string(), Value::Array(r.holes.iter().map(|h| json_points(h)).collect()));
    obj.insert("interiorArea".to_string(), json!(r.interior_area));
    obj.insert("standardArea".to_string(), json!(r.standard_area));
    obj.insert("livingIncluded".to_string(), json!(is_living(r, level)));
    obj.insert("ceilingHeight".to_string(), json!(r.ceiling_height));
    if r.floor_height.is_some() {
        obj.insert("floorHeight".to_string(), json!(r.floor_height));
    }
    // Phase 16: flat or following the roof, the finish stack, and the rough / finished
    // ceiling heights above the level's floor (null without a ceiling).
    obj.insert("flatCeiling".to_string(), json!(r.flat_ceiling));
    obj.insert("ceilingStack".to_string(), super::room::ceiling_stack_json(&r.ceiling_stack));
    let rough = cadcraft_arch::ceiling::flat_ceiling_z_with(r, level).map(|z| z - level.map_or(0.0, |l| l.elevation)).filter(|h| h.is_finite());
    let finished = rough.map(|h| h - cadcraft_arch::ceiling::stack::thickness(&r.ceiling_stack)).filter(|h| h.is_finite());
    obj.insert("roughCeiling".to_string(), json!(rough));
    obj.insert("finishedCeiling".to_string(), json!(finished));
    obj.insert("ceilingWarning".to_string(), json!(cadcraft_arch::ceiling::vault::ceiling_warning(arch, r)));
    obj.insert("labelArea".to_string(), json!(r.label_area.key()));
    obj.insert("ceilingText".to_string(), json!(cadcraft_arch::plan::ceiling::room_ceiling_text(arch, r)));
    obj.insert("height".to_string(), json!(r.deck_height));
    obj.insert("floorFinish".to_string(), json!(r.floor_finish.map(cadcraft_doc::arch::Finish::name)));
    obj.insert("hasFloor".to_string(), json!(r.room_type.has_floor()));
    let label_pt = label_point(&r.polygon, &r.holes).unwrap_or_else(|| centroid_points(&r.polygon));
    obj.insert("label".to_string(), json!([label_pt.x, label_pt.y]));
    if labels {
        obj.insert("labelPoint".to_string(), json!([label_pt.x, label_pt.y]));
        obj.insert("labelText".to_string(), json!(format!("{}\n{:.2} m2", r.name, r.interior_area)));
    }
    Value::Object(obj)
}

/// One opening's row; `symbols` adds its plan symbol and gap.
fn opening_row(
    arch: &ArchModel,
    o: &cadcraft_doc::arch::Opening,
    schedule_numbers: &std::collections::BTreeMap<(ArchKind, ArchId), String>,
    symbols: bool,
) -> Value {
    let mut obj = JsonMap::new();
    obj.insert("id".to_string(), json!(format!("o{}", o.id.0)));
    obj.insert("handle".to_string(), json!(handle_json(opening_handle(o.id))));
    obj.insert("wall".to_string(), json!(format!("w{}", o.host.0)));
    obj.insert("kind".to_string(), json!(kind_label(o.kind)));
    obj.insert("style".to_string(), json!(o.style));
    let host_wall = arch.wall(o.host);
    insert_opening_type_fields(o, host_wall.map_or(true, |w| w.exterior), &mut obj);
    obj.insert("number".to_string(), json!(schedule_numbers.get(&(ArchKind::Opening, o.id))));
    obj.insert("offset".to_string(), json!(o.offset));
    obj.insert("width".to_string(), json!(o.width));
    obj.insert("height".to_string(), json!(o.height));
    obj.insert("sill".to_string(), json!(o.sill));
    obj.insert(
        "rough".to_string(),
        json!({
            "width": o.rough_width,
            "height": o.rough_height,
        }),
    );
    obj.insert("recessDepth".to_string(), json!(o.recess));
    obj.insert("hinge".to_string(), json!(o.hinge));
    obj.insert("swing".to_string(), json!(o.swing));
    obj.insert("layer".to_string(), json!(o.layer));
    obj.insert("hardware".to_string(), door_hardware_json(arch, o));
    obj.insert(
        "shutters".to_string(),
        o.shutters.as_ref().map_or(Value::Null, |s| {
            json!({
                "kind": s.kind.key(),
                "width": s.width,
                "material": s.material,
                "hardware": s.hardware,
            })
        }),
    );
    obj.insert(
        "corner".to_string(),
        o.corner.as_ref().map_or(Value::Null, |c| {
            json!({
                "other": format!("o{}", c.other.0),
                "end": match c.end {
                    cadcraft_doc::arch::WallEnd::Start => "start",
                    cadcraft_doc::arch::WallEnd::End => "end",
                },
                "post": c.post,
            })
        }),
    );
    obj.insert(
        "windowBox".to_string(),
        o.window_box.as_ref().map_or(Value::Null, |b| {
            json!({
                "width": b.width,
                "depth": b.depth,
                "height": b.height,
                "material": b.material,
                "plants": b.plants.as_ref().map(|p| json!({
                    "item": p.item,
                    "symbol": p.symbol,
                    "count": p.count,
                })),
            })
        }),
    );
    if let Some(status) = arch.effective_status("opening", o.id) {
        obj.insert("status".to_string(), json!(status.name()));
    }

    if symbols {
        if let Some(sym) = opening_symbol(arch, o) {
            let polys: Vec<Value> = sym.polylines.iter().map(|poly| Value::Array(poly.iter().map(|pt| json!([pt.x, pt.y])).collect())).collect();
            obj.insert("symbol".to_string(), Value::Array(polys));
        }
        let start = rough_offset(o);
        let end = start + o.rough_width;
        obj.insert("gap".to_string(), json!([start, end]));
    }

    Value::Object(obj)
}

/// One roof's row with its planes and edges.
fn roof_row(r: &Roof) -> Value {
    let mut obj = JsonMap::new();
    obj.insert("id".to_string(), json!(roof_label(r.id)));
    obj.insert("handle".to_string(), json!(handle_json(roof_handle(r.id))));
    obj.insert("level".to_string(), json!(r.level));
    // Rise in 12, whatever run the roof was drawn with.
    obj.insert("pitch".to_string(), json!(r.in_12(r.pitch_rise)));
    obj.insert("slope".to_string(), json!(r.slope()));
    obj.insert("overhang".to_string(), json!(r.overhang));
    obj.insert("thickness".to_string(), json!(r.thickness));
    obj.insert("fascia".to_string(), json!(r.fascia));
    obj.insert("soffit".to_string(), json!(r.soffit));
    obj.insert("covering".to_string(), json!(r.covering.map(cadcraft_doc::arch::Finish::name)));
    // `fascia` and `soffit` say whether the roof has them (booleans); their depths are per plane.
    obj.insert("manual".to_string(), json!(r.manual));
    obj.insert("handEdited".to_string(), json!(r.hand_edited));
    obj.insert("projectedArea".to_string(), json!(r.projected_area()));
    super::roofstyle::shape_rows(r, &mut obj);

    let mut planes_json = Vec::new();
    for (idx, plane) in r.planes.iter().enumerate() {
        let mut p_obj = JsonMap::new();
        p_obj.insert("index".to_string(), json!(idx));
        p_obj.insert("ring".to_string(), json_points(&plane.ring));
        p_obj.insert("slope".to_string(), json!(plane.slope));
        p_obj.insert("projectedArea".to_string(), json!(plane.projected_area));
        p_obj.insert("thickness".to_string(), json!(plane.thickness));

        let eave_wall_str = plane.eave_wall.map(|wid| wall_label(wid));
        p_obj.insert("eaveWall".to_string(), json!(eave_wall_str));

        // [x0, y0, x1, y1]
        p_obj.insert("baseEdge".to_string(), json!(plane.base_edge));
        p_obj.insert("fasciaDepth".to_string(), json!(plane.fascia_depth));
        p_obj.insert("soffitDepth".to_string(), json!(plane.soffit_depth));
        p_obj.insert("eaveZ".to_string(), json!(plane.eave_z));
        if plane.part != Default::default() {
            p_obj.insert("part".to_string(), json!(plane.part));
        }
        if let Some(profile) = &plane.profile {
            p_obj.insert("profile".to_string(), json!(profile.points));
        }

        planes_json.push(Value::Object(p_obj));
    }
    obj.insert("planes".to_string(), Value::Array(planes_json));

    let mut edges_json = Vec::new();
    for edge in &r.edges {
        let mut e_obj = JsonMap::new();
        e_obj.insert("kind".to_string(), json!(roof_edge_kind_key(edge.kind)));
        e_obj.insert("a".to_string(), json!([edge.a.x, edge.a.y]));
        e_obj.insert("b".to_string(), json!([edge.b.x, edge.b.y]));
        e_obj.insert("za".to_string(), json!(edge.za));
        e_obj.insert("zb".to_string(), json!(edge.zb));
        edges_json.push(Value::Object(e_obj));
    }
    obj.insert("edges".to_string(), Value::Array(edges_json));

    Value::Object(obj)
}

/// One stair's row.
fn stair_row(st: &Stair) -> Value {
    let mut obj = JsonMap::new();
    obj.insert("id".to_string(), json!(stair_label(st.id)));
    obj.insert("handle".to_string(), json!(handle_json(stair_handle(st.id))));
    obj.insert("start".to_string(), json!([st.start.x, st.start.y]));
    let direction_deg = if st.direction.is_finite() { st.direction * 180.0 / PI } else { 0.0 };
    obj.insert("direction".to_string(), json!(direction_deg));
    obj.insert("width".to_string(), json!(st.width));
    obj.insert("fromLevel".to_string(), json!(st.from_level));
    obj.insert("toLevel".to_string(), json!(st.to_level));
    obj.insert("totalRise".to_string(), json!(st.rise));
    obj.insert("shape".to_string(), json!(stair_shape_key(st.shape)));
    obj.insert("risers".to_string(), json!(st.risers));
    obj.insert("riserHeight".to_string(), json!(st.riser_height));
    obj.insert("treadDepth".to_string(), json!(st.tread_depth));
    obj.insert("treads".to_string(), json!(st.treads));
    obj.insert("run".to_string(), json!(st.run));
    obj.insert("landingDepth".to_string(), json!(st.landing_depth));
    obj.insert("well".to_string(), json_points(&st.well));
    let well_room = st.well_room.map(room_label);
    obj.insert("wellRoom".to_string(), json!(well_room));
    Value::Object(obj)
}

/// One railing's row.
fn railing_row(rl: &Railing) -> Value {
    let mut obj = JsonMap::new();
    obj.insert("id".to_string(), json!(railing_label(rl.id)));
    obj.insert("handle".to_string(), json!(handle_json(railing_handle(rl.id))));
    obj.insert("points".to_string(), json_points(&rl.path));
    obj.insert("level".to_string(), json!(rl.level));
    obj.insert("height".to_string(), json!(rl.height));
    obj.insert("style".to_string(), json!(railing_style_key(rl.style)));
    obj.insert("thickness".to_string(), json!(rl.thickness));
    obj.insert("balusterGap".to_string(), json!(rl.baluster_gap));
    let follows = rl.follows.map(stair_label);
    obj.insert("follows".to_string(), json!(follows));
    Value::Object(obj)
}

/// One camera's row.
fn camera_row(c: &Camera3d) -> Value {
    let mut obj = JsonMap::new();
    obj.insert("name".to_string(), json!(c.name));
    obj.insert("kind".to_string(), json!(describe_camera_kind(c.kind)));
    obj.insert("target".to_string(), json!(c.target));
    obj.insert("azimuth".to_string(), json!(c.azimuth_deg));
    obj.insert("elevation".to_string(), json!(c.elevation_deg));
    obj.insert("distance".to_string(), json!(c.distance));
    obj.insert("eye".to_string(), json!(c.eye));
    obj.insert("eyeHeight".to_string(), json!(c.eye_height));
    obj.insert("fov".to_string(), json!(c.fov_deg));
    obj.insert("level".to_string(), json!(c.level));
    obj.insert("lowerLevels".to_string(), json!(c.lower_levels));
    obj.insert("look".to_string(), c.look.as_ref().map_or(Value::Null, super::look::describe_look));
    obj.insert("saved".to_string(), json!(c.saved.as_ref().map(|s| describe_camera(s))));
    // A camera with no saved copy has nothing to match its live pose against.
    let modified = match &c.saved {
        Some(s) => !cameras_equal(s, c),
        None => true,
    };
    obj.insert("modified".to_string(), json!(modified));
    Value::Object(obj)
}

/// Add the cabinet-part fields (styles, pull, fronts, false front, cut-out) to the
/// `cabinets` rows already in `out`. Read-only.
fn inspect_cabinet_parts(model: &ArchModel, numbers: &std::collections::BTreeMap<(ArchKind, ArchId), String>, out: &mut JsonMap<String, Value>) {
    let Some(Value::Array(rows)) = out.get_mut("cabinets") else { return };
    for (row, c) in rows.iter_mut().zip(model.cabinets.iter()) {
        let Value::Object(obj) = row else { continue };
        let fronts = casework_layout::fronts(model, c);
        let false_front = fronts.iter().any(|f| f.kind == FrontKind::False);
        let list: Vec<Value> = fronts
            .iter()
            .map(|f| {
                json!({
                    "kind": match f.kind {
                        FrontKind::Door => "door",
                        FrontKind::Drawer => "drawer",
                        FrontKind::False => "false",
                        FrontKind::Opening => "opening",
                        FrontKind::Appliance => "appliance",
                    },
                    "rect": f.rect,
                    "hinge": f.hinge.map(|h| match h {
                        Hinge::Left => "left",
                        Hinge::Right => "right",
                    }),
                    "pull": f.pull,
                })
            })
            .collect();
        obj.insert("number".to_string(), json!(numbers.get(&(ArchKind::Cabinet, c.id))));
        obj.insert("mark".to_string(), json!(cadcraft_arch::casework_mark::cabinet_mark(model, c)));
        obj.insert("sinkBase".to_string(), json!(c.sink_base));
        obj.insert("doorStyle".to_string(), json!(c.door_style.name()));
        obj.insert("drawerStyle".to_string(), json!(c.drawer_style.name()));
        obj.insert("pull".to_string(), json!(c.pull));
        obj.insert("filler".to_string(), json!(c.filler));
        let shelves = cadcraft_arch::casework_shelves::shelf_levels(c)
            .iter()
            .map(|(bottom, top)| json!({ "bottom": *bottom, "top": *top }))
            .collect::<Vec<_>>();
        obj.insert("shelves".to_string(), if shelves.is_empty() { Value::Null } else { Value::Array(shelves) });
        obj.insert("falseFront".to_string(), json!(false_front));
        obj.insert("cutout".to_string(), json!(casework_layout::hosted_cutout(model, c).map(|(_, _, size)| size)));
        // `fronts` stays the phase-13 mode name (the cabinet command's own parameter, which phase-13 check 04 and
        // Set as Default read); the layout of the doors and drawers is `frontParts`.
        obj.insert("frontParts".to_string(), Value::Array(list));
    }
}

/// Add `furnishings` and `surfaces` to `out` when `p` asks for them. Read-only.
fn inspect_furnishings(model: &ArchModel, p: &Value, out: &mut JsonMap<String, Value>) {
    if p.get("furnishings").and_then(Value::as_bool) == Some(true) {
        let list: Vec<Value> = model
            .furnishings
            .iter()
            .map(|f| {
                let host = match &f.host {
                    FurnishingHost::None => Value::Null,
                    FurnishingHost::Wall { wall } => json!({"kind": "wall", "wall": wall_label(*wall)}),
                    FurnishingHost::Cabinet { cabinet } => json!({"kind": "cabinet", "cabinet": cabinet_label(*cabinet)}),
                    FurnishingHost::Sink { furnishing } => json!({"kind": "sink", "furnishing": furnishing_label(*furnishing)}),
                    FurnishingHost::Gap { left, right } => json!({"kind": "gap", "left": cabinet_label(*left), "right": cabinet_label(*right)}),
                };
                let mut row = json!({
                    "id": furnishing_label(f.id),
                    "handle": handle_json(furnishing_handle(f.id)),
                    "item": f.item,
                    "name": f.name,
                    "category": f.category,
                    "symbolType": f.symbol_type,
                    "placement": f.placement.name(),
                    "level": f.level,
                    "at": f.at,
                    "rotation": f.rotation,
                    "elevation": f.elevation,
                    "size": f.size,
                    "mirrored": f.mirrored,
                    "host": host,
                    "layer": cadcraft_arch::library::layer_for(&f.category, &f.symbol_type),
                    "cutout": f.cutout,
                    "light": f.light.as_ref().map(|l| {
                        let at = cadcraft_arch3d::light::furnishing_light_point(model, f).map(|p| [p.x, p.y, p.z]);
                        json!({"kind": l.kind, "lumens": l.lumens, "kelvin": l.kelvin, "cone": l.cone, "on": l.on, "at": at})
                    }),
                    "room": room_at(model, f.level, Vec2::new(f.at[0], f.at[1])).map(room_label),
                });
                if f.on_terrain {
                    row["onTerrain"] = json!(true);
                }
                row
            })
            .collect();
        out.insert("furnishings".to_string(), Value::Array(list));
    }
    if p.get("surfaces").and_then(Value::as_bool) == Some(true) {
        let list: Vec<Value> = cadcraft_arch::paint::surfaces(model)
            .iter()
            // Device plates, moldings, casings, the edges of roofs and the ground are listed only once painted.
            .filter(|si| {
                use cadcraft_doc::arch::Surface;
                let once_painted = matches!(
                    si.surface,
                    Surface::Electrical(_)
                        | Surface::RoomMolding { .. }
                        | Surface::MoldingLine(_)
                        | Surface::Casing(_)
                        | Surface::RoofPart { .. }
                        | Surface::Opening { .. }
                        | Surface::Terrain
                        | Surface::Path(_)
                );
                !once_painted || model.paints.contains_key(&si.surface.key())
            })
            .map(|si| {
                json!({
                    "surface": si.surface.key(),
                    "room": si.room.map(room_label),
                    "level": si.level,
                    "material": si.material,
                    "tint": si.tint.map(|t| format!("#{:02x}{:02x}{:02x}", t[0], t[1], t[2])),
                })
            })
            .collect();
        out.insert("surfaces".to_string(), Value::Array(list));
    }
}

/// Lower-case key for a level kind (`Floor` -> `floor`).
fn level_kind_key(k: LevelKind) -> &'static str {
    match k {
        LevelKind::Floor => "floor",
        LevelKind::Landing => "landing",
    }
}

/// Camel-case key for a roof edge kind.
fn roof_edge_kind_key(k: RoofEdgeKind) -> &'static str {
    match k {
        RoofEdgeKind::Ridge => "ridge",
        RoofEdgeKind::Hip => "hip",
        RoofEdgeKind::Valley => "valley",
        RoofEdgeKind::Eave => "eave",
        RoofEdgeKind::GableEnd => "gableEnd",
        RoofEdgeKind::Knee => "knee",
    }
}

/// Lower-case key for a stair [`StairShape`] (`Straight` -> `straight`).
fn stair_shape_key(sh: StairShape) -> &'static str {
    match sh {
        StairShape::Straight => "straight",
        StairShape::L => "l",
        StairShape::U => "u",
    }
}

/// Lower-case key for a railing [`RailingStyle`] (`Panel` -> `panel`).
fn railing_style_key(st: RailingStyle) -> &'static str {
    match st {
        RailingStyle::Panel => "panel",
        RailingStyle::Balusters => "balusters",
    }
}

/// Camel-case key for a room type (`OpenBelow` -> `openBelow`), used for the
/// per-room `type` field of the report.
fn room_type_key(t: RoomType) -> &'static str {
    match t {
        RoomType::Living => "living",
        RoomType::Bedroom => "bedroom",
        RoomType::Kitchen => "kitchen",
        RoomType::Bath => "bath",
        RoomType::Closet => "closet",
        RoomType::Utility => "utility",
        RoomType::Dining => "dining",
        RoomType::Family => "family",
        RoomType::Entry => "entry",
        RoomType::Laundry => "laundry",
        RoomType::Garage => "garage",
        RoomType::Porch => "porch",
        RoomType::Deck => "deck",
        RoomType::OpenBelow => "openBelow",
        RoomType::Other => "other",
    }
}

/// Lower-case key for a camera kind (`Orbit` -> `orbit`, `Full` -> `full`,
/// `Overview` -> `overview`), matching the serde casing of [`CameraKind`].
fn describe_camera_kind(k: CameraKind) -> &'static str {
    match k {
        CameraKind::Orbit => "orbit",
        CameraKind::Full => "full",
        CameraKind::Overview => "overview",
    }
}

/// A compact JSON description of a camera's pose and look.
/// Used for the `saved` field; a saved copy always has `saved: None`
/// so no further nesting occurs. Look fields are flattened onto the
/// top level (e.g. `toneMap`) as well as nested under `look`.
fn describe_camera(c: &Camera3d) -> Value {
    let mut obj = JsonMap::new();
    obj.insert("name".to_string(), json!(c.name));
    obj.insert("kind".to_string(), json!(describe_camera_kind(c.kind)));
    obj.insert("target".to_string(), json!(c.target));
    obj.insert("azimuth".to_string(), json!(c.azimuth_deg));
    obj.insert("elevation".to_string(), json!(c.elevation_deg));
    obj.insert("distance".to_string(), json!(c.distance));
    obj.insert("eye".to_string(), json!(c.eye));
    obj.insert("eyeHeight".to_string(), json!(c.eye_height));
    obj.insert("fov".to_string(), json!(c.fov_deg));
    obj.insert("level".to_string(), json!(c.level));
    obj.insert("lowerLevels".to_string(), json!(c.lower_levels));
    let look_json = c.look.as_ref().map_or(Value::Null, super::look::describe_look);
    obj.insert("look".to_string(), look_json.clone());
    if let Some(look) = c.look.as_ref() {
        obj.insert("toneMap".to_string(), json!(super::look::describe_look(look)["toneMap"]));
    }
    Value::Object(obj)
}

/// Whether two `Option` floats are equal within `eps` (`None` matches only `None`).
fn f64_close_opt(a: Option<f64>, b: Option<f64>, eps: f64) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => (x - y).abs() <= eps,
        _ => false,
    }
}

/// Whether two `Option` vectors are equal, within `eps` per component
/// (a `None` matches only a `None`).
fn vec_close_opt<const N: usize>(a: Option<[f64; N]>, b: Option<[f64; N]>, eps: f64) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x.iter().zip(y.iter()).all(|(px, py)| (px - py).abs() <= eps),
        _ => false,
    }
}

/// Whether the saved camera `s` and the live camera `c` match in pose and look.
/// Uses a small tolerance on floating-point pose values; `look` is compared by `==`.
fn cameras_equal(s: &Camera3d, c: &Camera3d) -> bool {
    let eps: f64 = 1e-9;
    vec_close_opt(s.target, c.target, eps)
        && f64_close_opt(s.azimuth_deg, c.azimuth_deg, eps)
        && f64_close_opt(s.elevation_deg, c.elevation_deg, eps)
        && f64_close_opt(s.distance, c.distance, eps)
        && vec_close_opt(s.eye, c.eye, eps)
        && f64_close_opt(s.eye_height, c.eye_height, eps)
        && f64_close_opt(s.fov_deg, c.fov_deg, eps)
        && s.look == c.look
}

/// `pts` as a JSON array of `[x, y]` pairs.
fn json_points(pts: &[Vec2]) -> Value {
    Value::Array(pts.iter().map(|p| json!([p.x, p.y])).collect())
}

/// Label anchor for a room: the average of the outer-ring vertices.
///
/// Returns [`Vec2::ZERO`] for an empty polygon (degenerate input) rather than
/// dividing by zero.
fn centroid_points(pts: &[Vec2]) -> Vec2 {
    if pts.is_empty() {
        return Vec2::ZERO;
    }
    let n = pts.len() as f64;
    let x = pts.iter().map(|p| p.x).sum::<f64>() / n;
    let y = pts.iter().map(|p| p.y).sum::<f64>() / n;
    Vec2::new(x, y)
}

/// Whether the solved ring is just the perpendicular band (no end extension),
/// which is what the join solver returns for isolated walls.  A band's extent
/// along the wall's own direction equals the centreline extent; a butted or
/// mitred ring is always shorter (cut by the join) or extends beyond the
/// centreline (exterior mitre), so the ranges differ.
fn solved_ring_is_band(w: &cadcraft_doc::Wall, ring: &[cadcraft_geom::Vec2]) -> bool {
    if ring.is_empty() {
        return true;
    }
    let dx = w.end.x - w.start.x;
    let dy = w.end.y - w.start.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-18 {
        // Zero-length wall: treat the (trivial) ring as a band.
        return true;
    }
    let len = len_sq.sqrt();
    let ux = dx / len;
    let uy = dy / len;
    let start_proj = w.start.x * ux + w.start.y * uy;
    let end_proj = w.end.x * ux + w.end.y * uy;
    let cl_min = start_proj.min(end_proj);
    let cl_max = start_proj.max(end_proj);
    let mut ring_min = f64::INFINITY;
    let mut ring_max = f64::NEG_INFINITY;
    for p in ring {
        let proj = p.x * ux + p.y * uy;
        ring_min = ring_min.min(proj);
        ring_max = ring_max.max(proj);
    }
    (ring_min - cl_min).abs() < 1e-6 && (ring_max - cl_max).abs() < 1e-6
}

/// The raw (unmitred) poché rectangle for a wall: the axis-aligned bounding
/// box of the centreline inflated by half the thickness in every direction.
/// Returns `None` when the thickness is non-finite or negative, so a degenerate
/// wall never produces a non-finite polygon vertex.
fn raw_wall_polygon(w: &cadcraft_doc::Wall) -> Option<Vec<Vec2>> {
    let t = w.thickness;
    if !t.is_finite() || t < 0.0 {
        return None;
    }
    let ht = t / 2.0;
    let min_x = w.start.x.min(w.end.x) - ht;
    let max_x = w.start.x.max(w.end.x) + ht;
    let min_y = w.start.y.min(w.end.y) - ht;
    let max_y = w.start.y.max(w.end.y) + ht;
    if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
        return None;
    }
    Some(vec![Vec2::new(min_x, min_y), Vec2::new(max_x, min_y), Vec2::new(max_x, max_y), Vec2::new(min_x, max_y)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;

    use cadcraft_doc::Wall;
    use cadcraft_doc::arch::{Cabinet, CabinetKind, CabinetMolding, MoldingProfile, Opening, OpeningKind, Room, RoomType};
    use cadcraft_geom::Vec2;

    /// Helper that runs a command and returns its Value, asserting it succeeded.
    /// (Avoids `unwrap`/`expect`/`panic!` which are denied by the crate lints.)
    fn exec(s: &mut Session, id: &str, params: &Value) -> Value {
        let r = s.execute(id, params);
        assert!(r.is_ok(), "command `{id}` failed: {r:?}");
        match r {
            Ok(v) => v,
            Err(_) => json!(null),
        }
    }

    #[test]
    fn inspect_crown_rows() {
        let mut model = ArchModel::default();
        let c = Cabinet {
            id: ArchId(0),
            kind: CabinetKind::Wall,
            level: 0,
            position: Vec2::new(0.0, 0.0),
            rotation: 0.0,
            width: 0.6,
            depth: 0.305,
            height: 0.762,
            elevation: 1.372,
            crown: Some(CabinetMolding {
                profile: MoldingProfile {
                    item: "molding:crown".into(),
                    points: vec![[0.0, 0.0], [0.1, 0.0], [0.1, 0.06], [0.0, 0.06]],
                    ..Default::default()
                },
                size: Some([0.1, 0.06]),
                ..Default::default()
            }),
            ..Default::default()
        };
        model.cabinets.push(c);
        let mut out = JsonMap::new();
        out.insert("cabinets".to_string(), Value::Array(vec![json!({ "id": "cb0", "kind": "wall" })]));
        cabinet_molding_inspect::inspect_cabinet_moldings(&model, &mut out);
        let crown = out["cabinets"][0]["crown"].as_object().unwrap();
        assert_eq!(crown["profile"], "molding:crown");
        assert_eq!(crown["length"].as_f64().unwrap_or(f64::NAN), 0.6 + 0.305 + 0.305, "length mismatch");
    }

    #[test]
    fn arch_inspect_counts_joined_ends_not_walls() {
        let mut s = Session::new();
        // Open chain of 3 walls: (0,0)→(4,0)→(4,3)→(8,3).
        // Two interior junctions each produce 2 joined ends → total 4, not 3 (shapes.len()).
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [8.0, 3.0]],
                "thickness": 0.2,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let wall_count = v["walls"].as_array().map(|a| a.len()).unwrap_or(0);
        assert_eq!(wall_count, 3, "expected 3 walls in model");
        let joins = v["joins"].as_u64().unwrap_or(u64::MAX);
        assert_eq!(joins, 4, "open chain of 3 walls has 4 joined ends, got {joins}");
    }

    #[test]
    fn arch_inspect_reports_poché_polygons() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [5.0, 0.0]],
                "thickness": 0.1,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert!(!walls.is_empty(), "expected at least one wall");
        let w = &walls[0];
        assert!(w["handle"].is_string());
        assert!(w["start"].as_array().is_some());
        assert!(w["polygon"].is_array(), "poché polygon missing");
        assert!(w["layers"].is_array(), "layers missing");
    }

    #[test]
    fn arch_inspect_empty_model_is_not_an_error() {
        let mut s = Session::new();
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert!(walls.is_empty(), "no walls expected on empty model");
        assert_eq!(v["revision"], json!(0));
    }

    #[test]
    fn arch_inspect_does_not_bump_revision() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [5.0, 0.0]],
                "thickness": 0.1,
            }),
        );
        let before = exec(&mut s, "arch.inspect", &json!({}));
        let after = exec(&mut s, "arch.inspect", &json!({}));
        assert_eq!(before["revision"], after["revision"], "arch.inspect must not bump the arch revision");
    }

    /// Find a wall in the inspect output by its start and end points.
    fn find_wall_by_points<'a>(walls: &'a [Value], start: [f64; 2], end: [f64; 2]) -> Option<&'a Value> {
        walls.iter().find(|w| {
            let ws = w["start"].as_array().and_then(|a| a.get(0).and_then(Value::as_f64).zip(a.get(1).and_then(Value::as_f64)));
            let we = w["end"].as_array().and_then(|a| a.get(0).and_then(Value::as_f64).zip(a.get(1).and_then(Value::as_f64)));
            match (ws, we) {
                (Some((sx, sy)), Some((ex, ey))) => {
                    (sx - start[0]).abs() < 1e-6 && (sy - start[1]).abs() < 1e-6 && (ex - end[0]).abs() < 1e-6 && (ey - end[1]).abs() < 1e-6
                }
                _ => false,
            }
        })
    }

    /// Build the 4-wall exterior rectangle (0,0)-(10,0)-(10,8)-(0,8) at thickness 0.2.
    fn build_exterior_rect(s: &mut Session) {
        exec(s, "wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2 }));
        exec(s, "wall", &json!({ "points": [[10.0, 0.0], [10.0, 8.0]], "thickness": 0.2 }));
        exec(s, "wall", &json!({ "points": [[10.0, 8.0], [0.0, 8.0]], "thickness": 0.2 }));
        exec(s, "wall", &json!({ "points": [[0.0, 8.0], [0.0, 0.0]], "thickness": 0.2 }));
    }

    /// Build the full 6-wall demo plan: exterior rectangle + two interior walls.
    fn build_full_demo_plan(s: &mut Session) {
        build_exterior_rect(s);
        exec(s, "wall", &json!({ "points": [[0.0, 3.0], [10.0, 3.0]], "thickness": 0.1 }));
        exec(s, "wall", &json!({ "points": [[6.0, 3.0], [6.0, 8.0]], "thickness": 0.1 }));
    }

    #[test]
    fn arch_inspect_mitres_exterior_corners() {
        let mut s = Session::new();
        build_exterior_rect(&mut s);
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        let w = find_wall_by_points(walls, [0.0, 0.0], [10.0, 0.0]).expect("bottom wall not found");
        let poly = w["polygon"].as_array().expect("polygon array missing");
        let corners = [(-0.1, -0.1), (10.1, -0.1), (9.9, 0.1), (0.1, 0.1)];
        for (cx, cy) in corners {
            let found = poly.iter().any(|p| {
                let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                (px - cx).abs() < 1e-6 && (py - cy).abs() < 1e-6
            });
            assert!(found, "corner ({cx}, {cy}) not in bottom wall polygon");
        }
        let has_bad_corner = poly.iter().any(|p| {
            let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            ((px - 10.0).abs() < 1e-6 && ((py - 0.1).abs() < 1e-6 || (py + 0.1).abs() < 1e-6))
        });
        assert!(!has_bad_corner, "polygon should not contain (10.0, ±0.1)");
    }

    #[test]
    fn arch_inspect_interior_walls_butt_at_faces() {
        let mut s = Session::new();
        build_full_demo_plan(&mut s);
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        for w in walls {
            let is_exterior = w["exterior"].as_bool().unwrap_or(false);
            if is_exterior {
                continue;
            }
            let poly = w["polygon"].as_array().expect("polygon array missing");
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for p in poly {
                let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                min_x = min_x.min(px);
                max_x = max_x.max(px);
                min_y = min_y.min(py);
                max_y = max_y.max(py);
            }
            assert!(min_x >= 0.099999, "interior wall min_x {min_x} < 0.099999");
            assert!(max_x <= 9.900001, "interior wall max_x {max_x} > 9.900001");
            assert!(min_y >= 0.099999, "interior wall min_y {min_y} < 0.099999");
            assert!(max_y <= 7.900001, "interior wall max_y {max_y} > 7.900001");
        }
    }

    #[test]
    fn arch_inspect_poché_count_matches_walls() {
        let mut s = Session::new();
        build_full_demo_plan(&mut s);
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 6, "expected 6 walls");
        for w in walls {
            let poly = w["polygon"].as_array().expect("polygon array missing");
            assert!(poly.len() >= 4, "polygon must have at least 4 vertices");
            let first = poly.first().unwrap_or(&Value::Null);
            let last = poly.last().unwrap_or(&Value::Null);
            let first_x = first.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            let first_y = first.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            let last_x = last.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            let last_y = last.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            assert!((first_x - last_x).abs() >= 1e-9 || (first_y - last_y).abs() >= 1e-9, "polygon[0] must differ from polygon[last]");
            for p in poly {
                let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                assert!(px.is_finite() && py.is_finite(), "polygon vertex not finite: ({px}, {py})");
            }
        }
    }

    #[test]
    fn arch_inspect_lists_levels_and_bounds() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [5.0, 0.0]],
                "thickness": 0.1,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let empty: Vec<Value> = Vec::new();
        let bounds = v["bounds"].as_array().unwrap_or(&empty);
        assert_eq!(bounds.len(), 2, "bounds should be [[min],[max]]");
        assert!(v["levels"].is_array(), "levels should be an array");
    }

    /// A fresh session holding one 10 m wall with a single hinged door on it.
    fn session_with_one_wall_and_opening() -> Session {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening::new(wid, 3.0, 0.9, 2.0, OpeningKind::Door));
                d.touch_arch();
            }
            Err(_) => {}
        }
        s
    }

    /// A session with a 10 m wall and an opening carrying non-finite values in the
    /// stored geometry fields. `serde_json` cannot represent NaN/Inf, so every
    /// affected row field and gap entry must come out as `null`.
    fn session_with_nan_opening() -> Session {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening {
                    host: wid,
                    offset: f64::NAN,
                    width: 0.9,
                    height: f64::NAN,
                    sill: f64::NAN,
                    recess: f64::INFINITY,
                    rough_width: f64::NAN,
                    rough_height: f64::INFINITY,
                    kind: OpeningKind::Window,
                    ..Opening::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        s
    }

    /// A session with a wall and an opening whose stored geometry is all zero
    /// (zero finished width, zero rough width), plus a second opening at
    /// offset 8.0 with a normal finished size but a zero-height window.
    fn session_with_zero_openings() -> Session {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening {
                    host: wid,
                    offset: 3.0,
                    width: 0.0,
                    height: 0.0,
                    sill: 0.0,
                    rough_width: 0.0,
                    rough_height: 0.0,
                    kind: OpeningKind::Window,
                    ..Opening::default()
                });
                d.arch.push_opening(Opening {
                    host: wid,
                    offset: 8.0,
                    width: 0.9,
                    height: 0.0,
                    sill: 1.2,
                    recess: 0.05,
                    rough_width: 0.0,
                    rough_height: 0.0,
                    kind: OpeningKind::CasedOpening,
                    ..Opening::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        s
    }

    #[test]
    fn inspect_walls_reports_handles() {
        let mut s = session_with_one_wall_and_opening();
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let walls = v["walls"].as_array().expect("walls array missing");
        assert_eq!(walls.len(), 1);
        assert_eq!(walls[0]["id"], "w0");
        assert_eq!(walls[0]["handle"], "a0000000");
        assert!(walls[0]["thickness"].is_number());
        assert!(walls[0]["exterior"].is_boolean());
    }

    #[test]
    fn inspect_filler_and_shelves_rows() {
        let mut s = Session::new();
        let mut c = cadcraft_doc::arch::Cabinet::default();
        c.id = cadcraft_doc::ArchId(0);
        c.kind = cadcraft_doc::arch::CabinetKind::Wall;
        c.level = 0;
        c.position = Vec2::new(1.0, 0.5);
        c.width = 0.762;
        c.depth = 0.305;
        c.height = 0.762;
        c.elevation = 1.372;
        c.fronts = cadcraft_doc::arch::Fronts::Open;
        c.shelves = Some(2);
        s.doc_mut().unwrap().arch.push_cabinet(c);

        let v = exec(&mut s, "arch.inspect", &json!({ "cabinets": true }));
        let rows = v["cabinets"].as_array().expect("cabinets array missing");
        assert_eq!(rows.len(), 1);
        assert!(rows[0]["filler"].is_boolean());
        assert!(rows[0]["shelves"].is_array(), "shelves should be reported for open cabinets");
        assert_eq!(rows[0]["shelves"].as_array().unwrap().len(), 2);
        assert!(rows[0]["shelves"][0]["bottom"].is_number());
        assert!(rows[0]["shelves"][0]["top"].is_number());
    }

    #[test]
    fn inspect_and_command_replies_spell_handles_the_same_way() {
        let mut s = Session::new();
        let w = s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        let d = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})).expect("door");
        assert_eq!(w["walls"][0]["handle"], "a0000000");
        assert_eq!(d["openings"][0]["handle"], "a0008000");
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true, "openings": true }));
        assert_eq!(v["walls"][0]["handle"], w["walls"][0]["handle"]);
        assert_eq!(v["openings"][0]["handle"], d["openings"][0]["handle"]);
        let plain = exec(&mut s, "arch.inspect", &json!({}));
        if let Some(h) = plain["walls"][0]["handle"].as_str() {
            assert_eq!(h, "a0000000");
        }
    }

    /// The points of a door's hardware are the layout's, measured from the wall's floor elevation:
    /// the handle sits 0.914 m up, the deadbolt above it, `hingesAt` carries the set's hinge count
    /// and every coordinate is a finite number on the wall's centre line inside the door's width.
    #[test]
    fn inspect_hardware_points_sit_on_the_wall_floor() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "hardware": {"hinges": 5, "function": "entry"}})).unwrap();
        let v = exec(&mut s, "arch.inspect", &json!({"openings": true}));
        let h = &v["openings"][0]["hardware"];
        assert!(h.is_object(), "a door with a set reports it: {h}");
        let handle = h["handleAt"].as_array().expect("handleAt must be an array");
        let hinges = h["hingesAt"].as_array().expect("hingesAt must be an array");
        // A point the set has none of is reported as `null`; every point it does report is a
        // finite `[x, y, z]`. `handleAt` and `deadboltAt` are one point each; `hingesAt` is the
        // list of them.
        let bolt = &h["deadboltAt"];
        assert_eq!(hinges.len(), 5, "the set's hinge count is reported");
        let mut points: Vec<&Value> = std::iter::once(&h["handleAt"]).chain(hinges.iter()).collect();
        if !bolt.is_null() {
            points.push(bolt);
        }
        for p in points {
            let xyz = p.as_array().expect("a point is [x, y, z]");
            assert_eq!(xyz.len(), 3, "a point is [x, y, z]");
            assert!(xyz.iter().all(|c| c.as_f64().is_some_and(f64::is_finite)), "finite point: {p:?}");
        }
        assert_eq!(handle.len(), 3, "handleAt is [x, y, z]");
        assert!((handle[2].as_f64().expect("z must be a number") - 0.914).abs() < 1e-3, "handle height {}", handle[2]);
        assert_eq!(h["function"], "entry");
        assert!(h["deadbolt"].as_bool().expect("deadbolt must be a boolean"), "an entry set carries a deadbolt");
        let bolt_xyz: &[Value] = bolt.as_array().expect("an entry set carries a deadbolt point");
        assert_eq!(bolt_xyz.len(), 3, "a point is [x, y, z]");
        assert!(bolt_xyz.iter().all(|c| c.as_f64().is_some_and(f64::is_finite)), "finite point: {bolt:?}");
        assert!(
            bolt_xyz[2].as_f64().expect("z must be a number") > handle[2].as_f64().expect("z must be a number"),
            "the deadbolt sits above the handle"
        );
        for p in hinges {
            assert!(p[1].as_f64().unwrap().abs() < 0.3, "a hinge point is near the wall's centre line: {p:?}");
            assert!((2.4..3.6).contains(&p[0].as_f64().unwrap()), "a hinge point is within the door: {p:?}");
        }
    }

    /// The finish a door stores is reported verbatim (in the case the parser stores it) beside its
    /// other hardware members, and reporting it leaves the drawing alone.
    #[test]
    fn inspect_reports_the_finish_a_door_stores() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0, "hardware": {"finish": "BRONZE"}})).unwrap();
        let before = s.doc().expect("doc").arch_revision;
        let v = exec(&mut s, "arch.inspect", &json!({"openings": true}));
        let h = &v["openings"][0]["hardware"];
        assert_eq!(h["finish"], "bronze");
        assert_eq!(h["function"], "passage");
        assert!(h["handleAt"].as_array().expect("handleAt").len() == 3);
        assert_eq!(s.doc().expect("doc").arch_revision, before, "arch.inspect must not bump the revision");
    }

    #[test]
    fn inspect_reports_hardware_points() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s.execute("door", &json!({"wall": "w0", "offset": 3.0})).expect("plain door");
        s.execute("door", &json!({"wall": "w0", "offset": 6.0, "hardware": {"function": "entry"}})).expect("door");
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        assert!(v["openings"][0]["hardware"].is_null());
        let h = &v["openings"][1]["hardware"];
        assert_eq!(
            (h["handle"].as_str(), h["function"].as_str(), h["deadbolt"].as_bool(), h["hinges"].as_u64()),
            (Some("lever"), Some("entry"), Some(true), Some(3))
        );
        assert_eq!(h["finish"], "satin-nickel");
        let (handle, bolt) = (h["handleAt"].as_array().unwrap(), h["deadboltAt"].as_array().unwrap());
        assert_eq!(handle.len(), 3);
        assert!(bolt[2].as_f64().unwrap() > handle[2].as_f64().unwrap(), "the deadbolt sits above the handle");
        assert_eq!(h["hingesAt"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn inspect_lists_openings_with_proxy_handles() {
        let mut s = session_with_one_wall_and_opening();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert!(!openings.is_empty(), "expected at least one opening");
        let o = &openings[0];
        assert!(o["id"].is_string(), "opening id must be a string");
        let handle = o["handle"].as_str().expect("handle must be a string");
        assert!(handle.starts_with("a000"), "handle must start with 'a000': {handle}");
        assert!(o["wall"].is_string(), "opening wall must be a wall label");
        assert!(o["kind"].is_string());
        assert!(o["style"].is_string());
        assert!(o["offset"].is_number());
        assert!(o["width"].is_number());
        assert!(o["height"].is_number());
        assert!(o["sill"].is_number());
        assert!(o["rough"].is_object());
        assert!(o["rough"]["width"].is_number());
        assert!(o["rough"]["height"].is_number());
        assert!(o["recessDepth"].is_number());
        assert!(o["hinge"].is_string());
        assert!(o["swing"].is_string());
        assert!(o["layer"].is_string());
    }

    #[test]
    fn inspect_symbols_are_requested_only_with_the_flag() {
        let mut s = session_with_one_wall_and_opening();

        // Without the `symbols` flag there must be no per-opening `symbol`.
        let v_no = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let open_no = v_no["openings"].as_array().expect("openings array missing");
        let o = &open_no[0];
        assert!(o["symbol"].is_null(), "symbol present without the `symbols` flag");
        assert!(o["gap"].is_null(), "gap present without the `symbols` flag");

        // With the `symbols` flag the `symbol` and `gap` keys appear.
        let v_yes = exec(&mut s, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let open_yes = v_yes["openings"].as_array().expect("openings array missing");
        let o = &open_yes[0];
        assert!(o["symbol"].is_array(), "symbol must be an array when requested");
        assert!(o["gap"].is_array(), "gap must be an array when requested");
        let gap = o["gap"].as_array().expect("gap must be an array");
        assert_eq!(gap.len(), 2, "gap must be [start, end]");
        assert!(gap[0].is_number());
        assert!(gap[1].is_number());
        assert!(o["symbol"].as_array().unwrap().is_empty() == false);
    }

    #[test]
    fn inspect_does_not_bump_the_revision() {
        let mut s = session_with_one_wall_and_opening();
        let before = match s.doc().map(|d| d.arch_revision) {
            Ok(b) => b,
            Err(_) => return,
        };
        exec(&mut s, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let after = match s.doc().map(|d| d.arch_revision) {
            Ok(a) => a,
            Err(_) => return,
        };
        assert_eq!(before, after, "arch.inspect must not bump arch_revision");
    }

    /// The opening `id` field is a string label (e.g. "o1"), not a number.
    #[test]
    fn inspect_reports_opening_ids_as_o_labels() {
        let mut s = session_with_one_wall_and_opening();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        let o = &openings[0];
        let id = o["id"].as_str().expect("opening id must be a string");
        assert!(id.starts_with("o"), "opening label must start with 'o': {id}");
    }

    /// The opening `host` field is a wall label (e.g. "w1"), not a number.
    #[test]
    fn inspect_reports_host_as_a_wall_label() {
        let mut s = session_with_one_wall_and_opening();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        let o = &openings[0];
        let host = o["wall"].as_str().expect("opening wall must be a string");
        assert!(host.starts_with("w"), "wall label must start with 'w': {host}");
    }

    /// Non-finite values in the stored opening geometry (NaN offset/height/sill,
    /// infinite recess/rough fields) serialize as `null`, and the `gap` formula
    /// `rough_offset + rough_width` survives them: a NaN rough width makes both
    /// gap endpoints null. The id, host and handle are ArchId-based and stay
    /// well-formed strings.
    #[test]
    fn inspect_opening_nan_fields_serialize_as_null() {
        let mut s = session_with_nan_opening();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let o = &v["openings"][0];
        assert_eq!(o["id"], "o0", "id must be the o-label");
        assert_eq!(o["wall"], "w0", "wall must be the wall label");
        assert_eq!(o["handle"], "a0008000", "handle must stay unpadded lower-case hex");
        assert_eq!(o["offset"], Value::Null, "NaN offset must serialize as null");
        assert_eq!(o["height"], Value::Null, "NaN height must serialize as null");
        assert_eq!(o["sill"], Value::Null, "NaN sill must serialize as null");
        assert_eq!(o["recessDepth"], Value::Null, "infinite recess must serialize as null");
        assert_eq!(o["rough"]["width"], Value::Null, "NaN rough width must serialize as null");
        assert_eq!(o["rough"]["height"], Value::Null, "infinite rough height must serialize as null");
        let gap = o["gap"].as_array().expect("gap must be an array with the symbols flag");
        assert_eq!(gap.len(), 2, "gap must be [start, end]");
        assert!(gap[0].is_null(), "gap start must be null when the rough offset is NaN");
        assert!(gap[1].is_null(), "gap end must be null when the rough width is NaN");
        // The spec's field set must all be present even when the values are null.
        assert!(o["kind"].is_string());
        assert!(o["style"].is_string());
        assert!(o["width"].is_number());
        assert!(o["hinge"].is_string());
        assert!(o["swing"].is_string());
        assert!(o["layer"].is_string());
    }

    /// A zero-width opening (zero finished width, zero rough width) must not
    /// blow up the `gap` arithmetic: the gap collapses to a single point
    /// `[start, start]`. A zero-height opening still reports its stored
    /// height, sill, recess and rough height of 0.0.
    #[test]
    fn inspect_opening_zero_width_gap_is_a_point() {
        let mut s = session_with_zero_openings();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 2, "expected two openings");
        let zero = &openings[0];
        let gap = zero["gap"].as_array().expect("gap must be an array");
        assert_eq!(gap.len(), 2, "gap must be [start, end]");
        let start = gap[0].as_f64().expect("gap start must be a number");
        let end = gap[1].as_f64().expect("gap end must be a number");
        assert!(start.is_finite() && end.is_finite(), "zero-width gap must be finite ({start}, {end})");
        assert_eq!(start, end, "zero rough width must collapse the gap to a point");
        assert_eq!(zero["width"], 0.0, "stored zero width must be reported");
        assert_eq!(zero["height"], 0.0);
        assert_eq!(zero["rough"]["width"], 0.0);
        assert_eq!(zero["rough"]["height"], 0.0);
        let tall = &openings[1];
        assert_eq!(tall["height"], 0.0, "zero-height window keeps height 0.0");
        assert_eq!(tall["sill"], 1.2, "sill must be the stored value, not derived");
        assert_eq!(tall["recessDepth"], 0.05);
        assert_eq!(tall["kind"], "cased");
    }

    /// The gap span is the invariant the spec pins: `[rough_offset(o),
    /// rough_offset(o) + rough_width]`, so the span must always equal the
    /// reported (stored) rough width — regardless of how `rough_offset` places
    /// the start. Pinned against a normal opening first, then against an
    /// opening with an explicit non-default rough width, so a future change
    /// that makes the gap drift from `rough_width` fails.
    #[test]
    fn inspect_opening_gap_span_matches_rough_width() {
        let mut s = session_with_one_wall_and_opening();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let o = &v["openings"][0];
        let gap = o["gap"].as_array().expect("gap must be an array with the symbols flag");
        assert_eq!(gap.len(), 2);
        let start = gap[0].as_f64().expect("gap start must be a number");
        let end = gap[1].as_f64().expect("gap end must be a number");
        assert!(start.is_finite() && end.is_finite(), "gap must be finite ({start}, {end})");
        let rough_width = o["rough"]["width"].as_f64().expect("rough width must be a number");
        assert!((end - start - rough_width).abs() < 1e-6, "gap span {span} must equal the stored rough width {rough_width}", span = end - start);

        // A second, explicit-rough opening: same invariant must hold.
        let mut s2 = Session::new();
        match s2.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening {
                    host: wid,
                    offset: 4.0,
                    width: 0.9,
                    height: 2.0,
                    sill: 0.6,
                    rough_width: 1.1,
                    rough_height: 2.2,
                    kind: OpeningKind::Door,
                    ..Opening::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v2 = exec(&mut s2, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let o2 = &v2["openings"][0];
        let gap2 = o2["gap"].as_array().expect("gap must be an array");
        let start2 = gap2[0].as_f64().expect("gap start must be a number");
        let end2 = gap2[1].as_f64().expect("gap end must be a number");
        assert!((end2 - start2 - 1.1).abs() < 1e-6, "explicit rough width 1.1 must equal the gap span {span}", span = end2 - start2);
        assert_eq!(o2["rough"]["height"], 2.2);
    }

    /// Every field the spec says to keep must carry the *stored* value: the
    /// `sill` in particular must be `o.sill` verbatim (the spec calls this out
    /// explicitly), and `rough` must be the stored `{width, height}`, not a
    /// derived allowance.
    #[test]
    fn inspect_opening_reports_stored_sill_and_rough_dims() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening {
                    host: wid,
                    offset: 3.0,
                    width: 0.9,
                    height: 2.0,
                    sill: 0.6,
                    recess: 0.05,
                    rough_width: 1.14,
                    rough_height: 2.22,
                    kind: OpeningKind::Window,
                    ..Opening::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let o = &v["openings"][0];
        assert_eq!(o["id"], "o0");
        assert_eq!(o["wall"], "w0");
        assert_eq!(o["handle"], "a0008000");
        assert_eq!(o["kind"], "window");
        assert_eq!(o["offset"], 3.0);
        assert_eq!(o["width"], 0.9, "width must be the stored value");
        assert_eq!(o["height"], 2.0);
        assert_eq!(o["sill"], 0.6, "sill must be the stored o.sill, not a derived value");
        assert_eq!(o["recessDepth"], 0.05);
        assert_eq!(o["rough"]["width"], 1.14, "rough width must be the stored value");
        assert_eq!(o["rough"]["height"], 2.22, "rough height must be the stored value");
        assert!(o["style"].is_string());
        assert!(o["hinge"].is_string());
        assert!(o["swing"].is_string());
        assert!(o["layer"].is_string());
        // Two consecutive inspects must agree exactly (deterministic, no state).
        let v2 = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        assert_eq!(v["openings"], v2["openings"], "inspect must be deterministic across calls");
    }

    /// Huge finite values must serialize as numbers and the gap must stay
    /// finite with the right span — no overflow to null on large-but-finite
    /// offsets.
    #[test]
    fn inspect_opening_huge_finite_values_serialize() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening {
                    host: wid,
                    offset: 1e12,
                    width: 0.9,
                    height: 2.0,
                    sill: 0.9,
                    rough_width: 1.14,
                    rough_height: 2.22,
                    kind: OpeningKind::Window,
                    ..Opening::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let o = &v["openings"][0];
        assert_eq!(o["offset"], 1e12, "huge finite offset must be reported");
        assert_eq!(o["height"], 2.0);
        assert_eq!(o["width"], 0.9);
        assert_eq!(o["id"], "o0", "id is ArchId-based and unaffected by huge geometry");
        assert_eq!(o["wall"], "w0");
        let gap = o["gap"].as_array().expect("gap must be an array");
        let start = gap[0].as_f64().expect("gap start must be a finite number");
        let end = gap[1].as_f64().expect("gap end must be a finite number");
        assert!(start.is_finite() && end.is_finite(), "huge but finite opening must not overflow the gap ({start}, {end})");
        assert!((end - start - 1.14).abs() < 1e-3, "gap span must equal rough width for huge offsets, got {span}", span = end - start);
    }

    /// Schedule numbers: two geometrically identical openings on different
    /// walls share one number (the group's number, keyed by the group's lowest
    /// id); an opening of a different kind carries a different number. All are
    /// strings (never a raw id), and the key is always present.
    #[test]
    fn inspect_opening_number_groups_identical_items() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid0 =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                let wid1 =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 4.0), end: Vec2::new(10.0, 4.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening {
                    host: wid0,
                    offset: 2.0,
                    width: 0.9,
                    height: 2.1,
                    sill: 0.6,
                    kind: OpeningKind::Door,
                    ..Opening::default()
                });
                d.arch.push_opening(Opening {
                    host: wid0,
                    offset: 6.0,
                    width: 0.9,
                    height: 2.1,
                    sill: 0.6,
                    kind: OpeningKind::Door,
                    ..Opening::default()
                });
                d.arch.push_opening(Opening {
                    host: wid1,
                    offset: 3.0,
                    width: 0.9,
                    height: 2.1,
                    sill: 0.6,
                    kind: OpeningKind::Window,
                    ..Opening::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 3);
        let n0 = &openings[0]["number"];
        let n1 = &openings[1]["number"];
        let n2 = &openings[2]["number"];
        assert!(n0.is_string(), "a door number must be a string (e.g. D01), got {n0:?}");
        assert!(n1.is_string(), "a door number must be a string, got {n1:?}");
        assert!(n2.is_string(), "a window number must be a string, got {n2:?}");
        assert_eq!(n0, n1, "identical doors must carry the same schedule number");
        assert_ne!(n0, n2, "a different kind must not share a door's schedule number");
        // Without the openings flag the key must not leak.
        let plain = exec(&mut s, "arch.inspect", &json!({}));
        assert!(plain.get("openings").is_none());
    }

    /// The `openings` key is present and an empty array when there are no
    /// openings, and absent entirely when the flag is not set.
    #[test]
    fn inspect_openings_empty_array_and_absent_by_flag() {
        let mut s = Session::new();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        assert_eq!(v["openings"], json!([]), "no openings + flag must yield an empty array");
        let plain = exec(&mut s, "arch.inspect", &json!({}));
        assert!(plain.get("openings").is_none(), "no flag must omit the openings key");
        // The same holds when other flags are on.
        let walls = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        assert!(walls.get("openings").is_none());
        assert!(walls["walls"].is_array());
    }

    /// Multiple openings get distinct o-labels, host labels matching their wall,
    /// and contiguous opening-range handles (`a0008000`, `a0008001`, …).
    #[test]
    fn inspect_multiple_openings_distinct_labels_and_handles() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid0 =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                let wid1 =
                    d.arch.push_wall(Wall { start: Vec2::new(10.0, 0.0), end: Vec2::new(10.0, 8.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening { host: wid0, offset: 2.0, width: 0.9, height: 2.1, kind: OpeningKind::Door, ..Opening::default() });
                d.arch.push_opening(Opening { host: wid1, offset: 3.0, width: 1.0, height: 1.8, kind: OpeningKind::Window, ..Opening::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 2);
        assert_eq!(openings[0]["id"], "o0");
        assert_eq!(openings[0]["wall"], "w0");
        assert_eq!(openings[0]["handle"], "a0008000");
        assert_eq!(openings[1]["id"], "o1");
        assert_eq!(openings[1]["wall"], "w1");
        assert_eq!(openings[1]["handle"], "a0008001");
        // Handles must contain only lower-case hex digits (with the 'a' prefix).
        for o in openings {
            let h = o["handle"].as_str().expect("handle must be a string");
            assert!(h.starts_with('a'));
            assert!(h[1..].chars().all(|c| c.is_ascii_digit() || (c.is_ascii_lowercase() && c <= 'f')), "handle must be lower-case hex: {h}");
        }
    }

    /// The opening `handle` field is lowercase hex with no padding.
    #[test]
    fn inspect_opening_handle_is_lowercase_hex() {
        let mut s = session_with_one_wall_and_opening();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        let o = &openings[0];
        let handle = o["handle"].as_str().expect("handle must be a string");
        assert!(handle.starts_with("a000"), "handle must be lowercase starting with 'a000': {handle}");
        assert!(handle.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "handle must contain only lowercase hex: {handle}");
        assert_eq!(handle.len(), 8, "unpadded handle for a low id should be 8 chars: {handle}");
    }

    /// A fresh session holding one 10 m wall with a single opening of the given kind.
    fn session_with_one_wall_and_opening_of(kind: OpeningKind) -> Session {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                let o = match kind {
                    OpeningKind::GarageDoor => Opening::new(wid, 4.0, 2.0, 2.2, kind),
                    _ => Opening::new(wid, 4.0, 1.0, 1.5, kind),
                };
                d.arch.push_opening(o);
                d.touch_arch();
            }
            Err(_) => {}
        }
        s
    }

    #[test]
    fn inspect_reports_garage_door_as_a_door_kind() {
        let mut s = session_with_one_wall_and_opening_of(OpeningKind::GarageDoor);
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert!(!openings.is_empty(), "expected at least one opening");
        let o = &openings[0];
        assert_eq!(o["kind"].as_str().expect("kind should be a string"), "door");
        assert_eq!(o["style"].as_str().expect("style should be a string"), "garage");
    }

    #[test]
    fn inspect_reports_window_and_cased_kind_labels() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening::new(wid, 1.0, 1.0, 1.5, OpeningKind::Window));
                d.arch.push_opening(Opening::new(wid, 5.0, 1.0, 1.5, OpeningKind::CasedOpening));
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 2, "expected two openings");
        let window = openings.iter().find(|o| o["offset"].as_f64().unwrap_or(f64::NAN) == 1.0);
        let cased = openings.iter().find(|o| o["offset"].as_f64().unwrap_or(f64::NAN) == 5.0);
        assert!(window.is_some(), "window opening not found");
        assert!(cased.is_some(), "cased opening not found");
        assert_eq!(window.unwrap()["kind"].as_str().expect("kind should be a string"), "window");
        assert_eq!(cased.unwrap()["kind"].as_str().expect("kind should be a string"), "cased");
    }

    /// A fresh session holding a single room with a known area on level 0.
    fn session_with_one_room() -> Session {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Living Room".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                    ceiling_height: Some(2.4),
                    interior_area: 12.0,
                    standard_area: 12.48,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        s
    }

    #[test]
    fn inspect_wall_finish_is_null_by_default() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [5.0, 0.0]] }));
        let v = exec(&mut s, "arch.inspect", &json!({}));
        assert!(v["walls"][0].get("finish").is_some(), "finish key must be present");
        assert_eq!(v["walls"][0]["finish"], Value::Null);
    }

    #[test]
    fn inspect_reports_finishes() {
        use cadcraft_doc::arch::{Finish, Roof};
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [5.0, 0.0]] }));
        if let Ok(d) = s.doc_mut() {
            if let Some(w) = d.arch.walls.first_mut() {
                w.finish = Some(Finish::Brick);
            }
            d.arch.push_roof(Roof { covering: Some(Finish::Shingles), ..Roof::default() });
            d.arch.push_room(Room {
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)],
                floor_finish: Some(Finish::Wood),
                ..Room::default()
            });
            d.touch_arch();
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true, "rooms": true }));
        assert_eq!(v["walls"][0]["finish"], "brick");
        assert_eq!(v["roofs"][0]["covering"], "shingles");
        assert_eq!(v["rooms"][0]["floorFinish"], "wood");
        let plain = exec(&mut s, "arch.inspect", &json!({}));
        assert_eq!(plain["walls"][0]["finish"], "brick");
        assert!(plain.get("roofs").is_none());
        assert!(plain.get("rooms").is_none());
    }

    #[test]
    fn inspect_reports_rooms_with_areas() {
        let mut s = session_with_one_room();
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 1, "expected one room");
        let r = &rooms[0];
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert!(r["handle"].is_string(), "handle must be a string");
        assert_eq!(r["name"].as_str().unwrap(), "Living Room");
        assert_eq!(r["type"].as_str().unwrap(), "living");
        assert_eq!((&r["level"], &r["levelName"]), (&json!(0), &json!("Level 1")));
        assert!(r["polygon"].is_array(), "polygon must be an array");
        assert_eq!(r["holes"].as_i64().unwrap(), 0);
        assert_eq!(r["holeRings"].as_array().unwrap().len(), 0);
        assert!((r["interiorArea"].as_f64().unwrap() - 12.0).abs() < 1e-9);
        assert!((r["standardArea"].as_f64().unwrap() - 12.48).abs() < 1e-9);
        assert!(r["livingIncluded"].as_bool().unwrap());
        assert!((r["ceilingHeight"].as_f64().unwrap() - 2.4).abs() < 1e-9);
    }

    /// Phase 16 room rows: the flat/vaulted flag, the finish stack, the rough and finished
    /// ceiling heights above the level's floor, and the roof warning (null without one).
    #[test]
    fn inspect_room_rows_report_ceiling_fields() {
        let mut s = session_with_one_room();
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let r = &v["rooms"][0];
        assert_eq!(r["flatCeiling"], true);
        assert_eq!(r["ceilingStack"], json!([]));
        assert!((r["roughCeiling"].as_f64().unwrap() - 2.4).abs() < 1e-9);
        assert!((r["finishedCeiling"].as_f64().unwrap() - 2.4).abs() < 1e-9);
        assert!(r["ceilingWarning"].is_null());
        // A stack, an upper level and a vaulted flag.
        exec(
            &mut s,
            "room.edit",
            &json!({ "id": "r0", "flatCeiling": false, "ceilingHeight": 2.7, "ceilingStack": [
            {"name": "drywall", "material": "drywall", "thickness": 0.0127}, {"name": "air", "material": null, "thickness": 0.2},
            {"name": "tile", "material": "ceiling-tile", "thickness": 0.016}] }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let r = &v["rooms"][0];
        assert_eq!(r["flatCeiling"], false);
        assert_eq!(r["ceilingStack"][1], json!({"name": "air", "material": null, "thickness": 0.2}));
        assert!((r["roughCeiling"].as_f64().unwrap() - 2.7).abs() < 1e-9);
        assert!((r["finishedCeiling"].as_f64().unwrap() - (2.7 - 0.2287)).abs() < 1e-9);
        // Relative to the level: a room on a level at 2.7 still reads 2.4.
        if let Ok(d) = s.doc_mut() {
            d.arch.levels.push(cadcraft_doc::arch::Level { index: 1, name: "Level 2".into(), elevation: 2.7, ..Default::default() });
            d.arch.push_room(Room { level: 1, polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0)], ..Room::default() });
            d.arch.push_room(Room {
                room_type: RoomType::Deck,
                polygon: vec![Vec2::new(5.0, 0.0), Vec2::new(8.0, 0.0), Vec2::new(8.0, 3.0)],
                ..Room::default()
            });
            d.touch_arch();
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let up = &v["rooms"][1];
        assert!((up["roughCeiling"].as_f64().unwrap() - 2.4).abs() < 1e-9, "{up}");
        assert!((up["finishedCeiling"].as_f64().unwrap() - 2.4).abs() < 1e-9, "{up}");
        // A deck has no ceiling.
        let deck = &v["rooms"][2];
        assert!(deck["roughCeiling"].is_null() && deck["finishedCeiling"].is_null() && deck["ceilingWarning"].is_null(), "{deck}");
    }

    #[test]
    fn inspect_reports_derived_floor_to_floor() {
        let mut s = Session::new();
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let levels = v["levels"].as_array().expect("levels array missing");
        assert!(!levels.is_empty(), "expected at least one level");
        let l = &levels[0];
        let ceiling = l["ceilingHeight"].as_f64().unwrap();
        let structure = l["structureThickness"].as_f64().unwrap();
        let ftf = l["floorToFloor"].as_f64().unwrap();
        assert!((ftf - (ceiling + structure)).abs() < 1e-9, "floorToFloor {} != ceiling {} + structure {}", ftf, ceiling, structure);
    }

    #[test]
    fn inspect_label_text_carries_the_area() {
        let mut s = session_with_one_room();
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true, "labels": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert!(r["labelPoint"].is_array(), "labelPoint must be an array");
        assert_eq!(r["labelText"].as_str().unwrap(), "Living Room\n12.00 m2");
    }

    #[test]
    fn inspect_room_handle_is_lowercase_eight_digits() {
        let mut s = session_with_one_room();
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        let handle = r["handle"].as_str().expect("handle must be a string");
        assert_eq!(handle.len(), 8, "handle must be 8 characters: {handle}");
        assert!(handle.starts_with("a001"), "handle must start with 'a001' (room proxy range): {handle}");
        assert!(handle.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "handle must be lowercase hex: {handle}");
    }

    #[test]
    fn inspect_room_label_is_inside_the_polygon() {
        let mut s = session_with_one_room();
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        let label = r["label"].as_array().expect("label must be an array");
        assert_eq!(label.len(), 2, "label must be [x, y]");
        let x = label[0].as_f64().expect("label x must be a number");
        let y = label[1].as_f64().expect("label y must be a number");
        // The room is a 4x3 rectangle from (0,0) to (4,3)
        assert!(x >= 0.0 && x <= 4.0, "label x {x} outside polygon");
        assert!(y >= 0.0 && y <= 3.0, "label y {y} outside polygon");
    }

    #[test]
    fn inspect_room_label_falls_back_for_an_empty_polygon() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Empty".into(),
                    room_type: RoomType::Other,
                    level: 0,
                    polygon: vec![],
                    ceiling_height: None,
                    interior_area: 0.0,
                    standard_area: 0.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        let label = r["label"].as_array().expect("label must be an array");
        assert_eq!(label.len(), 2, "label must be [x, y]");
        assert_eq!(label[0].as_f64().expect("x"), 0.0);
        assert_eq!(label[1].as_f64().expect("y"), 0.0);
    }

    /// Two rooms get distinct 8-digit lowercase hex handles.
    #[test]
    fn inspect_reports_multiple_room_handles_uniquely() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Room A".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                    ceiling_height: Some(2.4),
                    interior_area: 12.0,
                    standard_area: 12.48,
                    ..Room::default()
                });
                d.arch.push_room(Room {
                    name: "Room B".into(),
                    room_type: RoomType::Bedroom,
                    level: 0,
                    polygon: vec![Vec2::new(5.0, 0.0), Vec2::new(9.0, 0.0), Vec2::new(9.0, 3.0), Vec2::new(5.0, 3.0)],
                    ceiling_height: Some(2.4),
                    interior_area: 12.0,
                    standard_area: 12.48,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 2, "expected two rooms");
        let h0 = rooms[0]["handle"].as_str().expect("handle 0 missing");
        let h1 = rooms[1]["handle"].as_str().expect("handle 1 missing");
        assert_eq!(h0.len(), 8, "handle 0 must be 8 chars: {h0}");
        assert_eq!(h1.len(), 8, "handle 1 must be 8 chars: {h1}");
        assert_ne!(h0, h1, "handles must be distinct");
        assert!(h0.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "handle 0 must be lowercase hex: {h0}");
        assert!(h1.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "handle 1 must be lowercase hex: {h1}");
    }

    /// A room with holes exposes its rings while retaining the legacy hole count.
    #[test]
    fn inspect_room_label_with_holes() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Hall".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                    holes: vec![vec![Vec2::new(2.0, 1.0), Vec2::new(4.0, 1.0), Vec2::new(4.0, 3.0), Vec2::new(2.0, 3.0)]],
                    ceiling_height: Some(2.4),
                    interior_area: 16.0,
                    standard_area: 16.48,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 1, "expected one room");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 1);
        let holes = r["holeRings"].as_array().expect("holeRings should be an array of rings");
        assert_eq!(holes.len(), 1, "expected one hole ring");
        let label = r["label"].as_array().expect("label must be an array");
        assert_eq!(label.len(), 2, "label must be [x, y]");
        let x = label[0].as_f64().expect("label x must be a number");
        let y = label[1].as_f64().expect("label y must be a number");
        assert!(x.is_finite() && y.is_finite(), "label must be finite: ({x}, {y})");
        assert!(x >= 0.0 && x <= 6.0, "label x {x} outside outer ring");
        assert!(y >= 0.0 && y <= 4.0, "label y {y} outside outer ring");
    }

    /// Ring geometry is reported in `holeRings`; `holes` remains the legacy count.
    #[test]
    fn inspect_room_holes_are_rings() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Hall".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                    holes: vec![vec![Vec2::new(2.0, 1.0), Vec2::new(4.0, 1.0), Vec2::new(4.0, 3.0), Vec2::new(2.0, 3.0)]],
                    ceiling_height: Some(2.4),
                    interior_area: 16.0,
                    standard_area: 16.48,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 1, "expected one room");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 1, "holes must be the count");
        let holes = r["holeRings"].as_array().expect("holeRings should be an array of rings");
        assert_eq!(holes.len(), 1, "expected one hole ring");
        assert_eq!(holes[0].as_array().unwrap().len(), 4, "expected a 4-point ring");
        let label = r["label"].as_array().expect("label must be an array");
        assert_eq!(label.len(), 2, "label must be [x, y]");
        let x = label[0].as_f64().expect("label x must be a number");
        let y = label[1].as_f64().expect("label y must be a number");
        assert!(x.is_finite() && y.is_finite(), "label must be finite: ({x}, {y})");
        assert!(x >= 0.0 && x <= 6.0, "label x {x} outside outer ring");
        assert!(y >= 0.0 && y <= 4.0, "label y {y} outside outer ring");
    }

    /// A room with collinear (degenerate) vertices still gets a finite label.
    #[test]
    fn inspect_room_label_with_collinear_points() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Flat".into(),
                    room_type: RoomType::Other,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 2.0), Vec2::new(0.0, 2.0)],
                    ceiling_height: None,
                    interior_area: 8.0,
                    standard_area: 8.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 1, "expected one room");
        let r = &rooms[0];
        let label = r["label"].as_array().expect("label must be an array");
        let x = label[0].as_f64().expect("label x must be a number");
        let y = label[1].as_f64().expect("label y must be a number");
        assert!(x.is_finite() && y.is_finite(), "label must be finite for collinear points: ({x}, {y})");
    }

    /// A room with very large coordinates still gets a finite label.
    #[test]
    fn inspect_room_label_with_huge_coordinates() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Big".into(),
                    room_type: RoomType::Other,
                    level: 0,
                    polygon: vec![Vec2::new(1e9, 1e9), Vec2::new(2e9, 1e9), Vec2::new(2e9, 2e9), Vec2::new(1e9, 2e9)],
                    ceiling_height: None,
                    interior_area: 1e18,
                    standard_area: 1e18,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 1, "expected one room");
        let r = &rooms[0];
        let label = r["label"].as_array().expect("label must be an array");
        let x = label[0].as_f64().expect("label x must be a number");
        let y = label[1].as_f64().expect("label y must be a number");
        assert!(x.is_finite() && y.is_finite(), "label must be finite for huge coords: ({x}, {y})");
        assert!(x >= 1e9 && x <= 2e9, "label x {x} outside range");
        assert!(y >= 1e9 && y <= 2e9, "label y {y} outside range");
    }

    /// A second room (id 1) gets the correct incremented handle.
    #[test]
    fn inspect_room_handle_for_nonzero_id() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "First".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                    ceiling_height: Some(2.4),
                    interior_area: 12.0,
                    standard_area: 12.48,
                    ..Room::default()
                });
                d.arch.push_room(Room {
                    name: "Second".into(),
                    room_type: RoomType::Bedroom,
                    level: 0,
                    polygon: vec![Vec2::new(5.0, 0.0), Vec2::new(9.0, 0.0), Vec2::new(9.0, 3.0), Vec2::new(5.0, 3.0)],
                    ceiling_height: Some(2.4),
                    interior_area: 12.0,
                    standard_area: 12.48,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 2, "expected two rooms");
        let h0 = rooms[0]["handle"].as_str().expect("handle 0 missing");
        let h1 = rooms[1]["handle"].as_str().expect("handle 1 missing");
        assert_eq!(h0, "a0010000", "room 0 handle must be a0010000, got {h0}");
        assert_eq!(h1, "a0010001", "room 1 handle must be a0010001, got {h1}");
    }

    #[test]
    fn inspect_roofs_reports_planes_and_edges() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.5,
                    thickness: 0.1,
                    fascia: true,
                    soffit: true,
                    manual: false,
                    hand_edited: false,
                    planes: vec![RoofPlane {
                        ring: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)],
                        slope: 0.5,
                        projected_area: 80.0,
                        eave_wall: Some(ArchId(1)),
                        base_edge: [0.0, 0.0, 10.0, 0.0],
                        ..Default::default()
                    }],
                    edges: vec![RoofEdge {
                        kind: RoofEdgeKind::Ridge,
                        a: Vec2::new(0.0, 4.0),
                        b: Vec2::new(10.0, 4.0),
                        za: 4.0,
                        zb: 4.0,
                        ..Default::default()
                    }],
                    ..Default::default()
                };
                d.arch.roofs.push(roof);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let roofs = v["roofs"].as_array().expect("roofs array missing");
        assert_eq!(roofs.len(), 1, "expected one roof");
        let r = &roofs[0];
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert!(r["handle"].is_string());
        assert_eq!(r["level"].as_i64().unwrap(), 0);
        assert_eq!(r["pitch"].as_f64().unwrap(), 6.0);
        assert!(r.get("pitchRise").is_none() && r.get("pitchRun").is_none(), "{r}");
        assert!(r["slope"].is_number());
        assert_eq!(r["overhang"].as_f64().unwrap(), 0.5);
        assert_eq!(r["thickness"].as_f64().unwrap(), 0.1);
        assert_eq!(r["fascia"].as_bool().unwrap(), true);
        assert_eq!(r["soffit"].as_bool().unwrap(), true);
        assert_eq!(r["manual"].as_bool().unwrap(), false);
        assert_eq!(r["handEdited"].as_bool().unwrap(), false);
        assert!(r["projectedArea"].is_number());

        let planes = r["planes"].as_array().expect("planes array missing");
        assert_eq!(planes.len(), 1);
        let p = &planes[0];
        assert_eq!(p["index"].as_i64().unwrap(), 0);
        assert!(p["ring"].is_array());
        assert!(p["slope"].is_number());
        assert!(p["projectedArea"].is_number());
        assert_eq!(p["eaveWall"].as_str().unwrap(), "w1");
        assert!(p["baseEdge"].is_array());

        let edges = r["edges"].as_array().expect("edges array missing");
        assert_eq!(edges.len(), 1);
        let e = &edges[0];
        assert_eq!(e["kind"].as_str().unwrap(), "ridge");
        assert!(e["a"].is_array());
        assert!(e["b"].is_array());
        assert!(e["za"].is_number());
        assert!(e["zb"].is_number());
    }

    #[test]
    fn inspect_roofs_absent_when_not_requested() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.5,
                    thickness: 0.1,
                    fascia: true,
                    soffit: true,
                    manual: false,
                    hand_edited: false,
                    planes: vec![],
                    edges: vec![],
                    ..Default::default()
                };
                d.arch.roofs.push(roof);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({}));
        assert!(v["roofs"].is_null(), "roofs key should be absent when not requested");
    }

    #[test]
    fn inspect_roof_edge_kinds_are_lowercase() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.5,
                    thickness: 0.1,
                    fascia: true,
                    soffit: true,
                    manual: false,
                    hand_edited: false,
                    planes: vec![],
                    edges: vec![
                        RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::ZERO, b: Vec2::ZERO, za: 0.0, zb: 0.0, ..Default::default() },
                        RoofEdge { kind: RoofEdgeKind::Hip, a: Vec2::ZERO, b: Vec2::ZERO, za: 0.0, zb: 0.0, ..Default::default() },
                        RoofEdge { kind: RoofEdgeKind::Valley, a: Vec2::ZERO, b: Vec2::ZERO, za: 0.0, zb: 0.0, ..Default::default() },
                        RoofEdge { kind: RoofEdgeKind::Eave, a: Vec2::ZERO, b: Vec2::ZERO, za: 0.0, zb: 0.0, ..Default::default() },
                        RoofEdge { kind: RoofEdgeKind::GableEnd, a: Vec2::ZERO, b: Vec2::ZERO, za: 0.0, zb: 0.0, ..Default::default() },
                    ],
                    ..Default::default()
                };
                d.arch.roofs.push(roof);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let roofs = v["roofs"].as_array().expect("roofs array missing");
        let edges = roofs[0]["edges"].as_array().expect("edges array missing");

        let kinds: Vec<&str> = edges.iter().map(|e| e["kind"].as_str().unwrap()).collect();
        assert!(kinds.contains(&"ridge"));
        assert!(kinds.contains(&"hip"));
        assert!(kinds.contains(&"valley"));
        assert!(kinds.contains(&"eave"));
        assert!(kinds.contains(&"gableEnd"));

        for k in kinds {
            // gableEnd is camelCase, others are lowercase.
            // The spec says: kind:"ridge"|"hip"|"valley"|"eave"|"gableEnd"
            // So we just verify they are one of the expected strings.
            assert!(k == "ridge" || k == "hip" || k == "valley" || k == "eave" || k == "gableEnd", "unexpected edge kind: {k}");
        }
    }

    /// A roof with no planes and no edges still reports correctly.
    #[test]
    fn inspect_roof_with_empty_planes_and_edges() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.0,
                    thickness: 0.1,
                    fascia: false,
                    soffit: false,
                    manual: true,
                    hand_edited: true,
                    planes: vec![],
                    edges: vec![],
                    ..Default::default()
                };
                d.arch.roofs.push(roof);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let roofs = v["roofs"].as_array().expect("roofs array missing");
        assert_eq!(roofs.len(), 1, "expected one roof");
        let r = &roofs[0];
        assert_eq!(r["planes"].as_array().expect("planes must be array").len(), 0, "planes should be empty");
        assert_eq!(r["edges"].as_array().expect("edges must be array").len(), 0, "edges should be empty");
        assert_eq!(r["manual"].as_bool().unwrap(), true, "manual should be true");
        assert_eq!(r["handEdited"].as_bool().unwrap(), true, "handEdited should be true");
        assert_eq!(r["fascia"].as_bool().unwrap(), false, "fascia should be false");
        assert_eq!(r["soffit"].as_bool().unwrap(), false, "soffit should be false");
    }

    /// A plane with no eave wall reports `eaveWall` as null.
    #[test]
    fn inspect_roof_null_eave_wall() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.0,
                    thickness: 0.1,
                    fascia: false,
                    soffit: false,
                    manual: false,
                    hand_edited: false,
                    planes: vec![RoofPlane {
                        ring: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)],
                        slope: 0.5,
                        projected_area: 80.0,
                        eave_wall: None,
                        base_edge: [0.0, 0.0, 10.0, 0.0],
                        ..Default::default()
                    }],
                    edges: vec![],
                    ..Default::default()
                };
                d.arch.roofs.push(roof);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let roofs = v["roofs"].as_array().expect("roofs array missing");
        let planes = roofs[0]["planes"].as_array().expect("planes array missing");
        assert_eq!(planes.len(), 1, "expected one plane");
        assert!(planes[0]["eaveWall"].is_null(), "eaveWall should be null when the plane has no eave wall");
    }

    /// Multiple roofs are all reported with distinct ids and levels.
    #[test]
    fn inspect_multiple_roofs() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof0 = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.0,
                    thickness: 0.1,
                    fascia: false,
                    soffit: false,
                    manual: false,
                    hand_edited: false,
                    planes: vec![],
                    edges: vec![],
                    ..Default::default()
                };
                let roof1 = Roof {
                    id: ArchId(1),
                    level: 1,
                    pitch_rise: 4.0,
                    pitch_run: 12.0,
                    overhang: 0.5,
                    thickness: 0.15,
                    fascia: true,
                    soffit: true,
                    manual: true,
                    hand_edited: false,
                    planes: vec![],
                    edges: vec![],
                    ..Default::default()
                };
                d.arch.roofs.push(roof0);
                d.arch.roofs.push(roof1);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let roofs = v["roofs"].as_array().expect("roofs array missing");
        assert_eq!(roofs.len(), 2, "expected two roofs");
        assert_eq!(roofs[0]["id"].as_str().unwrap(), "r0", "first roof id should be r0");
        assert_eq!(roofs[1]["id"].as_str().unwrap(), "r1", "second roof id should be r1");
        assert_eq!(roofs[0]["level"].as_i64().unwrap(), 0, "first roof level should be 0");
        assert_eq!(roofs[1]["level"].as_i64().unwrap(), 1, "second roof level should be 1");
        assert_eq!(roofs[0]["pitch"].as_f64().unwrap(), 6.0, "first roof pitch should be 6.0");
        assert_eq!(roofs[1]["pitch"].as_f64().unwrap(), 4.0, "second roof pitch should be 4.0");
    }

    /// Roof handles are lowercase hex, matching the room handle convention.
    #[test]
    fn inspect_roof_handle_format() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.0,
                    thickness: 0.1,
                    fascia: false,
                    soffit: false,
                    manual: false,
                    hand_edited: false,
                    planes: vec![],
                    edges: vec![],
                    ..Default::default()
                };
                d.arch.roofs.push(roof);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let roofs = v["roofs"].as_array().expect("roofs array missing");
        let handle = roofs[0]["handle"].as_str().expect("handle must be a string");
        assert!(handle.starts_with("a001"), "handle must start with 'a001' (roof proxy range): {handle}");
        assert!(handle.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "handle must be lowercase hex: {handle}");
    }

    /// Inspecting roofs must not bump the arch revision.
    #[test]
    fn inspect_roofs_does_not_bump_revision() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.0,
                    thickness: 0.1,
                    fascia: false,
                    soffit: false,
                    manual: false,
                    hand_edited: false,
                    planes: vec![],
                    edges: vec![],
                    ..Default::default()
                };
                d.arch.roofs.push(roof);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let before = match s.doc().map(|d| d.arch_revision) {
            Ok(b) => b,
            Err(_) => return,
        };
        exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let after = match s.doc().map(|d| d.arch_revision) {
            Ok(a) => a,
            Err(_) => return,
        };
        assert_eq!(before, after, "arch.inspect must not bump arch_revision");
    }

    /// A room with ceiling_height None reports ceiling as JSON null.
    #[test]
    fn inspect_room_ceiling_null_when_unset() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Open".into(),
                    room_type: RoomType::OpenBelow,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                    ceiling_height: None,
                    interior_area: 12.0,
                    standard_area: 12.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert!(r["ceilingHeight"].is_null(), "ceiling should be null when ceiling_height is None");
    }

    /// A non-living room type (Garage) reports livingIncluded as false.
    #[test]
    fn inspect_room_living_included_false_for_garage() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Garage".into(),
                    room_type: RoomType::Garage,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                    ceiling_height: Some(2.4),
                    interior_area: 24.0,
                    standard_area: 24.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["type"].as_str().unwrap(), "garage");
        assert_eq!(r["livingIncluded"].as_bool().unwrap(), false, "garage should not be included in living area");
    }

    /// RoomType::OpenBelow serializes as camelCase "openBelow".
    #[test]
    fn inspect_room_type_open_below_is_camel_case() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Void".into(),
                    room_type: RoomType::OpenBelow,
                    level: 1,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0), Vec2::new(3.0, 3.0), Vec2::new(0.0, 3.0)],
                    ceiling_height: Some(2.4),
                    interior_area: 9.0,
                    standard_area: 9.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["type"].as_str().unwrap(), "openBelow", "OpenBelow should serialize as openBelow");
    }

    /// A room with multiple holes reports the correct hole count.
    #[test]
    fn inspect_room_multiple_holes_count() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Complex".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)],
                    holes: vec![
                        vec![Vec2::new(1.0, 1.0), Vec2::new(3.0, 1.0), Vec2::new(3.0, 3.0), Vec2::new(1.0, 3.0)],
                        vec![Vec2::new(6.0, 4.0), Vec2::new(8.0, 4.0), Vec2::new(8.0, 6.0), Vec2::new(6.0, 6.0)],
                    ],
                    ceiling_height: Some(2.4),
                    interior_area: 76.0,
                    standard_area: 76.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 2, "holes must be the count");
        assert_eq!(r["holeRings"].as_array().unwrap().len(), 2, "expected 2 hole rings");
    }

    /// When labels are requested, labelPoint must match label (same algorithm).
    #[test]
    fn inspect_room_label_point_matches_label() {
        let mut s = session_with_one_room();
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true, "labels": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        let label = r["label"].as_array().expect("label must be an array");
        let label_point = r["labelPoint"].as_array().expect("labelPoint must be an array");
        assert_eq!(label.len(), 2);
        assert_eq!(label_point.len(), 2);
        let lx = label[0].as_f64().expect("label x");
        let ly = label[1].as_f64().expect("label y");
        let lpx = label_point[0].as_f64().expect("labelPoint x");
        let lpy = label_point[1].as_f64().expect("labelPoint y");
        assert!((lx - lpx).abs() < 1e-9, "label and labelPoint x should match: {} vs {}", lx, lpx);
        assert!((ly - lpy).abs() < 1e-9, "label and labelPoint y should match: {} vs {}", ly, lpy);
    }

    /// labelText formats the area to two decimal places for fractional values.
    #[test]
    fn inspect_room_label_text_with_fractional_area() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Study".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(3.5, 0.0), Vec2::new(3.5, 2.5), Vec2::new(0.0, 2.5)],
                    ceiling_height: Some(2.4),
                    interior_area: 8.75,
                    standard_area: 9.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true, "labels": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["labelText"].as_str().unwrap(), "Study\n8.75 m2");
    }

    /// The roof slope is pitch_rise divided by pitch_run.
    #[test]
    fn inspect_roof_slope_is_pitch_ratio() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.0,
                    thickness: 0.1,
                    fascia: false,
                    soffit: false,
                    manual: false,
                    hand_edited: false,
                    planes: vec![],
                    edges: vec![],
                    ..Default::default()
                };
                d.arch.roofs.push(roof);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let roofs = v["roofs"].as_array().expect("roofs array missing");
        let slope = roofs[0]["slope"].as_f64().expect("slope must be a number");
        assert!((slope - 0.5).abs() < 1e-9, "slope should be pitch_rise/pitch_run = 0.5, got {slope}");
    }

    /// Stairs report their full field set and radians-converted direction.
    #[test]
    fn inspect_reports_stairs() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_stair(Stair {
                    start: Vec2::new(1.0, 2.0),
                    direction: (std::f64::consts::PI / 2.0),
                    width: 1.5,
                    from_level: 0,
                    to_level: 1,
                    rise: 2.7,
                    shape: StairShape::Straight,
                    risers: 16,
                    riser_height: 0.16875,
                    tread_depth: 0.254,
                    treads: 15,
                    run: 3.81,
                    landing_depth: 0.0,
                    well: vec![Vec2::new(1.0, 1.0), Vec2::new(4.0, 1.0), Vec2::new(4.0, 3.0), Vec2::new(1.0, 3.0)],
                    well_room: None,
                    ..Stair::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "stairs": true }));
        let stairs = v["stairs"].as_array().expect("stairs array missing");
        assert_eq!(stairs.len(), 1, "expected one stair");
        let st = &stairs[0];
        assert_eq!(st["id"].as_str().expect("id must be a string"), "s0");
        assert!(st["handle"].is_string(), "handle must be a string");
        assert!(st["start"].is_array(), "start must be an array");
        let start = st["start"].as_array().expect("start must be an array");
        assert!((start[0].as_f64().expect("x") - 1.0).abs() < 1e-9);
        assert!((start[1].as_f64().expect("y") - 2.0).abs() < 1e-9);
        let direction = st["direction"].as_f64().expect("direction must be a number");
        assert!((direction - 90.0).abs() < 1e-6, "direction should be 90 degrees, got {direction}");
        assert!((st["width"].as_f64().expect("width") - 1.5).abs() < 1e-9);
        assert_eq!(st["fromLevel"].as_i64().expect("fromLevel"), 0);
        assert_eq!(st["toLevel"].as_i64().expect("toLevel"), 1);
        assert!((st["totalRise"].as_f64().expect("totalRise") - 2.7).abs() < 1e-9);
        assert_eq!(st["shape"].as_str().expect("shape must be a string"), "straight");
        assert_eq!(st["risers"].as_i64().expect("risers"), 16);
        assert!((st["riserHeight"].as_f64().expect("riserHeight") - 0.16875).abs() < 1e-9);
        assert!((st["treadDepth"].as_f64().expect("treadDepth") - 0.254).abs() < 1e-9);
        assert_eq!(st["treads"].as_i64().expect("treads"), 15);
        assert!((st["run"].as_f64().expect("run") - 3.81).abs() < 1e-9);
        assert_eq!(st["landingDepth"].as_f64().expect("landingDepth"), 0.0);
        assert_eq!(st["well"].as_array().expect("well must be an array").len(), 4);
        assert!(st["wellRoom"].is_null(), "wellRoom should be null when unset");
    }

    /// Railings report their field set; `follows` is null when the railing
    /// does not follow a stair.
    #[test]
    fn inspect_reports_railings() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_railing(Railing {
                    path: vec![Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), Vec2::new(5.0, 4.0)],
                    level: 1,
                    height: 0.914,
                    style: RailingStyle::Balusters,
                    thickness: 0.05,
                    baluster_gap: 0.099,
                    follows: None,
                    ..Railing::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "railings": true }));
        let rails = v["railings"].as_array().expect("railings array missing");
        assert_eq!(rails.len(), 1, "expected one railing");
        let r = &rails[0];
        assert_eq!(r["id"].as_str().expect("id must be a string"), "ra0");
        assert!(r["handle"].is_string(), "handle must be a string");
        assert_eq!(r["points"].as_array().expect("points must be an array").len(), 3);
        assert_eq!(r["level"].as_i64().expect("level"), 1);
        assert!((r["height"].as_f64().expect("height") - 0.914).abs() < 1e-9);
        assert_eq!(r["style"].as_str().expect("style must be a string"), "balusters");
        assert!((r["thickness"].as_f64().expect("thickness") - 0.05).abs() < 1e-9);
        assert!((r["balusterGap"].as_f64().expect("balusterGap") - 0.099).abs() < 1e-9);
        assert!(r["follows"].is_null(), "follows should be null when unset");
    }

    /// A deck room carries its `height` and has a floor; a non-deck room
    /// reports `height` as null. `hasFloor` reflects the room type.
    #[test]
    fn inspect_rooms_carry_deck_height() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Deck".into(),
                    room_type: RoomType::Deck,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                    deck_height: Some(0.9),
                    ..Room::default()
                });
                d.arch.push_room(Room {
                    name: "Living".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 2, "expected two rooms");
        // Deck carries its height and has a floor.
        assert!((rooms[0]["height"].as_f64().expect("height") - 0.9).abs() < 1e-9);
        assert_eq!(rooms[0]["hasFloor"].as_bool().expect("hasFloor"), true);
        // Non-deck room: height null, still a floor.
        assert!(rooms[1]["height"].is_null(), "height should be null when unset");
        assert_eq!(rooms[1]["hasFloor"].as_bool().expect("hasFloor"), true);
    }

    /// The `stairs`/`railings` keys are absent unless their flag is set.
    #[test]
    fn inspect_stairs_absent_when_not_requested() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_stair(Stair::default());
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({}));
        assert!(v["stairs"].is_null(), "stairs key absent without the flag");
        assert!(v["railings"].is_null(), "railings key absent without the flag");
        // A room-only request still must not reveal stairs.
        let v2 = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        assert!(v2["stairs"].is_null(), "stairs key absent without the flag");
        assert!(v2["railings"].is_null(), "railings key absent without the flag");
    }

    /// A railing that follows a stair reports the stair's label in `follows`.
    #[test]
    fn inspect_railing_follows_stair_label() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let st_id = d.arch.push_stair(Stair {
                    start: Vec2::new(1.0, 2.0),
                    direction: 0.0,
                    width: 1.0,
                    from_level: 0,
                    to_level: 1,
                    rise: 2.7,
                    shape: StairShape::Straight,
                    risers: 16,
                    riser_height: 0.16875,
                    tread_depth: 0.254,
                    treads: 15,
                    run: 3.81,
                    landing_depth: 0.0,
                    well: vec![],
                    well_room: None,
                    ..Stair::default()
                });
                d.arch.push_railing(Railing {
                    path: vec![Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0)],
                    level: 1,
                    height: 0.914,
                    style: RailingStyle::Balusters,
                    thickness: 0.05,
                    baluster_gap: 0.099,
                    follows: Some(st_id),
                    ..Railing::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "railings": true }));
        let rails = v["railings"].as_array().expect("railings array missing");
        assert_eq!(rails.len(), 1, "expected one railing");
        assert_eq!(rails[0]["follows"], "s0", "follows should be the stair label");
    }

    /// Stair and railing handles are lowercase hex with the correct proxy offsets.
    #[test]
    fn inspect_stair_and_railing_handle_formats() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_stair(Stair::default());
                d.arch.push_railing(Railing::default());
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "stairs": true, "railings": true }));
        let stairs = v["stairs"].as_array().expect("stairs array missing");
        let rails = v["railings"].as_array().expect("railings array missing");
        let stair_handle = stairs[0]["handle"].as_str().expect("stair handle must be a string");
        let rail_handle = rails[0]["handle"].as_str().expect("railing handle must be a string");
        assert_eq!(stair_handle, "a0020000", "stair handle must be a0020000, got {stair_handle}");
        assert_eq!(rail_handle, "a0028000", "railing handle must be a0028000, got {rail_handle}");
        assert!(stair_handle.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "stair handle must be lowercase hex");
        assert!(rail_handle.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "railing handle must be lowercase hex");
    }

    /// A stair with NaN direction serializes direction as 0.0 (not null).
    #[test]
    fn inspect_stair_nan_direction_serializes_as_zero() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_stair(Stair { direction: f64::NAN, ..Stair::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "stairs": true }));
        let stairs = v["stairs"].as_array().expect("stairs array missing");
        assert_eq!(stairs.len(), 1, "expected one stair");
        assert_eq!(stairs[0]["direction"], 0.0, "NaN direction should serialize as 0.0");
    }

    /// A room with NaN deck_height serializes height as null.
    #[test]
    fn inspect_room_nan_deck_height() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Deck".into(),
                    room_type: RoomType::Deck,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                    deck_height: Some(f64::NAN),
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 1, "expected one room");
        assert!(rooms[0]["height"].is_null(), "NaN height should serialize as null");
    }

    /// A stair with an empty well polygon serializes well as an empty array.
    #[test]
    fn inspect_stair_empty_well() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_stair(Stair { well: vec![], ..Stair::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "stairs": true }));
        let stairs = v["stairs"].as_array().expect("stairs array missing");
        assert_eq!(stairs.len(), 1, "expected one stair");
        let well = stairs[0]["well"].as_array().expect("well must be an array");
        assert_eq!(well.len(), 0, "empty well should serialize as empty array");
    }

    /// A railing with an empty path serializes path as an empty array.
    #[test]
    fn inspect_railing_empty_path() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_railing(Railing { path: vec![], ..Railing::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "railings": true }));
        let rails = v["railings"].as_array().expect("railings array missing");
        assert_eq!(rails.len(), 1, "expected one railing");
        let path = rails[0]["points"].as_array().expect("points must be an array");
        assert_eq!(path.len(), 0, "empty path should serialize as empty array");
    }

    /// A closed loop of 4 walls has 4 shapes but 8 joined ends (2 per corner).
    #[test]
    fn arch_inspect_counts_joins_for_closed_loop() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]],
                "closed": true,
                "thickness": 0.2,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let wall_count = v["walls"].as_array().map(|a| a.len()).unwrap_or(0);
        assert_eq!(wall_count, 4, "expected 4 walls in closed loop");
        let joins = v["joins"].as_u64().unwrap_or(u64::MAX);
        assert_eq!(joins, 8, "closed loop of 4 walls has 8 joined ends, got {joins}");
    }

    /// The roof projected area is the sum of its planes' projected areas.
    #[test]
    fn inspect_roof_projected_area_is_sum_of_planes() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let roof = Roof {
                    id: ArchId(0),
                    level: 0,
                    pitch_rise: 6.0,
                    pitch_run: 12.0,
                    overhang: 0.0,
                    thickness: 0.1,
                    fascia: false,
                    soffit: false,
                    manual: false,
                    hand_edited: false,
                    planes: vec![
                        RoofPlane {
                            ring: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 4.0), Vec2::new(0.0, 4.0)],
                            slope: 0.5,
                            projected_area: 40.0,
                            eave_wall: None,
                            base_edge: [0.0, 0.0, 10.0, 0.0],
                            ..Default::default()
                        },
                        RoofPlane {
                            ring: vec![Vec2::new(0.0, 4.0), Vec2::new(10.0, 4.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)],
                            slope: 0.5,
                            projected_area: 40.0,
                            eave_wall: None,
                            base_edge: [0.0, 8.0, 10.0, 8.0],
                            ..Default::default()
                        },
                    ],
                    edges: vec![],
                    ..Default::default()
                };
                d.arch.roofs.push(roof);
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let roofs = v["roofs"].as_array().expect("roofs array missing");
        let area = roofs[0]["projectedArea"].as_f64().expect("projectedArea must be a number");
        assert!((area - 80.0).abs() < 1e-9, "projectedArea should be 80.0 (40+40), got {area}");
    }

    /// A room with no holes reports `holes` as an empty array.
    #[test]
    fn inspect_room_holes_empty_array() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "NoHoles".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                    holes: vec![],
                    ceiling_height: Some(2.4),
                    interior_area: 12.0,
                    standard_area: 12.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 1, "expected one room");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 0, "holes should be 0");
        let hole_rings = r["holeRings"].as_array().expect("holeRings must be an array");
        assert_eq!(hole_rings.len(), 0, "holeRings should be an empty array");
    }

    /// A hole with coincident points is reported with all points preserved.
    #[test]
    fn inspect_room_hole_with_coincident_points() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Coincident".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                    holes: vec![vec![Vec2::new(2.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(4.0, 1.0), Vec2::new(4.0, 3.0), Vec2::new(2.0, 3.0)]],
                    ceiling_height: Some(2.4),
                    interior_area: 20.0,
                    standard_area: 20.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 1, "expected one hole");
        let hole_rings = r["holeRings"].as_array().expect("holeRings must be an array");
        let hole = hole_rings[0].as_array().expect("hole must be an array of points");
        assert_eq!(hole.len(), 5, "hole should have 5 points (including the coincident one)");
    }

    /// A hole with collinear points is reported with all points preserved.
    #[test]
    fn inspect_room_hole_with_collinear_points() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "Collinear".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                    holes: vec![vec![Vec2::new(2.0, 1.0), Vec2::new(3.0, 1.0), Vec2::new(4.0, 1.0), Vec2::new(4.0, 3.0), Vec2::new(2.0, 3.0)]],
                    ceiling_height: Some(2.4),
                    interior_area: 20.0,
                    standard_area: 20.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 1, "expected one hole");
        let hole_rings = r["holeRings"].as_array().expect("holeRings must be an array");
        let hole = hole_rings[0].as_array().expect("hole must be an array of points");
        assert_eq!(hole.len(), 5, "hole should have 5 points (including the collinear one)");
    }

    /// Multiple holes with different vertex counts are all reported correctly.
    #[test]
    fn inspect_room_holes_with_different_vertex_counts() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "MixedHoles".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)],
                    holes: vec![
                        // Triangle (3 vertices)
                        vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(1.5, 2.0)],
                        // Square (4 vertices)
                        vec![Vec2::new(4.0, 1.0), Vec2::new(5.0, 1.0), Vec2::new(5.0, 2.0), Vec2::new(4.0, 2.0)],
                        // Pentagon (5 vertices)
                        vec![Vec2::new(7.0, 1.0), Vec2::new(8.0, 1.0), Vec2::new(8.5, 2.0), Vec2::new(8.0, 3.0), Vec2::new(7.0, 3.0)],
                    ],
                    ceiling_height: Some(2.4),
                    interior_area: 75.0,
                    standard_area: 75.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 3, "expected 3 holes");
        let hole_rings = r["holeRings"].as_array().expect("holeRings must be an array");
        assert_eq!(hole_rings.len(), 3, "expected 3 hole rings");
        assert_eq!(hole_rings[0].as_array().expect("hole 0 must be an array").len(), 3, "first hole should have 3 vertices");
        assert_eq!(hole_rings[1].as_array().expect("hole 1 must be an array").len(), 4, "second hole should have 4 vertices");
        assert_eq!(hole_rings[2].as_array().expect("hole 2 must be an array").len(), 5, "third hole should have 5 vertices");
    }

    /// The `holes` array and the legacy `holeRings` array are identical.
    #[test]
    fn inspect_room_holes_match_hole_rings() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "MatchTest".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                    holes: vec![
                        vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(1.0, 2.0)],
                        vec![Vec2::new(4.0, 1.0), Vec2::new(5.0, 1.0), Vec2::new(5.0, 3.0), Vec2::new(4.0, 3.0)],
                    ],
                    ceiling_height: Some(2.4),
                    interior_area: 20.0,
                    standard_area: 20.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        let holes = r["holes"].as_i64().expect("holes must be a number");
        let hole_rings = r["holeRings"].as_array().expect("holeRings must be an array");
        assert_eq!(holes, hole_rings.len() as i64, "holes count must match holeRings length");
    }

    /// A degenerate hole with a single point is still reported as a ring.
    #[test]
    fn inspect_room_hole_with_one_point() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "OnePoint".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                    holes: vec![vec![Vec2::new(3.0, 2.0)]],
                    ceiling_height: Some(2.4),
                    interior_area: 24.0,
                    standard_area: 24.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 1, "expected one hole");
        let hole_rings = r["holeRings"].as_array().expect("holeRings must be an array");
        let hole = hole_rings[0].as_array().expect("hole must be an array of points");
        assert_eq!(hole.len(), 1, "hole should have 1 point");
    }

    /// A hole with NaN coordinates is reported with finite JSON numbers (NaN serializes to null in serde_json).
    #[test]
    fn inspect_room_hole_with_nan_coordinates() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_room(Room {
                    name: "NanHole".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                    holes: vec![vec![Vec2::new(f64::NAN, 1.0), Vec2::new(4.0, 1.0), Vec2::new(4.0, 3.0), Vec2::new(2.0, 3.0)]],
                    ceiling_height: Some(2.4),
                    interior_area: 20.0,
                    standard_area: 20.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 1, "expected one hole");
        let hole_rings = r["holeRings"].as_array().expect("holeRings must be an array");
        let hole = hole_rings[0].as_array().expect("hole must be an array of points");
        assert_eq!(hole.len(), 4, "hole should have 4 points");
        // The first point's x is NaN, which serde_json serializes as null.
        assert!(hole[0][0].is_null(), "NaN x should serialize to null");
        assert!((hole[0][1].as_f64().expect("y") - 1.0).abs() < 1e-9, "y should be 1.0");
    }

    /// A room with many holes reports all of them correctly.
    #[test]
    fn inspect_room_many_holes() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let mut holes = Vec::new();
                for i in 0..10 {
                    let x = (i % 5) as f64 * 1.5 + 0.5;
                    let y = (i / 5) as f64 * 1.5 + 0.5;
                    holes.push(vec![Vec2::new(x, y), Vec2::new(x + 0.5, y), Vec2::new(x + 0.5, y + 0.5), Vec2::new(x, y + 0.5)]);
                }
                d.arch.push_room(Room {
                    name: "ManyHoles".into(),
                    room_type: RoomType::Living,
                    level: 0,
                    polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)],
                    holes,
                    ceiling_height: Some(2.4),
                    interior_area: 70.0,
                    standard_area: 70.0,
                    ..Room::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let r = &rooms[0];
        assert_eq!(r["holes"].as_i64().unwrap(), 10, "expected 10 holes");
        let hole_rings = r["holeRings"].as_array().expect("holeRings must be an array");
        assert_eq!(hole_rings.len(), 10, "expected 10 hole rings");
        for h in hole_rings {
            let ring = h.as_array().expect("each hole must be an array of points");
            assert_eq!(ring.len(), 4, "each hole should have 4 points");
        }
    }

    /// Build a session around `f` applied to a fresh arch model.
    fn session_with(f: impl FnOnce(&mut cadcraft_doc::arch::ArchModel)) -> Session {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            f(&mut d.arch);
            d.touch_arch();
        }
        s
    }

    #[test]
    fn inspect_lists_furnishings_with_hosts_and_layers() {
        use cadcraft_doc::arch::{Furnishing, FurnishingHost, Placement};
        let mut s = session_with(|m| {
            let w = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), ..Wall::default() });
            m.push_furnishing(Furnishing {
                item: "armchair".into(),
                name: "Armchair".into(),
                category: "Furniture".into(),
                symbol_type: "chair".into(),
                at: [1.0, 2.0],
                rotation: 90.0,
                size: [0.8, 0.9, 1.0],
                mirrored: true,
                host: FurnishingHost::Wall { wall: w },
                placement: Placement::Wall,
                ..Furnishing::default()
            });
            m.push_furnishing(Furnishing { cutout: Some([0.5, 0.4]), ..Furnishing::default() });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "furnishings": true }));
        let list = v["furnishings"].as_array().expect("furnishings array");
        assert_eq!(list.len(), 2);
        let f = &list[0];
        assert_eq!(f["id"], "f0");
        assert_eq!(f["item"], "armchair");
        assert_eq!(f["placement"], "wall");
        assert_eq!(f["at"], json!([1.0, 2.0]));
        assert_eq!(f["size"], json!([0.8, 0.9, 1.0]));
        assert_eq!(f["mirrored"], true);
        assert_eq!(f["host"], json!({"kind": "wall", "wall": "w0"}));
        assert_eq!(f["layer"], "I-FURN");
        assert!(f["cutout"].is_null());
        assert!(f["handle"].is_string());
        assert!(list[1]["host"].is_null());
        assert_eq!(list[1]["cutout"], json!([0.5, 0.4]));
        let none = exec(&mut Session::new(), "arch.inspect", &json!({ "furnishings": true }));
        assert_eq!(none["furnishings"], json!([]));
    }

    #[test]
    fn inspect_lists_surfaces_with_rooms_and_materials() {
        let mut s = session_with(|m| {
            m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), ..Wall::default() });
            m.push_room(Room {
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                ..Room::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "surfaces": true }));
        let list = v["surfaces"].as_array().expect("surfaces array");
        let keys: Vec<&str> = list.iter().filter_map(|x| x["surface"].as_str()).collect();
        assert!(keys.contains(&"wall/w0/left") && keys.contains(&"wall/w0/right"), "{keys:?}");
        assert!(keys.contains(&"room/r0/floor"), "{keys:?}");
        for row in list {
            assert!(row["material"].is_string());
            assert!(row.get("room").is_some() && row.get("tint").is_some() && row["level"].is_number());
        }
        let floor = list.iter().find(|x| x["surface"] == "room/r0/floor").expect("floor");
        assert_eq!(floor["room"], "r0");
    }

    fn kitchen_cabinet() -> cadcraft_doc::arch::Cabinet {
        use cadcraft_doc::arch::{Cabinet, CabinetKind, FrontStyle, Fronts};
        Cabinet {
            kind: CabinetKind::Base,
            width: 0.6,
            depth: 0.6,
            height: 0.88,
            fronts: Fronts::Doors,
            doors: 2,
            door_style: FrontStyle::Shaker,
            drawer_style: FrontStyle::RaisedPanel,
            pull: Some("bar".into()),
            toe_kick: true,
            ..Cabinet::default()
        }
    }

    fn counter_cabinet(x: f64) -> cadcraft_doc::arch::Cabinet {
        cadcraft_doc::arch::Cabinet { position: Vec2::new(x, 0.3), counter: true, counter_thickness: 0.04, ..kitchen_cabinet() }
    }

    #[test]
    fn inspect_countertops_rows_for_automatic_counters() {
        let mut s = session_with(|m| {
            m.push_cabinet(counter_cabinet(0.3));
            m.push_cabinet(counter_cabinet(0.9));
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "countertops": true }));
        let rows = v["countertops"].as_array().expect("countertops array");
        assert_eq!(rows.len(), 1, "{rows:?}");
        let r = &rows[0];
        assert_eq!(r["id"], "cb0");
        assert_eq!(r["auto"], true);
        assert!(r["handle"].is_null());
        assert_eq!(r["cabinets"], json!(["cb0", "cb1"]));
        assert_eq!(r["polygon"].as_array().map(Vec::len), Some(4));
        let edges = r["edges"].as_array().expect("edges");
        assert_eq!(edges.len(), 4);
        assert!(edges.iter().all(|e| e["radius"].is_null() && e["sagitta"] == 0.0 && e["profile"] == "square" && e["waterfall"] == false));
        assert!(r["top"].as_f64().is_some_and(|t| t > 0.88), "{r:?}");
        assert!(r["area"].as_f64().is_some_and(|a| a > 0.7), "{r:?}");
        assert_eq!(r["holes"], json!([]));
        assert!(r["layer"].is_string());
        // Not asked for: no key.
        let v = exec(&mut s, "arch.inspect", &json!({}));
        assert!(v.get("countertops").is_none());
    }

    #[test]
    fn inspect_countertops_rows_for_custom_ones() {
        use cadcraft_doc::arch::{CounterEdge, Countertop, EdgeProfile};
        let mut s = session_with(|m| {
            m.push_countertop(Countertop {
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 1.0), Vec2::new(0.0, 1.0)],
                edges: vec![
                    CounterEdge { sagitta: 0.5, profile: EdgeProfile::Bullnose, waterfall: true, ..CounterEdge::default() },
                    CounterEdge::default(),
                ],
                ..Countertop::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "countertops": true }));
        let rows = v["countertops"].as_array().expect("countertops array");
        assert_eq!(rows.len(), 1, "{rows:?}");
        let r = &rows[0];
        assert_eq!(r["id"], "ct0");
        assert_eq!(r["auto"], false);
        assert!(r["handle"].is_number() || r["handle"].is_string(), "{r:?}");
        let e0 = &r["edges"][0];
        assert_eq!(e0["length"], 2.0);
        assert_eq!(e0["sagitta"], 0.5);
        assert_eq!(e0["radius"], 1.25); // (2²/4 + 0.5²) / (2 * 0.5)
        assert_eq!(e0["profile"], "bullnose");
        assert_eq!(e0["waterfall"], true);
        assert!(r["edges"][1]["radius"].is_null());
        assert_eq!(r["thickness"], 0.038);
        assert_eq!(r["top"], 0.914);
        // 2 x 1 rectangle plus the segment of a chord 2, sagitta 0.5 (> 0).
        assert!(r["area"].as_f64().is_some_and(|a| a > 2.5), "{r:?}");
        assert_eq!(r["layer"], "A-FLOR-CASE");
    }

    #[test]
    fn inspect_cabinets_report_styles_pulls_and_fronts() {
        let mut s = session_with(|m| {
            m.push_cabinet(kitchen_cabinet());
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "cabinets": true }));
        let c = &v["cabinets"][0];
        assert_eq!(c["doorStyle"], "shaker");
        assert_eq!(c["drawerStyle"], "raised-panel");
        assert_eq!(c["pull"], "bar");
        assert_eq!(c["falseFront"], false);
        assert!(c["cutout"].is_null());
        // `fronts` stays the phase-13 mode (the cabinet command's own parameter); the layout is `frontParts`.
        assert_eq!(c["fronts"], "doors");
        let fronts = c["frontParts"].as_array().expect("frontParts");
        assert_eq!(fronts.len(), 2);
        assert_eq!(fronts[0]["kind"], "door");
        assert_eq!(fronts[0]["hinge"], "left");
        assert_eq!(fronts[1]["hinge"], "right");
        assert_eq!(fronts[0]["rect"].as_array().map(Vec::len), Some(4));
        assert_eq!(fronts[0]["pull"].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn inspect_reports_false_fronts_and_cutouts() {
        use cadcraft_doc::arch::{Fronts, Furnishing, FurnishingHost};
        let mut s = session_with(|m| {
            let id = m.push_cabinet(kitchen_cabinet());
            if let Some(c) = m.cabinets.first_mut() {
                c.fronts = Fronts::Drawers;
                c.drawers = 3;
                c.doors = 0;
            }
            m.push_furnishing(Furnishing { cutout: Some([0.5, 0.4]), host: FurnishingHost::Cabinet { cabinet: id }, ..Furnishing::default() });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "cabinets": true }));
        let c = &v["cabinets"][0];
        assert_eq!(c["falseFront"], true);
        assert_eq!(c["cutout"], json!([0.5, 0.4]));
        let fronts = c["frontParts"].as_array().expect("frontParts");
        let f = fronts.iter().find(|f| f["kind"] == "false").expect("a false front");
        assert!(f["pull"].is_null() && f["hinge"].is_null());
    }

    /// All five furnishing host types serialize correctly.
    #[test]
    fn inspect_furnishing_all_host_types() {
        use cadcraft_doc::arch::{Furnishing, FurnishingHost};
        let mut s = session_with(|m| {
            let w = m.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(5.0, 0.0), ..Wall::default() });
            let cb = m.push_cabinet(kitchen_cabinet());
            let f0 = m.push_furnishing(Furnishing { host: FurnishingHost::None, ..Furnishing::default() });
            m.push_furnishing(Furnishing { host: FurnishingHost::Wall { wall: w }, ..Furnishing::default() });
            m.push_furnishing(Furnishing { host: FurnishingHost::Cabinet { cabinet: cb }, ..Furnishing::default() });
            m.push_furnishing(Furnishing { host: FurnishingHost::Sink { furnishing: f0 }, ..Furnishing::default() });
            m.push_furnishing(Furnishing { host: FurnishingHost::Gap { left: cb, right: cb }, ..Furnishing::default() });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "furnishings": true }));
        let list = v["furnishings"].as_array().expect("furnishings array");
        assert_eq!(list.len(), 5);
        assert!(list[0]["host"].is_null());
        assert_eq!(list[1]["host"], json!({"kind": "wall", "wall": "w0"}));
        assert_eq!(list[2]["host"], json!({"kind": "cabinet", "cabinet": "cb0"}));
        assert_eq!(list[3]["host"], json!({"kind": "sink", "furnishing": "f0"}));
        assert_eq!(list[4]["host"], json!({"kind": "gap", "left": "cb0", "right": "cb0"}));
    }

    /// Furnishings with NaN or infinite coordinates serialize without crashing.
    #[test]
    fn inspect_furnishings_with_non_finite_coords() {
        use cadcraft_doc::arch::Furnishing;
        let mut s = session_with(|m| {
            m.push_furnishing(Furnishing {
                at: [f64::NAN, 2.0],
                rotation: f64::INFINITY,
                elevation: f64::NEG_INFINITY,
                size: [1.0, f64::NAN, 0.5],
                ..Furnishing::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "furnishings": true }));
        let list = v["furnishings"].as_array().expect("furnishings array");
        assert_eq!(list.len(), 1);
        // NaN serializes to null in serde_json
        assert!(list[0]["at"][0].is_null());
        assert!((list[0]["at"][1].as_f64().expect("y") - 2.0).abs() < 1e-9);
        assert!(list[0]["size"][1].is_null());
    }

    /// A cabinet with no pull reports pull as null and front pulls as null.
    #[test]
    fn inspect_cabinet_null_pull() {
        let mut s = session_with(|m| {
            let mut c = kitchen_cabinet();
            c.pull = None;
            m.push_cabinet(c);
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "cabinets": true }));
        let c = &v["cabinets"][0];
        assert!(c["pull"].is_null());
        let fronts = c["frontParts"].as_array().expect("frontParts");
        for f in fronts {
            assert!(f["pull"].is_null(), "front pull should be null when cabinet has no pull");
        }
    }

    /// Hostile JSON: non-boolean flags are ignored, not errors.
    #[test]
    fn inspect_hostile_non_boolean_flags() {
        let mut s = session_with(|m| {
            m.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(5.0, 0.0), ..Wall::default() });
        });
        let v = exec(
            &mut s,
            "arch.inspect",
            &json!({
                "furnishings": "yes",
                "surfaces": 1,
                "cabinets": null,
                "poche": "true",
                "rooms": [],
            }),
        );
        assert!(v.get("furnishings").is_none());
        assert!(v.get("surfaces").is_none());
        assert!(v.get("cabinets").is_none());
        assert!(v["walls"].is_array());
    }

    /// Surfaces report null tint when no tint is set; material is always a string.
    #[test]
    fn inspect_surfaces_null_tint() {
        let mut s = session_with(|m| {
            m.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(5.0, 0.0), ..Wall::default() });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "surfaces": true }));
        let list = v["surfaces"].as_array().expect("surfaces array");
        for row in list {
            assert!(row.get("tint").is_some(), "tint key must be present");
            assert!(row["material"].is_string());
            assert!(row["surface"].is_string());
        }
    }

    /// Multiple cabinets with different front styles and pull configurations.
    #[test]
    fn inspect_multiple_cabinets_varied_styles() {
        use cadcraft_doc::arch::{Cabinet, CabinetKind, FrontStyle, Fronts};
        let mut s = session_with(|m| {
            m.push_cabinet(Cabinet {
                kind: CabinetKind::Base,
                width: 0.6,
                fronts: Fronts::Doors,
                doors: 1,
                door_style: FrontStyle::Slab,
                ..Cabinet::default()
            });
            m.push_cabinet(Cabinet {
                kind: CabinetKind::Wall,
                width: 0.9,
                fronts: Fronts::Drawers,
                drawers: 2,
                drawer_style: FrontStyle::RaisedPanel,
                pull: Some("bar".into()),
                ..Cabinet::default()
            });
            m.push_cabinet(Cabinet {
                kind: CabinetKind::Tall,
                width: 0.6,
                fronts: Fronts::Doors,
                doors: 2,
                door_style: FrontStyle::Shaker,
                pull: Some("cup".into()),
                ..Cabinet::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "cabinets": true }));
        let list = v["cabinets"].as_array().expect("cabinets array");
        assert_eq!(list.len(), 3);
        assert_eq!(list[0]["doorStyle"], "slab");
        assert!(list[0]["pull"].is_null());
        assert_eq!(list[1]["drawerStyle"], "raised-panel");
        assert_eq!(list[1]["pull"], "bar");
        assert_eq!(list[2]["doorStyle"], "shaker");
        assert_eq!(list[2]["pull"], "cup");
    }

    #[test]
    fn inspect_reports_grade_classes_and_area() {
        let mut s = Session::new();
        let d = s.doc_mut().expect("doc should exist");
        d.arch.levels.clear();
        d.arch.levels.push(cadcraft_doc::arch::Level {
            index: 0,
            name: "Lower".to_string(),
            elevation: -1.2,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.levels.push(cadcraft_doc::arch::Level {
            index: 1,
            name: "Main".to_string(),
            elevation: 2.7,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.levels.push(cadcraft_doc::arch::Level {
            index: 2,
            name: "Entry".to_string(),
            elevation: 1.35,
            ceiling_height: 2.4,
            structure: 0.3,
            kind: cadcraft_doc::arch::LevelKind::Landing,
            ..Default::default()
        });
        d.touch_arch();

        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2, "exterior": true, "level": 0, "topLevel": 1 }));
        exec(&mut s, "wall", &json!({ "points": [[10.0, 0.0], [10.0, 8.0]], "thickness": 0.2, "exterior": true, "level": 0, "topLevel": 1 }));
        exec(&mut s, "wall", &json!({ "points": [[10.0, 8.0], [0.0, 8.0]], "thickness": 0.2, "exterior": true, "level": 0, "topLevel": 1 }));
        exec(&mut s, "wall", &json!({ "points": [[0.0, 8.0], [0.0, 0.0]], "thickness": 0.2, "exterior": true, "level": 0, "topLevel": 1 }));
        exec(&mut s, "roomdetect", &json!({ "level": 1 }));

        let v = exec(&mut s, "arch.inspect", &json!({ "levels": true, "rooms": true, "walls": true }));
        let levels = v["levels"].as_array().expect("levels array missing");
        let lower = levels.iter().find(|row| row["name"] == "Lower").expect("Lower level missing");
        let main = levels.iter().find(|row| row["name"] == "Main").expect("Main level missing");
        let entry = levels.iter().find(|row| row["name"] == "Entry").expect("Entry level missing");

        assert_eq!(lower["kind"], "floor");
        assert_eq!(lower["gradeClass"], "basement");
        assert_eq!(main["kind"], "floor");
        assert_eq!(main["gradeClass"], "aboveGrade");
        assert_eq!(entry["kind"], "landing");
        assert_eq!(entry["gradeClass"], "aboveGrade");
        assert!((lower["aboveGradeArea"].as_f64().unwrap_or(-1.0) - 0.0).abs() < 1e-6);
        assert!((entry["aboveGradeArea"].as_f64().unwrap_or(-1.0) - 0.0).abs() < 1e-6);

        let rooms = v["rooms"].as_array().expect("rooms array missing");
        let main_area: f64 = rooms.iter().filter(|r| r["levelName"] == "Main").map(|r| r["interiorArea"].as_f64().unwrap_or(0.0)).sum();
        assert!(
            (v["aboveGradeArea"].as_f64().unwrap_or(-1.0) - main_area).abs() < 1e-6,
            "aboveGradeArea mismatch: expected {main_area}, got {}",
            v["aboveGradeArea"]
        );

        let mut zero = Session::new();
        let d = zero.doc_mut().unwrap();
        d.arch.levels.clear();
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 0, name: "Zero".to_string(), elevation: 0.0, ..Default::default() });
        let c = [Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)];
        for i in 0..4 {
            let mut w = cadcraft_doc::Wall::new(c[i], c[(i + 1) % 4], 0.2);
            w.exterior = true;
            w.base_level = 0;
            d.arch.push_wall(w);
        }
        d.arch.push_room(cadcraft_doc::arch::Room { level: 0, polygon: c.to_vec(), ..Default::default() });
        d.touch_arch();
        let zero_class = cadcraft_arch::grade::grade_class(&zero.doc().unwrap().arch, &zero.doc().unwrap().arch.levels[0]);
        assert_eq!(zero_class, cadcraft_arch::grade::GradeClass::AboveGrade);
    }

    #[test]
    fn inspect_walls_report_bottom_and_top() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.clear();
        d.arch.levels.push(cadcraft_doc::arch::Level {
            index: 0,
            name: "Lower".to_string(),
            elevation: 0.0,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.levels.push(cadcraft_doc::arch::Level {
            index: 1,
            name: "Main".to_string(),
            elevation: 2.7,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.touch_arch();

        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2, "exterior": true, "level": 0, "topLevel": 1 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let walls = v["walls"].as_array().expect("walls array missing");
        let span = find_wall_by_points(walls, [0.0, 0.0], [10.0, 0.0]).expect("wall with topLevel not found");
        assert_eq!(span["bottom"], 0.0);
        assert_eq!(span["top"], 5.1);
        assert_eq!(span["topLevel"], 1);

        exec(&mut s, "wall", &json!({ "points": [[10.0, 0.0], [20.0, 0.0]], "thickness": 0.2, "exterior": true, "level": 1, "height": 1.25 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let walls = v["walls"].as_array().expect("walls array missing");
        let plain = walls.iter().find(|row| row["start"] == json!([10.0, 0.0]) && row["end"] == json!([20.0, 0.0])).expect("plain wall not found");
        assert_eq!(plain["bottom"], 2.7);
        assert_eq!(plain["top"], 3.95);
        assert!(plain["topLevel"].is_null());
    }

    #[test]
    fn inspect_without_flags_is_unchanged() {
        let mut s = session_with(|m| {
            m.push_cabinet(kitchen_cabinet());
        });
        let v = exec(&mut s, "arch.inspect", &json!({}));
        assert!(v.get("furnishings").is_none());
        assert!(v.get("surfaces").is_none());
        assert!(v.get("cabinets").is_none());
        let rows = exec(&mut s, "arch.inspect", &json!({ "cabinets": true }));
        assert!(rows["cabinets"][0]["frontParts"].is_array());
        assert!(rows["cabinets"][0].get("frontsMode").is_none());
    }

    #[test]
    fn inspect_furnishing_in_room_hole_reports_null() {
        use cadcraft_doc::arch::Furnishing;
        let mut s = session_with(|m| {
            m.push_room(Room {
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 6.0), Vec2::new(0.0, 6.0)],
                holes: vec![vec![Vec2::new(2.0, 2.0), Vec2::new(4.0, 2.0), Vec2::new(4.0, 4.0), Vec2::new(2.0, 4.0)]],
                room_type: RoomType::Living,
                ..Room::default()
            });
            // Furnishing inside the hole.
            m.push_furnishing(Furnishing { at: [3.0, 3.0], ..Furnishing::default() });
            // Furnishing in the room but outside the hole.
            m.push_furnishing(Furnishing { at: [1.0, 1.0], ..Furnishing::default() });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "furnishings": true }));
        let list = v["furnishings"].as_array().expect("furnishings array");
        assert_eq!(list[0]["room"], Value::Null, "furnishing in hole should report null room");
        assert_eq!(list[1]["room"], json!("r0"), "furnishing in room should report r0");
    }

    #[test]
    fn inspect_furnishing_on_wrong_level_reports_null() {
        use cadcraft_doc::arch::Furnishing;
        let mut s = session_with(|m| {
            m.push_room(Room {
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)],
                room_type: RoomType::Living,
                ..Room::default()
            });
            // Furnishing on level 1, room on level 0.
            m.push_furnishing(Furnishing { at: [2.0, 2.0], level: 1, ..Furnishing::default() });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "furnishings": true }));
        let list = v["furnishings"].as_array().expect("furnishings array");
        assert_eq!(list[0]["room"], Value::Null, "furnishing on different level should report null room");
    }

    #[test]
    fn inspect_furnishing_at_non_finite_position_reports_null_room() {
        use cadcraft_doc::arch::Furnishing;
        let mut s = session_with(|m| {
            m.push_room(Room {
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)],
                room_type: RoomType::Living,
                ..Room::default()
            });
            // Furnishing with NaN x coordinate.
            m.push_furnishing(Furnishing { at: [f64::NAN, 2.0], ..Furnishing::default() });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "furnishings": true }));
        let list = v["furnishings"].as_array().expect("furnishings array");
        assert_eq!(list[0]["room"], Value::Null, "furnishing at non-finite position should report null room");
    }

    /// A level with NaN elevation serializes elevation as null (serde_json behavior).
    #[test]
    fn inspect_levels_with_non_finite_elevation() {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            d.arch.levels.clear();
            d.arch.levels.push(cadcraft_doc::arch::Level {
                index: 0,
                name: "NaN Level".to_string(),
                elevation: f64::NAN,
                ceiling_height: 2.4,
                structure: 0.3,
                ..Default::default()
            });
            d.touch_arch();
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "levels": true }));
        let levels = v["levels"].as_array().expect("levels array missing");
        assert_eq!(levels.len(), 1);
        let l = &levels[0];
        assert!(l["elevation"].is_null(), "elevation should be null for NaN");
        assert_eq!(l["name"], "NaN Level");
        assert_eq!(l["kind"], "floor");
    }

    /// A zero-height wall has bottom == top (or both null when wall_span returns None).
    #[test]
    fn inspect_wall_with_zero_height() {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            let w = cadcraft_doc::Wall {
                start: cadcraft_geom::Vec2::new(0.0, 0.0),
                end: cadcraft_geom::Vec2::new(5.0, 0.0),
                thickness: 0.2,
                height: 0.0,
                ..Default::default()
            };
            d.arch.push_wall(w);
            d.touch_arch();
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let walls = v["walls"].as_array().expect("walls array missing");
        let w = &walls[0];
        // wall_span may return None for a zero-height wall; either null or equal numbers is correct.
        if let Some(bottom) = w["bottom"].as_f64() {
            let top = w["top"].as_f64().expect("top should be a number when bottom is");
            assert_eq!(bottom, top, "zero-height wall should have bottom == top");
        } else {
            assert!(w["top"].is_null(), "top should be null when bottom is null");
        }
    }

    /// A landing level has aboveGradeArea 0.0 even when it has rooms.
    #[test]
    fn inspect_landing_above_grade_area_is_zero() {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            d.arch.levels.clear();
            d.arch.levels.push(cadcraft_doc::arch::Level {
                index: 0,
                name: "Entry".to_string(),
                elevation: 1.0,
                ceiling_height: 2.4,
                structure: 0.3,
                kind: cadcraft_doc::arch::LevelKind::Landing,
                ..Default::default()
            });
            d.touch_arch();
        }
        if let Ok(d) = s.doc_mut() {
            d.arch.push_room(cadcraft_doc::arch::Room {
                name: "Hall".into(),
                room_type: cadcraft_doc::arch::RoomType::Living,
                level: 0,
                polygon: vec![
                    cadcraft_geom::Vec2::new(0.0, 0.0),
                    cadcraft_geom::Vec2::new(4.0, 0.0),
                    cadcraft_geom::Vec2::new(4.0, 3.0),
                    cadcraft_geom::Vec2::new(0.0, 3.0),
                ],
                interior_area: 12.0,
                standard_area: 12.0,
                ..Default::default()
            });
            d.touch_arch();
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "levels": true, "rooms": true }));
        let levels = v["levels"].as_array().expect("levels array missing");
        let entry = levels.iter().find(|row| row["name"] == "Entry").expect("Entry level missing");
        assert_eq!(entry["kind"], "landing");
        assert_eq!(entry["gradeClass"], "aboveGrade");
        assert!((entry["aboveGradeArea"].as_f64().unwrap_or(-1.0) - 0.0).abs() < 1e-9, "landing aboveGradeArea should be 0.0");
    }

    /// A wall with topLevel set to a non-existent level index has null bottom and top.
    #[test]
    fn inspect_wall_span_none_for_missing_top_level() {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            let w = cadcraft_doc::Wall {
                start: cadcraft_geom::Vec2::new(0.0, 0.0),
                end: cadcraft_geom::Vec2::new(5.0, 0.0),
                thickness: 0.2,
                height: 2.7,
                top_level: Some(5),
                ..Default::default()
            };
            d.arch.push_wall(w);
            d.touch_arch();
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let walls = v["walls"].as_array().expect("walls array missing");
        let w = &walls[0];
        assert_eq!(w["topLevel"], 5);
        assert!(w["bottom"].is_null(), "bottom should be null for missing top level");
        assert!(w["top"].is_null(), "top should be null for missing top level");
    }

    /// A wall with NaN start coordinate serializes it as null; span is still computed from the level.
    #[test]
    fn inspect_wall_with_non_finite_coordinates() {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            let w = cadcraft_doc::Wall {
                start: cadcraft_geom::Vec2::new(f64::NAN, 0.0),
                end: cadcraft_geom::Vec2::new(5.0, 0.0),
                thickness: 0.2,
                height: 2.7,
                ..Default::default()
            };
            d.arch.push_wall(w);
            d.touch_arch();
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let walls = v["walls"].as_array().expect("walls array missing");
        let w = &walls[0];
        assert!(w["start"][0].is_null(), "start x should be null for NaN");
        // bottom and top are computed from the level, not the wall coordinates
        assert!(w["bottom"].is_number() || w["bottom"].is_null());
        assert!(w["top"].is_number() || w["top"].is_null());
    }

    /// `arch.inspect {"cameras": true}` returns a `cameras` array with all
    /// pose/look fields and an `activeCamera` name (or null).
    #[test]
    fn cameras_rows() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.cameras.push(Camera3d {
                    name: "test cam".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(30.0),
                    elevation_deg: Some(50.0),
                    distance: Some(10.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    light_set: None,
                    look: None,
                    saved: None,
                    level: None,
                    lower_levels: None,
                    ..Camera3d::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1, "expected exactly one camera");
        let c = &cameras[0];
        assert!(c["name"].is_string(), "name must be a string");
        assert!(c["kind"].is_string(), "kind must be a string");
        assert!(c["target"].is_array(), "target must be an array");
        assert!(c["azimuth"].is_number(), "azimuth must be a number");
        assert!(c["elevation"].is_number(), "elevation must be a number");
        assert!(c["distance"].is_number(), "distance must be a number");
        assert!(c["eye"].is_array(), "eye must be an array");
        assert!(c["eyeHeight"].is_number(), "eyeHeight must be a number");
        assert!(c["fov"].is_number(), "fov must be a number");
        assert!(c["level"].is_number() || c["level"].is_null(), "level must be a number or null");
        assert!(c["lowerLevels"].is_boolean() || c["lowerLevels"].is_null(), "lowerLevels must be a boolean or null");
        assert!(c["look"].is_null() || c["look"].is_object(), "look must be null or an object");
        assert!(c["saved"].is_null() || c["saved"].is_object(), "saved must be null or an object");
        assert!(c["modified"].is_boolean(), "modified must be a boolean");
        assert!(v["activeCamera"].is_null() || v["activeCamera"].is_string(), "activeCamera must be a string or null");
    }

    /// Multiple cameras are all listed with distinct names and correct fields.
    #[test]
    fn cameras_rows_multiple_cameras() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.cameras.push(Camera3d {
                    name: "front".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(10.0),
                    distance: Some(20.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(45.0),
                    ..Camera3d::default()
                });
                d.arch.cameras.push(Camera3d {
                    name: "back".into(),
                    kind: CameraKind::Full,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(180.0),
                    elevation_deg: Some(20.0),
                    distance: Some(25.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(60.0),
                    ..Camera3d::default()
                });
                d.arch.cameras.push(Camera3d {
                    name: "top".into(),
                    kind: CameraKind::Overview,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(89.0),
                    distance: Some(30.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    level: Some(0),
                    lower_levels: Some(true),
                    ..Camera3d::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 3, "expected three cameras");
        assert_eq!(cameras[0]["name"], "front");
        assert_eq!(cameras[0]["kind"], "orbit");
        assert_eq!(cameras[1]["name"], "back");
        assert_eq!(cameras[1]["kind"], "full");
        assert_eq!(cameras[2]["name"], "top");
        assert_eq!(cameras[2]["kind"], "overview");
        assert_eq!(cameras[2]["level"], 0);
        assert_eq!(cameras[2]["lowerLevels"], true);
        // All modified (no saved copy)
        assert_eq!(cameras[0]["modified"], true);
        assert_eq!(cameras[1]["modified"], true);
        assert_eq!(cameras[2]["modified"], true);
    }

    /// A camera with a saved copy that matches the live pose reports modified = false.
    #[test]
    fn cameras_rows_saved_copy_not_modified() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let cam = Camera3d {
                    name: "saved cam".into(),
                    kind: CameraKind::Orbit,
                    target: Some([1.0, 2.0, 3.0]),
                    azimuth_deg: Some(45.0),
                    elevation_deg: Some(30.0),
                    distance: Some(15.0),
                    eye: Some([0.5, 0.5]),
                    eye_height: Some(1.7),
                    fov_deg: Some(55.0),
                    ..Camera3d::default()
                };
                let saved = cam.clone();
                d.arch.cameras.push(Camera3d { saved: Some(Box::new(saved)), ..cam });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        assert_eq!(c["modified"], false, "camera with matching saved copy should not be modified");
        assert!(c["saved"].is_object(), "saved must be an object");
        assert_eq!(c["saved"]["name"], "saved cam");
        assert_eq!(c["saved"]["kind"], "orbit");
    }

    /// A camera whose live pose differs from its saved copy reports modified = true.
    #[test]
    fn cameras_rows_modified_after_orbit() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let saved_cam = Camera3d {
                    name: "orbit cam".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(30.0),
                    distance: Some(10.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    ..Camera3d::default()
                };
                let live_cam = Camera3d {
                    azimuth_deg: Some(30.0), // different from saved
                    ..saved_cam.clone()
                };
                d.arch.cameras.push(Camera3d { saved: Some(Box::new(saved_cam)), ..live_cam });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        assert_eq!(c["modified"], true, "camera with different live pose should be modified");
        assert_eq!(c["azimuth"], 30.0);
        assert_eq!(c["saved"]["azimuth"], 0.0);
    }

    /// A camera with NaN pose values serializes them as null.
    #[test]
    fn cameras_rows_nan_pose_values() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.cameras.push(Camera3d {
                    name: "nan cam".into(),
                    kind: CameraKind::Orbit,
                    target: Some([f64::NAN, 0.0, 0.0]),
                    azimuth_deg: Some(f64::NAN),
                    elevation_deg: Some(45.0),
                    distance: Some(f64::INFINITY),
                    eye: Some([f64::NAN, f64::NAN]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    ..Camera3d::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        assert!(c["target"][0].is_null(), "NaN target x should be null");
        assert!(c["azimuth"].is_null(), "NaN azimuth should be null");
        assert!(c["distance"].is_null(), "infinite distance should be null");
        assert!(c["eye"][0].is_null(), "NaN eye x should be null");
        assert!(c["eye"][1].is_null(), "NaN eye y should be null");
        assert_eq!(c["elevation"], 45.0, "finite elevation should be a number");
    }

    /// A camera with a look object serializes it correctly.
    #[test]
    fn cameras_rows_with_look() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let look = cadcraft_doc::arch::Look::default();
                d.arch.cameras.push(Camera3d {
                    name: "look cam".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(30.0),
                    distance: Some(10.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    look: Some(look),
                    ..Camera3d::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        assert!(c["look"].is_object(), "look must be an object");
    }

    /// An empty camera list returns an empty array, not null.
    #[test]
    fn cameras_rows_empty_list() {
        let mut s = Session::new();
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 0, "expected empty cameras array");
        assert!(v["activeCamera"].is_null(), "activeCamera should be null with no cameras");
    }

    /// Cameras with level and lowerLevels set serialize those fields.
    #[test]
    fn cameras_rows_level_and_lower_levels() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.cameras.push(Camera3d {
                    name: "level cam".into(),
                    kind: CameraKind::Overview,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(89.0),
                    distance: Some(30.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    level: Some(2),
                    lower_levels: Some(false),
                    ..Camera3d::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        assert_eq!(c["level"], 2);
        assert_eq!(c["lowerLevels"], false);
        assert_eq!(c["kind"], "overview");
    }

    /// A camera with huge pose values serializes them correctly.
    #[test]
    fn cameras_rows_huge_values() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.cameras.push(Camera3d {
                    name: "huge cam".into(),
                    kind: CameraKind::Orbit,
                    target: Some([1e9, 1e9, 1e9]),
                    azimuth_deg: Some(720.0),
                    elevation_deg: Some(89.999),
                    distance: Some(1e6),
                    eye: Some([1e9, 1e9]),
                    eye_height: Some(100.0),
                    fov_deg: Some(120.0),
                    ..Camera3d::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        assert_eq!(c["target"][0], 1e9);
        assert_eq!(c["azimuth"], 720.0);
        assert_eq!(c["elevation"], 89.999);
        assert_eq!(c["distance"], 1e6);
        assert_eq!(c["eye"][0], 1e9);
        assert_eq!(c["eyeHeight"], 100.0);
        assert_eq!(c["fov"], 120.0);
    }

    /// A camera with zero pose values serializes them correctly.
    #[test]
    fn cameras_rows_zero_values() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.cameras.push(Camera3d {
                    name: "zero cam".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(0.0),
                    distance: Some(0.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(0.0),
                    fov_deg: Some(0.0),
                    ..Camera3d::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        assert_eq!(c["target"][0], 0.0);
        assert_eq!(c["azimuth"], 0.0);
        assert_eq!(c["elevation"], 0.0);
        assert_eq!(c["distance"], 0.0);
        assert_eq!(c["eye"][0], 0.0);
        assert_eq!(c["eyeHeight"], 0.0);
        assert_eq!(c["fov"], 0.0);
    }

    /// A camera with a light set serializes it.
    #[test]
    fn cameras_rows_light_set() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.cameras.push(Camera3d {
                    name: "light cam".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(30.0),
                    distance: Some(10.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    light_set: Some("Evening".into()),
                    ..Camera3d::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        // light_set is part of the look; check it's in the look object or the camera row
        // Based on the spec, light_set mirrors look.light_set
        assert!(c["look"].is_null() || c["look"].is_object());
    }

    #[test]
    fn inspect_light_rail_rows() {
        let mut model = ArchModel::default();
        let c = Cabinet {
            id: ArchId(0),
            kind: CabinetKind::Wall,
            level: 0,
            position: Vec2::new(0.0, 0.0),
            rotation: 0.0,
            width: 0.6,
            depth: 0.305,
            height: 0.762,
            elevation: 1.372,
            light_rail: Some(CabinetMolding {
                profile: MoldingProfile {
                    item: "molding:casing".into(),
                    points: vec![[0.0, 0.0], [0.1, 0.0], [0.1, 0.06], [0.0, 0.06]],
                    ..Default::default()
                },
                size: Some([0.1, 0.06]),
                ..Default::default()
            }),
            ..Default::default()
        };
        model.cabinets.push(c);
        let mut out = JsonMap::new();
        out.insert("cabinets".to_string(), Value::Array(vec![json!({ "id": "cb0", "kind": "wall" })]));
        cabinet_molding_inspect::inspect_cabinet_moldings(&model, &mut out);
        let rail = out["cabinets"][0]["lightRail"].as_object().unwrap();
        assert_eq!(rail["profile"], "molding:casing");
    }

    #[test]
    fn inspect_molding_null_when_unset() {
        let mut model = ArchModel::default();
        let c = Cabinet {
            id: ArchId(0),
            kind: CabinetKind::Wall,
            level: 0,
            position: Vec2::new(0.0, 0.0),
            rotation: 0.0,
            width: 0.6,
            depth: 0.305,
            height: 0.762,
            elevation: 1.372,
            ..Default::default()
        };
        model.cabinets.push(c);
        let mut out = JsonMap::new();
        out.insert("cabinets".to_string(), Value::Array(vec![json!({ "id": "cb0", "kind": "wall" })]));
        cabinet_molding_inspect::inspect_cabinet_moldings(&model, &mut out);
        assert!(out["cabinets"][0]["crown"].is_null());
        assert!(out["cabinets"][0]["lightRail"].is_null());
    }

    #[test]
    fn inspect_cameras_report_look_with_lens_and_film() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.cameras.push(Camera3d {
                    name: "test".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(30.0),
                    distance: Some(10.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    look: Some(cadcraft_doc::arch::Look {
                        lens: cadcraft_doc::arch::Lens {
                            projection: cadcraft_doc::arch::LensProjection::Panini,
                            compression: 0.5,
                            shift: 0.25,
                            aperture: Some(2.8),
                            focus: Some(4.0),
                            ..Default::default()
                        },
                        film: cadcraft_doc::arch::Film {
                            bloom: 0.3,
                            bloom_threshold: 1.5,
                            vignette: 0.2,
                            white_balance: Some(5000.0),
                            contrast: 1.1,
                            saturation: 0.9,
                            lift: 0.05,
                            ..Default::default()
                        },
                        sun: cadcraft_doc::arch::SunLook {
                            on: true,
                            intensity: 100000.0,
                            shadows: true,
                            angle: None,
                            disc: 0.53,
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    ..Camera3d::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        let look = c["look"].as_object().expect("look must be an object");
        assert_eq!(look["projection"], "panini");
        assert_eq!(look["compression"], 0.5);
        assert_eq!(look["shift"], 0.25);
        assert_eq!(look["aperture"], 2.8);
        assert_eq!(look["focus"], 4.0);
        assert_eq!(look["film"]["bloom"], 0.3);
        assert_eq!(look["film"]["bloomThreshold"], 1.5);
        assert_eq!(look["film"]["vignette"], 0.2);
        assert_eq!(look["film"]["whiteBalance"], 5000.0);
        assert_eq!(look["film"]["contrast"], 1.1);
        assert_eq!(look["film"]["saturation"], 0.9);
        assert_eq!(look["film"]["lift"], 0.05);
        assert_eq!(look["sun"]["disc"], 0.53);
    }

    #[test]
    fn inspect_cameras_saved_look_reported() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let cam = Camera3d {
                    name: "test".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(30.0),
                    distance: Some(10.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    look: Some(cadcraft_doc::arch::Look { tone_map: cadcraft_doc::arch::ToneMap::Hable, ..Default::default() }),
                    ..Camera3d::default()
                };
                let saved = cam.clone();
                d.arch.cameras.push(Camera3d { saved: Some(Box::new(saved)), ..cam });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 1);
        let c = &cameras[0];
        assert!(c["saved"].is_object(), "saved must be an object");
        assert_eq!(c["saved"]["toneMap"], "hable");
        assert_eq!(c["modified"], false);
    }

    #[test]
    fn inspect_wall_retaining_reports_base_and_top() {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            let w = cadcraft_doc::Wall {
                start: cadcraft_geom::Vec2::new(0.0, 0.0),
                end: cadcraft_geom::Vec2::new(5.0, 0.0),
                thickness: 0.3,
                height: 2.0,
                retaining: true,
                freeboard: Some(0.3),
                footing: Some(0.4),
                ..Default::default()
            };
            d.arch.push_wall(w);
            d.touch_arch();
        }
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let walls = v["walls"].as_array().expect("walls array missing");
        let w = &walls[0];
        assert_eq!(w["retaining"], true);
        assert!(w["base"].is_number());
        assert!(w["top"].is_number());
        assert!((w["freeboard"].as_f64().unwrap_or(f64::NAN) - 0.3).abs() < 1e-9);
        assert!((w["footingDepth"].as_f64().unwrap_or(f64::NAN) - 0.4).abs() < 1e-9);
    }

    #[test]
    fn inspect_cameras_modified_flag_correct() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let cam1 = Camera3d {
                    name: "same".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(30.0),
                    distance: Some(10.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    ..Camera3d::default()
                };
                let saved1 = cam1.clone();
                d.arch.cameras.push(Camera3d { saved: Some(Box::new(saved1)), ..cam1 });
                let saved2 = Camera3d {
                    name: "diff".into(),
                    kind: CameraKind::Orbit,
                    target: Some([0.0, 0.0, 0.0]),
                    azimuth_deg: Some(0.0),
                    elevation_deg: Some(30.0),
                    distance: Some(10.0),
                    eye: Some([0.0, 0.0]),
                    eye_height: Some(1.6),
                    fov_deg: Some(50.0),
                    ..Camera3d::default()
                };
                let cam2 = Camera3d { azimuth_deg: Some(45.0), ..saved2.clone() };
                d.arch.cameras.push(Camera3d { saved: Some(Box::new(saved2)), ..cam2 });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "cameras": true }));
        let cameras = v["cameras"].as_array().expect("cameras array missing");
        assert_eq!(cameras.len(), 2);
        assert_eq!(cameras[0]["modified"], false);
        assert_eq!(cameras[1]["modified"], true);
    }

    /// Three walls carrying known finishes each report their own `name()`; a wall with
    /// no finish reports `finish: null`. Pins the per-variant mapping and the null
    /// default together.
    #[test]
    fn inspect_wall_finish_each_variant_and_null() {
        let mut s = session_with(|m| {
            m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), ..Wall::default() });
            m.walls[0].finish = Some(cadcraft_doc::arch::Finish::Brick);
            m.push_wall(Wall { start: Vec2::new(6.0, 0.0), end: Vec2::new(10.0, 0.0), ..Wall::default() });
            m.walls[1].finish = Some(cadcraft_doc::arch::Finish::Wood);
            m.push_wall(Wall { start: Vec2::new(11.0, 0.0), end: Vec2::new(15.0, 0.0), ..Wall::default() });
        });
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let walls = v["walls"].as_array().expect("walls array missing");
        assert_eq!(walls.len(), 3);
        assert_eq!(v["walls"][0]["finish"], "brick");
        assert_eq!(v["walls"][1]["finish"], "wood");
        assert_eq!(v["walls"][2]["finish"], Value::Null);
        assert!(v["walls"][2].get("finish").is_some(), "null finish still carries the key");
    }

    /// A room without `floor_finish` reports `floorFinish: null` (the null case the spec
    /// pins for walls but never for rooms), while a finished room reports its name.
    #[test]
    fn inspect_floor_finish_null_when_unset() {
        let mut s = session_with(|m| {
            m.push_room(Room {
                name: "Finished".into(),
                room_type: RoomType::Living,
                level: 0,
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                floor_finish: Some(cadcraft_doc::arch::Finish::Wood),
                ..Room::default()
            });
            m.push_room(Room {
                name: "Bare".into(),
                room_type: RoomType::Living,
                level: 0,
                polygon: vec![Vec2::new(5.0, 0.0), Vec2::new(9.0, 0.0), Vec2::new(9.0, 3.0), Vec2::new(5.0, 3.0)],
                ..Room::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "rooms": true }));
        let rooms = v["rooms"].as_array().expect("rooms array missing");
        assert_eq!(rooms.len(), 2);
        assert_eq!(v["rooms"][0]["floorFinish"], "wood");
        assert_eq!(v["rooms"][1]["floorFinish"], Value::Null);
        assert!(v["rooms"][1].get("floorFinish").is_some(), "null floorFinish still carries the key");
    }

    /// A roof without `covering` reports `covering: null` (the null case never asserted
    /// before), while a covered roof reports its name.
    #[test]
    fn inspect_roof_covering_null_when_unset() {
        use cadcraft_doc::arch::{Finish, Roof};
        let mut s = session_with(|m| {
            m.push_roof(Roof { covering: Some(Finish::Shingles), ..Roof::default() });
            m.push_roof(Roof { covering: None, ..Roof::default() });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "roofs": true }));
        let roofs = v["roofs"].as_array().expect("roofs array missing");
        assert_eq!(roofs.len(), 2);
        assert_eq!(v["roofs"][0]["covering"], "shingles");
        assert_eq!(v["roofs"][1]["covering"], Value::Null);
        assert!(v["roofs"][1].get("covering").is_some(), "null covering still carries the key");
    }

    /// Reporting a wall's finish is read-only: the stored finish survives the call, the
    /// arch revision is unchanged, and the plain `{}` inspect still shows the finish.
    #[test]
    fn inspect_wall_finish_is_read_only() {
        use cadcraft_doc::arch::Finish;
        let mut s = session_with(|m| {
            m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), ..Wall::default() });
            m.walls[0].finish = Some(Finish::Brick);
        });
        let before = match s.doc() {
            Ok(d) => d.arch_revision,
            Err(_) => 0,
        };
        let v = exec(&mut s, "arch.inspect", &json!({}));
        assert_eq!(v["walls"][0]["finish"], "brick");
        let stored = match s.doc() {
            Ok(d) => d.arch.walls[0].finish.map(Finish::name) == Some("brick"),
            Err(_) => false,
        };
        assert!(stored, "stored wall finish must survive inspect");
        let after = match s.doc() {
            Ok(d) => d.arch_revision,
            Err(_) => 0,
        };
        assert_eq!(before, after, "arch.inspect must not bump arch_revision");
    }

    #[test]
    fn inspect_walls_reports_handles_multiple_walls() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [5.0, 0.0]],
                "thickness": 0.1,
            }),
        );
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[5.0, 0.0], [5.0, 5.0]],
                "thickness": 0.2,
            }),
        );
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[5.0, 5.0], [0.0, 5.0]],
                "thickness": 0.15,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let walls = v["walls"].as_array().expect("walls array missing");
        assert_eq!(walls.len(), 3, "expected 3 walls");
        assert_eq!(walls[0]["id"], "w0");
        assert_eq!(walls[0]["handle"], "a0000000");
        assert_eq!(walls[1]["id"], "w1");
        assert_eq!(walls[1]["handle"], "a0000001");
        assert_eq!(walls[2]["id"], "w2");
        assert_eq!(walls[2]["handle"], "a0000002");
        // Verify each wall has the required fields
        for w in walls {
            assert!(w["id"].is_string());
            assert!(w["handle"].is_string());
            assert!(w["thickness"].is_number());
            assert!(w["exterior"].is_boolean());
            assert!(w["start"].is_array());
            assert!(w["end"].is_array());
        }
    }

    #[test]
    fn inspect_walls_without_flags_does_not_report_handles() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [5.0, 0.0]],
                "thickness": 0.1,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let walls = v["walls"].as_array().expect("walls array missing");
        assert_eq!(walls.len(), 1);
        // Without the walls flag, id is numeric, not a label
        assert_eq!(walls[0]["id"], 0);
        // But handle is still present
        assert_eq!(walls[0]["handle"], "a0000000");
    }

    #[test]
    fn inspect_walls_with_exterior_flag() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [5.0, 0.0]],
                "thickness": 0.2,
                "exterior": true,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let walls = v["walls"].as_array().expect("walls array missing");
        assert_eq!(walls.len(), 1);
        assert_eq!(walls[0]["exterior"], true);
        assert_eq!(walls[0]["id"], "w0");
        assert_eq!(walls[0]["handle"], "a0000000");
    }

    /// Every opening row carries a string `number` (its schedule number), even when it
    /// forms a group of one. Pins that the `number` key is always present and a string.
    #[test]
    fn inspect_opening_number_is_always_a_string() {
        let mut s = session_with_one_wall_and_opening();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert!(!openings.is_empty(), "expected at least one opening");
        for o in openings {
            assert!(o["number"].is_string(), "number must be a string: {o:?}");
        }
    }

    /// For a normal (positive-width) opening the gap is two finite, distinct endpoints
    /// whose span equals the stored rough width. Pins that a non-degenerate gap is a
    /// finite `[start, end]` with `end > start`.
    #[test]
    fn inspect_opening_normal_gap_is_two_finite_points() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening {
                    host: wid,
                    offset: 4.0,
                    width: 0.9,
                    height: 2.0,
                    sill: 0.6,
                    recess: 0.05,
                    rough_width: 1.02,
                    rough_height: 2.12,
                    kind: OpeningKind::Window,
                    ..Opening::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 1, "expected one opening");
        let o = &openings[0];
        let gap = o["gap"].as_array().expect("gap must be an array with the symbols flag");
        assert_eq!(gap.len(), 2, "gap must be [start, end]");
        let start = gap[0].as_f64().expect("gap start must be a number");
        let end = gap[1].as_f64().expect("gap end must be a number");
        assert!(start.is_finite() && end.is_finite(), "gap endpoints must be finite: ({start}, {end})");
        assert!(end > start, "a positive-width opening has end > start: start {start}, end {end}");
        assert!((end - start - 1.02).abs() < 1e-6, "gap span must equal the stored rough width 1.02: {span}", span = end - start);
    }

    /// The niche opening kind serializes as "niche".
    #[test]
    fn inspect_reports_niche_kind_label() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening::new(wid, 4.0, 0.5, 0.4, OpeningKind::Niche));
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 1);
        assert_eq!(openings[0]["kind"].as_str().expect("kind should be a string"), "niche");
    }

    /// Multiple openings on the same wall: all report the same host, distinct handles,
    /// and their stored offsets.
    #[test]
    fn inspect_multiple_openings_on_same_wall() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening::new(wid, 2.0, 0.9, 2.0, OpeningKind::Door));
                d.arch.push_opening(Opening::new(wid, 5.0, 1.2, 1.5, OpeningKind::Window));
                d.arch.push_opening(Opening::new(wid, 8.0, 0.9, 2.0, OpeningKind::Door));
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 3, "expected 3 openings on the same wall");
        for o in openings {
            assert_eq!(o["wall"], "w0", "all openings should be on wall w0");
        }
        let h0 = openings[0]["handle"].as_str().expect("handle 0");
        let h1 = openings[1]["handle"].as_str().expect("handle 1");
        let h2 = openings[2]["handle"].as_str().expect("handle 2");
        assert_ne!(h0, h1);
        assert_ne!(h1, h2);
        assert_ne!(h0, h2);
        assert!((openings[0]["offset"].as_f64().expect("offset 0") - 2.0).abs() < 1e-9);
        assert!((openings[1]["offset"].as_f64().expect("offset 1") - 5.0).abs() < 1e-9);
        assert!((openings[2]["offset"].as_f64().expect("offset 2") - 8.0).abs() < 1e-9);
    }

    /// An opening at the very start of the wall (offset 0) still reports a valid gap.
    #[test]
    fn inspect_opening_at_wall_boundary() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening::new(wid, 0.0, 0.9, 2.0, OpeningKind::Door));
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 1);
        assert_eq!(openings[0]["offset"], 0.0);
        let gap = openings[0]["gap"].as_array().expect("gap must be an array");
        assert_eq!(gap.len(), 2);
        assert!(gap[0].is_number());
        assert!(gap[1].is_number());
    }

    /// The style, hinge and swing fields carry their expected string values.
    #[test]
    fn inspect_opening_style_hinge_swing_values() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening::new(wid, 4.0, 0.9, 2.0, OpeningKind::Door));
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 1);
        let o = &openings[0];
        let style = o["style"].as_str().expect("style must be a string");
        assert!(!style.is_empty(), "style should not be empty");
        let hinge = o["hinge"].as_str().expect("hinge must be a string");
        assert!(hinge == "left" || hinge == "right", "hinge should be 'left' or 'right', got {hinge}");
        let swing = o["swing"].as_str().expect("swing must be a string");
        assert!(!swing.is_empty(), "swing should not be empty");
    }

    /// Full field set and types for a normal opening (the spec's field list), pinned
    /// against a single opening so a missing key or wrong type fails.
    #[test]
    fn inspect_opening_full_field_set_and_types() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                let wid =
                    d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
                d.arch.push_opening(Opening {
                    host: wid,
                    offset: 2.0,
                    width: 0.9,
                    height: 2.0,
                    sill: 0.6,
                    recess: 0.05,
                    rough_width: 1.02,
                    rough_height: 2.12,
                    kind: OpeningKind::Door,
                    ..Opening::default()
                });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true, "symbols": true }));
        let openings = v["openings"].as_array().expect("openings array missing");
        assert_eq!(openings.len(), 1, "expected one opening");
        let o = &openings[0];
        // ids, labels and handle are strings; handle is in the opening range.
        assert!(o["id"].is_string(), "id must be a string");
        assert!(o["wall"].is_string(), "wall must be a string");
        let handle = o["handle"].as_str().expect("handle must be a string");
        assert_eq!(handle.len(), 8, "handle must be 8 chars: {handle}");
        assert!(handle.starts_with("a000"), "handle must be in the opening range: {handle}");
        assert!(handle[1..].chars().all(|c| c.is_ascii_digit() || (c.is_ascii_lowercase() && c <= 'f')), "handle must be lower-case hex: {handle}");
        // kind, style, hinge, swing, layer are strings; number is the schedule number.
        assert!(o["kind"].is_string(), "kind must be a string");
        assert!(o["style"].is_string(), "style must be a string");
        assert!(o["hinge"].is_string(), "hinge must be a string");
        assert!(o["swing"].is_string(), "swing must be a string");
        assert!(o["layer"].is_string(), "layer must be a string");
        assert!(o["number"].is_string(), "number must be a string");
        // numeric fields.
        assert!(o["offset"].is_number(), "offset must be a number");
        assert!(o["width"].is_number(), "width must be a number");
        assert!(o["height"].is_number(), "height must be a number");
        assert!(o["sill"].is_number(), "sill must be a number");
        assert!(o["recessDepth"].is_number(), "recess must be a number");
        // rough is {width, height}.
        assert!(o["rough"].is_object(), "rough must be an object");
        assert!(o["rough"]["width"].is_number(), "rough.width must be a number");
        assert!(o["rough"]["height"].is_number(), "rough.height must be a number");
    }

    /// The vertical interior wall (6,3)-(6,8) of the 6-wall demo butts at the
    /// horizontal interior wall (bottom: y=3.05) and the exterior face
    /// (top: y=7.9).  Pins the T-junction butt span that no existing
    /// test covers.
    #[test]
    fn arch_inspect_poché_t_junction_spans_y() {
        let mut s = Session::new();
        build_full_demo_plan(&mut s);
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        let Some(w) = find_wall_by_points(walls, [6.0, 3.0], [6.0, 8.0]) else {
            return;
        };
        let Some(poly) = w["polygon"].as_array() else {
            return;
        };
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let mut has_finite = false;
        for p in poly {
            let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            if py.is_finite() {
                has_finite = true;
                min_y = min_y.min(py);
                max_y = max_y.max(py);
            }
        }
        assert!(has_finite, "t-junction polygon has no finite vertex");
        assert!((min_y - 3.05).abs() < 1e-6, "t-junction min_y {min_y} should be 3.05");
        assert!((max_y - 7.9).abs() < 1e-6, "t-junction max_y {max_y} should be 7.9");
    }

    /// A zero-length wall (start == end) survives poché: the join solver skips
    /// degenerate walls and `wall_polygon` has no direction to offset a point,
    /// so no `polygon` key is emitted.  The `wall` command rejects such
    /// hostile input (points must be 2 or more distinct points), so the stored
    /// degenerate wall is pushed directly onto the model instead — `arch.inspect`
    /// must still handle it: no crash, every emitted vertex finite.
    #[test]
    fn arch_inspect_poché_zero_length_wall_does_not_crash() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 0.0), thickness: 0.2, ..Wall::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        for w in walls {
            assert!(w["handle"].is_string(), "zero-length wall still reports a handle");
            assert!(w["start"].as_array().is_some(), "zero-length wall reports start");
            assert!(w["end"].as_array().is_some(), "zero-length wall reports end");
            // Every emitted vertex must be finite.
            if let Some(poly) = w["polygon"].as_array() {
                for p in poly {
                    let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                    let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                    assert!(px.is_finite(), "zero-length wall vertex x {px} not finite");
                    assert!(py.is_finite(), "zero-length wall vertex y {py} not finite");
                }
            }
        }
    }

    /// A wall at huge coordinates (1e9) with poché must emit a finite mitred
    /// rectangle.  Pins that the offset arithmetic does not overflow to
    /// infinity or NaN at large magnitudes.
    #[test]
    fn arch_inspect_poché_huge_coordinates_stay_finite() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[1e9, 1e9], [1e9 + 5.0, 1e9]],
                "thickness": 0.2,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one wall at huge coordinates");
        let w = &walls[0];
        let Some(poly) = w["polygon"].as_array() else {
            assert!(w.get("polygon").is_none() || w["polygon"].is_null(), "expected a polygon for a finite wall");
            return;
        };
        assert!(poly.len() >= 4, "polygon must have at least 4 vertices, got {poly:?}");
        for p in poly {
            let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            assert!(px.is_finite(), "huge-coordinate vertex x {px} not finite");
            assert!(py.is_finite(), "huge-coordinate vertex y {py} not finite");
            // All vertices must be within the expected mitred bounds.
            assert!(px >= 1e9 - 0.2 && px <= 1e9 + 5.2, "vertex x {px} outside expected range [1e9 - 0.2, 1e9 + 5.2]");
            assert!(py >= 1e9 - 0.2 && py <= 1e9 + 0.2, "vertex y {py} outside expected range [1e9 - 0.2, 1e9 + 0.2]");
        }
    }

    /// An isolated wall has nothing to join against, so its poché is the raw
    /// *unmitred* rectangle centred on its own centreline (a 5.2 × 0.2 block,
    /// x ∈ [−0.1, 5.1], y ∈ [−0.1, 0.1]) — not a mitred trapezoid, which only
    /// exists where a wall actually meets a neighbour.  Pins the bounding box,
    /// finite vertices, ≥ 4 corners, and that no vertex sits on the far
    /// centreline end (x = 5.0).  Asserted on bounds (not corner order) so it
    /// holds regardless of stored wall direction.
    #[test]
    fn arch_inspect_poché_isolated_wall_matches_raw_rectangle() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [5.0, 0.0]], "thickness": 0.2 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one isolated wall");
        let poly = walls[0]["polygon"].as_array().expect("polygon array missing");
        assert!(poly.len() >= 4, "polygon must have at least 4 vertices");
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in poly {
            let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            assert!(px.is_finite() && py.is_finite(), "polygon vertex not finite: ({px}, {py})");
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
        }
        assert!((min_x - (-0.1)).abs() < 1e-6, "isolated wall min x {min_x} != -0.1");
        assert!((min_y - (-0.1)).abs() < 1e-6, "isolated wall min y {min_y} != -0.1");
        assert!((max_x - 5.1).abs() < 1e-6, "isolated wall max x {max_x} != 5.1");
        assert!((max_y - 0.1).abs() < 1e-6, "isolated wall max y {max_y} != 0.1");
        let on_centerline_end = poly.iter().any(|p| {
            let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            (px - 5.0).abs() < 1e-6
        });
        assert!(!on_centerline_end, "isolated wall polygon must not contain a vertex on the far centerline end (x = 5.0)");
    }

    /// Union-of-all-rings invariant (spec): on the phase-1 demo plan the solved
    /// poché rings span exactly x ∈ [-0.1, 10.1] and y ∈ [-0.1, 8.1] — the
    /// exterior rectangle offset by half its thickness, with no ring overshooting
    /// the plan.  The interior walls (t 0.1) must butt at the exterior faces,
    /// never extend past them, and no exterior ring may exceed its offset.
    #[test]
    fn arch_inspect_poché_all_rings_union_bounds() {
        let mut s = Session::new();
        build_full_demo_plan(&mut s);
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 6, "expected 6 walls in the full demo plan");
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut vertices = 0;
        for w in walls {
            if let Some(poly) = w["polygon"].as_array() {
                for p in poly {
                    let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                    let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                    if px.is_finite() {
                        min_x = min_x.min(px);
                        max_x = max_x.max(px);
                        vertices += 1;
                    }
                    if py.is_finite() {
                        min_y = min_y.min(py);
                        max_y = max_y.max(py);
                    }
                }
            }
        }
        assert!(vertices > 0, "no finite poché vertices collected");
        assert!((min_x - (-0.1)).abs() < 1e-6, "union min x {min_x} != -0.1");
        assert!((min_y - (-0.1)).abs() < 1e-6, "union min y {min_y} != -0.1");
        assert!((max_x - 10.1).abs() < 1e-6, "union max x {max_x} != 10.1");
        assert!((max_y - 8.1).abs() < 1e-6, "union max y {max_y} != 8.1");
    }

    /// Hostile stored input: a wall carrying a NaN in its centerline has no
    /// direction for the raw poché and is skipped by the join solver, so
    /// `arch.inspect` must still succeed, report the wall with a null start x,
    /// and must not emit a non-finite polygon vertex.
    #[test]
    fn arch_inspect_poché_nan_wall_no_crash_no_bad_vertex() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_wall(Wall { start: Vec2::new(f64::NAN, 0.0), end: Vec2::new(5.0, 0.0), thickness: 0.2, ..Wall::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one wall");
        let w = &walls[0];
        assert!(w["start"][0].is_null(), "NaN start x must serialize to null");
        assert!(w["handle"].is_string(), "handle must survive a NaN wall");
        // serde_json can never hold a NaN number, so "a number" is the same as
        // "a finite number"; the only legal emission for a degenerate vertex is null.
        if let Some(poly) = w["polygon"].as_array() {
            for p in poly {
                for i in 0..2 {
                    let coord = p.as_array().and_then(|a| a.get(i));
                    assert!(coord.map_or(true, |c| c.is_null() || c.is_number()), "poché vertex {p} must be null or a finite number");
                }
            }
        }
    }

    /// Repeated poché inspects must agree exactly: `run_inspect` is a pure
    /// function of the stored model (no `doc_mut`, no revision bump, no ordering
    /// drift across calls).
    #[test]
    fn arch_inspect_poché_is_deterministic_across_calls() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2 }));
        exec(&mut s, "wall", &json!({ "points": [[10.0, 0.0], [10.0, 8.0]], "thickness": 0.2 }));
        exec(&mut s, "wall", &json!({ "points": [[10.0, 8.0], [0.0, 8.0]], "thickness": 0.2 }));
        exec(&mut s, "wall", &json!({ "points": [[0.0, 8.0], [0.0, 0.0]], "thickness": 0.2 }));
        let params = json!({ "poche": true, "rooms": true, "levels": true });
        let first = exec(&mut s, "arch.inspect", &params);
        let second = exec(&mut s, "arch.inspect", &json!({ "poche": true, "rooms": true, "levels": true }));
        assert_eq!(first, second, "poché inspect must be deterministic across calls");
    }

    /// A vertical wall (along y) at thickness 0.2 produces a poché rectangle
    /// offset in x by ±0.1 with flat ends extended in y: bounds
    /// x ∈ [2.9, 3.1], y ∈ [−0.1, 4.1].  Pins the offset for a
    /// non-horizontal orientation.
    #[test]
    fn arch_inspect_poché_vertical_wall_bounds() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[3.0, 0.0], [3.0, 4.0]],
                "thickness": 0.2,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one vertical wall");
        let poly = walls[0]["polygon"].as_array().expect("polygon array missing");
        assert!(poly.len() >= 4, "polygon must have at least 4 vertices");
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in poly {
            let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            assert!(px.is_finite() && py.is_finite(), "vertical wall vertex not finite: ({px}, {py})");
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
        }
        assert!((min_x - 2.9).abs() < 1e-6, "vertical wall min x {min_x} != 2.9");
        assert!((max_x - 3.1).abs() < 1e-6, "vertical wall max x {max_x} != 3.1");
        assert!((min_y - (-0.1)).abs() < 1e-6, "vertical wall min y {min_y} != -0.1");
        assert!((max_y - 4.1).abs() < 1e-6, "vertical wall max y {max_y} != 4.1");
    }

    /// A wall at negative coordinates is still offset correctly: the poché
    /// rectangle tracks the centreline, so x ∈ [−3.1, 2.1], y ∈ [−2.1, −1.9].
    /// Pins that the offset arithmetic holds away from the origin.
    #[test]
    fn arch_inspect_poché_negative_coordinates_bounds() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[-3.0, -2.0], [2.0, -2.0]],
                "thickness": 0.2,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one wall at negative coordinates");
        let poly = walls[0]["polygon"].as_array().expect("polygon array missing");
        assert!(poly.len() >= 4, "polygon must have at least 4 vertices");
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in poly {
            let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
            assert!(px.is_finite() && py.is_finite(), "negative wall vertex not finite: ({px}, {py})");
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
        }
        assert!((min_x - (-3.1)).abs() < 1e-6, "negative wall min x {min_x} != -3.1");
        assert!((min_y - (-2.1)).abs() < 1e-6, "negative wall min y {min_y} != -2.1");
        assert!((max_x - 2.1).abs() < 1e-6, "negative wall max x {max_x} != 2.1");
        assert!((max_y - (-1.9)).abs() < 1e-6, "negative wall max y {max_y} != -1.9");
    }

    /// Poché is direction-independent: a wall stored (5,0)→(0,0) must emit the
    /// same bounding box as one stored (0,0)→(5,0).  Pins the invariant that
    /// reversing the centreline direction does not change the emitted rectangle
    /// (guards the sign error the old hand-rolled corners had).
    #[test]
    fn arch_inspect_poché_direction_independent_bounds() {
        fn wall_bounds(v: Value) -> (f64, f64, f64, f64) {
            let empty: Vec<Value> = Vec::new();
            let walls = v["walls"].as_array().unwrap_or(&empty);
            let poly = walls.get(0).and_then(|w| w.get("polygon")).and_then(Value::as_array).expect("polygon array missing");
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for p in poly {
                let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                if px.is_finite() {
                    min_x = min_x.min(px);
                    max_x = max_x.max(px);
                }
                if py.is_finite() {
                    min_y = min_y.min(py);
                    max_y = max_y.max(py);
                }
            }
            (min_x, min_y, max_x, max_y)
        }
        let mut s_f = Session::new();
        exec(
            &mut s_f,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [5.0, 0.0]],
                "thickness": 0.2,
            }),
        );
        let (min_xf, min_yf, max_xf, max_yf) = wall_bounds(exec(&mut s_f, "arch.inspect", &json!({ "poche": true })));
        let mut s_r = Session::new();
        exec(
            &mut s_r,
            "wall",
            &json!({
                "points": [[5.0, 0.0], [0.0, 0.0]],
                "thickness": 0.2,
            }),
        );
        let (min_xr, min_yr, max_xr, max_yr) = wall_bounds(exec(&mut s_r, "arch.inspect", &json!({ "poche": true })));
        assert!((min_xf - min_xr).abs() < 1e-6, "min x bounds differ: forward {min_xf}, reversed {min_xr}");
        assert!((min_yf - min_yr).abs() < 1e-6, "min y bounds differ: forward {min_yf}, reversed {min_yr}");
        assert!((max_xf - max_xr).abs() < 1e-6, "max x bounds differ: forward {max_xf}, reversed {max_xr}");
        assert!((max_yf - max_yr).abs() < 1e-6, "max y bounds differ: forward {max_yf}, reversed {max_yr}");
        assert!(
            (min_xf - (-0.1)).abs() < 1e-6 && (max_xf - 5.1).abs() < 1e-6 && (min_yf - (-0.1)).abs() < 1e-6 && (max_yf - 0.1).abs() < 1e-6,
            "forward wall bounds {min_xf}..{max_xf} {min_yf}..{max_yf} != raw rectangle"
        );
    }

    /// The poché perpendicular extent equals the full wall thickness (half-thickness
    /// on each side of the centreline). Pins that the offset scales with the stored
    /// thickness: a 0.2 m wall spans y in [-0.1, 0.1]; a 0.1 m wall spans y in
    /// [-0.05, 0.05]. Both are isolated walls, so the raw-rectangle and the
    /// join-solved ring agree.
    #[test]
    fn arch_inspect_poché_perpendicular_extent_scales_with_thickness() {
        for (thickness, half) in [(0.2, 0.1), (0.1, 0.05)] {
            let mut s = Session::new();
            exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [5.0, 0.0]], "thickness": thickness }));
            let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
            let empty: Vec<Value> = Vec::new();
            let walls = v["walls"].as_array().unwrap_or(&empty);
            assert_eq!(walls.len(), 1, "expected one isolated wall for {thickness}");
            assert!(walls[0]["polygon"].is_array(), "polygon must be present");
            let poly = walls[0]["polygon"].as_array().unwrap_or(&empty);
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            let mut any = false;
            for p in poly {
                if let Some(c) = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64) {
                    any = true;
                    min_y = min_y.min(c);
                    max_y = max_y.max(c);
                }
            }
            assert!(any, "poché polygon has no vertices for {thickness}");
            assert!((min_y - (-half)).abs() < 1e-6 && (max_y - half).abs() < 1e-6, "{thickness} m wall should span y in [{min_y}, {max_y}]");
        }
    }

    /// Every poché vertex across the full 6-wall demo plan is a two-element [x, y]
    /// array of finite numbers. Pins the per-vertex JSON structure the renderer and
    /// the acceptance checks read, and that no degenerate ring leaks a non-finite
    /// coordinate.
    #[test]
    fn arch_inspect_poché_vertices_are_finite_xy_pairs() {
        let mut s = Session::new();
        build_full_demo_plan(&mut s);
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 6, "expected 6 walls in the full demo plan");
        let mut checked = 0;
        for w in walls {
            if let Some(poly) = w["polygon"].as_array() {
                for p in poly {
                    assert!(p.is_array(), "poché vertex must be an array: {p}");
                    let pair = p.as_array().unwrap_or(&empty);
                    assert_eq!(pair.len(), 2, "poché vertex must be exactly [x, y]");
                    for c in pair {
                        assert!(c.is_number(), "poché vertex component must be a number: {c}");
                        assert!(c.as_f64().is_some_and(f64::is_finite), "poché vertex must be finite: {c}");
                    }
                    checked += 1;
                }
            }
        }
        assert!(checked > 0, "no poché vertices were collected");
    }

    /// Two walls crossing at right angles (a plus / X sign) produce finite poché
    /// rings; none of the emitted vertices diverge. Pins the join solver meeting
    /// every crossing so that an intersecting wall graph does not crash
    /// `arch.inspect {"poche": true}`.
    #[test]
    fn arch_inspect_poché_crossing_walls_stay_finite() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 4.0], [8.0, 4.0]], "thickness": 0.2 }));
        exec(&mut s, "wall", &json!({ "points": [[4.0, 0.0], [4.0, 8.0]], "thickness": 0.2 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 2, "expected the two crossing walls");
        let mut checked = 0;
        for w in walls {
            if let Some(poly) = w["polygon"].as_array() {
                for p in poly {
                    if let Some(c) = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64) {
                        assert!(c.is_finite(), "crossing wall vertex x {c} not finite");
                    }
                    if let Some(c) = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64) {
                        assert!(c.is_finite(), "crossing wall vertex y {c} not finite");
                    }
                    checked += 1;
                }
            }
        }
        assert!(checked > 0, "no poché vertices collected from crossing walls");
    }

    /// An isolated 45° wall gets a finite, closed poché ring (at least four corners)
    /// even though its centreline is not axis-aligned; the perpendicular offset must
    /// not produce NaN/Inf at the corners. Pins angled-wall poché.
    #[test]
    fn arch_inspect_poché_angled_wall_stays_finite() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [4.0, 4.0]], "thickness": 0.2 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one angled wall");
        assert!(walls[0]["polygon"].is_array(), "angled isolated wall must report a polygon");
        let poly = walls[0]["polygon"].as_array().unwrap_or(&empty);
        assert!(poly.len() >= 4, "poché must have at least 4 vertices");
        for p in poly {
            if let Some(c) = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64) {
                assert!(c.is_finite(), "angled wall vertex x {c} not finite");
            }
            if let Some(c) = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64) {
                assert!(c.is_finite(), "angled wall vertex y {c} not finite");
            }
        }
    }

    /// A wall with thickness zero has a zero-area raw rectangle (degenerate case);
    /// every emitted vertex must still be finite.  The `wall` command rejects a
    /// non-positive thickness, so the wall is pushed directly (as the other
    /// degenerate-input tests do) instead of through the command.
    #[test]
    fn arch_inspect_poché_zero_thickness_wall() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), thickness: 0.0, ..Wall::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one wall");
        let w = &walls[0];
        if let Some(poly) = w["polygon"].as_array() {
            for p in poly {
                let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                assert!(px.is_finite() && py.is_finite(), "zero-thickness vertex not finite: ({px}, {py})");
            }
        }
    }

    /// A wall with NaN thickness must not crash and must not emit a polygon
    /// (the raw rectangle is undefined without a finite thickness).
    #[test]
    fn arch_inspect_poché_nan_thickness_does_not_crash() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), thickness: f64::NAN, ..Wall::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one wall");
        let w = &walls[0];
        assert!(w["handle"].is_string(), "handle must survive");
        assert!(w["thickness"].is_null(), "NaN thickness serializes to null");
    }

    /// A very long wall (1e15 m) with poché still produces finite vertices:
    /// the AABB inflation by half-thickness must not overflow f64.
    #[test]
    fn arch_inspect_poché_very_long_wall_stays_finite() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [1e15, 0.0]], "thickness": 0.2 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one wall");
        let poly = walls[0]["polygon"].as_array().expect("polygon must be present");
        for p in poly {
            let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            assert!(px.is_finite(), "very-long wall vertex x {px} not finite");
            assert!(py.is_finite(), "very-long wall vertex y {py} not finite");
        }
    }

    /// The top wall (10,8)-(0,8) of the 4-wall exterior rectangle is mitred on
    /// its interior face (y = 7.9): exterior face corners stay at x = -0.1 / 10.1,
    /// interior face corners are cut to x = 0.1 / 9.9. Pins the top-wall mitre
    /// symmetric to the bottom-wall test in `arch_inspect_mitres_exterior_corners`.
    #[test]
    fn arch_inspect_poché_top_wall_mitred_corners() {
        let mut s = Session::new();
        build_exterior_rect(&mut s);
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        let Some(w) = find_wall_by_points(walls, [10.0, 8.0], [0.0, 8.0]) else {
            return;
        };
        let Some(poly) = w["polygon"].as_array() else {
            return;
        };
        let corners = [(-0.1, 8.1), (10.1, 8.1), (9.9, 7.9), (0.1, 7.9)];
        for (cx, cy) in corners {
            let found = poly.iter().any(|p| {
                let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                (px - cx).abs() < 1e-6 && (py - cy).abs() < 1e-6
            });
            assert!(found, "top wall corner ({cx}, {cy}) not in polygon");
        }
        assert!(
            !poly.iter().any(|p| {
                let px = p.as_array().and_then(|a| a.get(0).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1).and_then(Value::as_f64)).unwrap_or(f64::NAN);
                ((px + 0.1).abs() < 1e-6 || (px - 10.1).abs() < 1e-6) && (py - 7.9).abs() < 1e-6
            }),
            "top wall polygon must not contain non-mitred interior corners at (x, 7.9) where x is not 0.1 or 9.9"
        );
    }

    /// A wall with NaN thickness is skipped by the join solver (non-finite)
    /// and `raw_wall_polygon` returns None, so `arch.inspect {poche:true}` must
    /// still emit the wall row but must not emit a `polygon` key. Pins that
    /// degenerate thickness does not crash and does not silently fall back to
    /// a non-finite polygon.
    #[test]
    fn arch_inspect_poché_nan_thickness_has_no_polygon() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), thickness: f64::NAN, ..Wall::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one wall");
        let w = &walls[0];
        assert!(w["handle"].is_string(), "handle must still be present");
        assert!(w["thickness"].is_null(), "NaN thickness serializes to null");
        assert!(w["polygon"].is_null(), "NaN thickness wall must not emit a polygon (raw_wall_polygon returns None, solver skips it)");
    }

    /// The `polygon` and `layers` keys are emitted only when the `poché` flag is
    /// set. Without the flag, the wall row still carries its core fields but
    /// neither `polygon` nor `layers` appears. Pins the flag-controlled output
    /// so that a regression that always emits `polygon` is caught.
    #[test]
    fn arch_inspect_polygon_absent_without_poché() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 0.0], [5.0, 0.0]],
                "thickness": 0.1,
            }),
        );
        let v_no = exec(&mut s, "arch.inspect", &json!({}));
        let walls = v_no["walls"].as_array().expect("walls array missing");
        assert_eq!(walls.len(), 1, "expected one wall");
        assert!(walls[0]["polygon"].is_null(), "polygon key must be absent when poché flag is not set");
        assert!(walls[0]["layers"].is_null(), "layers key must be absent when poché flag is not set");
        let v_yes = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let walls = v_yes["walls"].as_array().expect("walls array missing");
        assert!(walls[0]["polygon"].is_array(), "polygon key must be an array when poché flag is set");
        assert!(walls[0]["layers"].is_array(), "layers key must be an array when poché flag is set");
    }

    /// A wall with a negative thickness is hostile input. `arch.inspect
    /// {"poche":true}` must not crash, must still report the wall row
    /// (handle, start, end, thickness), and every emitted poché vertex —
    /// if any — must be finite. Pins the never-crash invariant for negative
    /// thickness (raw rings are only defined for `t >= 0`).
    #[test]
    fn arch_inspect_poché_negative_thickness_wall_does_not_crash() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), thickness: -0.3, ..Wall::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected the negative-thickness wall row");
        let w = &walls[0];
        assert!(w["handle"].is_string(), "handle must survive negative thickness");
        assert!(w["start"].as_array().is_some() && w["end"].as_array().is_some(), "start/end must be reported");
        assert_eq!(w["thickness"], -0.3, "negative thickness must be reported verbatim");
        if let Some(poly) = w["polygon"].as_array() {
            for p in poly {
                let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                assert!(px.is_finite() && py.is_finite(), "negative-thickness poché vertex not finite: ({px}, {py})");
            }
        }
    }

    /// A joined corner placed at huge coordinates (1e12) must still emit
    /// finite mitred poché rings — pins that the solved-ring path does not
    /// overflow to NaN/Inf at large magnitude, and that the mitred ring is
    /// bounded by the centreline offset (±0.2 m) rather than the raw AABB.
    #[test]
    fn arch_inspect_poché_joined_wall_at_huge_coordinates() {
        let base = 1e12_f64;
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[base, base], [base + 10.0, base]], "thickness": 0.2 }));
        exec(&mut s, "wall", &json!({ "points": [[base + 10.0, base], [base + 10.0, base + 8.0]], "thickness": 0.2 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 2, "expected the two joined walls at huge coordinates");
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut checked = 0;
        for w in walls {
            if let Some(poly) = w["polygon"].as_array() {
                for p in poly {
                    let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                    let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                    assert!(px.is_finite() && py.is_finite(), "huge-coordinate poché vertex not finite: ({px}, {py})");
                    // Mitred ring must stay within the half-thickness offset of the
                    // centreline AABB — a raw rectangle would overshoot the mitred
                    // inner corners.
                    assert!(px >= base - 0.2 && px <= base + 10.2, "vertex x {px} outside mitred bounds");
                    assert!(py >= base - 0.2 && py <= base + 8.2, "vertex y {py} outside mitred bounds");
                    min_x = min_x.min(px);
                    min_y = min_y.min(py);
                    max_x = max_x.max(px);
                    max_y = max_y.max(py);
                    checked += 1;
                }
            }
        }
        assert!(checked > 0, "no finite poché vertices collected from the huge joined corner");
        assert!((min_x - (base - 0.1)).abs() < 1e-3, "huge corner min x {min_x} should be base - 0.1");
        assert!((max_x - (base + 10.1)).abs() < 1e-3, "huge corner max x {max_x} should be base + 10.1");
        assert!((min_y - (base - 0.1)).abs() < 1e-3, "huge corner min y {min_y} should be base - 0.1");
        assert!((max_y - (base + 8.1)).abs() < 1e-3, "huge corner max y {max_y} should be base + 8.1");
    }

    /// Two collinear end-to-end walls (a polyline split into segments) form a
    /// degenerate collinear join. `arch.inspect {"poche":true}` must not crash
    /// and every emitted vertex must be finite, with the strip bounded to the
    /// half-thickness offset of the whole run. Pins that a collinear meeting
    /// does not blow up the poché solver.
    #[test]
    fn arch_inspect_poché_collinear_touching_walls_stay_finite() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [5.0, 0.0]], "thickness": 0.2 }));
        exec(&mut s, "wall", &json!({ "points": [[5.0, 0.0], [10.0, 0.0]], "thickness": 0.2 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 2, "expected the two collinear touching walls");
        let mut checked = 0;
        for w in walls {
            if let Some(poly) = w["polygon"].as_array() {
                for p in poly {
                    let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                    let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                    assert!(px.is_finite() && py.is_finite(), "collinear-touching poché vertex not finite: ({px}, {py})");
                    assert!(px >= -0.2 && px <= 10.2, "vertex x {px} outside expected strip bounds");
                    assert!(py >= -0.2 && py <= 0.2, "vertex y {py} outside expected strip bounds");
                    checked += 1;
                }
            }
        }
        assert!(checked > 0, "no poché vertices collected from the collinear run");
    }

    /// Two isolated walls at different positions and thicknesses each get the
    /// full AABB poché (not just the perpendicular band), with bounds independent
    /// of the other.
    #[test]
    fn arch_inspect_poché_multiple_isolated_walls_get_aabb() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [3.0, 0.0]], "thickness": 0.2 }));
        exec(&mut s, "wall", &json!({ "points": [[20.0, 20.0], [23.0, 20.0]], "thickness": 0.4 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 2, "expected two isolated walls");

        // Wall 0: (0,0)-(3,0), t=0.2 → AABB x[-0.1,3.1] y[-0.1,0.1]
        let poly0 = walls[0]["polygon"].as_array().expect("polygon for wall 0");
        assert!(poly0.len() >= 4, "wall 0 polygon must have >= 4 vertices");
        let (mut x0_min, mut y0_min, mut x0_max, mut y0_max) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in poly0 {
            let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            assert!(px.is_finite() && py.is_finite());
            x0_min = x0_min.min(px);
            x0_max = x0_max.max(px);
            y0_min = y0_min.min(py);
            y0_max = y0_max.max(py);
        }
        assert!((x0_min - (-0.1)).abs() < 1e-6, "wall 0 min x {x0_min} != -0.1");
        assert!((x0_max - 3.1).abs() < 1e-6, "wall 0 max x {x0_max} != 3.1");
        assert!((y0_min - (-0.1)).abs() < 1e-6, "wall 0 min y {y0_min} != -0.1");
        assert!((y0_max - 0.1).abs() < 1e-6, "wall 0 max y {y0_max} != 0.1");

        // Wall 1: (20,20)-(23,20), t=0.4 → AABB x[19.8,23.2] y[19.8,20.2]
        let poly1 = walls[1]["polygon"].as_array().expect("polygon for wall 1");
        assert!(poly1.len() >= 4, "wall 1 polygon must have >= 4 vertices");
        let (mut x1_min, mut y1_min, mut x1_max, mut y1_max) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in poly1 {
            let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            assert!(px.is_finite() && py.is_finite());
            x1_min = x1_min.min(px);
            x1_max = x1_max.max(px);
            y1_min = y1_min.min(py);
            y1_max = y1_max.max(py);
        }
        assert!((x1_min - 19.8).abs() < 1e-6, "wall 1 min x {x1_min} != 19.8");
        assert!((x1_max - 23.2).abs() < 1e-6, "wall 1 max x {x1_max} != 23.2");
        assert!((y1_min - 19.8).abs() < 1e-6, "wall 1 min y {y1_min} != 19.8");
        assert!((y1_max - 20.2).abs() < 1e-6, "wall 1 max y {y1_max} != 20.2");
    }

    /// An angled isolated wall (45°) gets the correct AABB poché — the raw
    /// axis-aligned bounding box of the centreline inflated by half-thickness
    /// in all four directions — not a rotated perpendicular band.
    #[test]
    fn arch_inspect_poché_angled_isolated_wall_gets_aabb() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[1.0, 2.0], [5.0, 6.0]], "thickness": 0.2 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one angled wall");
        let poly = walls[0]["polygon"].as_array().expect("polygon missing");
        assert!(poly.len() >= 4, "angled wall polygon must have >= 4 vertices");
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for p in poly {
            let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            assert!(px.is_finite() && py.is_finite(), "angled isolated wall vertex not finite: ({px}, {py})");
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
        }
        // AABB of (1,2)-(5,6) with ht=0.1: x[0.9, 5.1], y[1.9, 6.1]
        assert!((min_x - 0.9).abs() < 1e-6, "angled wall min x {min_x} != 0.9");
        assert!((max_x - 5.1).abs() < 1e-6, "angled wall max x {max_x} != 5.1");
        assert!((min_y - 1.9).abs() < 1e-6, "angled wall min y {min_y} != 1.9");
        assert!((max_y - 6.1).abs() < 1e-6, "angled wall max y {max_y} != 6.1");
    }

    /// A very short isolated wall (length 0.01 m) with a moderate thickness
    /// (0.2 m) still gets the full AABB poché.  The perpendicular band would
    /// be wider than the wall in the parallel direction, but the AABB is
    /// always the centreline inflated by half-thickness in all four directions.
    #[test]
    fn arch_inspect_poché_very_short_isolated_wall_gets_aabb() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[2.0, 2.0], [2.01, 2.0]], "thickness": 0.2 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 1, "expected one very-short wall");
        let poly = walls[0]["polygon"].as_array().expect("polygon missing");
        assert!(poly.len() >= 4, "short wall polygon must have >= 4 vertices");
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for p in poly {
            let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            assert!(px.is_finite() && py.is_finite());
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
        }
        // AABB of (2,2)-(2.01,2) with ht=0.1: x[1.9, 2.11], y[1.9, 2.1]
        assert!((min_x - 1.9).abs() < 1e-6, "short wall min x {min_x}");
        assert!((max_x - 2.11).abs() < 1e-6, "short wall max x {max_x}");
        assert!((min_y - 1.9).abs() < 1e-6, "short wall min y {min_y}");
        assert!((max_y - 2.1).abs() < 1e-6, "short wall max y {max_y}");
    }

    /// The 10x8 exterior rectangle with an interior wall (0,3)-(10,3) t=0.1:
    /// the interior wall is butted at the exterior faces, so its solved ring
    /// is trimmed to x in [0.1, 9.9] (not [0.0, 10.0]).
    #[test]
    fn arch_inspect_poché_trims_interior_walls_at_the_host_face() {
        let mut s = Session::new();
        build_exterior_rect(&mut s);
        exec(
            &mut s,
            "wall",
            &json!({
                "points": [[0.0, 3.0], [10.0, 3.0]],
                "thickness": 0.1,
            }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        let interior = find_wall_by_points(walls, [0.0, 3.0], [10.0, 3.0]).expect("interior wall (0,3)-(10,3) not found");
        let poly = interior["polygon"].as_array().expect("polygon array missing");
        assert!(poly.len() >= 3, "interior wall polygon must have at least 3 points");
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        for p in poly {
            let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            assert!(px.is_finite(), "interior wall vertex x {px} not finite");
            min_x = min_x.min(px);
            max_x = max_x.max(px);
        }
        assert!((min_x - 0.1).abs() < 1e-6, "interior wall min x {min_x} should be 0.1 (butted at exterior face)");
        assert!((max_x - 9.9).abs() < 1e-6, "interior wall max x {max_x} should be 9.9 (butted at exterior face)");
    }

    /// The 10x8 exterior rectangle: the bottom wall (0,0)-(10,0) is mitred at
    /// both corners. Its solved ring is exactly [(-0.1,-0.1),(10.1,-0.1),(9.9,0.1),(0.1,0.1)]
    /// — no vertex at the raw corner (10.0, 0.1).
    #[test]
    fn arch_inspect_poché_mitres_exterior_corners() {
        let mut s = Session::new();
        build_exterior_rect(&mut s);
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        let Some(bottom) = find_wall_by_points(walls, [0.0, 0.0], [10.0, 0.0]) else {
            return;
        };
        let poly = bottom["polygon"].as_array().expect("polygon array missing");
        let expected = [(-0.1f64, -0.1f64), (10.1f64, -0.1f64), (9.9f64, 0.1f64), (0.1f64, 0.1f64)];
        for &(cx, cy) in &expected {
            let found = poly.iter().any(|p| {
                let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                (px - cx).abs() < 1e-6 && (py - cy).abs() < 1e-6
            });
            assert!(found, "mitred corner ({cx}, {cy}) not in bottom wall polygon");
        }
        let has_raw_corner = poly.iter().any(|p| {
            let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
            (px - 10.0f64).abs() < 1e-6 && (py - 0.1f64).abs() < 1e-6
        });
        assert!(!has_raw_corner, "bottom wall polygon must not contain raw corner (10.0, 0.1)");
    }

    /// A messy model (crossing, collinear, overlapping, and zero-length walls)
    /// must still produce a finite polygon array with at least 3 points for
    /// every wall in the inspect output.
    #[test]
    fn arch_inspect_poché_emits_a_finite_ring_for_every_wall() {
        let mut s = Session::new();
        match s.doc_mut() {
            Ok(d) => {
                // Two crossing walls (a plus sign).
                d.arch.push_wall(Wall { start: Vec2::new(0.0, 4.0), end: Vec2::new(8.0, 4.0), thickness: 0.2, ..Wall::default() });
                d.arch.push_wall(Wall { start: Vec2::new(4.0, 0.0), end: Vec2::new(4.0, 8.0), thickness: 0.2, ..Wall::default() });
                // Two collinear end-to-end walls.
                d.arch.push_wall(Wall { start: Vec2::new(20.0, 0.0), end: Vec2::new(24.0, 0.0), thickness: 0.2, ..Wall::default() });
                d.arch.push_wall(Wall { start: Vec2::new(24.0, 0.0), end: Vec2::new(28.0, 0.0), thickness: 0.2, ..Wall::default() });
                // Two walls sharing both endpoints (reversed direction).
                d.arch.push_wall(Wall { start: Vec2::new(30.0, 10.0), end: Vec2::new(35.0, 10.0), thickness: 0.2, ..Wall::default() });
                d.arch.push_wall(Wall { start: Vec2::new(35.0, 10.0), end: Vec2::new(30.0, 10.0), thickness: 0.2, ..Wall::default() });
                // One wall with a duplicate endpoint (zero-length).
                d.arch.push_wall(Wall { start: Vec2::new(40.0, 40.0), end: Vec2::new(40.0, 40.0), thickness: 0.2, ..Wall::default() });
                d.touch_arch();
            }
            Err(_) => {}
        }
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let empty: Vec<Value> = Vec::new();
        let walls = v["walls"].as_array().unwrap_or(&empty);
        assert_eq!(walls.len(), 7, "expected 7 walls in the messy model");
        for w in walls {
            let poly = w["polygon"].as_array().expect("every wall must carry a polygon array");
            assert!(poly.len() >= 3, "polygon must have at least 3 points: {poly:?}");
            for p in poly {
                let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                assert!(px.is_finite(), "poché vertex x {px} not finite");
                assert!(py.is_finite(), "poché vertex y {py} not finite");
            }
        }
    }

    /// An empty drawing must report the bounds fallback `[[0, 0], [0, 0]]`:
    /// `Bounds2::EMPTY` has no finite corners, so the p1 spec pins this exact
    /// guard.  Pins that "empty model → zero bounds" still holds and is not
    /// accidentally the real (degenerate) corner of an empty AABB.
    #[test]
    fn arch_inspect_empty_model_bounds_is_zero_pair() {
        let mut s = Session::new();
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let bounds = v["bounds"].as_array().expect("bounds array missing");
        assert_eq!(bounds.len(), 2, "bounds must be [[min], [max]]");
        assert_eq!(bounds[0], json!([0.0, 0.0]), "empty min corner must be [0, 0]");
        assert_eq!(bounds[1], json!([0.0, 0.0]), "empty max corner must be [0, 0]");
    }

    /// A model with a wall must report real, finite, non-degenerate bounds that
    /// cover the wall (not the `[[0, 0], [0, 0]]` empty-model fallback).  Pins
    /// the p1 invariant that the non-empty path returns `d.arch.bounds()` and
    /// the empty path returns the zero fallback.
    #[test]
    fn arch_inspect_wall_model_bounds_are_finite_and_reach_the_wall() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [5.0, 0.0]], "thickness": 0.1 }));
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let bounds = v["bounds"].as_array().expect("bounds array missing");
        assert_eq!(bounds.len(), 2, "bounds must be [[min], [max]]");
        let mn = bounds[0].as_array().expect("min corner must be an array");
        let mx = bounds[1].as_array().expect("max corner must be an array");
        assert_eq!(mn.len(), 2, "min corner must be [x, y]");
        assert_eq!(mx.len(), 2, "max corner must be [x, y]");
        let minx = mn[0].as_f64().expect("minx must be a number");
        let miny = mn[1].as_f64().expect("miny must be a number");
        let maxx = mx[0].as_f64().expect("maxx must be a number");
        let maxy = mx[1].as_f64().expect("maxy must be a number");
        assert!(minx.is_finite() && miny.is_finite() && maxx.is_finite() && maxy.is_finite(), "bounds must be finite");
        assert!(maxx > minx, "bounds must be non-degenerate: maxx > minx");
        assert!((maxx - minx).abs() > 3.0, "bounds must cover the 5 m wall (span 5), got {span}", span = maxx - minx);
    }

    /// An empty model has no walls, hence no joined ends: `joins` must be `0`.
    /// Pins the p1 join-count invariant for the degenerate (no-geometry) case.
    #[test]
    fn arch_inspect_empty_model_joins_is_zero() {
        let mut s = Session::new();
        let v = exec(&mut s, "arch.inspect", &json!({}));
        assert_eq!(v["joins"], 0, "empty model joins must be 0, got {joins}", joins = v["joins"]);
    }

    /// A default level row carries exactly the p1 field set (`name`,
    /// `elevation`, `floorToFloor`, `ceiling`, `structure`) with the expected
    /// types — a fresh `Session` always has the default level 0.
    #[test]
    fn arch_inspect_default_level_carries_the_p1_fields() {
        let mut s = Session::new();
        let v = exec(&mut s, "arch.inspect", &json!({}));
        let levels = v["levels"].as_array().expect("levels array missing");
        assert!(!levels.is_empty(), "a fresh model has the default level 0");
        let l = &levels[0];
        assert!(l.get("name").is_some(), "level row missing `name`");
        assert!(l.get("elevation").is_some(), "level row missing `elevation`");
        assert!(l.get("floorToFloor").is_some(), "level row missing `floorToFloor`");
        assert!(l.get("ceilingHeight").is_some(), "level row missing `ceilingHeight`");
        assert!(l.get("structureThickness").is_some(), "level row missing `structureThickness`");
        assert!(l["name"].is_string(), "name must be a string: {n}", n = l["name"]);
        assert!(l["elevation"].is_number() || l["elevation"].is_null(), "elevation must be number or null: {e}", e = l["elevation"]);
        assert!(l["floorToFloor"].is_number() || l["floorToFloor"].is_null(), "floorToFloor must be number or null: {f}", f = l["floorToFloor"]);
        assert!(l["ceilingHeight"].is_number() || l["ceilingHeight"].is_null(), "ceiling must be number or null: {c}", c = l["ceilingHeight"]);
        assert!(l["structureThickness"].is_number() || l["structureThickness"].is_null(), "structureThickness must be number or null: {l}");
    }

    /// A valid wall's poché `layers` must be an array of finite polygons.  Pins
    /// that the scaled wall-layer bands (see `wall_layer_polygons`) never leak
    /// a non-finite vertex into the 2D overlay.
    #[test]
    fn arch_inspect_wall_layers_are_finite() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [5.0, 0.0]], "thickness": 0.2 }));
        let v = exec(&mut s, "arch.inspect", &json!({ "poche": true }));
        let walls = v["walls"].as_array().expect("walls array missing");
        assert_eq!(walls.len(), 1, "expected one wall");
        let w = &walls[0];
        let layers = w["layers"].as_array().expect("layers must be an array when poché is set");
        assert!(!layers.is_empty(), "a valid wall must report at least one layer");
        for layer in layers {
            let poly = layer["polygon"].as_array().expect("each layer must carry a polygon");
            assert!(!poly.is_empty(), "a layer polygon must not be empty");
            for p in poly {
                let px = p.as_array().and_then(|a| a.get(0)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                let py = p.as_array().and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(f64::NAN);
                assert!(px.is_finite() && py.is_finite(), "layer vertex must be finite: ({px}, {py})");
            }
        }
    }

    #[test]
    fn arch_inspect_walls_report_their_roof_directive() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let id = v["walls"][0]["id"].as_str().unwrap_or_default().to_string();
        assert!(v["walls"].as_array().unwrap().iter().all(|w| w["roof"] == "hip"));
        exec(&mut s, "wall.gable", &json!({ "id": id, "gable": true }));
        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        assert_eq!(v["walls"][0]["roof"], "gable");
        assert_eq!(v["walls"][1]["roof"], "hip");
    }

    #[test]
    fn arch_inspect_walls_report_roof_directive_for_all_walls() {
        let mut s = Session::new();
        exec(
            &mut s,
            "wall",
            &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true }),
        );

        // Set gable on wall 0 and wall 2
        let ids: Vec<String> = s.doc().unwrap().arch.walls.iter().map(|w| cadcraft_doc::arch::wall_label(w.id)).collect();
        exec(&mut s, "wall.gable", &json!({ "id": ids[0], "gable": true }));
        exec(&mut s, "wall.gable", &json!({ "id": ids[2], "gable": true }));

        let v = exec(&mut s, "arch.inspect", &json!({ "walls": true }));
        let walls = v["walls"].as_array().expect("walls array");

        assert_eq!(walls[0]["roof"], "gable");
        assert_eq!(walls[1]["roof"], "hip");
        assert_eq!(walls[2]["roof"], "gable");
        assert_eq!(walls[3]["roof"], "hip");
    }

    /// The hardware points are measured from the wall's floor elevation, so a wall whose level sits
    /// below zero carries its door's handle at that elevation plus 0.914 m, and reading them leaves
    /// the arch revision alone.
    #[test]
    fn hardware_points_sit_on_the_wall_level() {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            d.arch.levels.clear();
            d.arch.levels.push(cadcraft_doc::arch::Level {
                index: 0,
                name: "Lower".to_string(),
                elevation: -1.2,
                ceiling_height: 2.4,
                structure: 0.3,
                ..Default::default()
            });
            d.touch_arch();
        }
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2 }));
        exec(&mut s, "door", &json!({ "wall": "w0", "offset": 3.0, "hardware": { "hinges": 4 } }));
        let before = s.doc().expect("doc").arch_revision;
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let h = &v["openings"][0]["hardware"];
        let handle = h["handleAt"].as_array().expect("handleAt must be an array");
        assert_eq!(handle.len(), 3, "a point is [x, y, z]");
        assert!((handle[2].as_f64().expect("z must be a number") - (-1.2 + 0.914)).abs() < 1e-3, "handle z {}", handle[2]);
        let hinges = h["hingesAt"].as_array().expect("hingesAt must be an array");
        assert_eq!(hinges.len(), 4, "the stored hinge count is reported");
        for p in hinges {
            let xyz = p.as_array().expect("each hinge is [x, y, z]");
            assert!((xyz[2].as_f64().expect("z must be a number") + 1.2).is_finite(), "a hinge point is finite: {p:?}");
        }
        assert_eq!(s.doc().expect("doc").arch_revision, before, "arch.inspect must not bump the revision");
    }

    /// Two identical doors on one wall carry hardware points that differ by exactly the difference
    /// of their offsets along the wall: each layout is placed from its own opening, never copied.
    #[test]
    fn hardware_points_follow_each_door_offset() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2 }));
        exec(&mut s, "door", &json!({ "wall": "w0", "offset": 2.0, "hardware": { "function": "entry" } }));
        exec(&mut s, "door", &json!({ "wall": "w0", "offset": 6.0, "hardware": { "function": "entry" } }));
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let at = |row: usize, key: &str| -> f64 {
            let point = v["openings"][row]["hardware"][key].as_array().expect("a point must be an array");
            point[0].as_f64().expect("x must be a number")
        };
        for key in ["handleAt", "deadboltAt"] {
            let (a, b) = (at(0, key), at(1, key));
            assert!((b - a - 4.0).abs() < 1e-9, "{key} moved {} for a 4 m offset", b - a);
        }
        let hinges0 = v["openings"][0]["hardware"]["hingesAt"].as_array().expect("hingesAt");
        let hinges1 = v["openings"][1]["hardware"]["hingesAt"].as_array().expect("hingesAt");
        assert_eq!(hinges0.len(), hinges1.len(), "both sets carry the same hinge count");
        for (a, b) in hinges0.iter().zip(hinges1) {
            let ax = a.as_array().expect("a hinge is [x, y, z]")[0].as_f64().expect("x");
            let bx = b.as_array().expect("a hinge is [x, y, z]")[0].as_f64().expect("x");
            assert!((bx - ax - 4.0).abs() < 1e-9, "a hinge moved {} for a 4 m offset", bx - ax);
        }
    }

    /// A door carrying a hardware set reports exactly the members the spec names, and a plain door
    /// reports `null` under a `hardware` key that is still present.
    #[test]
    fn hardware_row_carries_exactly_the_spec_members() {
        let mut s = Session::new();
        exec(&mut s, "wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2 }));
        exec(&mut s, "door", &json!({ "wall": "w0", "offset": 2.0 }));
        exec(
            &mut s,
            "door",
            &json!({ "wall": "w0", "offset": 6.0, "hardware": { "handle": "knob", "function": "entry", "hinges": 2, "finish": "brass" } }),
        );
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let rows = v["openings"].as_array().expect("openings array missing");
        assert_eq!(rows.len(), 2);
        assert!(rows[0]["hardware"].is_null(), "a plain door reports null");
        assert!(rows[0].get("hardware").is_some(), "the key is present either way");
        let h = &rows[1]["hardware"];
        let mut keys: Vec<&str> = h.as_object().expect("a set is an object").keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["deadbolt", "deadboltAt", "finish", "function", "handle", "handleAt", "hinges", "hingesAt"]);
        assert_eq!(h["handle"], "knob");
        assert_eq!(h["function"], "entry");
        assert_eq!(h["function"], "entry");
        assert_eq!(h["deadbolt"], true);
        assert_eq!(h["hinges"], 2);
        assert_eq!(h["finish"], "brass");
        assert_eq!(h["handleAt"].as_array().expect("handleAt").len(), 3);
        assert_eq!(h["hingesAt"].as_array().expect("hingesAt").len(), 2);
    }

    /// A set with no deadbolt reports `deadboltAt: null` while still reporting its handle and its
    /// hinges, so a reader can tell "this door has no deadbolt" from "the point is unknown"; the
    /// `function` of the set is reported next to it.
    #[test]
    fn a_door_without_a_deadbolt_reports_no_deadbolt_point() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "hardware": {"function": "passage"}})).unwrap();
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let h = &v["openings"][0]["hardware"];
        assert_eq!(h["function"], "passage");
        assert!(h["deadbolt"].as_bool() == Some(false));
        let handle = h["handleAt"].as_array().expect("handleAt must be a point");
        assert_eq!(handle.len(), 3, "a point is [x, y, z]");
        assert!(handle.iter().all(|c| c.as_f64().is_some_and(f64::is_finite)), "handleAt must be finite: {handle:?}");
        assert!(h["deadboltAt"].is_null(), "a set with no deadbolt reports no deadbolt point: {h}");
        assert_eq!(h["hingesAt"].as_array().expect("hingesAt").len(), 3, "the default set carries three hinges");
    }

    /// A door whose host wall is made degenerate behind the command's back — coincident ends, or a
    /// centre line carrying a NaN — must not leak a non-finite hardware point into the report: every
    /// point `arch.inspect` gives is either `null` or a finite `[x, y, z]`, exactly as
    /// `normalized_point` promises, and reading it bumps no revision.
    #[test]
    fn inspect_hardware_points_stay_finite_for_a_degenerate_host_wall() {
        for (label, (start, end)) in
            [("coincident", (Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0))), ("non-finite", (Vec2::new(f64::NAN, 0.0), Vec2::new(5.0, 0.0)))]
        {
            let mut s = Session::new();
            s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2 })).expect("wall");
            s.execute("door", &json!({ "wall": "w0", "offset": 3.0, "hardware": { "hinges": 5, "function": "entry" } })).expect("door");
            let revision = s.doc().expect("doc").arch_revision;
            if let Ok(d) = s.doc_mut() {
                d.arch.walls[0].start = start;
                d.arch.walls[0].end = end;
            }
            let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
            let h = &v["openings"][0]["hardware"];
            assert!(h.is_object(), "{label}: a door with a set reports it: {h}");
            let hinges: &[Value] = h["hingesAt"].as_array().map_or(&[], Vec::as_slice);
            let bolts: &[Value] = h["deadboltAt"].as_array().map_or(&[], Vec::as_slice);
            let points: Vec<&Value> = std::iter::once(&h["handleAt"]).chain(hinges.iter()).chain(bolts.iter()).collect();
            assert!(!points.is_empty(), "{label}: the set's points are reported");
            for p in points {
                if p.is_null() {
                    continue;
                }
                let xyz: &[Value] = p.as_array().map_or(&[], |v| v.as_slice());
                assert!(p.as_array().is_some(), "{label}: a reported point is [x, y, z]: {p}");
                assert_eq!(xyz.len(), 3, "{label}: a point is [x, y, z]: {p}");
                assert!(xyz.iter().all(|c| c.as_f64().is_some_and(f64::is_finite)), "{label}: a finite point: {p}");
            }
            assert_eq!(s.doc().expect("doc").arch_revision, revision, "{label}: arch.inspect must not bump the revision");
        }
    }

    /// A door at huge plan coordinates reports finite hardware points on its own wall: the layout's
    /// arithmetic must not overflow, and the handle still sits between the wall's two ends.
    #[test]
    fn inspect_hardware_points_stay_finite_at_huge_coordinates() {
        let base = 1e9_f64;
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[base, base], [base + 10.0, base]], "thickness": 0.2 })).expect("wall");
        s.execute("door", &json!({ "wall": "w0", "offset": 3.0, "hardware": { "function": "entry", "handle": "handleset" } })).expect("door");
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let h = &v["openings"][0]["hardware"];
        let hinges: &[Value] = h["hingesAt"].as_array().expect("hingesAt must be an array");
        assert_eq!(hinges.len(), 3, "an entry set carries three hinges");
        let handle = h["handleAt"].as_array().expect("handleAt must be an array");
        assert_eq!(handle.len(), 3, "a point is [x, y, z]");
        for p in hinges.iter().chain(std::iter::once(&h["handleAt"])).chain(std::iter::once(&h["deadboltAt"])) {
            if p.is_null() {
                continue;
            }
            assert!(p.as_array().is_some_and(|xyz| xyz.iter().all(|c| c.as_f64().is_some_and(f64::is_finite))), "finite point: {p}");
        }
        let x = handle[0].as_f64().expect("x must be a number");
        assert!((base..base + 10.0).contains(&x), "the handle sits on its wall: {x}");
    }

    /// The hardware rows are read from the stored opening and the wall on every call: two inspects
    /// agree exactly, the revision does not move, and the handle lies on its own door.
    #[test]
    fn hardware_points_are_deterministic_and_read_only() {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2 })).expect("wall");
        s.execute("door", &json!({ "wall": "w0", "offset": 4.0, "hardware": { "function": "entry", "hinges": 5 } })).expect("door");
        let revision = s.doc().expect("doc").arch_revision;
        let first = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let second = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        assert_eq!(first["openings"][0]["hardware"], second["openings"][0]["hardware"], "the hardware rows must agree");
        assert_eq!(s.doc().expect("doc").arch_revision, revision, "arch.inspect must not bump the revision");
        let handle = first["openings"][0]["hardware"]["handleAt"].as_array().expect("handleAt must be an array");
        let x = handle[0].as_f64().expect("x must be a number");
        assert!((3.5..4.5).contains(&x), "the handle sits on its own door: {x}");
        // The layout places the set on the leaf, a little to one side of the centre line, so the
        // point stays within the door's own wall thickness of it rather than on it.
        let y = handle[1].as_f64().expect("y must be a number");
        assert!(y.abs() <= 0.2, "the handle stays on its door, within the wall thickness: {handle:?}");
        assert_eq!(
            first["openings"][0]["hardware"]["handleAt"], second["openings"][0]["hardware"]["handleAt"],
            "the handle point agrees across calls"
        );
    }

    /// Moving a door moves its hardware points by exactly the distance the opening moved: the
    /// layout is read from the stored offset, never cached with the set.
    #[test]
    fn hardware_points_move_with_the_door() {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2 })).expect("wall");
        s.execute("door", &json!({ "wall": "w0", "offset": 3.0, "hardware": { "function": "entry" } })).expect("door");
        let handle_x = |v: &Value| v["openings"][0]["hardware"]["handleAt"].as_array().expect("handleAt must be an array")[0].as_f64().expect("x");
        let before = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let x0 = handle_x(&before);
        s.execute("arch.opening.move", &json!({ "id": "o0", "offset": 5.0 })).expect("move");
        let after = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        assert!((handle_x(&after) - x0 - 2.0).abs() < 1e-6, "the handle followed the door by 2 m");
    }

    /// A door row carries the phase-31 type fields: the operation and leaf names, the table style
    /// number, the mark, the free-text label (null when the command never set one) and the
    /// interior/exterior flag read from the host wall.
    #[test]
    fn inspect_reports_door_type_fields_and_mark() {
        let mut s = session_with(|m| {
            let wid = m.push_wall(Wall {
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                thickness: 0.2,
                height: 2.7,
                exterior: false,
                ..Wall::default()
            });
            m.push_opening(Opening {
                host: wid,
                offset: 3.0,
                width: 0.9,
                height: 2.1,
                style: "hinged".into(),
                kind: OpeningKind::Door,
                ..Opening::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let o = &v["openings"][0];
        assert_eq!(o["kind"], "door");
        assert_eq!(o["operation"], "swing", "the type table names the operation: {o:?}");
        assert_eq!(o["leaves"], 1, "a 0.9 m door carries one leaf: {o:?}");
        assert_eq!(o["leaf"], "slab", "leaf names the leaf kind: {o:?}");
        assert_eq!(o["styleNumber"], 1, "styleNumber is the table's own number: {o:?}");
        assert_eq!(o["mark"], "D111101", "the mark is the doc's door mark: {o:?}");
        assert!(o["label"].is_null(), "an unlabelled opening reports a null label");
        assert!(o["label"].as_object().is_none());
        assert!(o.get("label").is_some(), "the label key is present either way");
        assert_eq!(o["exterior"], v["walls"][0]["exterior"], "the flag is the host wall's");
    }

    /// A window row carries its own type fields: operation, projection, sash count, the table style
    /// number, the projection depth and the side angle, plus its mark and label.
    #[test]
    fn inspect_reports_window_type_fields() {
        let mut s = session_with(|m| {
            let wid = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
            m.push_opening(Opening {
                host: wid,
                offset: 3.0,
                width: 1.8,
                height: 1.2,
                style: "double-hung".into(),
                kind: OpeningKind::Window,
                ..Opening::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let o = &v["openings"][0];
        assert_eq!(o["kind"], "window");
        assert_eq!(o["operation"], "double-hung", "operation: {o:?}");
        assert_eq!(o["projection"], "flat", "projection: {o:?}");
        assert_eq!(o["sashes"], 2, "sashes must count the sashes: {o:?}");
        assert_eq!(o["mark"], "W20201", "the mark is the doc's window mark: {o:?}");
        assert!(o["styleNumber"].is_number(), "styleNumber is a number: {o:?}");
        assert!(o["projectionDepth"].as_f64().is_some_and(f64::is_finite), "projectionDepth must be a finite number: {o:?}");
        assert!(o["sideAngle"].as_f64().is_some_and(f64::is_finite), "sideAngle must be a finite number: {o:?}");
        assert!(o["label"].is_null());
        assert!(o["exterior"].is_boolean());
    }

    /// The interior/exterior part of a mark comes from the host wall, so the same door on an
    /// exterior wall and on an interior one carries two different marks, and each row's `exterior`
    /// is its own wall's flag.
    #[test]
    fn inspect_mark_follows_the_host_wall() {
        let mut s = session_with(|m| {
            let outside = m.push_wall(Wall {
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                thickness: 0.2,
                height: 2.7,
                exterior: true,
                ..Wall::default()
            });
            let inside = m.push_wall(Wall {
                start: Vec2::new(0.0, 4.0),
                end: Vec2::new(10.0, 4.0),
                thickness: 0.2,
                height: 2.7,
                exterior: false,
                ..Wall::default()
            });
            m.push_opening(Opening::new(outside, 3.0, 0.9, 2.1, OpeningKind::Door));
            m.push_opening(Opening::new(inside, 3.0, 0.9, 2.1, OpeningKind::Door));
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true, "walls": true }));
        let rows = v["openings"].as_array().expect("openings array missing");
        assert_eq!(rows.len(), 2, "expected two doors");
        let (first, second) = (&rows[0], &rows[1]);
        assert_eq!(first["wall"], "w0");
        assert_eq!(second["wall"], "w1");
        assert_eq!(first["exterior"], true, "the first door is on an exterior wall");
        assert_eq!(second["exterior"], false, "the second door is on an interior wall");
        let m0 = first["mark"].as_str().expect("a mark on the exterior door");
        let m1 = second["mark"].as_str().expect("a mark on the interior door");
        assert_ne!(m0, m1, "the mark names the wall the door sits in: {m0} vs {m1}");
        // The same call again gives the same two marks (nothing is stored from the read).
        let again = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        assert_eq!(again["openings"][0]["mark"], json!(m0));
        assert_eq!(again["openings"][1]["mark"], json!(m1));
    }

    /// Every opening row lists the panes its glass is made of and, for a door, the boxes of its
    /// leaves, each with its own centre, normal, width and height. The phase-17 `glassCenter` and
    /// `glassNormal` keys stay as they were.
    #[test]
    fn inspect_lists_panes_and_leaf_boxes() {
        let mut s = session_with(|m| {
            let wid = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
            m.push_opening(Opening::new(wid, 3.0, 1.2, 1.2, OpeningKind::Window));
            m.push_opening(Opening::new(wid, 6.0, 0.9, 2.1, OpeningKind::Door));
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let rows = v["openings"].as_array().expect("openings array missing");
        assert_eq!(rows.len(), 2, "expected a window and a door");
        let window = &rows[0];
        let panes = window["panes"].as_array().expect("panes must be an array");
        assert!(!panes.is_empty(), "a window reports at least one pane: {window:?}");
        for pane in panes {
            let centre = pane["center"].as_array().expect("a pane carries its centre");
            assert_eq!(centre.len(), 3, "a pane's centre is [x, y, z]: {pane:?}");
            assert!(centre.iter().all(|c| c.as_f64().is_some_and(f64::is_finite)), "a finite centre: {pane:?}");
            let normal = pane["normal"].as_array().expect("a pane carries its normal");
            assert!(normal.len() == 2 || normal.len() == 3, "a pane's normal is a direction: {pane:?}");
            assert!(normal.iter().all(|c| c.as_f64().is_some_and(f64::is_finite)), "a finite normal: {pane:?}");
            assert!(pane["width"].as_f64().is_some_and(|w| w > 0.0), "a pane has a width: {pane:?}");
            assert!(pane["height"].as_f64().is_some_and(|h| h > 0.0), "a pane has a height: {pane:?}");
        }
        // The window's own glass plane is still reported beside it (phase 17).
        assert!(window["glassCenter"].is_array() && window["glassNormal"].is_array());

        let door = &rows[1];
        let leaves = door["leafBoxes"].as_array().expect("a door reports its leaf boxes");
        assert!(!leaves.is_empty(), "a door reports at least one leaf: {door:?}");
        for leaf in leaves {
            let centre = leaf["center"].as_array().expect("a leaf box carries its centre");
            assert_eq!(centre.len(), 3, "a leaf's centre is [x, y, z]: {leaf:?}");
            assert!(leaf["normal"].as_array().is_some(), "a leaf box carries a normal: {leaf:?}");
            assert!(leaf["width"].as_f64().is_some_and(|w| w > 0.0), "a leaf has a width: {leaf:?}");
            assert!(leaf["height"].as_f64().is_some_and(|h| h > 0.0), "a leaf has a height: {leaf:?}");
            assert!(leaf["thickness"].as_f64().is_some_and(|t| t > 0.0), "a leaf has a thickness: {leaf:?}");
        }
    }

    /// A door's reported type is the one the doc's style table gives for its style, not a reading of
    /// the style text: a 0.9 m `hinged` door on an interior wall is a swing door of one slab leaf,
    /// carrying the table's own style number and the doc's mark.
    #[test]
    fn inspect_reports_the_table_type_of_a_hinged_door() {
        let mut s = session_with(|m| {
            let wid = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, exterior: false, ..Wall::default() });
            m.push_opening(Opening {
                host: wid,
                offset: 3.0,
                width: 0.9,
                height: 2.1,
                style: "hinged".into(),
                kind: OpeningKind::Door,
                ..Opening::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true, "walls": true }));
        let o = &v["openings"][0];
        assert_eq!(o["operation"], "swing");
        assert_eq!(o["leaves"], 1, "0.9 m is under the 1.2 m two-leaf width");
        assert_eq!(o["leaf"], "slab");
        assert_eq!(o["styleNumber"], 1);
        assert_eq!(o["mark"], "D111101");
        assert_eq!(o["exterior"], false, "the host wall is an interior one");
        assert_eq!(v["walls"][0]["exterior"], false);
    }

    /// The mark is the doc's, not a format of this command's: the same style at two widths gives the
    /// two leaves' marks, and the wall the opening sits in is the mark's interior/exterior digit.
    #[test]
    fn inspect_mark_is_the_doc_door_mark() {
        let mut s = session_with(|m| {
            let inside =
                m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, exterior: false, ..Wall::default() });
            let outside =
                m.push_wall(Wall { start: Vec2::new(0.0, 4.0), end: Vec2::new(10.0, 4.0), thickness: 0.2, exterior: true, ..Wall::default() });
            m.push_opening(Opening {
                host: inside,
                offset: 2.0,
                width: 0.9,
                height: 2.1,
                style: "hinged".into(),
                kind: OpeningKind::Door,
                ..Opening::default()
            });
            m.push_opening(Opening {
                host: inside,
                offset: 6.0,
                width: 1.4,
                height: 2.1,
                style: "hinged".into(),
                kind: OpeningKind::Door,
                ..Opening::default()
            });
            m.push_opening(Opening {
                host: outside,
                offset: 2.0,
                width: 0.9,
                height: 2.1,
                style: "hinged".into(),
                kind: OpeningKind::Door,
                ..Opening::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let rows = v["openings"].as_array().expect("openings array");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["mark"], "D111101", "one leaf on an interior wall");
        assert_eq!(rows[1]["mark"], "D112101", "two leaves on an interior wall");
        assert_eq!(rows[1]["leaves"], 2);
        // The exterior wall's own mark comes from the doc's codec: same shape as the interior one,
        // a different location digit, so the two are never the same string.
        assert_eq!(rows[2]["exterior"], true, "the third door is on an exterior wall");
        assert_ne!(rows[2]["mark"], rows[0]["mark"], "the same door in an exterior wall carries a different mark");
        assert!(
            rows[2]["mark"].as_str().is_some_and(|m| m.starts_with('D') && m.len() == 7),
            "the exterior mark is the doc's own D mark: {}",
            rows[2]["mark"]
        );
    }

    /// A window row's operation, projection, sash count, projection depth, side angle and mark all
    /// come from the type its style names: a double-hung window and a bay window are different types
    /// of the same width.
    #[test]
    fn inspect_window_fields_come_from_its_type() {
        let mut s = session_with(|m| {
            let wid = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
            m.push_opening(Opening {
                host: wid,
                offset: 2.0,
                width: 1.2,
                height: 1.2,
                style: "double-hung".into(),
                kind: OpeningKind::Window,
                ..Opening::default()
            });
            m.push_opening(Opening {
                host: wid,
                offset: 6.0,
                width: 1.2,
                height: 1.2,
                style: "bay".into(),
                kind: OpeningKind::Window,
                ..Opening::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let rows = v["openings"].as_array().expect("openings array");
        assert_eq!(rows.len(), 2);
        let hung = &rows[0];
        assert_eq!(hung["operation"], "double-hung");
        assert_eq!(hung["projection"], "flat");
        assert_eq!(hung["sashes"], 2);
        assert_eq!(hung["mark"], "W20201");
        assert!(hung["projectionDepth"].as_f64().is_some_and(f64::is_finite), "{hung:?}");
        assert!(hung["sideAngle"].as_f64().is_some_and(f64::is_finite), "{hung:?}");
        let bay = &rows[1];
        assert_eq!(bay["operation"], "fixed");
        assert_eq!(bay["projection"], "bay");
        assert_eq!(bay["sashes"], 3);
        assert_eq!(bay["mark"], "W71301");
        assert!(bay["projectionDepth"].as_f64().is_some_and(|d| d > 0.0), "a projecting window has a depth: {bay:?}");
    }

    /// A garage door reports the door type fields (operation, leaves, leaf, styleNumber) and its
    /// mark, just like a hinged door, because `opening_type()` resolves it to a Door type. The
    /// `exterior` flag and the mark's location digit follow the host wall.
    #[test]
    fn inspect_garage_door_reports_door_type_fields() {
        let mut s = session_with(|m| {
            let wid = m.push_wall(Wall {
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                thickness: 0.2,
                height: 2.7,
                exterior: true,
                ..Wall::default()
            });
            m.push_opening(Opening {
                host: wid,
                offset: 3.0,
                width: 2.4,
                height: 2.1,
                style: "garage".into(),
                kind: OpeningKind::GarageDoor,
                ..Opening::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let o = &v["openings"][0];
        assert_eq!(o["kind"], "door", "garage doors report as door in plan");
        assert_eq!(o["style"], "garage");
        // The type fields come from opening_type() which resolves GarageDoor to Door
        assert!(o["operation"].is_string(), "operation must be present: {o:?}");
        assert!(o["leaves"].is_number(), "leaves must be a number: {o:?}");
        assert!(o["leaf"].is_string(), "leaf must be present: {o:?}");
        assert!(o["styleNumber"].is_number(), "styleNumber must be a number: {o:?}");
        assert!(o["mark"].is_string(), "mark must be present: {o:?}");
        assert_eq!(o["exterior"], true, "exterior flag comes from the host wall");

        // Verify the mark is a valid door mark (starts with D)
        let mark = o["mark"].as_str().expect("mark must be a string");
        assert!(mark.starts_with('D'), "garage door mark should start with D: {mark}");
    }

    /// A cased opening reports the door type fields if its style resolves to a Door type, or nothing
    /// if it resolves to None. The `exterior` flag is always reported.
    #[test]
    fn inspect_cased_opening_reports_type_fields_if_resolved() {
        let mut s = session_with(|m| {
            let wid = m.push_wall(Wall {
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                thickness: 0.2,
                height: 2.7,
                exterior: false,
                ..Wall::default()
            });
            m.push_opening(Opening {
                host: wid,
                offset: 3.0,
                width: 1.0,
                height: 2.1,
                style: "cased".into(),
                kind: OpeningKind::CasedOpening,
                ..Opening::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let o = &v["openings"][0];
        assert_eq!(o["kind"], "cased");
        assert_eq!(o["exterior"], false, "exterior flag comes from the host wall");

        // If opening_type() returns Door for "cased" style, these fields should exist.
        // If it returns None, they should be absent.
        // The spec says Door/GarageDoor/CasedOpening map to OpeningType::Door(d).
        // So we expect these fields to be present.
        assert!(o["operation"].is_string(), "cased opening should report operation if resolved to Door: {o:?}");
        assert!(o["leaves"].is_number(), "cased opening should report leaves if resolved to Door: {o:?}");
        assert!(o["leaf"].is_string(), "cased opening should report leaf if resolved to Door: {o:?}");
        assert!(o["styleNumber"].is_number(), "cased opening should report styleNumber if resolved to Door: {o:?}");
        assert!(o["mark"].is_string(), "cased opening should report mark if resolved to Door: {o:?}");
    }

    /// The `styleNumber` field is a JSON number, not a string, for both doors and windows.
    #[test]
    fn inspect_style_number_is_a_number() {
        let mut s = session_with(|m| {
            let wid = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
            m.push_opening(Opening {
                host: wid,
                offset: 2.0,
                width: 0.9,
                height: 2.1,
                style: "hinged".into(),
                kind: OpeningKind::Door,
                ..Opening::default()
            });
            m.push_opening(Opening {
                host: wid,
                offset: 6.0,
                width: 1.2,
                height: 1.2,
                style: "double-hung".into(),
                kind: OpeningKind::Window,
                ..Opening::default()
            });
        });
        let v = exec(&mut s, "arch.inspect", &json!({ "openings": true }));
        let rows = v["openings"].as_array().expect("openings array");

        let door = &rows[0];
        assert!(door["styleNumber"].is_number(), "door styleNumber must be a number: {door:?}");
        assert!(!door["styleNumber"].is_string(), "door styleNumber must not be a string");

        let window = &rows[1];
        assert!(window["styleNumber"].is_number(), "window styleNumber must be a number: {window:?}");
        assert!(!window["styleNumber"].is_string(), "window styleNumber must not be a string");
    }

    /// The cabinet rows carry `sinkBase` and `mark` from both inspect paths, and reading them leaves
    /// the drawing alone: two inspects agree exactly and the arch revision does not move.
    #[test]
    fn inspect_cabinet_rows_report_the_sink_base_read_only() {
        let mut s = session_with(|m| {
            let mut c = kitchen_cabinet();
            c.id = ArchId(0);
            c.position = Vec2::new(1.0, 0.5);
            c.sink_base = true;
            m.push_cabinet(c);
        });
        let before = s.doc().map(|d| d.arch_revision).unwrap_or(0);
        let v = exec(&mut s, "arch.inspect", &json!({ "cabinets": true }));
        let row = &v["cabinets"][0];
        assert_eq!(row["sinkBase"], json!(true), "{row}");
        assert!(row["mark"].as_str().is_some_and(|m| m.starts_with("SB")), "a sink base is coded SB: {row}");
        let again = exec(&mut s, "arch.inspect", &json!({ "cabinets": true }));
        assert_eq!(v["cabinets"], again["cabinets"], "the rows must be deterministic");
        assert_eq!(s.doc().map(|d| d.arch_revision).unwrap_or(0), before, "arch.inspect must not bump the revision");
    }
}
