//! `soffit`, `soffit.edit` and `soffit.delete` (phase 16), and the `soffits` rows of `arch.inspect`.
//!
//! A soffit is a box hung from the ceiling over a plan outline: a `rect` (two corners, snapped to
//! nearby wall faces), a closed `polygon`, or the wall cabinets it fills `over`. Its bottom is given
//! as a height above the level's floor (`bottom`), a depth below the finished ceiling (`depth`), or
//! comes from the cabinets' tops. Every change reseats the ceiling items on the level
//! (`seated_ceiling_items` before, `reseat` after) so lights and furnishings follow the underside.

use super::level_ref::given_level;
use super::paint::with_materials;
use cadcraft_arch::ceiling::soffit::{interior_point, snap_rect, soffit_bottom, soffit_ring, validate};
use cadcraft_arch::ceiling::{finished_ceiling_at, reseat, room_at_point, seated_ceiling_items};
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{ArchId, ArchModel, CEILING_LAYER, Soffit, cabinet_label, handle_json, room_label, soffit_handle, soffit_label};
use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{Result, Session};

/// Most vertices in a `polygon` and most cabinets in `over` a command accepts.
const MAX_LIST: usize = 256;

/// How far from a wall face a click may be for the run to snap onto that face, in metres.
const REACH: f64 = 0.5;
/// How far the tool's soffit comes out from the wall unless `Depth` says otherwise, in metres.
const DEPTH: f64 = 0.4;
/// How far the tool's soffit hangs below the ceiling unless `Drop` says otherwise, in metres.
const DROP: f64 = 0.3;

/// What the `soffit` tool asks for next.
#[derive(Clone, Copy, Default, PartialEq)]
enum Ask {
    /// The next point of the run, or Enter once there are two.
    #[default]
    Run,
    Depth,
    Drop,
}

/// The `soffit` tool: two clicks give the run, Enter makes the box.
struct SoffitM {
    first: Option<Vec2>,
    second: Option<Vec2>,
    depth: f64,
    drop: f64,
    ask: Ask,
}

impl Default for SoffitM {
    fn default() -> Self {
        SoffitM { first: None, second: None, depth: DEPTH, drop: DROP, ask: Ask::Run }
    }
}

/// The face to run along for the clicks `a` and `b`: a point on it, its direction and the
/// normal pointing into the room. It belongs to the nearest wall parallel to the run that has
/// a room on that face within `REACH`.
fn wall_face(model: &ArchModel, level: u32, a: Vec2, b: Vec2) -> Option<(Vec2, Vec2, Vec2)> {
    let run = (b - a).normalized();
    let mid = (a + b) * 0.5;
    let mut best: Option<(f64, (Vec2, Vec2, Vec2))> = None;
    for w in model.walls.iter().filter(|w| w.base_level == level && !w.divider) {
        let Some(dir) = cadcraft_arch::wall::wall_dir(w) else { continue };
        let along = (mid - w.start).dot(dir);
        if run.dot(dir).abs() < 0.9 || along < 0.0 || along > w.start.dist(w.end) {
            continue;
        }
        let off = (mid - w.start).dot(dir.perp());
        for side in [1.0, -1.0] {
            let normal = dir.perp() * side;
            let origin = w.start + normal * (w.thickness / 2.0);
            let dist = (off * side - w.thickness / 2.0).abs();
            if dist <= REACH && best.is_none_or(|(d, _)| dist < d) && room_at_point(model, level, origin + dir * along + normal * 0.05).is_some() {
                best = Some((dist, (origin, dir, normal)));
            }
        }
    }
    best.map(|(_, face)| face)
}

/// The box outline for the run `a`-`b`, `depth` out from the wall face it snaps to. Away from
/// every wall the run itself is the back edge, and the box lies on whichever side has a room.
fn outline(model: &ArchModel, level: u32, a: Vec2, b: Vec2, depth: f64) -> Vec<Vec2> {
    let (origin, dir, normal) = wall_face(model, level, a, b).unwrap_or_else(|| {
        let dir = (b - a).normalized();
        let left = dir.perp();
        let probe = (a + b) * 0.5 + left * (depth / 2.0);
        let normal = if room_at_point(model, level, probe).is_some() { left } else { left * -1.0 };
        (a, dir, normal)
    });
    let p = origin + dir * (a - origin).dot(dir);
    let q = origin + dir * (b - origin).dot(dir);
    vec![p, q, q + normal * depth, p + normal * depth]
}

/// A refusal as a re-prompt message (no `invalid parameters for` lead).
fn retry(e: crate::EngineError) -> crate::EngineError {
    match e {
        crate::EngineError::BadParams { msg, .. } => crate::EngineError::Other(msg),
        other => other,
    }
}

impl SoffitM {
    /// The `soffit` params for the clicked run.
    fn params(&self, model: &ArchModel) -> Option<Value> {
        let ring = outline(model, model.plan_level.unwrap_or(0), self.first?, self.second?, self.depth);
        let mut params = Map::new();
        // An axis-parallel box goes in as a `rect`, so its ends also snap to nearby wall faces.
        let (p, q, r) = (*ring.first()?, *ring.get(1)?, *ring.get(2)?);
        if (p.x - q.x).abs() < 1e-9 || (p.y - q.y).abs() < 1e-9 {
            params.insert("rect".to_string(), json!([point_json(p), point_json(r)]));
        } else {
            params.insert("polygon".to_string(), ring.into_iter().map(point_json).collect());
        }
        params.insert("depth".to_string(), json!(self.drop));
        if let Some(level) = model.plan_level {
            params.insert("level".to_string(), json!(level));
        }
        Some(Value::Object(params))
    }
}

impl Interactive for SoffitM {
    fn name(&self) -> &'static str {
        "soffit"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let message = match (self.ask, self.first, self.second) {
            (Ask::Depth, ..) => return Prompt::new("Enter soffit depth from the wall", Accept::NUMBER).default(self.depth.to_string()),
            (Ask::Drop, ..) => return Prompt::new("Enter soffit drop below the ceiling", Accept::NUMBER).default(self.drop.to_string()),
            (Ask::Run, None, _) => "Specify the start of the soffit",
            (Ask::Run, Some(_), None) => "Specify the end of the soffit",
            (Ask::Run, Some(_), Some(_)) => "Press Enter to make the soffit",
        };
        Prompt::new(message, Accept::POINT).kw(&["Depth", "Drop"]).base_opt(self.first.filter(|_| self.second.is_none()))
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Cancel => return Ok(Step::Cancel),
            // Keywords may be typed as text, and a blank line is Enter.
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) if self.ask == Ask::Run => match self.prompt(s).match_keyword(&t) {
                Some(k) => Input::Keyword(k),
                None => Input::Text(t),
            },
            other => other,
        };
        if self.ask != Ask::Run {
            let value = match i {
                Input::Text(t) => t.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0),
                Input::Enter => Some(if self.ask == Ask::Depth { self.depth } else { self.drop }),
                _ => return Ok(Step::Continue),
            };
            let Some(value) = value else {
                return Err(crate::EngineError::Other("Enter a number above zero.".into()));
            };
            if self.ask == Ask::Depth {
                self.depth = value;
            } else {
                self.drop = value;
            }
            self.ask = Ask::Run;
            return Ok(Step::Continue);
        }
        match i {
            Input::Point(p) if p.is_finite() => match self.first {
                None => self.first = Some(p),
                Some(a) if a.near(p, 1e-6) => return Err(crate::EngineError::Other("The soffit needs two different points.".into())),
                Some(_) => self.second = Some(p),
            },
            Input::Keyword(k) if k.eq_ignore_ascii_case("Depth") => self.ask = Ask::Depth,
            Input::Keyword(k) if k.eq_ignore_ascii_case("Drop") => self.ask = Ask::Drop,
            Input::Enter => {
                let Some(params) = self.params(&s.doc()?.arch) else {
                    return Err(crate::EngineError::Other("Click both ends of the soffit first.".into()));
                };
                return s.execute("soffit", &params).map(|_| Step::Done).map_err(retry);
            }
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let (Some(a), Ok(doc)) = (self.first, s.doc()) else { return Vec::new() };
        let b = self.second.unwrap_or(cursor);
        if !b.is_finite() || a.near(b, 1e-6) {
            return Vec::new();
        }
        let ring = outline(&doc.arch, doc.arch.plan_level.unwrap_or(0), a, b, self.depth);
        ring.iter().zip(ring.iter().cycle().skip(1)).map(|(p, q)| EntityKind::Line(cadcraft_doc::Line { a: p.to3(0.0), b: q.to3(0.0) })).collect()
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("soffit", "Soffit", |s, p| with_materials("soffit", s, p, run_soffit))
            .menu(&["Architecture", "Roof and Ceilings", "Soffit"])
            .interactive(|_| Ok(Box::new(SoffitM::default()))),
        CommandSpec::new("soffit.edit", "Edit Soffit", |s, p| with_materials("soffit.edit", s, p, run_soffit_edit)).menu(&[
            "Architecture",
            "Roof and Ceilings",
            "Edit Soffit",
        ]),
        CommandSpec::new("soffit.delete", "Delete Soffit", run_soffit_delete).menu(&["Architecture", "Roof and Ceilings", "Delete Soffit"]),
    ]
}

/// `sf<n>` (or a bare number) to an id.
fn parse_id(cmd: &str, p: &Value) -> Result<ArchId> {
    let raw = match p.get("id") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Err(bad(cmd, "`id` (\"sf0\") is required")),
    };
    let t = raw.trim();
    let digits = t.get(..2).filter(|pre| pre.eq_ignore_ascii_case("sf")).and_then(|_| t.get(2..)).unwrap_or(t);
    digits.parse::<u32>().map(ArchId).map_err(|_| bad(cmd, format!("unknown soffit `{raw}`")))
}

/// `[x, y]` of two finite numbers.
fn parse_point(cmd: &str, key: &str, v: &Value) -> Result<Vec2> {
    let pair = v.as_array().filter(|a| a.len() == 2);
    let x = pair.and_then(|a| a.first()).and_then(Value::as_f64).filter(|n| n.is_finite());
    let y = pair.and_then(|a| a.get(1)).and_then(Value::as_f64).filter(|n| n.is_finite());
    match (x, y) {
        (Some(x), Some(y)) => Ok(Vec2::new(x, y)),
        _ => Err(bad(cmd, format!("`{key}` holds a point that is not [x, y] of finite numbers"))),
    }
}

/// `rect`: two corners in any order, as the stored 4-point CCW outline snapped to wall faces.
fn parse_rect(cmd: &str, model: &ArchModel, level: u32, v: &Value) -> Result<Vec<Vec2>> {
    let corners = v.as_array().filter(|a| a.len() == 2).ok_or_else(|| bad(cmd, "`rect` must be [[x0, y0], [x1, y1]]"))?;
    let a = parse_point(cmd, "rect", &corners[0])?;
    let b = parse_point(cmd, "rect", &corners[1])?;
    let r = snap_rect(model, level, [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)]);
    Ok(vec![Vec2::new(r[0], r[1]), Vec2::new(r[2], r[1]), Vec2::new(r[2], r[3]), Vec2::new(r[0], r[3])])
}

/// `polygon`: a closed ring of at least 3 finite points; a trailing duplicate of the first is dropped.
fn parse_polygon(cmd: &str, v: &Value) -> Result<Vec<Vec2>> {
    let items =
        v.as_array().filter(|a| a.len() <= MAX_LIST).ok_or_else(|| bad(cmd, format!("`polygon` must be a list of at most {MAX_LIST} points")))?;
    let mut ring = items.iter().map(|pt| parse_point(cmd, "polygon", pt)).collect::<Result<Vec<_>>>()?;
    if ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    if ring.len() < 3 {
        return Err(bad(cmd, "`polygon` needs at least 3 distinct points"));
    }
    Ok(ring)
}

/// `over`: a non-empty array of `cb<n>`.
fn parse_over(cmd: &str, v: &Value) -> Result<Vec<ArchId>> {
    let items = v
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= MAX_LIST)
        .ok_or_else(|| bad(cmd, format!("`over` must list 1 to {MAX_LIST} cabinets (\"cb3\")")))?;
    items
        .iter()
        .map(|item| {
            let s = item.as_str().map(str::trim).unwrap_or_default();
            s.get(..2)
                .filter(|pre| pre.eq_ignore_ascii_case("cb"))
                .and_then(|_| s.get(2..))
                .and_then(|d| d.parse::<u32>().ok())
                .map(ArchId)
                .ok_or_else(|| bad(cmd, format!("`over` holds {item}, not a cabinet id like \"cb3\"")))
        })
        .collect()
}

/// A finite number under `key` (not null).
fn parse_metres(cmd: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|n| n.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number of metres"))),
    }
}

/// `material`: a non-empty key of at most 128 characters.
fn parse_material(cmd: &str, v: &Value) -> Result<String> {
    match v.as_str() {
        Some(s) if !s.trim().is_empty() && s.chars().count() <= 128 => Ok(s.to_string()),
        _ => Err(bad(cmd, "`material` must be a non-empty key of at most 128 characters")),
    }
}

fn point_json(p: Vec2) -> Value {
    json!([p.x, p.y])
}

fn ring_json(model: &ArchModel, s: &Soffit) -> Value {
    Value::Array(soffit_ring(model, s).unwrap_or_default().into_iter().map(point_json).collect())
}

/// How high the floor of level `index` is.
fn level_z(model: &ArchModel, index: u32) -> f64 {
    model.level(index).map_or(0.0, |l| l.elevation)
}

/// The reply of `soffit` and `soffit.edit`.
fn reply(model: &ArchModel, s: &Soffit) -> Value {
    let bottom = soffit_bottom(model, s);
    let ip = soffit_ring(model, s).and_then(|r| interior_point(&r));
    let top = ip.and_then(|p| finished_ceiling_at(model, s.level, p));
    json!({
        "soffit": soffit_label(s.id),
        "handle": handle_json(soffit_handle(s.id)),
        "polygon": ring_json(model, s),
        "bottom": bottom.map(|z| z - level_z(model, s.level)),
        "bottomZ": bottom,
        "top": top.map(|z| z - level_z(model, s.level)),
        "topZ": top,
        "moldings": !s.no_moldings,
        "room": ip.and_then(|p| room_at_point(model, s.level, p)).map(|r| room_label(r.id)),
    })
}

fn run_soffit(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "soffit";
    let model = s.doc()?.arch.clone();
    let level = given_level(cmd, "level", &model, p)?.unwrap_or(0);
    let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    if [given("rect"), given("polygon"), given("over")].iter().filter(|g| **g).count() != 1 {
        return Err(bad(cmd, "exactly one of `rect`, `polygon` or `over` is required"));
    }
    let mut cand = Soffit { id: ArchId(model.next_soffit_id), level, layer: CEILING_LAYER.to_string(), ..Default::default() };
    if let Some(v) = p.get("moldings").filter(|v| !v.is_null()) {
        cand.no_moldings = v.as_bool().map(|b| !b).ok_or_else(|| bad(cmd, "`moldings` must be a boolean"))?;
    }
    if let Some(v) = p.get("rect").filter(|v| !v.is_null()) {
        cand.polygon = parse_rect(cmd, &model, level, v)?;
    } else if let Some(v) = p.get("polygon").filter(|v| !v.is_null()) {
        cand.polygon = parse_polygon(cmd, v)?;
    } else if let Some(v) = p.get("over") {
        cand.over = parse_over(cmd, v)?;
        if given("bottom") || given("depth") {
            return Err(bad(cmd, "`over` takes neither `bottom` nor `depth`"));
        }
    }
    cand.bottom = parse_metres(cmd, p, "bottom")?;
    cand.depth = parse_metres(cmd, p, "depth")?;
    if let Some(v) = p.get("material").filter(|v| !v.is_null()) {
        cand.material = Some(parse_material(cmd, v)?);
    }
    validate(&model, &cand).map_err(|e| bad(cmd, e))?;

    let doc = s.doc_mut()?;
    let seated = seated_ceiling_items(&doc.arch, level);
    let id = doc.arch.push_soffit(cand);
    reseat(&mut doc.arch, &seated);
    doc.ensure_layer(CEILING_LAYER);
    doc.touch_arch();
    let row = doc.arch.soffit(id).map_or(Value::Null, |s| reply(&doc.arch, s));
    Ok(row)
}

fn run_soffit_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "soffit.edit";
    let id = parse_id(cmd, p)?;
    let model = s.doc()?.arch.clone();
    let current = model.soffit(id).ok_or_else(|| bad(cmd, format!("unknown soffit `{}`", soffit_label(id))))?.clone();
    let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    if given("rect") && given("polygon") {
        return Err(bad(cmd, "give `rect` or `polygon`, not both"));
    }
    if given("bottom") as u8 + given("depth") as u8 + given("over") as u8 > 1 {
        return Err(bad(cmd, "give at most one of `bottom`, `depth` or `over`"));
    }
    let mut cand = current.clone();
    if let Some(v) = p.get("rect").filter(|v| !v.is_null()) {
        cand.polygon = parse_rect(cmd, &model, cand.level, v)?;
    } else if let Some(v) = p.get("polygon").filter(|v| !v.is_null()) {
        cand.polygon = parse_polygon(cmd, v)?;
    }
    if let Some(v) = p.get("moldings").filter(|v| !v.is_null()) {
        cand.no_moldings = v.as_bool().map(|b| !b).ok_or_else(|| bad(cmd, "`moldings` must be a boolean"))?;
    }
    if let Some(v) = p.get("over").filter(|v| !v.is_null()) {
        cand.over = parse_over(cmd, v)?;
        cand.bottom = None;
        cand.depth = None;
    } else if let Some(b) = parse_metres(cmd, p, "bottom")? {
        cand.bottom = Some(b);
        cand.depth = None;
        cand.over.clear();
    } else if let Some(d) = parse_metres(cmd, p, "depth")? {
        cand.depth = Some(d);
        cand.bottom = None;
        cand.over.clear();
    }
    if (given("rect") || given("polygon")) && !cand.over.is_empty() {
        return Err(bad(cmd, "a soffit over cabinets takes its outline from them: give `bottom` or `depth` to replace them first"));
    }
    match p.get("material") {
        None => {}
        Some(Value::Null) => cand.material = None,
        Some(v) => cand.material = Some(parse_material(cmd, v)?),
    }
    // The soffit being edited does not count against the cap.
    let mut others = model.clone();
    others.soffits.retain(|o| o.id != id);
    validate(&others, &cand).map_err(|e| bad(cmd, e))?;

    let doc = s.doc_mut()?;
    let seated = seated_ceiling_items(&doc.arch, cand.level);
    let Some(slot) = doc.arch.soffits.iter_mut().find(|o| o.id == id) else {
        return Err(bad(cmd, format!("unknown soffit `{}`", soffit_label(id))));
    };
    *slot = cand.clone();
    reseat(&mut doc.arch, &seated);
    doc.touch_arch();
    Ok(reply(&doc.arch, &cand))
}

fn run_soffit_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "soffit.delete";
    let id = parse_id(cmd, p)?;
    let level = s.doc()?.arch.soffit(id).map(|o| o.level).ok_or_else(|| bad(cmd, format!("unknown soffit `{}`", soffit_label(id))))?;
    let doc = s.doc_mut()?;
    let seated = seated_ceiling_items(&doc.arch, level);
    doc.arch.soffits.retain(|o| o.id != id);
    reseat(&mut doc.arch, &seated);
    doc.touch_arch();
    Ok(json!({ "deleted": soffit_label(id) }))
}

/// A soffit's `arch.inspect` row.
fn soffit_row(model: &ArchModel, s: &Soffit) -> Value {
    let bottom = soffit_bottom(model, s);
    let ring = soffit_ring(model, s).unwrap_or_default();
    let tops = ring.iter().filter(|v| v.is_finite()).filter_map(|v| finished_ceiling_at(model, s.level, *v));
    let (lo, hi) = tops.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
    let top = (lo.is_finite() && hi.is_finite()).then_some([lo, hi]);
    let room = interior_point(&ring).and_then(|p| room_at_point(model, s.level, p)).map(|r| room_label(r.id));
    json!({
        "id": soffit_label(s.id),
        "handle": handle_json(soffit_handle(s.id)),
        "level": s.level,
        "polygon": Value::Array(ring.into_iter().map(point_json).collect()),
        "bottom": bottom.map(|z| z - level_z(model, s.level)),
        "bottomZ": bottom,
        "top": top.map(|t| t.map(|z| z - level_z(model, s.level))),
        "topZ": top,
        "depth": s.depth,
        "over": s.over.iter().map(|c| cabinet_label(*c)).collect::<Vec<_>>(),
        "moldings": !s.no_moldings,
        "material": s.material,
        "room": room,
        "layer": s.layer,
    })
}

/// `arch.inspect {"soffits": true}`: one row per soffit, in model order.
pub(crate) fn inspect_soffits(model: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    if p.get("soffits").and_then(Value::as_bool) != Some(true) {
        return;
    }
    let rows = model.soffits.iter().map(|s| soffit_row(model, s)).collect();
    out.insert("soffits".to_string(), Value::Array(rows));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    /// The phase-1 house through the commands (exterior ring, one interior wall along y = 3 and
    /// one along x = 6 above it), rooms detected.
    fn house() -> Session {
        let mut s = Session::new();
        let walls = [
            json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8], [0, 0]], "thickness": 0.2, "height": 2.4, "exterior": true}),
            json!({"points": [[0, 3], [10, 3]], "thickness": 0.1, "height": 2.4, "type": "interior"}),
            json!({"points": [[6, 3], [6, 8]], "thickness": 0.1, "height": 2.4, "type": "interior"}),
        ];
        for w in &walls {
            s.execute("wall", w).unwrap();
        }
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    fn undo_len(s: &Session) -> usize {
        s.state().map(|st| st.undo.len()).unwrap_or_default()
    }

    fn near(a: &Value, b: f64) -> bool {
        a.as_f64().is_some_and(|x| (x - b).abs() < 1e-6)
    }

    #[test]
    fn soffit_create_edit_delete_are_single_undo_steps() {
        let mut s = house();
        let n = undo_len(&s);
        let r = s.execute("soffit", &json!({"rect": [[7.0, 7.3], [9.0, 7.9]], "bottom": 2.1})).unwrap();
        assert_eq!(r["soffit"], "sf0");
        assert_eq!(undo_len(&s), n + 1);
        assert!(near(&r["bottom"], 2.1) && near(&r["top"], 2.4), "{r}");
        {
            let d = s.doc().unwrap();
            assert_eq!(d.arch.soffits.len(), 1);
            assert!(d.layer("A-CLNG").is_some());
        }
        let r = s.execute("soffit.edit", &json!({"id": "sf0", "depth": 0.4})).unwrap();
        assert!(near(&r["bottom"], 2.0), "{r}");
        assert_eq!(undo_len(&s), n + 2);
        {
            let d = s.doc().unwrap();
            assert_eq!((d.arch.soffits[0].bottom, d.arch.soffits[0].depth), (None, Some(0.4)));
        }
        assert_eq!(s.undo().unwrap().as_deref(), Some("Edit Soffit"));
        assert_eq!(s.doc().unwrap().arch.soffits[0].bottom, Some(2.1));
        let r = s.execute("soffit.delete", &json!({"id": "sf0"})).unwrap();
        assert_eq!(r["deleted"], "sf0");
        assert_eq!(undo_len(&s), n + 2);
        assert!(s.doc().unwrap().arch.soffits.is_empty());
        assert_eq!(s.undo().unwrap().as_deref(), Some("Delete Soffit"));
        assert_eq!(s.doc().unwrap().arch.soffits.len(), 1);
        assert_eq!(s.undo().unwrap().as_deref(), Some("Soffit"));
        assert!(s.doc().unwrap().arch.soffits.is_empty());
    }

    /// `bottom` came back as a height above the drawing's zero, so giving it back on an upper level was refused or
    /// moved the soffit.
    #[test]
    fn the_bottom_of_a_soffit_is_read_as_it_is_given() {
        let mut s = Session::new();
        s.execute("level", &json!({"name": "Upper", "elevation": 3.0, "ceilingHeight": 2.7})).unwrap();
        s.execute("wall", &json!({"points": [[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]], "level": 1})).unwrap();
        s.execute("room", &json!({"polygon": [[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]], "level": 1})).unwrap();
        let made = s.execute("soffit", &json!({"rect": [[0.5, 0.5], [1.5, 1.5]], "bottom": 2.0, "level": 1})).unwrap();
        let row = s.execute("arch.inspect", &json!({"soffits": true})).unwrap()["soffits"][0].clone();
        for r in [&made, &row] {
            assert!((r["bottom"].as_f64().unwrap() - 2.0).abs() < 1e-9 && (r["bottomZ"].as_f64().unwrap() - 5.0).abs() < 1e-9, "{r}");
        }
        let number = |v: &Value| if v.is_array() { v[0].as_f64().unwrap() } else { v.as_f64().unwrap() };
        for r in [&made, &row] {
            assert!((number(&r["top"]) - 2.7).abs() < 1e-9 && (number(&r["topZ"]) - 5.7).abs() < 1e-9, "{r}");
        }
    }

    #[test]
    fn soffit_refusals_leave_nothing() {
        let mut s = house();
        s.execute("soffit", &json!({"rect": [[7.0, 7.3], [9.0, 7.9]], "bottom": 2.1})).unwrap();
        let before = s.doc().unwrap().clone();
        let n = undo_len(&s);
        let rect = json!([[6.5, 3.5], [7.3, 4.3]]);
        let long = "m".repeat(129);
        for (c, p) in [
            ("soffit", json!({})),
            ("soffit", json!({"rect": rect, "bottom": 2.1, "depth": 0.3})),
            ("soffit", json!({"over": ["cb0"], "bottom": 2.1})),
            ("soffit", json!({"rect": rect})),
            ("soffit", json!({"rect": [[6.5, 3.5], [6.55, 3.55]], "bottom": 2.1})),
            ("soffit", json!({"rect": [[20.0, 20.0], [21.0, 21.0]], "bottom": 2.1})),
            ("soffit", json!({"rect": rect, "bottom": 0.2})),
            ("soffit", json!({"rect": rect, "bottom": 2.5})),
            ("soffit", json!({"rect": rect, "depth": 0.005})),
            ("soffit", json!({"rect": rect, "depth": 3.5})),
            ("soffit", json!({"rect": rect, "bottom": 2.1, "material": ""})),
            ("soffit", json!({"rect": rect, "bottom": 2.1, "material": long})),
            ("soffit", json!({"polygon": [[6.5, 3.5], [7.3, 4.3]], "bottom": 2.1})),
            ("soffit", json!({"rect": [[6.5, 3.5], [null, 4.3]], "bottom": 2.1})),
            ("soffit", json!({"rect": [[6.5, 3.5], [f64::INFINITY, 4.3]], "bottom": 2.1})),
            ("soffit", json!({"over": ["cb9"]})),
            ("soffit", json!({"rect": rect, "bottom": 2.1, "level": "Moon"})),
            ("soffit.edit", json!({"id": "sf9", "bottom": 2.1})),
            ("soffit.edit", json!({"id": "sf0", "bottom": 0.2})),
            ("soffit.edit", json!({"id": "sf0", "bottom": 2.1, "depth": 0.3})),
            ("soffit.edit", json!({"id": "sf0", "rect": rect, "polygon": [[0, 0], [1, 0], [1, 1]]})),
            ("soffit.edit", json!({"id": "sf0", "material": ""})),
            ("soffit.edit", json!({"bottom": 2.1})),
            ("soffit.delete", json!({"id": "sf9"})),
            ("soffit.delete", json!({})),
        ] {
            assert!(s.execute(c, &p).is_err(), "{c} {p} is refused");
        }
        assert_eq!(*s.doc().unwrap(), before, "nothing changed");
        assert_eq!(undo_len(&s), n, "no undo step");
    }

    #[test]
    fn inspect_soffits_rows() {
        let mut s = house();
        s.execute("soffit", &json!({"rect": [[7.0, 7.3], [9.0, 7.9]], "depth": 0.3, "material": "plaster"})).unwrap();
        let r = s.execute("arch.inspect", &json!({"walls": true})).unwrap();
        assert!(r.get("soffits").is_none(), "only on request");
        let r = s.execute("arch.inspect", &json!({"soffits": true})).unwrap();
        let rows = r["soffits"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["id"], "sf0");
        assert_eq!(row["handle"], handle_json(soffit_handle(ArchId(0))));
        assert_eq!(row["level"], 0);
        assert_eq!(row["polygon"].as_array().map(Vec::len), Some(4));
        assert!(near(&row["bottom"], 2.1), "{row}");
        assert!(near(&row["top"][0], 2.4) && near(&row["top"][1], 2.4), "{row}");
        assert!(near(&row["depth"], 0.3));
        assert!(row["over"].as_array().unwrap().is_empty());
        assert_eq!(row["material"], "plaster");
        assert!(row["room"].as_str().is_some_and(|r| r.starts_with('r')), "{row}");
        assert_eq!(row["layer"], "A-CLNG");
    }

    #[test]
    fn soffit_moldings_param_sets_no_moldings() {
        let mut s = house();
        let r = s.execute("soffit", &json!({"rect": [[7.0, 7.3], [9.0, 7.9]], "bottom": 2.1, "moldings": false})).unwrap();
        assert_eq!(r["moldings"], false);
        let d = s.doc().unwrap();
        assert!(d.arch.soffits[0].no_moldings);
    }

    /// The phase-25 check house (8 m square from (8, 5), 0.2 walls), the tool started and the
    /// run clicked from `a` to `b`.
    fn run_clicked(a: [f64; 2], b: [f64; 2]) -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[8, 5], [16, 5], [16, 13], [8, 13]], "closed": true, "thickness": 0.2, "exterior": true})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.start("soffit").unwrap();
        s.input(Input::Point(Vec2::new(a[0], a[1]))).unwrap();
        s.input(Input::Point(Vec2::new(b[0], b[1]))).unwrap();
        s
    }

    fn rows(s: &mut Session) -> Vec<Value> {
        s.execute("arch.inspect", &json!({"soffits": true})).unwrap()["soffits"].as_array().unwrap().clone()
    }

    /// `[min x, min y, max x, max y]` of a row's outline.
    fn extent(row: &Value) -> [f64; 4] {
        let mut e = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in row["polygon"].as_array().unwrap() {
            let (x, y) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
            e = [e[0].min(x), e[1].min(y), e[2].max(x), e[3].max(y)];
        }
        e
    }

    #[test]
    fn soffit_tool_makes_a_soffit_from_two_clicks() {
        let mut s = run_clicked([9.0, 5.3], [15.0, 5.3]);
        assert!(!s.preview(Vec2::new(12.0, 9.0)).is_empty());
        assert!(rows(&mut s).is_empty(), "nothing is made before Enter");
        s.input(Input::Enter).unwrap();
        assert_eq!(rows(&mut s).len(), 1);
        assert!(s.current_prompt().is_none(), "the tool is finished");
        assert!(s.execute("soffit", &json!({})).is_err(), "JSON with no params is still refused");
    }

    #[test]
    fn soffit_tool_snaps_to_the_wall_face() {
        // The south face (y = 5.1), and the north face (y = 12.9) with the run clicked backwards.
        for (a, b, face, side) in [([9.0, 5.3], [15.0, 5.3], 5.1, 1), ([15.0, 12.7], [9.0, 12.6], 12.9, 3)] {
            let mut s = run_clicked(a, b);
            s.input(Input::Enter).unwrap();
            let e = extent(&rows(&mut s)[0]);
            assert!((e[side] - face).abs() < 1e-6, "{e:?}");
            assert!(e[1] >= 5.1 - 1e-6 && e[3] <= 12.9 + 1e-6, "inside the room: {e:?}");
        }
    }

    #[test]
    fn soffit_tool_keywords_set_depth_and_drop() {
        let mut s = run_clicked([9.0, 5.3], [15.0, 5.3]);
        s.input(Input::Keyword("Depth".to_string())).unwrap();
        s.input(Input::Text("0.6".to_string())).unwrap();
        s.input(Input::Keyword("Drop".to_string())).unwrap();
        // A drop the command refuses keeps the tool at its prompt.
        s.input(Input::Text("9".to_string())).unwrap();
        let _ = s.input(Input::Enter);
        assert!(s.current_prompt().is_some(), "the tool stays at its prompt");
        assert!(rows(&mut s).is_empty());
        s.input(Input::Keyword("Drop".to_string())).unwrap();
        s.input(Input::Text("0.45".to_string())).unwrap();
        s.input(Input::Enter).unwrap();
        let row = rows(&mut s)[0].clone();
        let e = extent(&row);
        assert!((e[3] - e[1] - 0.6).abs() < 1e-6, "{e:?}");
        assert!(near(&row["depth"], 0.45), "{row}");
    }

    #[test]
    fn moving_a_soffit_reseats_ceiling_items_and_lights() {
        crate::library::testing::install_io();
        let mut s = house();
        s.execute("library.place", &json!({"item": "light-pendant", "at": [8.0, 7.6]})).unwrap();
        s.execute("lightfixture", &json!({"type": "Surface ceiling fixture", "at": [8.0, 7.6]})).unwrap();
        let top = |s: &Session| {
            let m = &s.doc().unwrap().arch;
            m.furnishings.first().map_or(f64::NAN, |f| f.elevation + f.size[2])
        };
        let light_z = |s: &mut Session| s.execute("arch.inspect", &json!({"lights": true})).unwrap()["lights"][0]["z"].as_f64().unwrap_or(f64::NAN);
        assert!((top(&s) - 2.4).abs() < 1e-6 && (light_z(&mut s) - 2.4).abs() < 0.06);
        s.execute("soffit", &json!({"rect": [[7.0, 7.3], [9.0, 7.9]], "bottom": 2.1})).unwrap();
        assert!((top(&s) - 2.1).abs() < 1e-6, "{}", top(&s));
        assert!((light_z(&mut s) - 2.05).abs() < 1e-6, "{}", light_z(&mut s));
        s.execute("soffit.edit", &json!({"id": "sf0", "rect": [[6.5, 3.5], [7.3, 4.3]]})).unwrap();
        assert!((top(&s) - 2.4).abs() < 1e-6, "{}", top(&s));
        assert!((light_z(&mut s) - 2.35).abs() < 1e-6, "{}", light_z(&mut s));
        s.execute("soffit.edit", &json!({"id": "sf0", "rect": [[7.0, 7.3], [9.0, 7.9]]})).unwrap();
        assert!((top(&s) - 2.1).abs() < 1e-6 && (light_z(&mut s) - 2.05).abs() < 1e-6);
    }

    /// Degenerate and hostile parameters are refused, and a refusal leaves the drawing and the
    /// undo stack exactly as they were: an empty or one-point ring, a ring whose trailing
    /// duplicate leaves two points, coincident `rect` corners, a `rect` of three corners, a
    /// whitespace-only material, a size given as text or as null, a fractional level, a rect far
    /// outside every room, `rect` together with `over` or with `polygon`, an empty `over`, an
    /// `over` of a non-cabinet id, unreadable ids, and a delete of an unknown soffit.
    #[test]
    fn soffit_degenerate_and_hostile_params_leave_the_drawing_alone() {
        let mut s = house();
        s.execute("soffit", &json!({"rect": [[7.0, 7.3], [9.0, 7.9]], "bottom": 2.1})).unwrap();
        let before = s.doc().unwrap().clone();
        let n = undo_len(&s);
        let good = json!([[6.5, 3.5], [7.3, 4.3]]);
        for (c, p) in [
            ("soffit", json!({"polygon": [], "bottom": 2.1})),
            ("soffit", json!({"polygon": [[6.5, 3.5]], "bottom": 2.1})),
            ("soffit", json!({"polygon": [[6.5, 3.5], [7.3, 4.3], [6.5, 3.5]], "bottom": 2.1})),
            ("soffit", json!({"rect": [[7.0, 7.3], [7.0, 7.3]], "bottom": 2.1})),
            ("soffit", json!({"rect": good, "bottom": 2.1, "material": "   "})),
            ("soffit", json!({"rect": good, "bottom": "2.1"})),
            ("soffit", json!({"rect": good, "bottom": null, "depth": null})),
            ("soffit", json!({"rect": good, "level": 1.5})),
            ("soffit", json!({"rect": [[1e6, 1e6], [1e6 + 1.0, 1e6 + 1.0]], "bottom": 2.1})),
            ("soffit", json!({"rect": good, "over": ["cb0"]})),
            ("soffit", json!({"over": []})),
            ("soffit", json!({"over": ["fd0"]})),
            ("soffit", json!({"rect": good, "polygon": good, "bottom": 2.1})),
            ("soffit.edit", json!({"id": "sf0000000000000000000000001", "bottom": 2.1})),
            ("soffit.edit", json!({"id": "sf0x", "bottom": 2.1})),
            ("soffit.edit", json!({"id": "sf0", "rect": [[7.0, 7.3], [7.0, 7.3]], "bottom": 2.1})),
            ("soffit.edit", json!({"id": "sf0", "rect": good, "polygon": good})),
            ("soffit.edit", json!({"id": "sf9", "bottom": 2.1})),
            ("soffit.delete", json!({"id": "sf0x"})),
            ("soffit.delete", json!({"id": 1.5})),
        ] {
            assert!(s.execute(c, &p).is_err(), "{c} {p} is refused");
        }
        assert_eq!(*s.doc().unwrap(), before, "nothing changed");
        assert_eq!(undo_len(&s), n, "no undo step");
    }

    /// `soffit.edit` gives the size keys as one set — `bottom` clears the stored `depth` — and
    /// `material: null` clears the material; every change round-trips through the `soffits` rows.
    #[test]
    fn soffit_edit_clears_the_other_size_key_and_the_material() {
        let mut s = house();
        s.execute("soffit", &json!({"rect": [[7.0, 7.3], [9.0, 7.9]], "depth": 0.3, "material": "plaster"})).unwrap();
        let row = |s: &mut Session| s.execute("arch.inspect", &json!({"soffits": true})).unwrap()["soffits"][0].clone();
        let first = row(&mut s);
        assert!(near(&first["bottom"], 2.1) && near(&first["depth"], 0.3), "{first}");
        assert_eq!(first["material"], "plaster");
        let reply = s.execute("soffit.edit", &json!({"id": "sf0", "bottom": 2.0, "material": null})).unwrap();
        assert!(near(&reply["bottom"], 2.0), "{reply}");
        let second = row(&mut s);
        assert!(near(&second["bottom"], 2.0), "{second}");
        assert!(second["depth"].is_null(), "the stored depth is cleared: {second}");
        assert!(second["material"].is_null(), "{second}");
        let d = s.doc().unwrap();
        assert_eq!((d.arch.soffits[0].depth, d.arch.soffits[0].material.as_deref()), (None, None));
    }

    /// Two soffits report in model order with their own labels, handles and outlines, and a soffit
    /// with no material reports `material: null` beside its two-element `top`.
    #[test]
    fn soffit_rows_carry_handles_and_keep_model_order() {
        let mut s = house();
        let a = s.execute("soffit", &json!({"rect": [[7.0, 7.3], [9.0, 7.9]], "bottom": 2.1})).unwrap();
        let b = s.execute("soffit", &json!({"rect": [[6.5, 3.5], [7.3, 4.3]], "bottom": 2.2})).unwrap();
        assert_eq!((a["soffit"].as_str().unwrap(), b["soffit"].as_str().unwrap()), ("sf0", "sf1"));
        let rows = s.execute("arch.inspect", &json!({"soffits": true})).unwrap()["soffits"].as_array().unwrap().clone();
        assert_eq!(rows.len(), 2);
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row["id"], format!("sf{i}"));
            assert_eq!(row["handle"], handle_json(soffit_handle(ArchId(i as u32))));
            assert_eq!(row["level"], 0);
            assert_eq!(row["polygon"].as_array().map(Vec::len), Some(4));
            assert_eq!(row["layer"], "A-CLNG");
            assert!(row["over"].as_array().unwrap().is_empty());
            assert!(row["material"].is_null());
            assert!(row["top"].as_array().is_some_and(|t| t.len() == 2), "{row}");
        }
        assert!(near(&rows[0]["bottom"], 2.1) && near(&rows[1]["bottom"], 2.2));
        assert_ne!(rows[0]["handle"], rows[1]["handle"]);
    }

    /// The reply of `soffit` names the object, its handle, its outline and its height above the
    /// level's floor, the finished ceiling it hangs under, and the room it sits in.
    #[test]
    fn soffit_reply_names_the_object_its_room_and_its_top() {
        let mut s = house();
        let r = s.execute("soffit", &json!({"rect": [[7.0, 7.3], [9.0, 7.9]], "bottom": 2.1})).unwrap();
        assert_eq!(r["soffit"], "sf0");
        assert_eq!(r["handle"], handle_json(soffit_handle(ArchId(0))));
        assert_eq!(r["polygon"].as_array().map(Vec::len), Some(4));
        assert!(near(&r["bottom"], 2.1) && near(&r["top"], 2.4), "{r}");
        assert_eq!(r["moldings"], true);
        assert!(r["room"].as_str().is_some_and(|x| x.starts_with('r')), "{r}");
        let row = s.execute("arch.inspect", &json!({"soffits": true})).unwrap()["soffits"][0].clone();
        let top = row["top"].as_array().expect("`top` is [min, max]");
        assert!(near(&top[0], 2.4) && near(&top[1], 2.4), "{row}");
    }

    /// The tool's `Depth` keyword keeps its default when Enter follows it, so the box still comes
    /// out `Depth` deep from the wall face it snapped to and hangs by the default drop.
    #[test]
    fn soffit_tool_depth_keyword_accepts_its_default() {
        let mut s = run_clicked([9.0, 5.3], [15.0, 5.3]);
        s.input(Input::Keyword("Depth".to_string())).unwrap();
        s.input(Input::Enter).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none(), "the tool is finished");
        let row = rows(&mut s)[0].clone();
        let e = extent(&row);
        assert!((e[3] - e[1] - 0.4).abs() < 1e-6, "{e:?}");
        assert!(near(&row["depth"], 0.3), "{row}");
        assert!(near(&row["bottom"], 2.1), "{row}");
    }
}
