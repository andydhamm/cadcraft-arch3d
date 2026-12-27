//! The `roofplane` command: create or edit a single manual roof plane.

use cadcraft_arch::poly::is_simple;
use cadcraft_arch::roof_shape::Span;
use cadcraft_doc::arch::{ArchId, ArchModel, Level, Roof, RoofEdge, RoofEdgeKind, RoofPlane, RoofTrim, Wall, roof_label};
use cadcraft_geom::Vec2;
use serde_json::Value;

use super::roofstyle::{dresses, trim_params, with_not_built};
use crate::Session;
use crate::cmd::{Result, bad, f64_or, points_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};

/// Height of the wall sitting under the eave `base` segment.
///
/// A wall matches when its centre line is parallel to the base segment (cosine within
/// 0.99) and its infinite line is within half the wall thickness plus a small tolerance
/// of the base midpoint. Returns the matching wall's height (closest wins); `None` when
/// no wall is under the base.
fn wall_height_under(base_a: Vec2, base_b: Vec2, model: &ArchModel) -> Option<f64> {
    let base = base_b - base_a;
    let base_len = base.len();
    if base_len <= 1e-9 || !base_len.is_finite() {
        return None;
    }
    let base_dir = base * (1.0 / base_len);
    let base_mid = base_a + base * 0.5;
    let mut best: Option<(f64, f64)> = None; // (distance, height)
    for w in &model.walls {
        if !w.start.is_finite() || !w.end.is_finite() {
            continue;
        }
        let wl = w.start.dist(w.end);
        if wl <= 1e-12 || !wl.is_finite() {
            continue;
        }
        if w.height <= 0.0 || !w.height.is_finite() {
            continue;
        }
        if !w.thickness.is_finite() || w.thickness < 0.0 {
            continue;
        }
        let w_dir = (w.end - w.start) * (1.0 / wl);
        let dot = base_dir.dot(w_dir);
        if dot.abs() < 0.99 {
            continue;
        }
        let ap = base_mid - w.start;
        let t = ap.dot(w_dir);
        let closest = w.start + w_dir * t;
        let d = base_mid.dist(closest);
        let max_d = w.thickness * 0.5 + 0.05;
        if d <= max_d {
            let cand = (d, w.height);
            match &best {
                Some(b) if b.0 <= cand.0 => {}
                _ => best = Some(cand),
            }
        }
    }
    best.map(|(_, h)| h)
}

/// A depth from a JSON parameter: a boolean (`true` => the default 0.1,
/// `false` => 0.0) or a finite number (as is). `None` for anything else.
fn depth_param(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(on) => Some(if *on { 0.1 } else { 0.0 }),
        _ => v.as_f64().filter(|x| x.is_finite()),
    }
}

/// The roof and the plane a name like "r0p1" stands for.
fn parse_roof_plane_id(id: &str) -> Option<(ArchId, usize)> {
    let (r, p) = id.strip_prefix('r')?.split_once('p')?;
    Some((ArchId(r.parse().ok()?), p.parse().ok()?))
}

/// Create a new roof plane from points and a base edge.
#[allow(clippy::too_many_arguments)]
fn create_roof_plane(
    s: &mut Session,
    mut points: Vec<Vec2>,
    base: (Vec2, Vec2),
    pitch_rise: f64,
    pitch_run: f64,
    thickness: f64,
    fascia: f64,
    soffit: f64,
    level: Option<usize>,
    curve: Option<Span>,
) -> Result<Value> {
    if points.len() < 3 || points.len() > 256 {
        return Err(bad("roofplane", "points must be between 3 and 256"));
    }
    if !points.iter().all(|p| p.is_finite()) {
        return Err(bad("roofplane", "points must be finite"));
    }
    // Closed rings commonly repeat the first vertex as the last; drop the redundant
    // trailing point before any simplicity or edge check so the ring is well formed.
    if points.len() >= 2 && points.last().is_some_and(|last| points.first().is_some_and(|first| last.near(*first, 1e-6))) {
        points.pop();
    }
    if points.len() < 3 {
        return Err(bad("roofplane", "points must be between 3 and 256"));
    }
    if !is_simple(&points) {
        return Err(bad("roofplane", "polygon is self-crossing"));
    }
    if !base.0.is_finite() || !base.1.is_finite() {
        return Err(bad("roofplane", "base points must be finite"));
    }
    if base.0.near(base.1, 1e-6) {
        return Err(bad("roofplane", "base edge is degenerate"));
    }
    if pitch_run <= 0.0 || !pitch_run.is_finite() {
        return Err(bad("roofplane", "pitchRun must be positive and finite"));
    }
    if !pitch_rise.is_finite() {
        return Err(bad("roofplane", "pitchRise must be finite"));
    }
    if thickness < 0.0 || !thickness.is_finite() {
        return Err(bad("roofplane", "thickness must be non-negative and finite"));
    }
    if fascia < 0.0 || !fascia.is_finite() {
        return Err(bad("roofplane", "fascia must be non-negative and finite"));
    }
    if soffit < 0.0 || !soffit.is_finite() {
        return Err(bad("roofplane", "soffit must be non-negative and finite"));
    }

    // Check if base lies on one of the polygon's edges (1e-6 tolerance)
    let mut on_edge = false;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let ab = b - a;
        let len_sq = ab.len2();
        if len_sq < 1e-12 {
            continue;
        }

        let is_on_segment = |p: Vec2| -> bool {
            let ap = p - a;
            let t = ap.dot(ab) / len_sq;
            if t < -1e-6 || t > 1.0 + 1e-6 {
                return false;
            }
            let proj = a + ab * t.clamp(0.0, 1.0);
            p.near(proj, 1e-6)
        };

        if is_on_segment(base.0) && is_on_segment(base.1) {
            on_edge = true;
            break;
        }
    }

    if !on_edge {
        return Err(bad("roofplane", "base edge does not lie on a polygon edge"));
    }

    let slope = pitch_rise / pitch_run;

    let mut area = 0.0;
    for i in 0..points.len() {
        let j = (i + 1) % points.len();
        area += points[i].x * points[j].y - points[j].x * points[i].y;
    }
    let projected_area = area.abs() / 2.0;

    let mut ring = points.clone();
    if area < 0.0 {
        ring.reverse();
    }

    let mut base_edge = [base.0.x, base.0.y, base.1.x, base.1.y];
    let mut curved = RoofPlane::default();
    if let Some(curve) = curve {
        // The curve starts at the base edge and ends at the far side of the plane.
        let far = |edge: [f64; 4]| {
            let line = RoofPlane { base_edge: edge, ..Default::default() };
            ring.iter().filter_map(|p| line.distance(*p)).fold(0.0, |a: f64, d| if d.abs() > a.abs() { d } else { a })
        };
        if far(base_edge) < 0.0 {
            base_edge = [base.1.x, base.1.y, base.0.x, base.0.y];
        }
        curved = curved_plane(&curve, far(base_edge))?;
    }

    let mut doc = s.doc_mut()?;
    // Roofs add their save-time proxy layer on first use; a fresh drawing carries no
    // arch layers.
    doc.ensure_layer("A-ROOF");
    let arch = &mut doc.arch;

    // Resolve the roof level: the requested index when it exists, otherwise the top level.
    let top = arch.levels.iter().map(|l| l.index).max().unwrap_or(0);
    let level_idx = match level {
        Some(l) if arch.level(l as u32).is_some() => l as u32,
        Some(_) | None => top,
    };
    let lev = arch.level(level_idx).cloned().unwrap_or_else(Level::default);

    // Eave height: level elevation + the wall height under the base edge, falling back
    // to the level's ceiling height when no wall lies under the base.
    let eave_z = match wall_height_under(base.0, base.1, &arch) {
        Some(h) => lev.elevation + h,
        None => lev.elevation + lev.ceiling_height,
    };

    let slope = if curved.profile.is_some() { curved.slope } else { slope };
    let plane = RoofPlane { ring, slope, projected_area, base_edge, thickness, eave_z, fascia_depth: fascia, soffit_depth: soffit, ..curved };

    let edge = RoofEdge { kind: RoofEdgeKind::Eave, a: base.0, b: base.1, ..Default::default() };

    let id = arch.next_roof_id;
    arch.next_roof_id += 1;

    let roof = Roof {
        id: cadcraft_doc::ArchId(id),
        level: level_idx,
        pitch_rise,
        pitch_run,
        thickness,
        fascia: fascia > 0.0,
        soffit: soffit > 0.0,
        manual: true,
        hand_edited: true,
        planes: vec![plane],
        edges: vec![edge],
        ..Default::default()
    };

    let seated = cadcraft_arch::ceiling::seated_ceiling_items(arch, level_idx);
    arch.roofs.push(roof);
    cadcraft_arch::ceiling::reseat(arch, &seated);
    doc.touch_arch();

    let handle = format!("r{}", id);
    Ok(serde_json::json!({
        "handles": [handle],
        "plane": 0,
        "projectedArea": projected_area
    }))
}

/// The profile and mean slope of a plane `width` across under `curve`.
fn curved_plane(curve: &Span, width: f64) -> Result<RoofPlane> {
    let profile = curve.profile(width).map_err(|e| bad("roofplane", e.to_string()))?;
    let crown = profile.points.iter().map(|p| p[1]).fold(0.0, f64::max);
    Ok(RoofPlane { slope: 2.0 * crown / width, profile: Some(profile), ..Default::default() })
}

/// The curve in the parameters: `curve` with its `rise`, or the points it goes `through`.
fn curve_param(p: &Value) -> Result<Option<Span>> {
    let given = |k: &str| p.get(k).filter(|v| !v.is_null());
    if let Some(v) = given("through") {
        return Ok(Some(Span::Through(super::roofstyle::through("roofplane", v)?)));
    }
    let Some(kind) = given("curve") else {
        return if given("rise").is_some() { Err(bad("roofplane", "`rise` needs a `curve`")) } else { Ok(None) };
    };
    let rise = given("rise").and_then(Value::as_f64).filter(|r| r.is_finite());
    let rise = rise.ok_or_else(|| bad("roofplane", "a curve needs a finite `rise`"))?;
    match kind.as_str() {
        Some("arc") => Ok(Some(Span::Arc(rise))),
        Some("eyebrow") => Ok(Some(Span::Eyebrow(rise))),
        _ => Err(bad("roofplane", "`curve` must be \"arc\" or \"eyebrow\"")),
    }
}

/// The depths given with a curve for a plane there is: thickness, fascia and soffit.
fn depths(p: &Value) -> Result<[Option<f64>; 3]> {
    if p.get("pitchRise").or(p.get("pitchRun")).is_some_and(|v| !v.is_null()) {
        return Err(bad("roofplane", "a curve has no pitch: leave out `pitchRise` and `pitchRun`"));
    }
    let read = |key: &str| match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => {
            let depth = depth_param(v).filter(|d| d.is_finite() && *d >= 0.0);
            depth.map(Some).ok_or_else(|| bad("roofplane", format!("`{key}` must be 0 or more")))
        }
    };
    Ok([read("thickness")?, read("fascia")?, read("soffit")?])
}

/// Give plane `id` another curve: `{edit: "r0p0", curve, rise}` or `{edit: "r0p0", through}`, and the depths of `p`.
/// The curve spans the plane from edge to edge, with the overhang, and keeps its height over the wall.
fn edit_curve(s: &mut Session, id: &str, curve: &Span, p: &Value) -> Result<Value> {
    let [thickness, fascia, soffit] = depths(p)?;
    let missing = || bad("roofplane", format!("roof plane {id} not found"));
    let (r, index) = parse_roof_plane_id(id).ok_or_else(missing)?;
    let arch = &s.doc()?.arch;
    let old = arch.roof(r).and_then(|r| r.planes.get(index)).ok_or_else(missing)?;
    if !old.is_covering() {
        return Err(bad("roofplane", "a parapet has no curve"));
    }
    let far = |plane: &RoofPlane| plane.ring.iter().filter_map(|q| plane.distance(*q)).fold(0.0, |a: f64, d| if d.abs() > a.abs() { d } else { a });
    let [x0, y0, x1, y1] = old.base_edge;
    let base_edge = if far(old) < 0.0 { [x1, y1, x0, y0] } else { old.base_edge };
    let mut plane = RoofPlane { base_edge, ..old.clone() };
    let made = curved_plane(curve, far(&plane))?;
    plane.slope = made.slope;
    plane.profile = made.profile.map(|mut f| {
        // A profile is measured from the eave line over the wall.
        let over = plane.eave_offset();
        let eave = f.height(over).unwrap_or(0.0);
        f.points.iter_mut().for_each(|q| *q = [q[0] - over, q[1] - eave]);
        f
    });
    plane.thickness = thickness.unwrap_or(plane.thickness);
    plane.fascia_depth = fascia.unwrap_or(plane.fascia_depth);
    plane.soffit_depth = soffit.unwrap_or(plane.soffit_depth);
    let area = plane.projected_area;
    let mut roof = arch.roof(r).ok_or_else(missing)?.clone();
    let leaves_walls = !roof.manual && !roof.hand_edited;
    roof.trim = trim_params("roofplane", p, &roof.trim)?;
    if let Some(slot) = roof.planes.get_mut(index) {
        *slot = plane;
    }
    roof.thickness = thickness.unwrap_or(roof.thickness);
    roof.fascia = fascia.map_or(roof.fascia, |v| v > 0.0);
    roof.soffit = soffit.map_or(roof.soffit, |v| v > 0.0);
    roof.hand_edited = true;
    super::roofstyle::replace_roof(s.doc_mut()?, roof);
    let reply = with_not_built(s, p, r, serde_json::json!({ "handles": [roof_label(r)], "plane": index, "projectedArea": area }))?;
    Ok(if leaves_walls { off_its_walls(r, reply) } else { reply })
}

/// `reply` with the note that the automatic roof `r` is one edited by hand now.
fn off_its_walls(r: ArchId, mut reply: Value) -> Value {
    let note = format!("roof {} was edited by hand and no longer follows its walls", roof_label(r));
    match reply.get_mut("warnings").and_then(Value::as_array_mut) {
        Some(list) => list.push(note.into()),
        None => reply["warnings"] = serde_json::json!([note]),
    }
    reply
}

/// What [`edit_roof_plane`] can change, for its refusal.
const EDITS: &str = "pitchRise, pitchRun, thickness, fascia, soffit, curve, through, or an edge setting such as gutters or rafterTails";

/// A number in `p` that must be `ok`, and not a boolean.
fn edit_number(p: &Value, key: &str, ok: fn(f64) -> bool, must: &str) -> Result<Option<f64>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let n = v.as_f64().filter(|n| n.is_finite() && ok(*n));
    n.map(Some).ok_or_else(|| bad("roofplane", format!("{key} must be {must}")))
}

/// Set whether the roof has a board and how deep it is on this plane from `p[key]`: a depth, or true or false.
fn edit_depth(p: &Value, key: &str, has: &mut bool, depth: &mut f64) -> Result<()> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => {}
        Some(Value::Bool(on)) => *has = *on,
        Some(_) => {
            let d = edit_number(p, key, |d| d >= 0.0, "non-negative and finite, or true or false")?.unwrap_or(0.0);
            *has = d > 0.0;
            if *has {
                *depth = d;
            }
        }
    }
    Ok(())
}

/// Change plane `id` of a roof; what dresses its edges changes for the whole roof.
fn edit_roof_plane(s: &mut Session, id: &str, p: &Value) -> Result<Value> {
    let (r, index) = parse_roof_plane_id(id).ok_or_else(|| bad("roofplane", format!("invalid roof plane id: {id}")))?;
    let old = s.doc()?.arch.roof(r).ok_or_else(|| bad("roofplane", format!("roof {} not found", roof_label(r))))?;
    let mut roof = old.clone();
    let plane = roof.planes.get_mut(index).ok_or_else(|| bad("roofplane", format!("plane p{index} not found")))?;

    let rise = edit_number(p, "pitchRise", |_| true, "finite")?;
    let run = edit_number(p, "pitchRun", |v| v > 0.0, "positive and finite")?;
    let thickness = edit_number(p, "thickness", |v| v >= 0.0, "non-negative and finite")?;
    if rise.or(run).is_some() {
        if plane.profile.is_some() {
            return Err(bad("roofplane", "this plane is curved: give it a `curve` and `rise`, or points to go `through`"));
        }
        roof.pitch_rise = rise.unwrap_or(roof.pitch_rise);
        roof.pitch_run = run.unwrap_or(roof.pitch_run);
        let slope = roof.pitch_rise / roof.pitch_run;
        if (plane.slope - slope).abs() > 1e-9 {
            plane.slope = slope;
        }
    }
    if let Some(v) = thickness {
        plane.thickness = v;
        roof.thickness = v;
    }
    edit_depth(p, "fascia", &mut roof.fascia, &mut plane.fascia_depth)?;
    edit_depth(p, "soffit", &mut roof.soffit, &mut plane.soffit_depth)?;
    let area = plane.projected_area;
    let by_hand = roof != *old;
    roof.trim = trim_params("roofplane", p, &roof.trim)?;
    let named = ["pitchRise", "pitchRun", "thickness", "fascia", "soffit"].iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null()));
    if !named && !dresses(p) {
        return Err(bad("roofplane", format!("nothing to change was given: use {EDITS}")));
    }
    if roof == *old {
        return Err(bad("roofplane", format!("no changes: plane {id} already is as asked for")));
    }
    // The planes of an automatic roof are made from its walls until one of them is changed.
    let leaves_walls = by_hand && !old.manual && !old.hand_edited;
    roof.hand_edited |= by_hand;
    let doc = s.doc_mut()?;
    // Roofs add their save-time proxy layer on first use; a fresh drawing carries no
    // arch layers.
    doc.ensure_layer("A-ROOF");
    super::roofstyle::replace_roof(doc, roof);
    let reply = with_not_built(s, p, r, serde_json::json!({ "handles": [roof_label(r)], "plane": index, "projectedArea": area }))?;
    Ok(if leaves_walls { off_its_walls(r, reply) } else { reply })
}

/// Run the `roofplane` command.
pub fn run_roofplane(s: &mut Session, p: &Value) -> Result<Value> {
    let curve = curve_param(p)?;
    if let Some(edit_id) = p.get("edit").and_then(Value::as_str) {
        if let Some(curve) = curve {
            return edit_curve(s, edit_id, &curve, p);
        }
        return edit_roof_plane(s, edit_id, p);
    }

    let points_val = p.get("points").ok_or_else(|| bad("roofplane", "`points` is required"))?;
    let points_arr = points_val.as_array().ok_or_else(|| bad("roofplane", "`points` must be an array"))?;
    let mut points = Vec::new();
    for pt in points_arr {
        let v = crate::cmd::point_value(pt).ok_or_else(|| bad("roofplane", "points must be finite"))?;
        if !v.is_finite() {
            return Err(bad("roofplane", "points must be finite"));
        }
        points.push(v);
    }

    let base_val = p.get("base").ok_or_else(|| bad("roofplane", "`base` is required"))?;

    let base_arr = base_val.as_array().ok_or_else(|| bad("roofplane", "`base` must be an array of two points"))?;

    // Accept the flat four-number form `[x0, y0, x1, y1]` as well as the
    // two-point form `[[x0, y0], [x1, y1]]`; anything else is rejected.
    let (base_0, base_1) = match base_arr.len() {
        4 if base_arr.iter().all(|v| v.as_f64().is_some_and(|x| x.is_finite())) => {
            let vals: Vec<f64> = base_arr.iter().map(|v| v.as_f64().filter(|x| x.is_finite()).unwrap_or(f64::NAN)).collect();
            (Vec2::new(vals[0], vals[1]), Vec2::new(vals[2], vals[3]))
        }
        2 => (
            crate::cmd::point_value(&base_arr[0]).ok_or_else(|| bad("roofplane", "invalid base point 0"))?,
            crate::cmd::point_value(&base_arr[1]).ok_or_else(|| bad("roofplane", "invalid base point 1"))?,
        ),
        _ => {
            return Err(bad("roofplane", "`base` must be an array of two points"));
        }
    };

    let pitch_rise = match p.get("pitchRise") {
        None => 6.0,
        Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad("roofplane", "`pitchRise` must be a finite number"))?,
    };
    let pitch_run = match p.get("pitchRun") {
        None => 12.0,
        Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad("roofplane", "`pitchRun` must be a finite number"))?,
    };
    let thickness = match p.get("thickness") {
        None => 0.1,
        Some(v) => depth_param(v).ok_or_else(|| bad("roofplane", "`thickness` must be a finite number"))?,
    };
    let fascia = match p.get("fascia") {
        None => 0.1,
        Some(v) => depth_param(v).ok_or_else(|| bad("roofplane", "`fascia` must be a finite number"))?,
    };
    let soffit = match p.get("soffit") {
        None => 0.1,
        Some(v) => depth_param(v).ok_or_else(|| bad("roofplane", "`soffit` must be a finite number"))?,
    };
    let level = match p.get("level").filter(|v| !v.is_null()) {
        // A number that is no level's is taken for the top one.
        Some(Value::Number(n)) if n.is_u64() => n.as_u64().and_then(|i| usize::try_from(i).ok()),
        Some(v) => Some(super::views::level_of("roofplane", &s.doc()?.arch, v)? as usize),
        None => None,
    };

    let trim = trim_params("roofplane", p, &RoofTrim::default())?;
    let reply = create_roof_plane(s, points, (base_0, base_1), pitch_rise, pitch_run, thickness, fascia, soffit, level, curve)?;
    let Some(roof) = s.doc_mut()?.arch.roofs.last_mut() else { return Ok(reply) };
    roof.trim = trim;
    let id = roof.id;
    with_not_built(s, p, id, reply)
}

/// Where the Roof Plane tool is in its prompts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// First eave point.
    First,
    /// Second eave point.
    Second,
    /// The side the plane rises to (clicked), with the options.
    Side,
    /// A typed pitch (rise per 12 of run).
    Pitch,
    /// A typed overhang (metres).
    Overhang,
    /// The typed rise of an arch or an eyebrow.
    Rise,
}

/// Interactive `roofplane` machine: two clicks give the eave, a third says which side the
/// plane rises to (its distance from the eave is the run); pitch and overhang default and are
/// keywords; Enter makes the plane through the JSON `roofplane` command.
pub struct RoofPlaneM {
    stage: Stage,
    a: Option<Vec2>,
    b: Option<Vec2>,
    side: Option<Vec2>,
    rise: f64,
    overhang: f64,
    /// `arc` or `eyebrow` with its rise, once chosen: the plane then spans from the eave to the side.
    curve: Option<(&'static str, f64)>,
}

impl Default for RoofPlaneM {
    fn default() -> Self {
        Self { stage: Stage::First, a: None, b: None, side: None, rise: 6.0, overhang: 0.0, curve: None }
    }
}

/// An engine refusal as a re-prompt message (no `invalid parameters for …` lead).
fn retry(e: crate::EngineError) -> crate::EngineError {
    match e {
        crate::EngineError::BadParams { msg, .. } => crate::EngineError::Other(msg),
        other => other,
    }
}

impl RoofPlaneM {
    /// The plane's ring and eave for a third point `c`: `Some((ring, base))` when `c` lies off
    /// the eave line. The ring is the eave pushed `overhang` outward, then `run` toward `c`; the eave runs with the
    /// plane on its left, so that it rises towards `c`.
    fn outline(&self, c: Vec2) -> Option<(Vec<Vec2>, (Vec2, Vec2))> {
        let (a, b) = (self.a?, self.b?);
        let ab = b - a;
        let len = ab.len();
        if !(len > 1e-9) || !c.is_finite() {
            return None;
        }
        let dir = ab * (1.0 / len);
        let n = Vec2::new(-dir.y, dir.x);
        let d = (c - a).dot(n);
        if !(d.abs() > 1e-6) {
            return None;
        }
        let (a, b, n) = if d < 0.0 { (b, a, n * -1.0) } else { (a, b, n) };
        let run = d.abs();
        let (ea, eb) = (a - n * self.overhang, b - n * self.overhang);
        Some((vec![ea, eb, b + n * run, a + n * run], (ea, eb)))
    }

    /// The JSON parameters of the plane for the third point `c`.
    fn build_params(&self, c: Vec2) -> Option<Value> {
        let (ring, (ea, eb)) = self.outline(c)?;
        let points: Vec<Value> = ring.iter().map(|p| serde_json::json!([p.x, p.y])).collect();
        let mut params = serde_json::json!({
            "points": points,
            "base": [ea.x, ea.y, eb.x, eb.y],
            "pitchRise": self.rise,
            "pitchRun": 12.0,
        });
        if let Some((curve, rise)) = self.curve {
            params["curve"] = curve.into();
            params["rise"] = rise.into();
        }
        Some(params)
    }

    fn keyword(&mut self, k: &str) {
        self.stage = match k {
            "Overhang" => Stage::Overhang,
            "Pitch" => {
                self.curve = None;
                Stage::Pitch
            }
            k => {
                let kind = if k == "Arch" { "arc" } else { "eyebrow" };
                self.curve = Some((kind, self.curve.map_or(0.5, |c| c.1)));
                Stage::Rise
            }
        };
    }
}

impl Interactive for RoofPlaneM {
    fn name(&self) -> &'static str {
        "roofplane"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match self.stage {
            Stage::First => Prompt::new("Specify first eave point", Accept::POINT),
            Stage::Second => {
                let mut p = Prompt::new("Specify second eave point", Accept::POINT);
                p.base = self.a;
                p
            }
            Stage::Side => {
                let msg = if self.side.is_some() {
                    "Press Enter to make the plane, or click the side again"
                } else {
                    "Specify the side the plane rises to"
                };
                let mut p = Prompt::new(msg, Accept::POINT).kw(&["Pitch", "Overhang", "Arch", "Eyebrow"]);
                p.base = self.a;
                p
            }
            Stage::Pitch => Prompt::new("Enter pitch (rise per 12 of run)", Accept::NUMBER).default(format!("{}", self.rise)),
            Stage::Overhang => Prompt::new("Enter overhang", Accept::NUMBER).default(format!("{}", self.overhang)),
            Stage::Rise => Prompt::new("Enter height of the curve", Accept::NUMBER).default(format!("{}", self.curve.map_or(0.5, |c| c.1))),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        // Keywords may be typed as text at the side prompt.
        let i = match i {
            Input::Text(t) if self.stage == Stage::Side => match self.prompt(s).match_keyword(&t) {
                Some(k) => Input::Keyword(k),
                None => Input::Text(t),
            },
            other => other,
        };
        match self.stage {
            Stage::First | Stage::Second => match i {
                Input::Point(p) if p.is_finite() => {
                    if self.stage == Stage::First {
                        self.a = Some(p);
                        self.stage = Stage::Second;
                    } else if self.a.is_some_and(|a| a.near(p, 1e-6)) {
                        return Err(crate::EngineError::Other("The eave needs two different points.".into()));
                    } else {
                        self.b = Some(p);
                        self.stage = Stage::Side;
                    }
                    Ok(Step::Continue)
                }
                _ => Ok(Step::Continue),
            },
            Stage::Pitch | Stage::Overhang | Stage::Rise => {
                let was = match self.stage {
                    Stage::Pitch => self.rise,
                    Stage::Rise => self.curve.map_or(0.5, |c| c.1),
                    _ => self.overhang,
                };
                let v = match &i {
                    Input::Text(t) => t.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
                    Input::Enter => Some(was),
                    _ => None,
                };
                match v {
                    Some(v) if self.stage == Stage::Pitch => self.rise = v,
                    Some(v) if v > 0.0 && self.stage == Stage::Rise => self.curve = self.curve.map(|(kind, _)| (kind, v)),
                    _ if self.stage == Stage::Rise => return Err(crate::EngineError::Other("Enter a number above zero.".into())),
                    Some(v) if v >= 0.0 => self.overhang = v,
                    _ => return Err(crate::EngineError::Other("Enter a number.".into())),
                }
                self.stage = Stage::Side;
                Ok(Step::Continue)
            }
            Stage::Side => match i {
                Input::Point(p) if p.is_finite() => {
                    if self.outline(p).is_none() {
                        return Err(crate::EngineError::Other("Click away from the eave line, on the side the plane rises to.".into()));
                    }
                    self.side = Some(p);
                    Ok(Step::Continue)
                }
                Input::Keyword(k) => {
                    self.keyword(&k);
                    Ok(Step::Continue)
                }
                Input::Enter => {
                    let Some(params) = self.side.and_then(|c| self.build_params(c)) else {
                        return Err(crate::EngineError::Other("Click the side the plane rises to first.".into()));
                    };
                    s.execute("roofplane", &params).map(|_| Step::Done).map_err(retry)
                }
                Input::Text(t) => match t.trim().parse::<f64>() {
                    Ok(v) if v.is_finite() => {
                        self.rise = v;
                        Ok(Step::Continue)
                    }
                    _ => Err(crate::EngineError::Other("Click a point, press Enter, or choose one of the options.".into())),
                },
                _ => Ok(Step::Continue),
            },
        }
    }

    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        let line = |p: Vec2, q: Vec2| cadcraft_doc::EntityKind::Line(cadcraft_doc::Line { a: p.to3(0.0), b: q.to3(0.0) });
        match (self.a, self.b) {
            (Some(a), None) => vec![line(a, cursor)],
            (Some(a), Some(b)) => {
                let c = if self.stage == Stage::Side { cursor } else { self.side.unwrap_or(cursor) };
                match self.outline(c) {
                    Some((ring, _)) => (0..ring.len()).map(|k| line(ring[k], ring[(k + 1) % ring.len()])).collect(),
                    None => vec![line(a, b)],
                }
            }
            _ => Vec::new(),
        }
    }
}

pub fn specs() -> Vec<crate::cmd::CommandSpec> {
    vec![
        crate::cmd::CommandSpec::new("roofplane", "Roof Plane", run_roofplane)
            .menu(&["Architecture", "Roof and Ceilings", "Roof", "Plane"])
            .alias(&["rp"])
            .params("{points: [[x,y],...], base: [x0,y0,x1,y1], pitchRise?, pitchRun?, thickness?, fascia?, soffit?, level?, curve?: arc|eyebrow, rise?, through?: [[run, height]], returns?, rafterTails?, rafterEnd?: plumb|taper, gableTrim?: none|beams|truss, beamSpacing?, memberWidth?, memberDepth?, gutters?} | {edit: \"r0p1\", pitchRise?, pitchRun?, thickness?, fascia?, soffit?, curve?, rise?, through?, returns?, rafterTails?, rafterEnd?, gableTrim?, beamSpacing?, memberWidth?, memberDepth?, gutters?}; edge settings are for the whole roof")
            .interactive(|_| Ok(Box::new(RoofPlaneM::default()))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    fn click(s: &mut Session, x: f64, y: f64) {
        s.input(Input::Point(Vec2::new(x, y))).unwrap();
    }

    /// The underside of plane `r0p0` over `x`, `y`.
    fn under(s: &Session, x: f64, y: f64) -> f64 {
        let p = &s.doc().unwrap().arch.roofs[0].planes[0];
        cadcraft_arch::ceiling::underside_z_of(p, Vec2::new(x, y)).unwrap()
    }

    /// An arch given to a plane with an overhang spans the whole plane, level at both of its edges, and keeps its
    /// height over the wall.
    #[test]
    fn a_curve_on_a_plane_with_an_overhang_spans_all_of_it() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 6], [0, 6]], "closed": true, "thickness": 0.2, "exterior": true})).unwrap();
        s.execute("roofauto", &json!({"style": "shed", "overhang": 1.0})).unwrap();
        let wall = under(&s, 5.0, -0.1);
        s.execute("roofplane", &json!({"edit": "r0p0", "curve": "arc", "rise": 1.0})).unwrap();
        let (low, high) = (under(&s, 5.0, -1.1), under(&s, 5.0, 7.1));
        assert!((low - high).abs() < 1e-9, "{low} {high}");
        assert!((under(&s, 5.0, 3.0) - low - 1.0).abs() < 1e-9, "{}", under(&s, 5.0, 3.0));
        assert!((under(&s, 5.0, -0.1) - wall).abs() < 1e-9);
    }

    #[test]
    fn a_plane_with_its_base_the_other_way_round_takes_a_curve() {
        let mut s = Session::new();
        s.execute("roofplane", &json!({"points": [[0, 0], [3, 0], [3, 2], [0, 2]], "base": [0, 0, 0, 2]})).unwrap();
        s.execute("roofplane", &json!({"edit": "r0p0", "curve": "arc", "rise": 0.5})).unwrap();
        let ends = (under(&s, 0.0, 1.0), under(&s, 3.0, 1.0));
        assert!((ends.0 - ends.1).abs() < 1e-9 && (under(&s, 1.5, 1.0) - ends.0 - 0.5).abs() < 1e-9);
    }

    #[test]
    fn the_other_settings_given_with_a_curve_are_taken_or_refused() {
        let mut s = Session::new();
        s.execute("roofplane", &json!({"points": [[0, 0], [3, 0], [3, 2], [0, 2]], "base": [0, 0, 3, 0]})).unwrap();
        s.execute("roofplane", &json!({"edit": "r0p0", "curve": "arc", "rise": 0.5, "thickness": 0.4, "fascia": 0.33, "soffit": 0})).unwrap();
        let roof = s.doc().unwrap().arch.roofs[0].clone();
        assert_eq!((roof.thickness, roof.planes[0].thickness, roof.planes[0].fascia_depth, roof.fascia, roof.soffit), (0.4, 0.4, 0.33, true, false));
        for bad in [json!({"pitchRise": 3}), json!({"pitchRun": 10}), json!({"thickness": -1.0}), json!({"fascia": "wide"})] {
            let mut p = bad.clone();
            (p["edit"], p["curve"], p["rise"]) = (json!("r0p0"), json!("arc"), json!(0.4));
            assert!(s.execute("roofplane", &p).is_err(), "{bad}");
            assert_eq!(s.doc().unwrap().arch.roofs[0], roof, "{bad}");
        }
    }

    /// An entry roof 3 m wide over a 2 m deep porch: the arch spans from the first eave to the far side.
    #[test]
    fn a_curved_plane_spans_from_eave_to_eave() {
        let ring = json!([[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [0.0, 2.0]]);
        let make = |more: &Value| {
            let mut s = Session::new();
            let mut p = json!({"points": ring, "base": [0.0, 0.0, 0.0, 2.0]});
            p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            s.execute("roofplane", &p).map(|_| s)
        };
        let height = |s: &Session, x: f64| {
            let plane = &s.doc().unwrap().arch.roofs[0].planes[0];
            cadcraft_arch::ceiling::underside_z_of(plane, Vec2::new(x, 1.0)).unwrap() - plane.eave_z
        };
        for (more, at) in [
            (json!({"curve": "arc", "rise": 0.6}), [(0.0, 0.0), (1.5, 0.6), (3.0, 0.0)]),
            (json!({"curve": "eyebrow", "rise": 0.6}), [(0.0, 0.0), (0.75, 0.3), (1.5, 0.6)]),
            (json!({"through": [[1.0, 0.5], [2.0, 0.2], [4.0, 0.0]]}), [(0.75, 0.5), (1.5, 0.2), (3.0, 0.0)]),
        ] {
            let s = make(&more).unwrap();
            for (x, z) in at {
                assert!((height(&s, x) - z).abs() < 1e-9, "{more}: {} at {x}", height(&s, x));
            }
        }
        for bad in [
            json!({"curve": "arc"}),
            json!({"rise": 1.0}),
            json!({"curve": "arc", "rise": 2.0}),
            json!({"curve": "eyebrow", "rise": -1.0}),
            json!({"curve": "wave", "rise": 1.0}),
            json!({"through": [[0.0, 0.0]]}),
            json!({"through": "high"}),
        ] {
            assert!(make(&bad).is_err(), "{bad}");
        }
        // The same plane takes another curve, and no pitch.
        let mut s = make(&json!({"curve": "arc", "rise": 0.6})).unwrap();
        s.execute("roofplane", &json!({"edit": "r0p0", "curve": "arc", "rise": 1.0})).unwrap();
        assert!((height(&s, 1.5) - 1.0).abs() < 1e-9);
        assert!(s.execute("roofplane", &json!({"edit": "r0p0", "pitchRise": 4.0})).is_err());
        s.execute("undo", &json!({})).unwrap();
        assert!((height(&s, 1.5) - 0.6).abs() < 1e-9);
    }

    #[test]
    fn roofplane_tool_makes_an_eyebrow_from_three_clicks() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        click(&mut s, 0.0, 0.0);
        click(&mut s, 0.0, 2.0);
        s.input(Input::Text("e".into())).unwrap();
        s.input(Input::Text("0.4".into())).unwrap();
        click(&mut s, 3.0, 1.0);
        s.input(Input::Enter).unwrap();
        let roof = &s.doc().unwrap().arch.roofs[0];
        assert!(roof.planes[0].profile.as_ref().is_some_and(|p| p.points.iter().any(|q| (q[1] - 0.4).abs() < 1e-9)));
    }

    #[test]
    fn roofplane_tool_makes_a_plane_from_three_clicks() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        click(&mut s, 8.0, 5.0);
        click(&mut s, 16.0, 5.0);
        click(&mut s, 12.0, 9.0);
        assert!(s.doc().unwrap().arch.roofs.is_empty(), "nothing is made before Enter");
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.roofs.len(), 1);
        let p = &doc.arch.roofs[0].planes[0];
        assert!((p.projected_area - 32.0).abs() < 1e-6, "8 wide x 4 run");
        assert!(s.current_prompt().is_none(), "the tool is finished");
    }

    /// The plane goes up towards the side clicked, whichever way round the eave was drawn.
    #[test]
    fn roofplane_tool_rises_to_the_side_clicked() {
        for (from, to, side) in [(0.0, 6.0, -4.0), (6.0, 0.0, -4.0), (0.0, 6.0, 4.0), (6.0, 0.0, 4.0)] {
            let mut s = Session::new();
            s.start("roofplane").unwrap();
            click(&mut s, from, 0.0);
            click(&mut s, to, 0.0);
            click(&mut s, 3.0, side);
            s.input(Input::Enter).unwrap();
            assert!((under(&s, 3.0, side) - under(&s, 3.0, 0.0) - 2.0).abs() < 1e-9, "{from} to {to}, side {side}");
        }
    }

    /// A plane of an automatic roof that is given a curve takes the roof off its walls, and the reply says so once.
    #[test]
    fn a_curve_on_a_plane_of_an_automatic_roof_is_told() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 6], [0, 6]], "closed": true, "thickness": 0.2, "exterior": true})).unwrap();
        s.execute("roofauto", &json!({"style": "gable", "overhang": 0.5})).unwrap();
        let r = s.execute("roofplane", &json!({"edit": "r0p0", "curve": "arc", "rise": 0.6})).unwrap();
        assert!(r["warnings"][0].as_str().unwrap().contains("no longer follows its walls"), "{r}");
        let r = s.execute("roofplane", &json!({"edit": "r0p0", "curve": "arc", "rise": 0.7})).unwrap();
        assert!(r.get("warnings").is_none(), "{r}");
    }

    #[test]
    fn roofplane_tool_keyword_sets_the_pitch() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        click(&mut s, 0.0, 0.0);
        click(&mut s, 6.0, 0.0);
        click(&mut s, 3.0, -4.0);
        s.input(Input::Keyword("Pitch".into())).unwrap();
        s.input(Input::Text("12".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert!((doc.arch.roofs[0].pitch_rise - 12.0).abs() < 1e-9);
        assert!((doc.arch.roofs[0].planes[0].slope - 1.0).abs() < 1e-9);
    }

    #[test]
    fn roofplane_tool_previews_the_outline() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        click(&mut s, 0.0, 0.0);
        click(&mut s, 6.0, 0.0);
        let near_eave = s.preview(Vec2::new(3.0, 0.0)).len();
        let outline = s.preview(Vec2::new(3.0, 4.0)).len();
        assert!(outline > near_eave, "the outline is wider than the bare eave");
        // Enter before the third click is a re-prompt, not a dead end.
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some(), "the tool stays at its prompt");
        assert!(s.doc().unwrap().arch.roofs.is_empty());
    }

    #[test]
    fn roofplane_makes_one_plane() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params).unwrap();
        assert_eq!(res["handles"][0], "r0");
        assert_eq!(res["plane"], 0);
        assert!((res["projectedArea"].as_f64().unwrap() - 100.0).abs() < 1e-6);
    }

    #[test]
    fn roofplane_rejects_a_non_edge_base() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [5.0, 5.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("base edge does not lie on a polygon edge"));
    }

    #[test]
    fn roofplane_rejects_a_self_crossing_polygon() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 10.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("self-crossing"));
    }

    #[test]
    fn roofplane_rejects_over_256_points() {
        let mut s = Session::new();
        let mut pts = Vec::new();
        for i in 0..257 {
            let angle = (i as f64) * std::f64::consts::PI * 2.0 / 257.0;
            pts.push(vec![angle.cos() * 10.0, angle.sin() * 10.0]);
        }

        let params = json!({
            "points": pts,
            "base": [pts[0], pts[1]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("between 3 and 256"));
    }

    #[test]
    fn roofplane_rejects_degenerate_base() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [0.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("degenerate"));
    }

    #[test]
    fn roofplane_edit_marks_hand_edited() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        run_roofplane(&mut s, &params).unwrap();

        let edit_params = json!({
            "edit": "r0p0",
            "pitchRise": 8.0
        });
        let res = run_roofplane(&mut s, &edit_params).unwrap();
        assert_eq!(res["handles"][0], "r0");

        let doc = s.doc().unwrap();
        let roof = &doc.arch.roofs[0];
        assert!(roof.hand_edited);
    }

    #[test]
    fn roofplane_edit_of_unknown_id_is_refused() {
        let mut s = Session::new();
        let params = json!({
            "edit": "r99p0",
            "pitchRise": 8.0
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("not found"));
    }

    #[test]
    fn roofplane_is_one_undo_step() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        s.execute("roofplane", &params).unwrap();

        s.undo().unwrap();
        let doc = s.doc().unwrap();
        assert!(doc.arch.roofs.is_empty());
    }

    #[test]
    fn roofplane_rejects_nan_pitch() {
        let mut s = Session::new();
        let mut params = serde_json::Map::new();
        params.insert("points".to_string(), json!([[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]));
        params.insert("base".to_string(), json!([[0.0, 0.0], [10.0, 0.0]]));
        params.insert("pitchRise".to_string(), serde_json::Value::from(f64::NAN));
        params.insert("pitchRun".to_string(), json!(12.0));
        let params = serde_json::Value::Object(params);
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("finite"));
    }

    #[test]
    fn roofplane_rejects_zero_pitch_run() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 0.0
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("positive"));
    }

    #[test]
    fn roofplane_edit_refuses_noop() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        run_roofplane(&mut s, &params).unwrap();

        let edit_params = json!({
            "edit": "r0p0",
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &edit_params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("no changes"));
    }

    #[test]
    fn roofplane_accepts_three_points() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params).unwrap();
        assert_eq!(res["handles"][0], "r0");
        assert!((res["projectedArea"].as_f64().unwrap() - 50.0).abs() < 1e-6);
    }

    #[test]
    fn roofplane_base_on_last_edge() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 10.0], [0.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params).unwrap();
        assert_eq!(res["handles"][0], "r0");
    }

    #[test]
    fn roofplane_edit_pitch_updates_slope() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        run_roofplane(&mut s, &params).unwrap();

        let edit_params = json!({
            "edit": "r0p0",
            "pitchRise": 12.0,
            "pitchRun": 12.0
        });
        run_roofplane(&mut s, &edit_params).unwrap();

        let doc = s.doc().unwrap();
        let roof = &doc.arch.roofs[0];
        assert!((roof.planes[0].slope - 1.0).abs() < 1e-9);
    }

    /// `roofplane` creates the A-ROOF save-time proxy layer on first use (exactly once).
    #[test]
    fn roofplane_creates_roof_layer() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        run_roofplane(&mut s, &params).unwrap();
        let d = s.doc().unwrap();
        assert!(d.layers.iter().any(|l| l.name == "A-ROOF"), "A-ROOF not created by roofplane");
        assert_eq!(d.layers.iter().filter(|l| l.name == "A-ROOF").count(), 1, "A-ROOF created more than once");
    }

    #[test]
    fn roofplane_rejects_negative_thickness() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
            "thickness": -0.1
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("non-negative"));
    }

    /// A closed ring that repeats its first vertex as the last is accepted and the
    /// stored ring has the redundant point dropped.
    #[test]
    fn roofplane_accepts_a_closed_ring() {
        let mut s = Session::new();
        let params = json!({
            "points": [[-0.1, -0.1], [10.1, -0.1], [10.1, 4.0], [-0.1, 4.0], [-0.1, -0.1]],
            "base": [[-0.1, -0.1], [10.1, -0.1]],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_ok(), "closed ring rejected: {res:?}");
        let v = res.unwrap();
        assert_eq!(v["handles"][0], "r0");
        assert_eq!(v["plane"], 0);
        let area = v["projectedArea"].as_f64().unwrap();
        assert!((area - 41.82).abs() < 1e-6, "projectedArea {area} != 41.82");
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.roofs.len(), 1);
        let plane = &doc.arch.roofs[0].planes[0];
        assert_eq!(plane.ring.len(), 4, "ring should drop the repeated closing point");
        assert_eq!(plane.base_edge, [-0.1, -0.1, 10.1, -0.1]);
        assert!((plane.slope - 0.5).abs() < 1e-9);
    }

    /// Numeric `fascia`/`soffit` depths become the roof booleans and are stored as
    /// `fascia_depth`/`soffit_depth` on the plane.
    #[test]
    fn roofplane_numeric_fascia_and_soffit() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
            "fascia": 0.2,
            "soffit": 0.15,
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_ok(), "numeric fascia/soffit rejected: {res:?}");
        let roof = &s.doc().unwrap().arch.roofs[0];
        assert!(roof.fascia, "fascia bool should be true for fascia 0.2");
        assert!(roof.soffit, "soffit bool should be true for soffit 0.15");
        let p = &roof.planes[0];
        assert!((p.fascia_depth - 0.2).abs() < 1e-9, "fascia_depth {}", p.fascia_depth);
        assert!((p.soffit_depth - 0.15).abs() < 1e-9, "soffit_depth {}", p.soffit_depth);

        let mut s2 = Session::new();
        let res2 = run_roofplane(
            &mut s2,
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
                "base": [[0.0, 0.0], [10.0, 0.0]],
                "fascia": 0.0,
                "soffit": 0.0,
            }),
        );
        assert!(res2.is_ok(), "zero fascia/soffit rejected: {res2:?}");
        let roof2 = &s2.doc().unwrap().arch.roofs[0];
        assert!(!roof2.fascia, "fascia bool should be false for fascia 0.0");
        assert!(!roof2.soffit, "soffit bool should be false for soffit 0.0");
        let p2 = &roof2.planes[0];
        assert_eq!(p2.fascia_depth, 0.0, "fascia_depth should be 0.0");
        assert_eq!(p2.soffit_depth, 0.0, "soffit_depth should be 0.0");
    }

    /// A roof created via `roofplane` is reported by `arch.inspect` under `roofs`.
    #[test]
    fn roofplane_reports_the_roof_in_inspect() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
            "fascia": 0.2,
            "soffit": 0.15,
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_ok(), "roofplane rejected: {res:?}");

        let inspect = s.execute("arch.inspect", &json!({ "roofs": true }));
        assert!(inspect.is_ok(), "arch.inspect rejected: {inspect:?}");
        let v = inspect.unwrap();
        let roofs = v["roofs"].as_array().expect("arch.inspect should report `roofs`");
        assert_eq!(roofs.len(), 1, "expected exactly one roof");
        let r = &roofs[0];
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert!(r["planes"].as_array().unwrap().len() == 1, "roof should have one plane");
        assert!(r["manual"].as_bool().unwrap(), "manual roof should report manual:true");
        assert_eq!(r["planes"][0].as_object().unwrap()["fasciaDepth"], json!(0.2));
        assert_eq!(r["planes"][0].as_object().unwrap()["soffitDepth"], json!(0.15));
    }

    /// NaN in any point coordinate is rejected as non-finite input.
    #[test]
    fn roofplane_rejects_nan_points() {
        let mut s = Session::new();
        let mut points = serde_json::Value::Array(Vec::new());
        points.as_array_mut().unwrap().push(json!([0.0, 0.0]));
        let mut p2 = serde_json::Value::Array(Vec::new());
        p2.as_array_mut().unwrap().push(json!(10.0));
        p2.as_array_mut().unwrap().push(serde_json::Value::from(f64::NAN));
        points.as_array_mut().unwrap().push(p2);
        points.as_array_mut().unwrap().push(json!([10.0, 10.0]));
        points.as_array_mut().unwrap().push(json!([0.0, 10.0]));

        let mut params = serde_json::Map::new();
        params.insert("points".to_string(), points);
        params.insert("base".to_string(), json!([[0.0, 0.0], [10.0, 0.0]]));
        params.insert("pitchRise".to_string(), json!(6.0));
        params.insert("pitchRun".to_string(), json!(12.0));
        let params = serde_json::Value::Object(params);
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("finite"));
    }

    /// Creating two roofs assigns sequential IDs r0 and r1.
    #[test]
    fn roofplane_two_roofs_get_sequential_ids() {
        let mut s = Session::new();
        let params1 = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res1 = run_roofplane(&mut s, &params1).unwrap();
        assert_eq!(res1["handles"][0], "r0");

        let params2 = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[10.0, 0.0], [10.0, 10.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res2 = run_roofplane(&mut s, &params2).unwrap();
        assert_eq!(res2["handles"][0], "r1");
    }

    /// A negative pitch rise produces a negative slope (downward plane).
    #[test]
    fn roofplane_negative_pitch_rise() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": -6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params).unwrap();
        let doc = s.doc().unwrap();
        let roof = &doc.arch.roofs[0];
        assert!((roof.planes[0].slope - (-0.5)).abs() < 1e-9);
        assert!((roof.pitch_rise - (-6.0)).abs() < 1e-9);
    }

    /// Editing only the thickness updates both the plane and the roof record.
    #[test]
    fn roofplane_edit_thickness_only() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        run_roofplane(&mut s, &params).unwrap();

        let edit_params = json!({
            "edit": "r0p0",
            "thickness": 0.25
        });
        run_roofplane(&mut s, &edit_params).unwrap();

        let doc = s.doc().unwrap();
        let roof = &doc.arch.roofs[0];
        assert!((roof.planes[0].thickness - 0.25).abs() < 1e-9);
        assert!((roof.thickness - 0.25).abs() < 1e-9);
    }

    /// A closed ring with the minimum 3 points (triangle) is accepted.
    #[test]
    fn roofplane_closed_ring_three_points() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [0.0, 0.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params).unwrap();
        let doc = s.doc().unwrap();
        let plane = &doc.arch.roofs[0].planes[0];
        assert_eq!(plane.ring.len(), 3);
        assert!((res["projectedArea"].as_f64().unwrap() - 50.0).abs() < 1e-6);
    }

    /// Very large coordinates stay finite and produce a correct projected area.
    #[test]
    fn roofplane_huge_coordinates() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [1e6, 0.0], [1e6, 1e6], [0.0, 1e6]],
            "base": [[0.0, 0.0], [1e6, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0
        });
        let res = run_roofplane(&mut s, &params).unwrap();
        let area = res["projectedArea"].as_f64().unwrap();
        assert!(area.is_finite());
        assert!((area - 1e12).abs() < 1e6);
    }

    /// The flat base form `[x0, y0, x1, y1]` and boolean `fascia`/`soffit` are
    /// accepted (as invoked by the acceptance check): a 6 m × 4 m plane at 6/12
    /// reports `projectedArea` 24.0, and `arch.inspect` shows the manual roof's
    /// slope, thickness, fascia and soffit.
    #[test]
    fn roofplane_accepts_a_flat_base_array() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0, 0], [6, 0], [6, 4], [0, 4], [0, 0]],
            "base": [0, 0, 6, 0],
            "pitchRise": 6,
            "pitchRun": 12,
            "thickness": 0.25,
            "fascia": true,
            "soffit": true,
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_ok(), "flat-base roofplane rejected: {res:?}");
        let res = res.unwrap();
        assert_eq!(res["handles"][0], "r0");
        assert_eq!(res["plane"], 0);
        assert!((res["projectedArea"].as_f64().unwrap() - 24.0).abs() < 1e-6);

        let inspect = s.execute("arch.inspect", &json!({ "roofs": true }));
        assert!(inspect.is_ok(), "arch.inspect rejected: {inspect:?}");
        let v = inspect.unwrap();
        let roofs = v["roofs"].as_array().expect("arch.inspect should report `roofs`");
        assert_eq!(roofs.len(), 1, "expected exactly one roof");
        let r = &roofs[0];
        assert_eq!(r["id"].as_str().unwrap(), "r0");
        assert!(r["manual"].as_bool().unwrap(), "manual roof should report manual:true");
        assert!(r["fascia"].as_bool().unwrap(), "fascia should report true");
        assert!(r["soffit"].as_bool().unwrap(), "soffit should report true");
        let p = &r["planes"][0];
        assert!((p["slope"].as_f64().unwrap() - 0.5).abs() < 1e-9, "slope {}", p["slope"]);
        assert!((p["thickness"].as_f64().unwrap() - 0.25).abs() < 1e-9, "thickness {}", p["thickness"]);
    }

    /// A base that is neither an array of two points nor an array of four finite
    /// numbers (three numbers here) is rejected.
    #[test]
    fn roofplane_rejects_a_base_that_is_not_two_points_or_four_numbers() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0, 0], [6, 0], [6, 4], [0, 4]],
            "base": [0.0, 0.0, 6.0],
            "pitchRise": 6,
            "pitchRun": 12,
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        let err = res.as_ref().unwrap_err();
        assert!(err.to_string().contains("must be an array of two points"));
    }

    /// An unknown level index falls back to the top level (level 0 in a new drawing).
    #[test]
    fn roofplane_unknown_level_falls_back_to_top() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
            "level": 99
        });
        let res = run_roofplane(&mut s, &params).unwrap();
        let doc = s.doc().unwrap();
        let roof = &doc.arch.roofs[0];
        assert_eq!(roof.level, 0);
    }

    /// The edit path accepts boolean `fascia`/`soffit` (the create path already did).
    #[test]
    fn roofplane_edit_accepts_boolean_fascia_and_soffit() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
            "fascia": true,
            "soffit": true,
        });
        run_roofplane(&mut s, &params).unwrap();

        let edit_params = json!({
            "edit": "r0p0",
            "fascia": false,
            "soffit": false,
        });
        let res = run_roofplane(&mut s, &edit_params);
        assert!(res.is_ok(), "edit with boolean fascia/soffit rejected: {res:?}");

        let doc = s.doc().unwrap();
        let roof = &doc.arch.roofs[0];
        assert!(!roof.fascia, "fascia should be false after edit");
        assert!(!roof.soffit, "soffit should be false after edit");
    }

    /// The edit path accepts numeric `fascia` and updates the boolean accordingly.
    #[test]
    fn roofplane_edit_accepts_numeric_fascia() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
            "fascia": 0.0,
        });
        run_roofplane(&mut s, &params).unwrap();

        let edit_params = json!({
            "edit": "r0p0",
            "fascia": 0.15,
        });
        let res = run_roofplane(&mut s, &edit_params);
        assert!(res.is_ok(), "edit with numeric fascia rejected: {res:?}");

        let doc = s.doc().unwrap();
        let roof = &doc.arch.roofs[0];
        assert!(roof.fascia, "fascia should be true after edit with 0.15");
    }

    /// A flat base with a NaN element is rejected.
    #[test]
    fn roofplane_rejects_flat_base_with_nan() {
        let mut s = Session::new();
        let mut base = serde_json::Value::Array(Vec::new());
        base.as_array_mut().unwrap().push(json!(0.0));
        base.as_array_mut().unwrap().push(serde_json::Value::from(f64::NAN));
        base.as_array_mut().unwrap().push(json!(6.0));
        base.as_array_mut().unwrap().push(json!(0.0));

        let mut params = serde_json::Map::new();
        params.insert("points".to_string(), json!([[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]]));
        params.insert("base".to_string(), base);
        params.insert("pitchRise".to_string(), json!(6.0));
        params.insert("pitchRun".to_string(), json!(12.0));
        let params = serde_json::Value::Object(params);
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        let err = res.as_ref().unwrap_err();
        assert!(err.to_string().contains("must be an array of two points"));
    }

    /// A flat base with a non-number element is rejected.
    #[test]
    fn roofplane_rejects_flat_base_with_non_number() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]],
            "base": [0.0, "a", 6.0, 0.0],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_err());
        let err = res.as_ref().unwrap_err();
        assert!(err.to_string().contains("must be an array of two points"));
    }

    /// `thickness` accepts a boolean like `fascia` and `soffit` (`true` => 0.1, `false` => 0.0).
    #[test]
    fn roofplane_accepts_boolean_thickness() {
        let mut s = Session::new();
        let params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
            "thickness": true,
        });
        let res = run_roofplane(&mut s, &params);
        assert!(res.is_ok(), "boolean thickness rejected: {res:?}");
        let doc = s.doc().unwrap();
        let roof = &doc.arch.roofs[0];
        assert!((roof.planes[0].thickness - 0.1).abs() < 1e-9, "thickness should default to 0.1");

        let mut s2 = Session::new();
        let params2 = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "base": [[0.0, 0.0], [10.0, 0.0]],
            "pitchRise": 6.0,
            "pitchRun": 12.0,
            "thickness": false,
        });
        let res2 = run_roofplane(&mut s2, &params2);
        assert!(res2.is_ok(), "boolean thickness rejected: {res2:?}");
        let roof2 = &s2.doc().unwrap().arch.roofs[0];
        assert_eq!(roof2.planes[0].thickness, 0.0, "thickness should be 0.0");
    }

    /// The Overhang keyword sets the overhang and returns to the side prompt.
    #[test]
    fn roofplane_tool_overhang_keyword() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        click(&mut s, 0.0, 0.0);
        click(&mut s, 6.0, 0.0);
        click(&mut s, 3.0, -4.0);
        s.input(Input::Keyword("Overhang".into())).unwrap();
        s.input(Input::Text("0.5".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        let roof = &doc.arch.roofs[0];
        let p = &roof.planes[0];
        // With 0.5 overhang, the base is pushed 0.5 outward: ring is 6 wide, 4.5 deep.
        assert!((p.projected_area - 27.0).abs() < 1e-6, "projected area with 0.5 overhang");
    }

    /// A third click on the eave line re-prompts; the tool does not dead-end.
    #[test]
    fn roofplane_tool_collinear_third_point_reprompts() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        click(&mut s, 0.0, 0.0);
        click(&mut s, 6.0, 0.0);
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert!(s.current_prompt().is_some(), "the tool should still be prompting");
        assert!(s.doc().unwrap().arch.roofs.is_empty());
        click(&mut s, 3.0, 4.0);
        s.input(Input::Enter).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
    }

    /// Escape cancels the tool and leaves no roof behind.
    #[test]
    fn roofplane_tool_cancel_leaves_nothing() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        click(&mut s, 0.0, 0.0);
        click(&mut s, 6.0, 0.0);
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
        assert!(s.doc().unwrap().arch.roofs.is_empty());
    }

    /// Two planes can be made in sequence by starting the tool twice.
    #[test]
    fn roofplane_tool_two_planes_in_sequence() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        click(&mut s, 0.0, 0.0);
        click(&mut s, 6.0, 0.0);
        click(&mut s, 3.0, -4.0);
        s.input(Input::Enter).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);

        s.start("roofplane").unwrap();
        click(&mut s, 6.0, 0.0);
        click(&mut s, 12.0, 0.0);
        click(&mut s, 9.0, -4.0);
        s.input(Input::Enter).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 2);
    }

    /// A NaN point is rejected and the tool stays at its prompt.
    #[test]
    fn roofplane_tool_nan_point_rejected() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        s.input(Input::Point(Vec2::new(f64::NAN, 0.0))).unwrap();
        assert!(s.current_prompt().is_some(), "the tool should still be prompting");
        assert!(s.doc().unwrap().arch.roofs.is_empty());
        click(&mut s, 0.0, 0.0);
        click(&mut s, 6.0, 0.0);
        click(&mut s, 3.0, 4.0);
        s.input(Input::Enter).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
    }

    /// Very large coordinates work in the interactive tool.
    #[test]
    fn roofplane_tool_huge_coordinates() {
        let mut s = Session::new();
        s.start("roofplane").unwrap();
        click(&mut s, 0.0, 0.0);
        click(&mut s, 1e6, 0.0);
        click(&mut s, 5e5, 4e5);
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.roofs.len(), 1);
        let p = &doc.arch.roofs[0].planes[0];
        assert!(p.projected_area.is_finite());
        assert!((p.projected_area - 4e11).abs() < 1e5, "area 1e6 x 4e5");
    }
}
