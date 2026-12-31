//! `opening.center`: put one or more openings in the middle of their wall, or of the room beside it.
//!
//! A room's polygon already lies on the inner faces, so the stretch of the wall a room covers is one of
//! its edges, or the union of edges that lie on the wall's line and touch. The new offset is the middle
//! of that stretch, measured from the wall's start exactly as `Opening.offset` is. Several ids are moved
//! one after the other in the order given, in one undo step, and all or nothing.

use serde_json::{Value, json};

use cadcraft_doc::ArchId;
use cadcraft_doc::arch::{ArchModel, Opening, OpeningTop, Wall, opening_label, wall_label};
use cadcraft_geom::Vec2;

use crate::EngineError;
use crate::Session;
use crate::cmd::CommandSpec;
use crate::cmd::arch::opening::{parse_arch_id, validate_top};
use crate::cmd::bad;

/// The command id, named in every refusal of this module.
const CMD: &str = "opening.center";

/// How far a room edge may be from the wall's middle line and still be its face: half the wall plus a
/// little more, so a room whose polygon is drawn on the finished face is found.
const FACE_MARGIN: f64 = 0.02;

/// How nearly parallel a room edge must be to the wall to be taken for the face along it.
const PARALLEL: f64 = 0.001;

/// Two stretches on one line are one when they touch, or overlap by no more than this.
const TOUCHES: f64 = 1e-6;

/// Which stretch of the wall an opening is centred in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    /// Half the wall's own length.
    Wall,
    /// The middle of the room's edge along the wall.
    Room,
}

/// Read `on`.
fn on_param(p: &Value) -> Result<On, EngineError> {
    match crate::cmd::str_param(p, "on").map(|s| s.trim().to_ascii_lowercase()) {
        Some(s) if s == "wall" => Ok(On::Wall),
        Some(s) if s == "room" => Ok(On::Room),
        Some(s) => Err(bad(CMD, format!("`on` must be \"wall\" or \"room\", not `{s}`"))),
        None => Err(bad(CMD, "`on` is required: \"wall\" or \"room\"")),
    }
}

/// The openings this command acts on, in the order given: `id` or `ids`.
fn id_list(p: &Value) -> Result<Vec<ArchId>, EngineError> {
    let one = |key: &str, v: &Value| -> Result<ArchId, EngineError> {
        let s = match v {
            Value::String(s) => s.trim().to_string(),
            Value::Number(_) => v.to_string(),
            _ => return Err(bad(CMD, format!("`{key}` must be an opening id"))),
        };
        if s.is_empty() {
            return Err(bad(CMD, format!("`{key}` must be an opening id")));
        }
        parse_arch_id(&s, "opening").map_err(|e| bad(CMD, format!("`{key}`: {e}")))
    };
    if let Some(list) = p.get("ids").and_then(Value::as_array) {
        if list.is_empty() {
            return Err(bad(CMD, "`ids` must list at least one opening id"));
        }
        return list.iter().map(|v| one("ids", v)).collect();
    }
    match p.get("id").filter(|v| !v.is_null()) {
        Some(v) => Ok(vec![one("id", v)?]),
        None => Err(bad(CMD, "`id` or `ids` is required")),
    }
}

/// The room `room` names, when it was given.
fn room_param(p: &Value) -> Result<Option<ArchId>, EngineError> {
    match p.get("room").filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => super::parse_room_id(CMD, v).map(Some),
    }
}

/// The stretch of the wall's middle line that one room edge covers, and the middle of it in offsets.
fn edge_stretch(unit: Vec2, wall: &Wall, a: Vec2, b: Vec2) -> Option<(f64, f64)> {
    let from = a - wall.start;
    let to = b - wall.start;
    let dir = b - a;
    let len = a.dist(b);
    if !len.is_finite() || len < 1e-9 {
        return None;
    }
    let along = dir * (1.0 / len);
    // Parallel to the wall, and within the wall plus the margin of its middle line. A room polygon can
    // lie a full thickness away when the wall was drawn from its outer face.
    let across_wall = unit.x * along.y - unit.y * along.x;
    let perp = Vec2::new(-unit.y, unit.x);
    let near = from.dot(perp).abs();
    if !near.is_finite() || across_wall.abs() > PARALLEL || near > wall.thickness + FACE_MARGIN {
        return None;
    }
    let mut s0 = from.dot(unit);
    let mut s1 = to.dot(unit);
    if !s0.is_finite() || !s1.is_finite() {
        return None;
    }
    if s0 > s1 {
        std::mem::swap(&mut s0, &mut s1);
    }
    Some((s0, s1))
}

/// Whether the point lies on the left of the wall, from its start to its end.
fn left_of(wall: &Wall, unit: Vec2, a: Vec2) -> bool {
    let from = a - wall.start;
    unit.x * from.y - unit.y * from.x > 0.0
}

/// The stretches of the wall that one room covers, where its polygon touches the opening's own place.
fn room_spans(model: &ArchModel, wall: &Wall, o: &Opening, want: Option<ArchId>) -> Vec<(bool, f64)> {
    let lo = o.offset - o.width / 2.0;
    let hi = o.offset + o.width / 2.0;
    let unit = (wall.end - wall.start).normalized();
    let mut out = Vec::new();
    for r in model.rooms.iter().filter(|r| r.level == wall.base_level) {
        if want.is_some_and(|w| r.id != w) {
            continue;
        }
        let poly = &r.polygon;
        let mut spans: Vec<(f64, f64)> = Vec::new();
        let mut left = false;
        for i in 0..poly.len() {
            let (Some(stretch), side) = (edge_stretch(unit, wall, poly[i], poly[(i + 1) % poly.len()]), left_of(wall, unit, poly[i])) else {
                continue;
            };
            // The room must lie along the wall where the opening stands.
            if stretch.1 < lo || stretch.0 > hi {
                continue;
            }
            left |= side;
            spans.push(stretch);
        }
        if spans.is_empty() {
            continue;
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Edges on one line that touch are one stretch.
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for (s0, s1) in spans {
            match merged.last_mut() {
                Some(last) if s0 <= last.1 + TOUCHES => {
                    if s1 > last.1 {
                        last.1 = s1;
                    }
                }
                _ => merged.push((s0, s1)),
            }
        }
        out.extend(merged.into_iter().map(|(s0, s1)| (left, (s0 + s1) / 2.0)));
    }
    out
}

/// The middle of the wall, or of the room beside it, as `Opening.offset`.
fn centre(model: &ArchModel, o: &Opening, on: On, want: Option<ArchId>) -> Result<f64, EngineError> {
    let wall = model.wall(o.host).ok_or_else(|| bad(CMD, format!("no wall {}", wall_label(o.host))))?;
    let length = wall.start.dist(wall.end);
    if !length.is_finite() || length < 1e-9 {
        return Err(bad(CMD, format!("wall {} has no length", wall_label(o.host))));
    }
    match on {
        On::Wall => Ok(length / 2.0),
        On::Room => {
            let found = room_spans(model, wall, o, want);
            let chosen = match want {
                // The room named, whichever side of the wall it lies on.
                Some(_) => found.into_iter().next(),
                // Without `room`, the room on the wall's left; one on the right only when there is none.
                None => {
                    let mut chosen: Option<(bool, f64)> = None;
                    for now in &found {
                        match chosen {
                            None => chosen = Some(*now),
                            Some((was_left, _)) if !was_left && now.0 => chosen = Some(*now),
                            Some(_) => {}
                        }
                    }
                    chosen
                }
            };
            chosen.map_or_else(
                || Err(bad(CMD, format!("`on`: no room lies beside {} at {}", wall_label(o.host), opening_label(o.id)))),
                |(_, middle)| Ok(middle),
            )
        }
    }
}

/// Move one opening to `offset` the way `arch.opening.move` does: re-validated against the wall with the
/// opening itself left out, and its shaped top derived again at the new place.
fn move_to(s: &mut Session, id: ArchId, offset: f64) -> Result<(), EngineError> {
    let label = opening_label(id);
    let d = s.doc_mut()?;
    let mut o = match d.arch.opening(id) {
        Some(o) => o.clone(),
        None => return Err(bad(CMD, format!("no opening {label}"))),
    };
    let host = o.host;
    let check_h = cadcraft_arch::opening::check_height(&d.arch, &o);
    cadcraft_arch::opening::validate_placement(&d.arch, host, offset, o.width, o.sill, check_h, o.kind, &o.opening_type(), Some(id))
        .map_err(|e| bad(CMD, format!("{label}: {e}")))?;
    // A shaped top is checked, and a roof top's height derived, at the new centre.
    if o.top != OpeningTop::Square {
        o.offset = offset;
        validate_top(&d.arch, &mut o).map_err(|e| bad(CMD, format!("{label}: {e}")))?;
    }
    super::room::guard_door(&d.arch, &o, CMD)?;
    if let Some(i) = d.arch.opening_index(id) {
        if let Some(slot) = d.arch.openings.get_mut(i) {
            slot.offset = offset;
            if o.top != OpeningTop::Square {
                slot.height = o.height;
                slot.rough_height = o.rough_height;
            }
        }
    }
    d.touch_arch();
    Ok(())
}

/// Centre the openings `id` or `ids` names, in the order given: one undo step, all or nothing.
fn run(s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    let on = on_param(p)?;
    let want = room_param(p)?;
    let ids = id_list(p)?;
    // One undo step for every opening, and nothing of a refusal is left behind.
    let before = s.doc()?.clone();
    let mut rows = Vec::new();
    for id in ids {
        let (offset, label) = {
            let d = s.doc()?;
            let o = d.arch.opening(id).ok_or_else(|| bad(CMD, format!("no opening {}", opening_label(id))))?;
            (centre(&d.arch, &o, on, want)?, opening_label(id))
        };
        if let Err(e) = move_to(s, id, offset) {
            *s.doc_mut()? = before;
            return Err(e);
        }
        rows.push(json!({"id": label, "offset": offset}));
    }
    Ok(json!({"openings": rows, "on": if on == On::Wall { "wall" } else { "room" }}))
}

/// Command specs for `opening.center`.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new(CMD, "Center Opening", run).menu(&["Architecture", "Doors and Windows", "Center Opening"])]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use crate::Session;

    /// A session with one 6 m wall at the origin.
    fn session_with_wall() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [6.0, 0.0]], "thickness": 0.2})).expect("wall");
        s
    }

    /// The house of the brief: a 6 x 4 m house with walls 0.2 thick and a 0.1 m partition at x = 4.
    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0], [0.0, 0.0]], "thickness": 0.2, "exterior": true}))
            .expect("the ring");
        s.execute("wall", &json!({"points": [[4.0, 0.0], [4.0, 4.0]], "thickness": 0.1, "type": "interior"})).expect("the partition");
        s.execute("roomdetect", &json!({})).expect("the rooms");
        s
    }

    fn offset_of(s: &Session, id: ArchId) -> f64 {
        s.doc().expect("doc").arch.opening(id).expect("opening").offset
    }

    /// A middle worked out from corners is a sum of products, so its last digits may differ.
    fn assert_near(v: &Value, want: f64, what: &str) {
        let got = v.as_f64().expect("a number");
        assert!((got - want).abs() < 1e-9, "{what}: {got} against {want}");
    }

    /// `on: "wall"` is half the wall's own length, measured from its start.
    #[test]
    fn a_door_in_a_wall_four_metres_long_stands_at_two() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1})).expect("door");
        let r = s.execute("opening.center", &json!({"id": "o0", "on": "wall"})).expect("centre");
        assert_eq!(r["on"], json!("wall"));
        assert_eq!(r["openings"][0]["id"], json!("o0"));
        assert_eq!(r["openings"][0]["offset"], json!(3.0));
        assert!((offset_of(&s, ArchId(0)) - 3.0).abs() < 1e-9, "offset {}", offset_of(&s, ArchId(0)));
    }

    /// `on: "room"` is the middle of the room's edge along the wall: between its faces, not the middle
    /// lines. Without `room` the room whose edge lies where the opening stands is the one taken.
    #[test]
    fn the_middle_of_the_room_is_between_its_faces() {
        let mut s = house();
        s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1})).expect("the west door");
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1})).expect("the east door");
        let west = s.execute("opening.center", &json!({"id": "o0", "on": "room"})).expect("the west room");
        assert_near(&west["openings"][0]["offset"], 2.025, "the west door");
        assert!((offset_of(&s, ArchId(0)) - 2.025).abs() < 1e-6, "offset {}", offset_of(&s, ArchId(0)));
        let east = s.execute("opening.center", &json!({"ids": ["o1"], "on": "room"})).expect("the east room");
        assert_eq!(east["on"], json!("room"));
        assert_near(&east["openings"][0]["offset"], 4.975, "the east door");
        assert!((offset_of(&s, ArchId(1)) - 4.975).abs() < 1e-6, "offset {}", offset_of(&s, ArchId(1)));
    }

    /// Several ids are one step and all or nothing: a second opening that would stand on the first is
    /// refused by its own id, and neither opening has moved.
    #[test]
    fn two_doors_cannot_share_the_middle() {
        let mut s = house();
        s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1})).expect("the west door");
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1})).expect("the east door");
        let e = s
            .execute("opening.center", &json!({"ids": ["o0", "o1"], "on": "wall"}))
            .expect_err("a second door at the same middle stands on the first");
        let msg = e.to_string();
        assert!(msg.contains("o1"), "the refusal names the opening: {msg}");
        assert!((offset_of(&s, ArchId(0)) - 1.0).abs() < 1e-9, "all or nothing: {}", offset_of(&s, ArchId(0)));
        assert!((offset_of(&s, ArchId(1)) - 5.0).abs() < 1e-9, "all or nothing: {}", offset_of(&s, ArchId(1)));
        // One undo step takes both openings back to where they were drawn.
        s.undo().expect("undo");
        assert!((offset_of(&s, ArchId(0)) - 1.0).abs() < 1e-9);
        assert!((offset_of(&s, ArchId(1)) - 5.0).abs() < 1e-9);
    }
}
