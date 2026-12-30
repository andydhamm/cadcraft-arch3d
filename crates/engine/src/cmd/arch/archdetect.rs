//! `archdetect`: find walls, openings and rooms in plain linework, as a dry-run report or an accept.
use std::collections::BTreeSet;
use std::time::Instant;

use cadcraft_arch::detect::{CandKind, DetectOptions, Detection, Evidence, detect, units_named, units_scale};
use cadcraft_doc::arch::opening_type::{default_type, type_for_style};
use cadcraft_doc::arch::{MAX_OPENINGS, MAX_ROOMS, MAX_WALLS, Opening, OpeningKind, Room, Wall, opening_label, room_label, wall_label};
use cadcraft_geom::{Vec2, point_in_polygon};
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, Session, bad};
use crate::{EngineError, Input, Interactive, Prompt, Result, Step};

/// Command specs for `archdetect`.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("archdetect", "Detect from Linework", run_archdetect)
            .menu(&["Architecture", "Detect", "Detect from Linework"])
            .interactive(|_| Ok(Box::new(ArchDetectM))),
    ]
}

/// The tool form: nothing to ask, so it runs a dry run at once and logs what it proposes.
struct ArchDetectM;

impl Interactive for ArchDetectM {
    fn name(&self) -> &'static str {
        "ARCHDETECT"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Detecting from linework", crate::Accept::default())
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        let line = match propose(s) {
            Ok(reply) => summary(&reply),
            Err(EngineError::BadParams { msg, .. }) => format!("Detect from Linework: {msg}"),
            Err(e) => return Err(e),
        };
        s.echo(line);
        Ok(Step::Done)
    }

    fn input(&mut self, _s: &mut Session, _i: Input) -> Result<Step> {
        Ok(Step::Done)
    }
}

/// The one line the tool logs for a dry-run reply.
fn summary(reply: &Value) -> String {
    let count = |k: &str| reply.get(k).and_then(Value::as_array).map_or(0, Vec::len);
    let (walls, openings, rooms) = (count("walls"), count("openings"), count("rooms"));
    if reply.pointer("/stats/primitives").and_then(Value::as_u64) == Some(0) {
        "Detect from Linework: there is no linework to detect; draw or import lines first.".into()
    } else if walls == 0 {
        "Detect from Linework: no walls found in the linework.".into()
    } else {
        format!("Detect from Linework: {walls} wall(s) proposed, with {openings} opening(s) and {rooms} room(s).")
    }
}

/// The dry run the tool shows: over the selected linework, or over all plain linework when no
/// object is selected. Candidate ids are those of the whole drawing's detection, so they can be
/// passed to `accept` as they are.
pub fn propose(s: &mut Session) -> Result<Value> {
    let selection = s.selection();
    let d = s.doc()?;
    let selected: BTreeSet<String> = selection.into_iter().filter(|h| d.entity(*h).is_some()).map(|h| format!("{:x}", h.0)).collect();
    let mut reply = s.execute("archdetect", &json!({"dryRun": true}))?;
    if !selected.is_empty() {
        keep_selected(&mut reply, &selected);
    }
    Ok(reply)
}

/// Drop the candidates not made from the selected objects: a wall needs all its linework selected,
/// an opening its host wall, and a room a kept wall along every edge.
fn keep_selected(reply: &mut Value, selected: &BTreeSet<String>) {
    let xy = |v: &Value| Some(Vec2::new(v.get(0)?.as_f64()?, v.get(1)?.as_f64()?));
    let Some(m) = reply.as_object_mut() else { return };
    let mut hosts = BTreeSet::new();
    let mut kept: Vec<(Vec2, Vec2, f64)> = Vec::new();
    let mut all_walls: Vec<(Vec2, Vec2, f64)> = Vec::new();
    if let Some(walls) = m.get_mut("walls").and_then(Value::as_array_mut) {
        walls.retain(|w| {
            if let (Some(a), Some(b), Some(t)) = (w.get("start").and_then(xy), w.get("end").and_then(xy), w.get("thickness").and_then(Value::as_f64))
            {
                all_walls.push((a, b, t));
            }
            let from_selection = w
                .pointer("/evidence/handles")
                .and_then(Value::as_array)
                .is_some_and(|h| !h.is_empty() && h.iter().all(|h| h.as_str().is_some_and(|h| selected.contains(h))));
            if from_selection {
                hosts.extend(w.get("id").and_then(Value::as_str).map(str::to_owned));
                let ends = (w.get("start").and_then(xy), w.get("end").and_then(xy), w.get("thickness").and_then(Value::as_f64));
                if let (Some(a), Some(b), Some(t)) = ends {
                    kept.push((a, b, t));
                }
            }
            from_selection
        });
    }
    if let Some(openings) = m.get_mut("openings").and_then(Value::as_array_mut) {
        openings.retain(|o| o.get("host").and_then(Value::as_str).is_some_and(|h| hosts.contains(h)));
    }
    let near = |q: Vec2, walls: &[(Vec2, Vec2, f64)]| {
        walls.iter().any(|&(a, b, t)| {
            let d = b - a;
            let len = d.len();
            let u = if len > 0.0 { (((q.x - a.x) * d.x + (q.y - a.y) * d.y) / (len * len)).clamp(0.0, 1.0) } else { 0.0 };
            (q - (a + d * u)).len() <= t
        })
    };
    if let Some(rooms) = m.get_mut("rooms").and_then(Value::as_array_mut) {
        rooms.retain(|r| {
            let poly: Vec<Vec2> = r.get("polygon").and_then(Value::as_array).map_or_else(Vec::new, |p| p.iter().filter_map(xy).collect());
            if poly.is_empty() {
                return false;
            }
            poly.iter().zip(poly.iter().cycle().skip(1)).all(|(a, b)| {
                let mid = (*a + *b) * 0.5;
                if near(mid, &all_walls) { near(mid, &kept) } else { true }
            })
        });
    }
}

/// Which candidates an accept takes.
#[derive(Debug)]
enum Accept {
    /// Every candidate at or above `minConfidence`.
    All,
    /// Exactly these candidate ids.
    Ids(Vec<String>),
}

fn kind_name(k: CandKind) -> &'static str {
    match k {
        CandKind::Door => "door",
        CandKind::Window => "window",
        CandKind::Cased => "cased",
    }
}

fn evidence_json(e: &Evidence) -> Value {
    json!({
        "layers": e.layers,
        "handles": e.handles.iter().map(|h| format!("{:x}", h.0)).collect::<Vec<_>>(),
        "rules": e.rules,
    })
}

fn pt(v: Vec2) -> Value {
    json!([v.x, v.y])
}

/// Candidate ids: walls first, then openings, then rooms.
fn wall_id(i: usize) -> String {
    format!("c{i}")
}

fn opening_id(det: &Detection, i: usize) -> String {
    format!("c{}", det.walls.len() + i)
}

fn room_id(det: &Detection, i: usize) -> String {
    format!("c{}", det.walls.len() + det.openings.len() + i)
}

fn dry_run_reply(det: &Detection, units: &str, scale: f64, ms: f64) -> Value {
    let walls: Vec<Value> = det
        .walls
        .iter()
        .enumerate()
        .map(|(i, w)| {
            json!({
                "id": wall_id(i), "start": pt(w.start), "end": pt(w.end), "thickness": w.thickness,
                "confidence": w.confidence, "evidence": evidence_json(&w.evidence),
            })
        })
        .collect();
    let openings: Vec<Value> = det
        .openings
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let mut v = json!({
                "id": opening_id(det, i), "kind": kind_name(o.kind), "host": wall_id(o.host), "center": pt(o.center),
                "offset": o.offset, "width": o.width, "style": o.style,
                "confidence": o.confidence, "evidence": evidence_json(&o.evidence),
            });
            if let (Some(m), Some(h)) = (v.as_object_mut(), o.hinge.and_then(|h| serde_json::to_value(h).ok())) {
                m.insert("hinge".into(), h);
            }
            if let (Some(m), Some(sw)) = (v.as_object_mut(), o.swing.and_then(|x| serde_json::to_value(x).ok())) {
                m.insert("swing".into(), sw);
            }
            v
        })
        .collect();
    let rooms: Vec<Value> = det
        .rooms
        .iter()
        .enumerate()
        .map(|(i, r)| {
            json!({
                "id": room_id(det, i), "polygon": r.polygon.iter().map(|p| pt(*p)).collect::<Vec<_>>(), "name": r.name,
                "area": r.area, "confidence": r.confidence, "evidence": evidence_json(&r.evidence),
            })
        })
        .collect();
    json!({
        "units": units, "scale": scale, "walls": walls, "openings": openings, "rooms": rooms,
        "stats": {"entities": det.entities, "primitives": det.primitives, "ms": ms},
    })
}

fn parse_accept(p: &Value) -> Result<Option<Accept>> {
    match p.get("accept") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s == "all" => Ok(Some(Accept::All)),
        Some(Value::Array(a)) => {
            let mut ids = Vec::with_capacity(a.len().min(4096));
            for v in a {
                ids.push(v.as_str().ok_or_else(|| bad("archdetect", "`accept` ids must be strings"))?.to_string());
            }
            Ok(Some(Accept::Ids(ids)))
        }
        Some(_) => Err(bad("archdetect", "`accept` must be \"all\" or an array of candidate ids")),
    }
}

fn run_archdetect(s: &mut Session, p: &Value) -> Result<Value> {
    // (1) Validate every parameter before anything else.
    if !p.is_object() {
        return Err(bad("archdetect", "params must be an object"));
    }
    let dry = match p.get("dryRun") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad("archdetect", "`dryRun` must be a boolean")),
    };
    let accept = parse_accept(p)?;
    if dry && accept.is_some() {
        return Err(bad("archdetect", "`dryRun` and `accept` cannot be combined"));
    }
    let min_conf = match p.get("minConfidence") {
        None | Some(Value::Null) => cadcraft_arch::detect::DEFAULT_MIN_CONFIDENCE,
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite() && (0.0..=1.0).contains(x))
            .ok_or_else(|| bad("archdetect", "`minConfidence` must be a number from 0 to 1"))?,
    };
    let units_param = match p.get("units") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let name = v.as_str().ok_or_else(|| bad("archdetect", "`units` must be a string"))?;
            Some(units_named(name).ok_or_else(|| bad("archdetect", format!("unknown units `{name}` (use mm, cm, dm, m, in or ft)")))?)
        }
    };
    let layers = match p.get("layers") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => {
            let mut v = Vec::with_capacity(a.len().min(4096));
            for x in a {
                v.push(x.as_str().ok_or_else(|| bad("archdetect", "`layers` must be an array of layer names"))?.to_string());
            }
            Some(v)
        }
        Some(_) => return Err(bad("archdetect", "`layers` must be an array of layer names")),
    };

    // (2) Scale.
    let (units, scale) = match units_param {
        Some(u) => u,
        None => {
            let code = s.doc()?.header.i64("INSUNITS", 0);
            units_scale(code).ok_or_else(|| bad("archdetect", format!("unknown $INSUNITS code {code}: pass `units` (mm, cm, dm, m, in or ft)")))?
        }
    };

    // (3) Detect on the unmutated drawing.
    let t0 = Instant::now();
    let mut opts = DetectOptions::default();
    opts.scale = scale;
    opts.layers = layers;
    let det = detect(s.doc()?, &opts).map_err(|e| bad("archdetect", e.0))?;
    let ms = t0.elapsed().as_secs_f64() * 1000.0;

    // (4) Dry run.
    let Some(accept) = accept else {
        return Ok(dry_run_reply(&det, units, scale, ms));
    };

    // (5) Accept: resolve the id set and refuse before any mutation.
    let total = det.walls.len() + det.openings.len() + det.rooms.len();
    let confidence = |n: usize| -> f64 {
        if let Some(w) = det.walls.get(n) {
            w.confidence
        } else if let Some(o) = det.openings.get(n - det.walls.len()) {
            o.confidence
        } else {
            det.rooms.get(n - det.walls.len() - det.openings.len()).map_or(0.0, |r| r.confidence)
        }
    };
    let mut chosen: BTreeSet<usize> = BTreeSet::new();
    match &accept {
        Accept::All => chosen.extend((0..total).filter(|&n| confidence(n) >= min_conf)),
        Accept::Ids(ids) => {
            for id in ids {
                let n = id
                    .strip_prefix('c')
                    .and_then(|r| r.parse::<usize>().ok())
                    .filter(|&n| n < total && format!("c{n}") == *id)
                    .ok_or_else(|| bad("archdetect", format!("unknown candidate id `{id}`")))?;
                chosen.insert(n);
            }
        }
    }
    for (i, o) in det.openings.iter().enumerate() {
        if chosen.contains(&(det.walls.len() + i)) && !chosen.contains(&o.host) {
            return Err(bad("archdetect", format!("opening {} needs its host wall {}, which is not accepted", opening_id(&det, i), wall_id(o.host))));
        }
    }
    if chosen.is_empty() {
        return Ok(json!({"accepted": {}, "walls": 0, "openings": 0, "rooms": 0, "converted": Value::Null}));
    }
    let n_walls = chosen.iter().filter(|&&n| n < det.walls.len()).count();
    let n_open = chosen.iter().filter(|&&n| n >= det.walls.len() && n < det.walls.len() + det.openings.len()).count();
    let n_rooms = chosen.len() - n_walls - n_open;
    {
        let a = &s.doc()?.arch;
        if a.walls.len() + n_walls > MAX_WALLS || a.openings.len() + n_open > MAX_OPENINGS || a.rooms.len() + n_rooms > MAX_ROOMS {
            return Err(bad("archdetect", "accepting these candidates would exceed the model limits"));
        }
    }

    // Exterior = at most one side of the wall (probed 0.6 x thickness off its midpoint) lies in a room.
    let is_exterior = |w: &cadcraft_arch::detect::WallRun| -> bool {
        let d = w.end - w.start;
        let len = d.len();
        if !(len.is_finite() && len > 0.0) {
            return true;
        }
        let mid = (w.start + w.end) * 0.5;
        let nrm = Vec2::new(-d.y / len, d.x / len);
        let off = nrm * (0.6 * w.thickness);
        let sides = [mid + off, mid - off];
        sides.iter().filter(|q| det.rooms.iter().any(|r| point_in_polygon(&r.polygon, **q))).count() <= 1
    };

    // (6) Apply in ONE document step.
    let start = s.doc()?.arch.has_ruling_types().then(|| s.doc().cloned()).transpose()?;
    let d = s.doc_mut()?;
    let converted = if scale != 1.0 {
        super::units::convert_drawing_to_metres(d, scale).map_err(|e| EngineError::BadParams { cmd: "archdetect".into(), msg: e })?;
        json!({"from": units, "scale": scale})
    } else {
        Value::Null
    };

    let height =
        d.arch.levels.first().map(|l| l.ceiling_height + l.structure).filter(|h| h.is_finite() && *h > 0.0).unwrap_or(super::DEFAULT_WALL_HEIGHT);
    let mut accepted = serde_json::Map::new();
    let mut skipped: Vec<Value> = Vec::new();
    let mut wall_ids = std::collections::HashMap::new();
    let (mut nw, mut no, mut nr) = (0usize, 0usize, 0usize);
    let (mut used_wall, mut used_door, mut used_glaz, mut used_room) = (false, false, false, false);

    for (i, w) in det.walls.iter().enumerate() {
        if !chosen.contains(&i) {
            continue;
        }
        let exterior = is_exterior(w);
        let raw = super::wall_layers(exterior);
        let sum: f64 = raw.iter().map(|(_, t)| t).sum();
        let layers = if sum > 0.0 && sum.is_finite() && w.thickness.is_finite() {
            raw.into_iter().map(|(n, t)| (n, t * w.thickness / sum)).collect()
        } else {
            raw
        };
        let id = d.arch.push_wall(Wall {
            exterior,
            wall_type: if exterior { "exterior" } else { "interior" }.into(),
            layers,
            height,
            ..Wall::new(w.start, w.end, w.thickness)
        });
        wall_ids.insert(i, id);
        accepted.insert(wall_id(i), Value::String(wall_label(id)));
        nw += 1;
        used_wall = true;
    }

    for (i, o) in det.openings.iter().enumerate() {
        let cid = opening_id(&det, i);
        if !chosen.contains(&(det.walls.len() + i)) {
            continue;
        }
        let Some(&host) = wall_ids.get(&o.host) else { continue };
        let (kind, oh, sill) = match o.kind {
            CandKind::Door => (OpeningKind::Door, 2.1, 0.0),
            CandKind::Window => (OpeningKind::Window, 1.2, 0.9),
            CandKind::Cased => (OpeningKind::CasedOpening, 2.1, 0.0),
        };
        let mut op = Opening::new(host, o.offset, o.width, oh, kind);
        op.sill = sill;
        if !o.style.is_empty() {
            op.style = o.style.clone();
        }
        if let Some(h) = o.hinge {
            op.hinge = h;
        }
        if let Some(sw) = o.swing {
            op.swing = sw;
        }
        let ty = type_for_style(kind, &op.style, op.width).unwrap_or_else(|| default_type(kind));
        op.set_type(ty);
        match cadcraft_arch::opening::validate_placement(&d.arch, host, o.offset, o.width, sill, oh, kind, &ty, None) {
            Ok(offset) => {
                op.offset = offset;
                let id = d.arch.push_opening(op);
                accepted.insert(cid, Value::String(opening_label(id)));
                no += 1;
                if kind == OpeningKind::Window {
                    used_glaz = true;
                } else {
                    used_door = true;
                }
            }
            Err(e) => skipped.push(json!({"id": cid, "reason": e.to_string()})),
        }
    }

    for (i, r) in det.rooms.iter().enumerate() {
        if !chosen.contains(&(det.walls.len() + det.openings.len() + i)) {
            continue;
        }
        let id = d.arch.push_room(Room {
            name: r.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "Room".into()),
            polygon: r.polygon.clone(),
            level: 0,
            ..Room::default()
        });
        accepted.insert(room_id(&det, i), Value::String(room_label(id)));
        nr += 1;
        used_room = true;
    }

    for (used, name) in [(used_wall, "A-WALL"), (used_door, "A-DOOR"), (used_glaz, "A-GLAZ"), (used_room, "A-ROOM")] {
        if used {
            d.ensure_layer(name);
        }
    }
    cadcraft_arch::area::refresh_areas(&mut d.arch);
    d.touch_arch();

    let mut reply = json!({"accepted": accepted, "walls": nw, "openings": no, "rooms": nr, "converted": converted});
    if let Some(start) = start {
        match follow_types_now(s, wall_ids.values().copied().collect()) {
            Ok(rows) if rows.is_empty() => {}
            Ok(rows) => reply["asTheirType"] = Value::Array(rows),
            Err(e) => {
                *s.doc_mut()? = start;
                return Err(e);
            }
        }
    }
    if let (Some(m), false) = (reply.as_object_mut(), skipped.is_empty()) {
        m.insert("skipped".into(), Value::Array(skipped));
    }
    Ok(reply)
}

/// Make the found walls `ids` as thick as the types of the drawing that rule them; what is in them and between them
/// follows. The walls that this changed.
fn follow_types_now(s: &mut Session, mut ids: Vec<cadcraft_doc::ArchId>) -> Result<Vec<Value>> {
    let before = s.doc()?.arch.clone();
    ids.retain(|id| before.wall(*id).is_some_and(|w| before.wall_ruler(w).is_some()));
    ids.sort_unstable();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    super::wall_edit::change_walls(s, None, |m| super::wall_edit::follow_types("archdetect", m, &before, &ids))?;
    let now = &s.doc()?.arch;
    let rows = ids.iter().filter_map(|id| Some((before.wall(*id)?, now.wall(*id)?))).filter(|(a, b)| (a.thickness - b.thickness).abs() > 1e-9);
    Ok(rows.map(|(a, b)| json!({ "id": wall_label(b.id), "type": b.wall_type, "was": a.thickness, "thickness": b.thickness })).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session_with_walls() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall 1");
        s.execute("wall", &json!({"points": [[10.0, 0.0], [10.0, 8.0]]})).expect("wall 2");
        s.execute("wall", &json!({"points": [[10.0, 8.0], [0.0, 8.0]]})).expect("wall 3");
        s.execute("wall", &json!({"points": [[0.0, 8.0], [0.0, 0.0]]})).expect("wall 4");
        s
    }

    #[test]
    fn archdetect_dry_run_returns_structure() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!({"dryRun": true})).expect("dry run");
        assert!(r["units"].is_string());
        assert!(r["scale"].is_number());
        assert!(r["walls"].is_array());
        assert!(r["openings"].is_array());
        assert!(r["rooms"].is_array());
        assert!(r["stats"]["entities"].is_number());
        assert!(r["stats"]["primitives"].is_number());
        assert!(r["stats"]["ms"].is_number());
    }

    #[test]
    fn archdetect_dry_run_and_accept_conflict() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!({"dryRun": true, "accept": "all"}));
        let err = r.expect_err("dryRun and accept should conflict");
        assert!(err.to_string().contains("cannot be combined"));
    }

    #[test]
    fn archdetect_min_confidence_validation() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!({"dryRun": true, "minConfidence": 1.5}));
        let err = r.expect_err("minConfidence > 1 should fail");
        assert!(err.to_string().contains("minConfidence"));

        let r = s.execute("archdetect", &json!({"dryRun": true, "minConfidence": -0.1}));
        let err = r.expect_err("minConfidence < 0 should fail");
        assert!(err.to_string().contains("minConfidence"));

        let r = s.execute("archdetect", &json!({"dryRun": true, "minConfidence": "high"}));
        let err = r.expect_err("non-numeric minConfidence should fail");
        assert!(err.to_string().contains("minConfidence"));
    }

    #[test]
    fn archdetect_units_validation() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!({"dryRun": true, "units": "yards"}));
        let err = r.expect_err("unknown units should fail");
        assert!(err.to_string().contains("unknown units"));

        let r = s.execute("archdetect", &json!({"dryRun": true, "units": 12}));
        let err = r.expect_err("non-string units should fail");
        assert!(err.to_string().contains("units"));
    }

    #[test]
    fn archdetect_layers_validation() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!({"dryRun": true, "layers": "A-WALL"}));
        let err = r.expect_err("non-array layers should fail");
        assert!(err.to_string().contains("layers"));

        let r = s.execute("archdetect", &json!({"dryRun": true, "layers": ["A-WALL", 123]}));
        let err = r.expect_err("non-string layer name should fail");
        assert!(err.to_string().contains("layers"));
    }

    #[test]
    fn archdetect_accept_all_with_no_candidates() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!({"accept": "all"})).expect("accept all");
        assert!(r["accepted"].is_object());
        assert!(r["walls"].is_number());
        assert!(r["openings"].is_number());
        assert!(r["rooms"].is_number());
    }

    #[test]
    fn archdetect_accept_unknown_id() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!({"accept": ["c99"]}));
        let err = r.expect_err("unknown candidate id should fail");
        assert!(err.to_string().contains("unknown candidate id"));
    }

    #[test]
    fn archdetect_accept_non_array_non_string() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!({"accept": 42}));
        let err = r.expect_err("accept must be string or array");
        assert!(err.to_string().contains("accept"));
    }

    #[test]
    fn archdetect_params_must_be_object() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!(42));
        let err = r.expect_err("params must be object");
        assert!(err.to_string().contains("params must be an object"));
    }

    #[test]
    fn archdetect_dry_run_flag_validation() {
        let mut s = session_with_walls();
        let r = s.execute("archdetect", &json!({"dryRun": "yes"}));
        let err = r.expect_err("dryRun must be boolean");
        assert!(err.to_string().contains("dryRun"));
    }

    #[test]
    fn parse_accept_all() {
        let p = json!({"accept": "all"});
        let a = parse_accept(&p).expect("parse");
        assert!(matches!(a, Some(Accept::All)));
    }

    #[test]
    fn parse_accept_ids() {
        let p = json!({"accept": ["c0", "c1", "c2"]});
        let a = parse_accept(&p).expect("parse");
        match a {
            Some(Accept::Ids(ids)) => assert_eq!(ids, vec!["c0", "c1", "c2"]),
            _ => panic!("expected Ids"),
        }
    }

    #[test]
    fn parse_accept_none() {
        let p = json!({});
        let a = parse_accept(&p).expect("parse");
        assert!(a.is_none());

        let p = json!({"accept": null});
        let a = parse_accept(&p).expect("parse");
        assert!(a.is_none());
    }

    /// A 0.2 m thick square outline drawn with two closed polylines, its lower left at (x, 0).
    fn outline(s: &mut Session, x: f64) {
        for (a, b) in [(0.0, 6.0), (0.2, 5.8)] {
            let pts = json!([[x + a, a], [x + b, a], [x + b, b], [x + a, b]]);
            s.execute("pline", &json!({"vertices": pts, "closed": true})).expect("pline");
        }
    }

    fn metres() -> Session {
        let mut s = Session::new();
        s.doc_mut().expect("doc").header.set_i64("INSUNITS", 6);
        s
    }

    #[test]
    fn archdetect_tool_dry_runs_and_reports_proposals() {
        let mut s = metres();
        outline(&mut s, 0.0);
        outline(&mut s, 20.0);
        let all = propose(&mut s).expect("all linework")["walls"].as_array().map_or(0, Vec::len);
        s.start("archdetect").expect("start");
        assert!(!s.prompting(), "nothing to ask");
        let line = s.log.last().expect("a line");
        assert!(line.contains(&format!("{all} wall(s) proposed")), "{line}");
        assert!(s.doc().expect("doc").arch.walls.is_empty(), "a dry run makes nothing");

        // With one of the two outlines selected, only its walls are proposed.
        let first: Vec<_> = s.doc().expect("doc").model.iter().map(|e| e.handle).take(2).collect();
        s.set_selection(first);
        let some = propose(&mut s).expect("selected linework");
        let walls = some["walls"].as_array().expect("walls");
        assert!(!walls.is_empty() && walls.len() < all, "{some}");
        assert!(walls.iter().all(|w| w["start"][0].as_f64().is_some_and(|x| x < 10.0)), "{some}");
        assert_eq!(some["rooms"].as_array().map(Vec::len), Some(1), "{some}");
        s.start("archdetect").expect("start");
        let line = s.log.last().expect("a line");
        assert!(line.contains(&format!("{} wall(s) proposed", walls.len())), "{line}");
    }

    #[test]
    fn archdetect_tool_says_when_there_is_no_linework() {
        let mut s = metres();
        s.start("archdetect").expect("start");
        assert!(!s.prompting());
        let line = s.log.last().expect("a line");
        assert!(line.contains("no linework"), "{line}");
        assert!(!line.contains("invalid parameters"), "{line}");
        s.execute("archdetect", &Value::Null).expect_err("no params is still refused");
    }

    #[test]
    fn kind_name_values() {
        assert_eq!(kind_name(CandKind::Door), "door");
        assert_eq!(kind_name(CandKind::Window), "window");
        assert_eq!(kind_name(CandKind::Cased), "cased");
    }

    #[test]
    fn keep_selected_filters_walls_openings_and_rooms() {
        let reply = json!({
            "units": "m",
            "scale": 1.0,
            "walls": [
                {
                    "id": "c0",
                    "start": [0.0, 0.0],
                    "end": [10.0, 0.0],
                    "thickness": 0.2,
                    "evidence": {"handles": ["a", "b"]}
                },
                {
                    "id": "c1",
                    "start": [10.0, 0.0],
                    "end": [10.0, 8.0],
                    "thickness": 0.2,
                    "evidence": {"handles": ["c", "d"]}
                }
            ],
            "openings": [
                {"id": "c2", "host": "c0", "kind": "door"},
                {"id": "c3", "host": "c1", "kind": "window"}
            ],
            "rooms": [
                {
                    "id": "c4",
                    "polygon": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]]
                }
            ]
        });
        let mut r = reply.clone();
        let selected: BTreeSet<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        keep_selected(&mut r, &selected);
        assert_eq!(r["walls"].as_array().map(Vec::len), Some(2));
        assert_eq!(r["openings"].as_array().map(Vec::len), Some(2));
        assert_eq!(r["rooms"].as_array().map(Vec::len), Some(1));

        // Select only wall c0's handles
        let mut r2 = reply.clone();
        let selected2: BTreeSet<String> = ["a", "b"].iter().map(|s| s.to_string()).collect();
        keep_selected(&mut r2, &selected2);
        assert_eq!(r2["walls"].as_array().map(Vec::len), Some(1));
        assert_eq!(r2["walls"][0]["id"], "c0");
        assert_eq!(r2["openings"].as_array().map(Vec::len), Some(1));
        assert_eq!(r2["openings"][0]["id"], "c2");
        // Room edges: [0,0]-[10,0] is on wall c0 (kept), [10,0]-[10,8] is on wall c1 (not kept)
        // The midpoint of [10,0]-[10,8] is [10,4], which is not near wall c0, so the room is dropped.
        assert_eq!(r2["rooms"].as_array().map(Vec::len), Some(0));

        // Empty selection drops everything
        let mut r3 = reply.clone();
        let selected3: BTreeSet<String> = BTreeSet::new();
        keep_selected(&mut r3, &selected3);
        assert_eq!(r3["walls"].as_array().map(Vec::len), Some(0));
        assert_eq!(r3["openings"].as_array().map(Vec::len), Some(0));
        assert_eq!(r3["rooms"].as_array().map(Vec::len), Some(0));
    }

    #[test]
    fn summary_shows_openings_and_rooms() {
        let reply = json!({
            "walls": [{"id": "c0"}, {"id": "c1"}],
            "openings": [{"id": "c2"}],
            "rooms": [{"id": "c3"}, {"id": "c4"}],
            "stats": {"primitives": 10}
        });
        let s = summary(&reply);
        assert!(s.contains("2 wall(s) proposed"), "{s}");
        assert!(s.contains("1 opening(s)"), "{s}");
        assert!(s.contains("2 room(s)"), "{s}");

        let reply2 = json!({
            "walls": [],
            "openings": [],
            "rooms": [],
            "stats": {"primitives": 5}
        });
        let s2 = summary(&reply2);
        assert!(s2.contains("no walls found"), "{s2}");
    }

    #[test]
    fn accept_with_specific_ids_and_min_confidence() {
        let mut s = metres();
        outline(&mut s, 0.0);
        let dry = s.execute("archdetect", &json!({"dryRun": true})).expect("dry run");
        let walls = dry["walls"].as_array().expect("walls");
        assert!(!walls.is_empty(), "need walls for this test");

        // Accept only the first wall
        let r = s.execute("archdetect", &json!({"accept": ["c0"]})).expect("accept c0");
        assert_eq!(r["walls"], 1);
        assert!(r["accepted"].get("c0").is_some());

        // Accept all with high minConfidence should accept fewer or equal
        let mut s2 = metres();
        outline(&mut s2, 0.0);
        let dry2 = s2.execute("archdetect", &json!({"dryRun": true})).expect("dry run");
        let all_count = dry2["walls"].as_array().map_or(0, Vec::len);
        let high = s2.execute("archdetect", &json!({"accept": "all", "minConfidence": 0.99})).expect("accept high");
        let high_count = high["walls"].as_u64().expect("walls count") as usize;
        assert!(high_count <= all_count, "high confidence should accept fewer or equal");
    }

    #[test]
    fn archdetect_openings_carry_types() {
        use cadcraft_doc::arch::DoorOperation;
        let mut s = metres();
        // A 0.2 m thick outline whose lower wall has a one metre gap.
        for (a, b) in [(0.0, 6.0), (0.2, 5.8)] {
            for (p, q) in [([0.0, a], [2.0, a]), ([3.0, a], [6.0, a]), ([b, 0.0], [b, 6.0]), ([6.0, b], [0.0, b]), ([a, 6.0], [a, 0.0])] {
                s.execute("line", &json!({"points": [p, q]})).expect("line");
            }
        }
        let r = s.execute("archdetect", &json!({"accept": "all", "minConfidence": 0.0})).expect("accept");
        assert!(r["openings"].as_u64().unwrap_or(0) >= 1, "{r}");
        let d = s.doc().expect("doc");
        assert!(!d.arch.openings.is_empty());
        for o in &d.arch.openings {
            match o.kind {
                OpeningKind::Window => assert!(o.window_type.is_some(), "{o:?}"),
                _ => assert!(o.door_type.is_some(), "{o:?}"),
            }
            if o.kind == OpeningKind::CasedOpening {
                assert_eq!(o.door_type.map(|t| t.operation), Some(DoorOperation::None));
            }
        }
    }

    #[test]
    fn accept_empty_array_returns_nothing() {
        let mut s = metres();
        outline(&mut s, 0.0);
        let r = s.execute("archdetect", &json!({"accept": []})).expect("accept empty");
        assert_eq!(r["walls"], 0);
        assert_eq!(r["openings"], 0);
        assert_eq!(r["rooms"], 0);
        assert!(r["accepted"].is_object());
    }

    #[test]
    fn accept_opening_without_host_wall_fails() {
        let mut s = metres();
        outline(&mut s, 0.0);
        let dry = s.execute("archdetect", &json!({"dryRun": true})).expect("dry run");
        let openings = dry["openings"].as_array().expect("openings");
        if openings.is_empty() {
            return; // No openings to test with
        }
        let opening_id = openings[0]["id"].as_str().expect("id");
        let r = s.execute("archdetect", &json!({"accept": [opening_id]}));
        let err = r.expect_err("opening without host wall should fail");
        assert!(err.to_string().contains("host wall"), "{}", err);
    }

    #[test]
    fn parse_accept_ids_must_be_strings() {
        let p = json!({"accept": ["c0", 42]});
        let r = parse_accept(&p);
        let err = r.expect_err("non-string id should fail");
        assert!(err.to_string().contains("strings"), "{}", err);
    }

    #[test]
    fn parse_accept_ids_must_be_valid_format() {
        let mut s = metres();
        outline(&mut s, 0.0);
        let r = s.execute("archdetect", &json!({"accept": ["c0x"]}));
        let err = r.expect_err("invalid id format should fail");
        assert!(err.to_string().contains("unknown candidate id"), "{}", err);

        let r = s.execute("archdetect", &json!({"accept": ["c"]}));
        let err = r.expect_err("incomplete id should fail");
        assert!(err.to_string().contains("unknown candidate id"), "{}", err);
    }
}
