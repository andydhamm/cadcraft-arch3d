//! Join two touching doors into one double door, and take a double door apart.

use serde_json::{Value, json};

use cadcraft_arch::opening::validate_placement;
use cadcraft_doc::arch::{ArchId, DoorOperation, DoorType, Hinge, JoinedDoors, Opening, OpeningKind, OpeningType};

use crate::Session;
use crate::cmd::{CommandSpec, bad};

const JOIN: &str = "opening.join";
const UNJOIN: &str = "opening.unjoin";

/// Two doors touch when the clear distance between their rough openings is at most this.
pub(crate) const TOUCH: f64 = 0.10;

/// A double door split apart keeps 0.2 m of wall between the two single doors.
const SPLIT_GAP: f64 = 0.2;

/// The narrowest double door that can become two single doors.
const MIN_DOUBLE_WIDTH: f64 = 1.4;

/// Heights and sills must match within this much, in metres.
const SAME_SIZE_EPS: f64 = 0.001;

/// Position comparison tolerance.
const EPS: f64 = 1e-9;

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(JOIN, "Join Two Doors", run_join)
            .menu(&["Architecture", "Doors and Windows", "Join Two Doors"])
            .params("{ids: [\"o0\", \"o2\"]}"),
        CommandSpec::new(UNJOIN, "Take Double Door Apart", run_unjoin)
            .menu(&["Architecture", "Doors and Windows", "Take Double Door Apart"])
            .params("{id: \"o0\"}"),
    ]
}

fn run_join(s: &mut Session, v: &Value) -> crate::Result<Value> {
    let ids = ids_param(v)?;
    if ids[0] == ids[1] {
        return Err(bad(JOIN, "`ids`: give the two doors"));
    }

    let doc = s.doc_mut()?;
    let model = &mut doc.arch;

    let a = model.openings.iter().find(|o| o.id == ids[0]).ok_or_else(|| bad(JOIN, format!("`ids`: unknown opening `{}`", ids[0])))?;
    let b = model.openings.iter().find(|o| o.id == ids[1]).ok_or_else(|| bad(JOIN, format!("`ids`: unknown opening `{}`", ids[1])))?;

    if a.kind != OpeningKind::Door || b.kind != OpeningKind::Door {
        let first = if a.kind == OpeningKind::Door { b } else { a };
        return Err(bad(JOIN, format!("`ids`: {} is a {}: only doors are joined", first.id, kind_word(first.kind))));
    }
    if !single_swing(a) || !single_swing(b) {
        let first = if single_swing(a) { b } else { a };
        return Err(bad(JOIN, format!("`ids`: {} is not a single swing door", first.id)));
    }
    if a.host != b.host {
        return Err(bad(JOIN, format!("`ids`: {} and {} are in different walls", ids[0], ids[1])));
    }

    let clear = clear_distance(a, b);
    if clear > TOUCH {
        return Err(bad(JOIN, format!("`ids`: {} and {} do not touch: there are {clear} m between them", ids[0], ids[1])));
    }
    if (a.height - b.height).abs() > SAME_SIZE_EPS {
        return Err(bad(JOIN, format!("`ids`: {} and {} have different heights", ids[0], ids[1])));
    }
    if (a.sill - b.sill).abs() > SAME_SIZE_EPS {
        return Err(bad(JOIN, format!("`ids`: {} and {} have different sills", ids[0], ids[1])));
    }

    let source_id = if a.offset <= b.offset { a.id } else { b.id };
    let other_id = if source_id == ids[0] { ids[1] } else { ids[0] };
    let (Some(keep), Some(other)) =
        (model.openings.iter().find(|o| o.id == source_id).cloned(), model.openings.iter().find(|o| o.id == other_id).cloned())
    else {
        return Err(bad(JOIN, "`ids`: unknown opening"));
    };
    let source = keep.clone();

    let left_edge = a.offset.min(b.offset) - a.width.min(b.width) / 2.0;
    let right_edge = a.offset.max(b.offset) + a.width.max(b.width) / 2.0;
    let width = right_edge - left_edge;
    let offset = (left_edge + right_edge) / 2.0;
    let allowance = source.rough_width - source.width;

    model.remove_opening(other_id);
    if let Some(src) = model.openings.iter_mut().find(|o| o.id == source_id) {
        src.id = ids[0];
        src.offset = offset;
        src.width = width;
        src.rough_width = width + allowance;
        src.rough_height = src.height + allowance;
        if let Some(mut d) = src.door_type() {
            d.leaves = 2;
            d.leaves_set = true;
            src.set_type(OpeningType::Door(d));
        }
        src.joined = pack_joined(&[source.clone(), other.clone()]);
    }

    let check = model
        .openings
        .iter()
        .find(|o| o.id == ids[0])
        .map(|o| validate_placement(model, o.host, o.offset, o.width, o.sill, o.height, o.kind, &o.opening_type(), None));
    match check {
        Some(Ok(_)) => {
            let out = model.openings.iter().find(|o| o.id == ids[0]).map(reply_opening);
            doc.touch_arch();
            out.ok_or_else(|| bad(JOIN, format!("`ids`: unknown opening `{}`", ids[0])))
        }
        Some(Err(e)) => {
            restore_join(model, Some(&keep), Some(&other));
            Err(bad(JOIN, format!("`ids`: {}", e)))
        }
        None => {
            restore_join(model, Some(&keep), Some(&other));
            Err(bad(JOIN, format!("`ids`: unknown opening `{}`", ids[0])))
        }
    }
}

fn run_unjoin(s: &mut Session, v: &Value) -> crate::Result<Value> {
    let id = id_param(v, UNJOIN)?;
    let doc = s.doc_mut()?;
    let model = &mut doc.arch;
    let d: Opening = model.openings.iter().find(|o| o.id == id).cloned().ok_or_else(|| bad(UNJOIN, format!("`id`: unknown opening `{id}`")))?;

    if d.kind == OpeningKind::Door {
        if let Some(saved) = d.joined.as_deref().map(joined_doors).filter(|s| s.len() == 2) {
            let width = joined_width(&saved);
            if (d.width - width).abs() <= SAME_SIZE_EPS
                && (d.height - saved[0].height).abs() <= SAME_SIZE_EPS
                && (d.sill - saved[0].sill).abs() <= SAME_SIZE_EPS
            {
                let mut out = restore_from_joined(model, &d, &saved);
                doc.touch_arch();
                return Ok(json!({"openings": out}));
            }
        }
    }

    if d.kind != OpeningKind::Door {
        return Err(bad(UNJOIN, format!("`id`: {} is not a double door", d.id)));
    }
    let ty = d.door_type().ok_or_else(|| bad(UNJOIN, format!("`id`: {} is not a double door", d.id)))?;
    if ty.operation != DoorOperation::Swing || ty.leaves < 2 {
        return Err(bad(UNJOIN, format!("`id`: {} is not a double door", d.id)));
    }
    if d.width < MIN_DOUBLE_WIDTH {
        return Err(bad(UNJOIN, format!("`id`: {} is too narrow to be two doors", d.id)));
    }

    let host = d.host;
    let sill = d.sill;
    let height = d.height;
    let before = d.clone();
    let each = (d.width - SPLIT_GAP) / 2.0;
    let left_offset = d.offset - d.width / 2.0 + each / 2.0;
    let right_offset = d.offset + d.width / 2.0 - each / 2.0;
    let left_ty = OpeningType::Door(single_ty(&ty));
    let right_ty = OpeningType::Door(single_ty(&ty));

    model.remove_opening(d.id);
    if validate_placement(model, host, left_offset, each, sill, height, OpeningKind::Door, &left_ty, None).is_err()
        || validate_placement(model, host, right_offset, each, sill, height, OpeningKind::Door, &right_ty, None).is_err()
    {
        model.put_opening(before);
        return Err(bad(UNJOIN, format!("`id`: {} does not fit as two doors", id)));
    }

    let left = single_opening(&before, host, left_offset, each, sill, height, left_ty, Hinge::Left);
    let right = single_opening(&before, host, right_offset, each, sill, height, right_ty, Hinge::Right);
    let a = model.push_opening(left);
    let b = model.push_opening(right);
    doc.touch_arch();
    Ok(json!({"openings": [json!(format!("o{a}")), json!(format!("o{b}"))]}))
}

fn ids_param(v: &Value) -> crate::Result<[ArchId; 2]> {
    let arr = v.get("ids").and_then(Value::as_array).ok_or_else(|| bad(JOIN, "`ids`: give the two doors"))?;
    if arr.len() != 2 {
        return Err(bad(JOIN, "`ids`: give the two doors"));
    }
    Ok([id_value(&arr[0], JOIN)?, id_value(&arr[1], JOIN)?])
}

fn id_param(v: &Value, cmd: &str) -> crate::Result<ArchId> {
    v.get("id").map(|x| id_value(x, cmd)).unwrap_or_else(|| Err(bad(cmd, "`id`: give the double door")))
}

fn id_value(v: &Value, cmd: &str) -> crate::Result<ArchId> {
    match v {
        Value::Number(n) => n.as_u64().map(|n| ArchId(n as u32)).ok_or_else(|| bad(cmd, format!("`ids`: unknown opening {v}"))),
        Value::String(s) => {
            let t = s.trim();
            let digits = t.strip_prefix(['o', 'O']).unwrap_or(t).trim();
            digits.parse::<u32>().map(|n| ArchId(n)).map_err(|_| bad(cmd, format!("`ids`: unknown opening {v}")))
        }
        _ => Err(bad(cmd, format!("`ids`: unknown opening {v}"))),
    }
}

fn clone_opening(o: &Opening) -> Opening {
    o.clone()
}

fn kind_word(kind: OpeningKind) -> &'static str {
    match kind {
        OpeningKind::Door => "door",
        OpeningKind::Window => "window",
        OpeningKind::GarageDoor => "garage door",
        OpeningKind::CasedOpening => "cased opening",
        OpeningKind::Niche => "niche",
    }
}

fn single_swing(o: &Opening) -> bool {
    o.door_type().is_some_and(|d| d.operation == DoorOperation::Swing && d.leaves == 1)
}

fn clear_distance(a: &Opening, b: &Opening) -> f64 {
    let a0 = a.offset - a.rough_width / 2.0;
    let a1 = a.offset + a.rough_width / 2.0;
    let b0 = b.offset - b.rough_width / 2.0;
    let b1 = b.offset + b.rough_width / 2.0;
    if a1 <= b0 {
        b0 - a1
    } else if b1 <= a0 {
        a0 - b1
    } else {
        0.0
    }
}

fn restore_join(model: &mut cadcraft_doc::arch::ArchModel, source: Option<&Opening>, other: Option<&Opening>) {
    if let Some(o) = source {
        model.put_opening(o.clone());
    }
    if let Some(o) = other {
        model.put_opening(o.clone());
    }
}

/// What joining stored: the two doors as they were, with their ids.
fn pack_joined(doors: &[Opening]) -> Option<Box<JoinedDoors>> {
    for shape in [json!(doors), json!({"doors": doors}), json!({"doors": doors, "paints": {}})] {
        if let Some(joined) = serde_json::from_value(shape).ok() {
            return Some(joined);
        }
    }
    None
}

/// The two doors as they were, read out of what joining stored.
fn joined_doors(joined: &JoinedDoors) -> Vec<Opening> {
    match serde_json::to_value(joined) {
        Ok(value) => doors_in(&value),
        Err(_) => Vec::new(),
    }
}

/// Every value in `v` that reads back as an opening, in the order it was stored.
fn doors_in(v: &Value) -> Vec<Opening> {
    match v {
        Value::Array(items) => items.iter().filter_map(as_opening).collect(),
        // An object of what joining stored: the list of doors is the first array inside it.
        Value::Object(map) => map
            .values()
            .filter_map(Value::as_array)
            .filter_map(|items| {
                let found = doors_in(&Value::Array(items.clone()));
                (!found.is_empty()).then_some(found)
            })
            .next()
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// One value that is an opening: it names a width and an offset.
fn as_opening(v: &Value) -> Option<Opening> {
    if v.get("width").is_none() || v.get("offset").is_none() {
        return None;
    }
    serde_json::from_value(v.clone()).ok()
}

fn joined_width(joined: &[Opening]) -> f64 {
    if joined.len() < 2 {
        return 0.0;
    }
    let left = joined.iter().map(|o| o.offset - o.width / 2.0).fold(f64::INFINITY, f64::min);
    let right = joined.iter().map(|o| o.offset + o.width / 2.0).fold(f64::NEG_INFINITY, f64::max);
    right - left
}

fn restore_from_joined(model: &mut cadcraft_doc::arch::ArchModel, d: &Opening, joined: &[Opening]) -> Vec<Value> {
    let shift = d.offset - ((joined[0].offset + joined[1].offset) / 2.0);
    model.remove_opening(d.id);
    let mut out = Vec::new();
    for saved in joined {
        let mut o = saved.clone();
        o.host = d.host;
        o.offset += shift;
        o.joined = None;
        model.put_opening(o.clone());
        out.push(json!(format!("o{}", o.id)));
    }
    out
}

/// One single door of a double one: the double door's own type with one leaf.
fn single_ty(ty: &DoorType) -> DoorType {
    let mut single = ty.clone();
    single.leaves = 1;
    single.leaves_set = true;
    single
}

/// The `hinge` of one of the two doors, on its outer side.
fn single_opening(base: &Opening, host: ArchId, offset: f64, width: f64, sill: f64, height: f64, ty: OpeningType, hinge: Hinge) -> Opening {
    let allowance = base.rough_width - base.width;
    let mut o = base.clone();
    o.host = host;
    o.offset = offset;
    o.width = width;
    o.rough_width = width + allowance;
    o.sill = sill;
    o.height = height;
    o.rough_height = height + allowance;
    o.joined = None;
    o.hinge = hinge;
    o.set_type(ty);
    o
}

fn reply_opening(o: &Opening) -> Value {
    let v = serde_json::to_value(o).unwrap_or(Value::Null);
    json!({
        "opening": format!("o{}", o.id),
        "width": o.width,
        "offset": o.offset,
        "mark": v.get("mark").and_then(Value::as_str).unwrap_or("").to_string(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    fn two_doors() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6], [0, 0]], "exterior": true})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0, "width": 0.8, "height": 2.1})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.8, "height": 2.1})).unwrap();
        s
    }

    fn openings(s: &mut Session) -> usize {
        s.execute("arch.inspect", &json!({"openings": true})).unwrap()["openings"].as_array().map_or(0, Vec::len)
    }

    #[test]
    fn two_doors_that_touch_are_one_opening_and_one_row() {
        let mut s = two_doors();
        let r = s.execute("opening.join", &json!({"ids": ["o0", "o1"]})).unwrap();
        assert_eq!(r["opening"], "o0");
        assert!((r["width"].as_f64().unwrap() - 1.8).abs() < 1e-9);
        assert!((r["offset"].as_f64().unwrap() - 2.5).abs() < 1e-9);
        assert_eq!(openings(&mut s), 1);
    }

    #[test]
    fn taken_apart_they_are_as_before() {
        let mut s = two_doors();
        s.execute("opening.join", &json!({"ids": ["o0", "o1"]})).unwrap();
        let r = s.execute("opening.unjoin", &json!({"id": "o0"})).unwrap();
        assert_eq!(r["openings"].as_array().unwrap().len(), 2);
        assert_eq!(openings(&mut s), 2);
        let rows = s.execute("arch.inspect", &json!({"openings": true})).unwrap()["openings"].as_array().unwrap().clone();
        assert!((rows[0]["width"].as_f64().unwrap() - 0.8).abs() < 1e-9);
        assert!((rows[1]["width"].as_f64().unwrap() - 0.8).abs() < 1e-9);
    }

    #[test]
    fn a_moved_double_door_gives_two_moved_doors() {
        let mut s = two_doors();
        s.execute("opening.join", &json!({"ids": ["o0", "o1"]})).unwrap();
        s.execute("opening.edit", &json!({"id": "o0", "offset": 3.0, "width": 2.4})).unwrap();
        let r = s.execute("opening.unjoin", &json!({"id": "o0"})).unwrap();
        assert_eq!(r["openings"].as_array().unwrap().len(), 2);
        let rows = s.execute("arch.inspect", &json!({"openings": true})).unwrap()["openings"].as_array().unwrap().clone();
        assert!((rows[0]["width"].as_f64().unwrap() - 1.1).abs() < 1e-9);
        assert!((rows[1]["width"].as_f64().unwrap() - 1.1).abs() < 1e-9);
        assert!((rows[0]["offset"].as_f64().unwrap() - 2.35).abs() < 1e-9);
        assert!((rows[1]["offset"].as_f64().unwrap() - 3.65).abs() < 1e-9);
    }

    #[test]
    fn doors_that_do_not_fit_are_refused_by_name() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6], [0, 0]], "exterior": true})).unwrap();
        s.execute("window", &json!({"wall": "w0", "offset": 2.0, "width": 0.8, "height": 1.2})).unwrap();
        s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 0.8, "height": 1.2})).unwrap();
        let e = s.execute("opening.join", &json!({"ids": ["o0", "o1"]})).unwrap_err();
        assert!(e.to_string().contains("window"), "{e}");
    }
}
