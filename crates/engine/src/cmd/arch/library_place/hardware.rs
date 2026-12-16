//! Placing a hardware item: a door set clicked over a door goes onto it, a hinge or latch clicked
//! over a cabinet goes onto the cabinet, and so does a built-in pull or knob or a user's copy of
//! one (a `user:` id).

use cadcraft_arch::library::ItemRecord;
use cadcraft_doc::arch::{cabinet_label, opening_label};
use cadcraft_doc::{ArchId, Drawing};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::bad;
use crate::{EngineError, Result, Session};

/// How far from a door's opening segment a click still counts as over the door, in metres.
const DOOR_REACH: f64 = 0.5;

fn refuse(msg: impl Into<String>) -> EngineError {
    EngineError::Other(msg.into())
}

fn point_at(p: &Value) -> Result<Vec2> {
    let arr = p.get("at").and_then(Value::as_array).filter(|a| a.len() == 2).ok_or_else(|| bad("library.place", "`at` must be [x, y]"))?;
    let x = arr[0].as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad("library.place", "`at[0]` must be a finite number"))?;
    let y = arr[1].as_f64().filter(|y| y.is_finite()).ok_or_else(|| bad("library.place", "`at[1]` must be a finite number"))?;
    Ok(Vec2::new(x, y))
}

/// The level named by `level` (an index or a name), else the one the plan shows.
fn level_for(doc: &Drawing, p: &Value) -> Result<u32> {
    let Some(v) = p.get("level") else {
        return Ok(doc.arch.plan_level.or_else(|| doc.arch.levels.first().map(|l| l.index)).unwrap_or(0));
    };
    let known = |n: u32| doc.arch.level(n).is_some() || (doc.arch.levels.is_empty() && n == 0);
    if let Some(n) = v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| known(*n)) {
        return Ok(n);
    }
    if let Some(t) = v.as_str().map(str::trim).filter(|t| !t.is_empty()) {
        if let Some(l) = doc.arch.levels.iter().find(|l| l.name == t) {
            return Ok(l.index);
        }
        if let Some(n) = t.parse::<u32>().ok().filter(|n| known(*n)) {
            return Ok(n);
        }
    }
    Err(bad("library.place", format!("unknown level `{v}`")))
}

/// Distance from `p` to the segment `a`-`b`.
fn segment_dist(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b - a;
    let len2 = ab.dot(ab);
    let t = if len2 > 1e-18 { ((p - a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    p.dist(a + ab * t)
}

/// The door on `level` nearest `at` (within [`DOOR_REACH`] of its opening segment: the wall's
/// centre line between the two jambs).
fn door_near(doc: &Drawing, at: Vec2, level: u32) -> Option<ArchId> {
    let mut best: Option<(f64, ArchId)> = None;
    for o in doc.arch.openings.iter().filter(|o| o.kind == cadcraft_doc::arch::OpeningKind::Door) {
        let Some(w) = doc.arch.walls.iter().find(|w| w.id == o.host && w.base_level == level) else { continue };
        let axis = w.end - w.start;
        let len = axis.len();
        if !(len.is_finite() && len > 1e-9 && o.offset.is_finite() && o.width.is_finite()) {
            continue;
        }
        let dir = axis * (1.0 / len);
        let half = o.width.max(0.0) / 2.0;
        let d = segment_dist(at, w.start + dir * (o.offset - half), w.start + dir * (o.offset + half));
        if d <= DOOR_REACH && best.is_none_or(|(bd, bid)| d < bd || (d == bd && o.id < bid)) {
            best = Some((d, o.id));
        }
    }
    best.map(|(_, id)| id)
}

/// The cabinet on `level` whose footprint holds `at`.
fn cabinet_at(doc: &Drawing, at: Vec2, level: u32) -> Option<ArchId> {
    let mut cabs: Vec<_> = doc.arch.cabinets.iter().filter(|c| c.level == level && c.width.is_finite() && c.depth.is_finite()).collect();
    cabs.sort_by_key(|c| c.id);
    cabs.into_iter()
        .find(|c| {
            let (sin, cos) = c.rotation.to_radians().sin_cos();
            let d = at - c.position;
            let (u, v) = (cos * d.x + sin * d.y, -sin * d.x + cos * d.y);
            u.abs() <= c.width / 2.0 + 1e-9 && v >= -1e-9 && v <= c.depth + 1e-9
        })
        .map(|c| c.id)
}

/// The reply for placing `item` when it is hardware, else `None`.
pub(crate) fn place(s: &mut Session, item: &ItemRecord, p: &Value) -> Result<Option<Value>> {
    // A user copy takes the symbol type of the item it copies when its own is empty.
    let symbol_type = match s.library.resolved(&item.id) {
        Some((copy, Some(source))) if copy.symbol_type.is_empty() => source.symbol_type,
        Some((copy, _)) => copy.symbol_type,
        None => item.symbol_type.clone(),
    };
    match symbol_type.as_str() {
        "door-hardware" => {
            let at = point_at(p)?;
            let doc = s.doc()?;
            let level = level_for(&doc, p)?;
            let id = door_near(&doc, at, level).ok_or_else(|| refuse("No door within 0.5 m of the click."))?;
            if let Some(o) = doc.arch.openings.iter().find(|o| o.id == id) {
                cadcraft_arch::door_hardware::fits(o).map_err(refuse)?;
            }
            let label = opening_label(id);
            s.execute("opening.edit", &json!({ "id": label, "hardware": item.id }))?;
            Ok(Some(json!({ "swapped": { "opening": label, "part": "hardware" } })))
        }
        // A built-in pull or knob (a Hardware item) goes on the cabinet under the click, and so does a user's copy
        // of one (a `user:` id).
        part @ ("pull" | "knob") if item.kind == cadcraft_arch::library::ItemKind::Hardware || item.id.starts_with("user:") => {
            let at = point_at(p)?;
            let doc = s.doc()?;
            let level = level_for(&doc, p)?;
            let id = cabinet_at(&doc, at, level).ok_or_else(|| refuse(format!("A {part} goes on a cabinet: no cabinet under the click.")))?;
            let label = cabinet_label(id);
            s.execute("cabinet.edit", &json!({ "id": label, "pull": item.id }))?;
            Ok(Some(json!({ "swapped": { "cabinet": label, "part": "pull" } })))
        }
        part @ ("hinge" | "latch") => {
            let at = point_at(p)?;
            let doc = s.doc()?;
            let level = level_for(&doc, p)?;
            let id = cabinet_at(&doc, at, level).ok_or_else(|| refuse(format!("A {part} goes on a cabinet: no cabinet under the click.")))?;
            let label = cabinet_label(id);
            s.execute("cabinet.edit", &json!({ "id": label, part: item.id }))?;
            Ok(Some(json!({ "swapped": { "cabinet": label, "part": part } })))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]], "thickness": 0.2 })).unwrap();
        s.execute("door", &json!({ "wall": "w0", "offset": 2.0 })).unwrap();
        s
    }

    #[test]
    fn door_set_item_over_a_door_swaps_its_hardware() {
        let mut s = session();
        let r = s.execute("library.place", &json!({ "item": "hardware:door-passage-lever", "at": [2.2, 0.3] })).unwrap();
        assert_eq!(r, json!({ "swapped": { "opening": "o0", "part": "hardware" } }));
        let doc = s.doc().unwrap();
        assert!(doc.arch.openings.iter().any(|o| o.hardware.is_some()));
    }

    #[test]
    fn contract_door_set_item_over_a_door_swaps_its_hardware() {
        use cadcraft_doc::arch::{DoorFunction, DoorHandle};

        let mut s = session();
        let r = s.execute("library.place", &json!({ "item": "hardware:door-passage-lever", "at": [2.2, 0.3] })).unwrap();
        assert_eq!(r, json!({ "swapped": { "opening": "o0", "part": "hardware" } }));
        let doc = s.doc().unwrap();
        let hw = doc.arch.openings[0].hardware.clone().expect("hardware");
        assert_eq!((hw.handle, hw.function, hw.deadbolt), (DoorHandle::Lever, DoorFunction::Passage, false));
    }

    #[test]
    fn door_set_item_away_from_doors_is_refused() {
        let mut s = session();
        let e = s.execute("library.place", &json!({ "item": "hardware:door-passage-lever", "at": [8.0, 0.0] })).unwrap_err();
        assert_eq!(e.to_string(), "No door within 0.5 m of the click.");
    }

    #[test]
    fn hinge_item_over_a_cabinet_sets_its_hinge() {
        let mut s = session();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 6.0, "width": 0.9 })).unwrap();
        let (c, at) = {
            let doc = s.doc().unwrap();
            let c = doc.arch.cabinets[0].clone();
            (c.id, [c.position.x, c.position.y + 0.1])
        };
        let r = s.execute("library.place", &json!({ "item": "hardware:hinge-butt", "at": at })).unwrap();
        assert_eq!(r, json!({ "swapped": { "cabinet": cabinet_label(c), "part": "hinge" } }));
        assert_eq!(s.doc().unwrap().arch.cabinets[0].hinge.as_deref(), Some("hardware:hinge-butt"));
    }

    #[test]
    fn other_items_fall_through() {
        let mut s = session();
        let item = ItemRecord { id: "x:other".into(), symbol_type: "pull".into(), ..Default::default() };
        assert!(place(&mut s, &item, &json!({ "at": [2.0, 0.0] })).unwrap().is_none());
    }
}
